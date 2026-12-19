//! Everything derived from the project that the front ends, reports, checks and
//! exports share: device index, netlists, connections, panel wiring, 3D routing and
//! field plan, the report tables of the registered reports (generated on demand) and
//! the issues the host's checks found.

use crate::ext::Report;
use crate::index::Index;
pub use crate::issue::{Issue, Severity};
pub use crate::parallel::{join, par_map, par_map_n, threads};
use crate::model::{Project, ReportId};
use crate::netlist::{Connection, NetQueries, Netlist};
use crate::panel::{self, OpenWire, RoutedWire};
use crate::report_queries::{Reader, ReportDb};
use crate::table::Table;
pub use queries::PanelQueries;
use openecraft_i18n::tr;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Everything derived from the project that is expensive enough to cache. The report
/// tables are generated when they are first asked for ([`Analysis::report`]).
#[derive(Default)]
pub struct Analysis {
    /// Tells this analysis from every other one built before (caches of the front ends
    /// that follow the analysis); 0 for an empty one.
    pub id: u64,
    /// Device / cross-reference index.
    pub index: Index,
    pub netlist: Netlist,
    /// Netlist with the terminal sides apart: one net per physical connection
    /// (wire numbers, cables).
    pub open: Netlist,
    pub issues: Vec<Issue>,
    /// Virtual wiring of the panel layout.
    pub wiring: Vec<RoutedWire>,
    /// Connections the panel layout could not route.
    pub open_wires: Vec<OpenWire>,
    /// Changes since the last revision (revision marks).
    pub changes: Vec<crate::revision::PageChanges>,
    /// Point-to-point connections: the same `Arc` from analysis to analysis of one [`QueryDb`] while they stay
    /// equal.
    pub connections: Arc<Vec<Connection>>,
    /// The wires at each connection point, for the termination of their ends (twin
    /// ferrules).
    pub ends: crate::production::Ends,
    /// Fill levels of the cable ducts the wiring runs through.
    pub duct_fill: Vec<panel::DuctFill>,
    /// The weight of each enclosure, by index ([`panel::enclosure_weight`]).
    pub weights: Vec<panel::Weight>,
    /// 3D routing of wires, cables and tubes.
    pub routing: crate::routing3d::Routing,
    /// `routing` is what is left of the routing of an earlier state until the routing
    /// of this one is ready ([`QueryDb::analyse_kept`]).
    pub routes_pending: bool,
    /// Cables planned through the route network of the plant.
    pub field: crate::field::Plan,
    /// Reports the tables come from: the built-in ones until the host sets the
    /// reports of its registry ([`Analysis::set_reports`]).
    reports: Vec<Report>,
    /// The report tables as queries, kept with the [`QueryDb`] from analysis to analysis.
    report_db: ReportDb,
    /// The tables [`Analysis::make_report`] made, given before the queries, which hold those of later analyses.
    made: Vec<(String, Arc<Table>)>,
    /// Findings of the layout checks per enclosure.
    layout: Mutex<HashMap<usize, Arc<Vec<panel::Finding>>>>,
}

/// Id of the next analysis built.
static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// The steps of building an analysis, in their order, and the checks the host runs
/// on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Netlists,
    Connections,
    Wiring,
    Routing,
    Ducts,
    Checks,
}

impl Step {
    pub const ALL: [Step; 6] = [Step::Netlists, Step::Connections, Step::Wiring, Step::Routing, Step::Ducts, Step::Checks];

    pub fn title(self) -> &'static str {
        match self {
            Step::Netlists => tr("Building the netlists"),
            Step::Connections => tr("Collecting the connections"),
            Step::Wiring => tr("Wiring the panels"),
            Step::Routing => tr("Routing cables and pipes in 3D"),
            Step::Ducts => tr("Filling the cable ducts"),
            Step::Checks => tr("Checking the project"),
        }
    }
}

/// Where a build of the analysis is: its step and, in a step of many items (the 3D
/// routing), how many of `total` are done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub step: Step,
    pub done: usize,
    pub total: usize,
}

/// What an analysis keeps for the next one of the same project: the queries of the
/// netlists and connections (a page is scanned again only when it or the symbol
/// library changed) and the 3D routing while nothing it depends on changed are
/// reused (see [`QueryDb::analyse`]). A clone is a snapshot of the query databases (it
/// keeps their results and goes on on its own), except the report tables, which the clone shares
/// (a table computed by an analysis of either is kept for both).
#[derive(Clone, Default)]
pub struct QueryDb {
    queries: NetQueries,
    routing: crate::routing3d::Cache,
    index: crate::index::IndexDb,
    panels: PanelQueries,
    reports: ReportDb,
    checks: crate::ext::CheckQueries,
    /// What changed in the project since the build before, for the next build only.
    changes: Option<crate::changes::ChangeSet>,
}

impl QueryDb {
    /// The results of the checks that declare what they read, kept from build to build.
    pub fn checks_mut(&mut self) -> &mut crate::ext::CheckQueries {
        &mut self.checks
    }

    /// How often the query of this name ran its function since the first build (the
    /// queries of the index, the netlists and the panels; names are unique), for tests
    /// and the profile of the session.
    pub fn recomputed(&self, name: &str) -> usize {
        self.queries.recomputed(name) + self.index.recomputed(name) + self.panels.recomputed(name)
    }

    /// How many report tables were computed (not counting kept ones).
    pub fn reports_recomputed(&self) -> usize {
        self.reports.recomputed()
    }

    /// Tells the cache what changed in the project since its last build
    /// ([`crate::history::History::changes_since`]): the next build compares only the pages
    /// and enclosures the change set names with the ones it holds, instead of all of them.
    /// Only for a project that differs from the last one built by these changes alone.
    pub fn set_changes(&mut self, changes: crate::changes::ChangeSet) {
        self.changes = Some(changes);
    }

    /// Pages and enclosures the last build compared with the ones the queries hold
    /// (all of them without [`QueryDb::set_changes`]).
    pub fn compared(&self) -> usize {
        self.queries.compared() + self.index.compared() + self.panels.compared()
    }

    /// Pages scanned again by the last build (both netlists).
    pub fn scanned(&self) -> usize {
        self.queries.scanned()
    }

    /// The 3D routing kept here as text, for [`QueryDb::adopt_routing`] of a build of
    /// the same project where it cannot be handed over otherwise (another process,
    /// the worker of a web page); none before the first build.
    pub fn routing_searched(&self) -> Option<String> {
        self.routing.searched()
    }

    /// Takes a 3D routing searched elsewhere ([`QueryDb::routing_searched`]): the next
    /// build takes it instead of searching, if it is of the same wiring and language.
    pub fn adopt_routing(&mut self, searched: &str) -> Result<(), String> {
        self.routing.adopt(searched)
    }

    /// A routing ([`QueryDb::routing_searched`]) as one of any language, for a routing
    /// known to have no translated text (the same in several languages).
    pub fn routing_for_any_language(searched: &str) -> Result<String, String> {
        crate::routing3d::Cache::for_any_language(searched)
    }

    /// Takes the 3D routing kept by `other` (a build of the same project elsewhere,
    /// e.g. in the background).
    pub fn keep_routing(&mut self, other: QueryDb) {
        self.routing = other.routing;
    }
}

impl Analysis {
    /// The analysis of a project on query databases of its own: nothing kept, for one
    /// use (tests, exports, commands that change the project). A front end that analyses
    /// again and again keeps a [`QueryDb`] and asks it ([`QueryDb::analyse`]).
    pub fn build(prj: &Project) -> Analysis {
        QueryDb::default().analyse(prj)
    }

    /// The connection of a key ([`crate::netlist::connection_key`]), if the drawing has it: the first of several, as
    /// the parallel cores of a cable, or two cables with the same source and target, join the same connection points.
    pub fn connection(&self, key: &crate::netlist::ConnectionKey) -> Option<&Connection> {
        self.connections.iter().find(|c| c.key == *key)
    }
}

impl QueryDb {
    /// The analysis of `prj`, taking from the databases what did not change since the
    /// last one. On machines with several cores the two netlists are built at the same time.
    pub fn analyse(&mut self, prj: &Project) -> Analysis {
        self.analyse_progress(prj, &|_| {})
    }

    /// Like [`QueryDb::analyse`], telling `progress` each step it begins and, in the 3D
    /// routing, each route.
    pub fn analyse_progress(&mut self, prj: &Project, progress: &(dyn Fn(Progress) + Sync)) -> Analysis {
        Analysis::build_inner(prj, self, progress, None)
    }

    /// Like [`QueryDb::analyse`], but the 3D routing is not searched: it is taken from
    /// the databases where nothing it depends on changed, otherwise what still fits of
    /// `before` (the routing of an earlier state) stands in for it, and
    /// [`Analysis::routes_pending`] is set. Fast enough after every edit; the routing is
    /// searched by an analysis elsewhere and handed over with [`QueryDb::keep_routing`].
    pub fn analyse_kept(&mut self, prj: &Project, before: &crate::routing3d::Routing) -> Analysis {
        self.analyse_kept_progress(prj, before, &|_| {})
    }

    /// Like [`QueryDb::analyse_kept`], telling `progress` each step it begins.
    pub fn analyse_kept_progress(&mut self, prj: &Project, before: &crate::routing3d::Routing, progress: &(dyn Fn(Progress) + Sync)) -> Analysis {
        Analysis::build_inner(prj, self, progress, Some(before))
    }
}

impl Analysis {
    fn build_inner(prj: &Project, cache: &mut QueryDb, progress: &(dyn Fn(Progress) + Sync), before: Option<&crate::routing3d::Routing>) -> Analysis {
        let step = |step| progress(Progress { step, done: 0, total: 0 });
        step(Step::Netlists);
        // Old files keep page id 0 (or repeated ids): a change set names no page there.
        let changes = cache.changes.take().filter(|_| {
            let ids: std::collections::BTreeSet<u64> = prj.pages.iter().map(|p| p.id).collect();
            ids.len() == prj.pages.len() && !ids.contains(&0)
        });
        let QueryDb { queries, routing: kept, index: queried, panels, reports: kept_reports, .. } = cache;
        queries.sync_changed(prj, changes.as_ref());
        let (netlist, open) = queries.netlists(prj);
        let idx = queried.build_changed(prj, changes.as_ref());
        step(Step::Connections);
        let conns = queries.connections(prj, &netlist, &open);
        step(Step::Wiring);
        panels.sync_changed(prj, &conns, changes.as_ref());
        let (mut wiring, open_wires) = panels.wiring(prj, &conns);
        // The queries are not shared between threads: these run before the routing.
        let (field, changes, weights) = (panels.field(prj, &conns), panels.changes(prj), panels.weights(prj));
        step(Step::Routing);
        let (routing, routes_pending) = match before {
            None => (crate::routing3d::analyse_cached(prj, &mut wiring, &conns, &open, kept, &|done, total| progress(Progress { step: Step::Routing, done, total })), false),
            Some(before) => match crate::routing3d::kept(prj, &mut wiring, &conns, &open, kept) {
                Some(routing) => (routing, false),
                // Only control points changed: the routes they lead searched again now,
                // among the others where they lie, until the whole routing is done.
                None => (crate::routing3d::rerouted(prj, &mut wiring, &conns, &open, kept).unwrap_or_else(|| before.interim(prj.layout.enclosures.len())), true),
            },
        };
        step(Step::Ducts);
        let fill = panels.duct_fill(prj, &wiring, &crate::routing3d::duct_contents(prj, &routing));
        Analysis {
            id: NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            index: idx,
            netlist,
            open,
            issues: Vec::new(),
            wiring,
            open_wires,
            changes,
            ends: panels.ends(prj, &conns),
            connections: conns,
            duct_fill: fill,
            weights,
            routing,
            routes_pending,
            field,
            reports: Vec::new(),
            report_db: kept_reports.share(),
            made: Vec::new(),
            layout: Mutex::default(),
        }
    }


    /// This analysis with the revision marks `changes` of a copy of its project that marks them otherwise (an export
    /// with a revision marking of its own): the rest as it is, the report tables made again from the copy.
    pub fn with_changes(&self, changes: Vec<crate::revision::PageChanges>) -> Analysis {
        Analysis {
            id: NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            index: self.index.clone(),
            netlist: self.netlist.clone(),
            open: self.open.clone(),
            issues: self.issues.clone(),
            wiring: self.wiring.clone(),
            open_wires: self.open_wires.clone(),
            changes,
            connections: self.connections.clone(),
            ends: self.ends.clone(),
            duct_fill: self.duct_fill.clone(),
            weights: self.weights.clone(),
            routing: self.routing.clone(),
            routes_pending: self.routes_pending,
            field: self.field.clone(),
            reports: self.reports.clone(),
            report_db: ReportDb::default(),
            made: Vec::new(),
            layout: Mutex::default(),
        }
    }

    /// The reports the tables come from.
    pub fn reports(&self) -> &[Report] {
        &self.reports
    }

    /// Takes the reports of the host's registry (built-in and of plugins).
    pub fn set_reports(&mut self, reports: impl IntoIterator<Item = Report>) {
        self.reports = reports.into_iter().collect();
        self.made.clear();
        self.report_db.register(&self.reports);
    }

    /// The table of a report: generated on the first call (from the project the
    /// analysis was built from) and kept, also for the analyses built next with the
    /// same [`QueryDb`] while what the report reads stays as it is ([`crate::report_queries`]).
    /// `None` for a report that is not registered.
    pub fn report(&self, prj: &Project, id: impl Into<ReportId>) -> Option<Arc<Table>> {
        let id = id.into();
        let r = self.reports.iter().find(|r| r.name == id.as_str())?;
        if let Some((_, table)) = self.made.iter().find(|(name, _)| *name == r.name) {
            return Some(table.clone());
        }
        crate::frame::with_column_offsets(prj, || Some(self.report_db.table(prj, self, r).unwrap_or_else(|| Arc::new((r.run)(prj, self).unwrap_or_default()))))
    }

    /// Makes the table of report `id`, which declares its reads, for a window that is to find it: outside the
    /// queries, which stay free for other tables while a plugin takes its time. A report with a [`Report::key`] then
    /// gives this table for as long as the analysis is shown, also after the language or a setting changed: it is
    /// not computed on the thread of the window, the next analysis has the new one.
    pub fn make_report(&mut self, prj: &Project, id: impl Into<ReportId>) {
        let id = id.into();
        let Some(at) = self.reports.iter().position(|r| r.name == id.as_str() && r.reads.is_some()) else { return };
        let (table, every) = crate::frame::with_column_offsets(prj, || self.report_db.table_apart(prj, self, &self.reports[at]));
        if self.reports[at].key.is_none() || self.id == 0 {
            return;
        }
        self.made.retain(|(name, _)| *name != id.as_str());
        self.made.push((id.as_str().to_string(), table.clone()));
        let r = &mut self.reports[at];
        let stamp = r.stamp.clone();
        let now = move || (openecraft_i18n::lang(), stamp.as_ref().map(|s| s()));
        let (then, areas, given) = (now(), r.areas.clone(), table.clone());
        r.run = Arc::new(move |_: &Project, _: &Analysis| Ok(Table::clone(&given)));
        r.reads = Some(Arc::new(move |rd: &Reader| {
            // What the table was made from, so that the queries compute it again for a later analysis.
            rd.project(&areas);
            if every || now() != then {
                rd.each_analysis();
            }
            Ok(Table::clone(&table))
        }));
    }

    /// How many report tables the queries computed so far, for tests.
    pub fn reports_computed(&self) -> usize {
        self.report_db.recomputed()
    }

    /// The reports that read an area of the project or the analysis they did not declare, each once, for
    /// tests: every entry is a bug of the report, the list must be empty.
    pub fn reports_undeclared(&self) -> Vec<(String, crate::report_queries::Area)> {
        self.report_db.undeclared()
    }

    /// Forgets the findings of the layout checks. The report tables follow the language
    /// and the project as queries and need no clearing.
    pub fn clear_reports(&self) {
        if let Ok(mut m) = self.layout.lock() {
            m.clear();
        }
    }

    /// The findings of the layout checks of enclosure `ei` ([`panel::validate`]),
    /// made on the first call (from the project the analysis was built from) and kept.
    pub fn layout_findings(&self, prj: &Project, ei: usize) -> Arc<Vec<panel::Finding>> {
        if let Some(f) = self.layout.lock().ok().and_then(|m| m.get(&ei).cloned()) {
            return f;
        }
        let Some(e) = prj.layout.enclosures.get(ei) else { return Arc::default() };
        let found = Arc::new(panel::validate(prj, e));
        if let Ok(mut m) = self.layout.lock() {
            m.insert(ei, found.clone());
        }
        found
    }

}

mod queries;
impl crate::harness::Wired for Analysis {
    fn connections(&self) -> &[Connection] {
        &self.connections
    }

    fn open(&self) -> &Netlist {
        &self.open
    }

    fn wiring(&self) -> &[RoutedWire] {
        &self.wiring
    }

    fn routing(&self) -> &crate::routing3d::Routing {
        &self.routing
    }
}

#[cfg(test)]
mod tests;
