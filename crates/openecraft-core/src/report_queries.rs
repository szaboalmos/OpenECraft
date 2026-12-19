//! Report tables as queries (roadmap 2.4, `docs/architecture/queries.md`): one
//! `report(name)` query per report, kept from analysis to analysis in [`ReportDb`].
//! A report that declares what it reads ([`Report::reads`] and [`Report::areas`], through a
//! [`Reader`]) is computed again only when one of those areas or the language changed;
//! the others (the old `fn(&Project, &Analysis)`) are wrapped: they read everything, so
//! they are computed again with every analysis, as before. The checks declare their reads
//! the same way ([`crate::ext::Reads::Declared`], through the same [`Reader`]).

use crate::analysis::Analysis;
use crate::ext::{Report, Slice};
use crate::index::Index;
use crate::model::forms::Forms;
use crate::model::project_template::TemplateDefinition;
use crate::model::standards::Standards;
use crate::model::graphics::{DefaultLayers, Layer};
use crate::model::revision::Revision;
use crate::model::{Layout, Page, Project, ProjectInfo, Section};
use crate::netlist::{Connection, Netlist};
use crate::parts::Part;
use crate::production::Ends;
use crate::table::Table;
use openecraft_query::{Db, Durability, Error, Query};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

/// A part of the project or of its analysis a report or a check can declare to read ([`Report::areas`],
/// [`crate::ext::Declared::areas`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Area {
    /// The panel layout (`Project::layout`), with the standards its macros resolve through (`Project::standards`).
    Layout,
    /// The parts of the project (`Project::parts`).
    Parts,
    /// The pages and the sections of the project, with the page types that say how their pages are analysed.
    Pages,
    /// The project without its pages and sections, without what only presents it (info, the forms but
    /// the plot frames and the default frame, report blocks, revisions, review, baselines, workflow,
    /// templates, layers, subprojects, imported sources, check settings) and without the counter of new
    /// ids: [`Reader::view`] gives these empty. The plot frames stay: they place the cross references.
    Rest,
    /// `Analysis::netlist`.
    Netlist,
    /// `Analysis::open`.
    Open,
    /// `Analysis::connections`.
    Connections,
    /// `Analysis::index`.
    Index,
    /// `Analysis::ends`: the wires ending at each connection point.
    Ends,
    /// The title blocks, plot frames and report forms (`Project::forms`) with the standards the plot frames resolve through, not part of [`Area::Rest`].
    Forms,
    /// The project template: its parameters and formulas (`Project::template`), not part of [`Area::Rest`].
    Template,
    /// The project information (`Project::info`), not part of [`Area::Rest`]: a property can show it through its format.
    Info,
    /// What a page is printed with besides its content, not part of [`Area::Rest`]: the layers
    /// (`Project::layers`, `Project::default_layers`) and the revisions (`Project::revisions`).
    Printing,
    /// `Analysis::routing`: the wires, cables and tubes routed in 3D and their bundles.
    Routing,
    /// `Analysis::field`: the field cables planned through the route network.
    Field,
}

/// The pages, the sections and the page types, one input.
type Pages = (Vec<Page>, Vec<Section>, Vec<crate::model::page_types::PageType>);

/// The project of [`Area::Rest`].
fn rest(prj: &Project) -> Project {
    let mut r = prj.without_pages();
    r.sections.clear();
    r.page_types.clear();
    r.info = Default::default();
    // The frames give the columns of a cross reference (`frame::reference`).
    r.forms = crate::model::forms::Forms { frames: std::mem::take(&mut r.forms.frames), default_frame: std::mem::take(&mut r.forms.default_frame), ..Default::default() };
    r.report_blocks.clear();
    r.revisions.clear();
    r.review = Default::default();
    r.workflow = Default::default();
    r.template = Default::default();
    r.page_templates.clear();
    r.layers.clear();
    r.default_layers = Default::default();
    r.plot_table = None;
    r.subprojects = Default::default();
    r.import_sources.clear();
    r.check_settings = Default::default();
    r.revision_marking = Default::default();
    r.next_id = 0;
    r
}

/// What a report that declares its reads gets: the project and its analysis, with the reads recorded.
pub struct Reader<'a> {
    prj: &'a Project,
    an: &'a Analysis,
    db: Option<&'a Db>,
    /// The areas the report declared.
    areas: &'a [Area],
    /// A read of an area not in `areas` is noted also without `db`.
    apart: bool,
    /// The part of the project a check of [`crate::ext::Check::declared`] reads, compared by value.
    slice: Option<&'a Slice>,
}

thread_local! {
    /// The areas the report or check being computed read although it did not declare them: a bug
    /// that [`ReportDb::undeclared`] and [`crate::ext::CheckQueries::undeclared`] show to the tests
    /// (the table or the issues of the run are still made).
    static UNDECLARED: Cell<Vec<Area>> = const { Cell::new(Vec::new()) };
}

impl<'a> Reader<'a> {
    /// A reader that records nothing, for a check or a report run apart from the queries
    /// ([`crate::ext::Check::reading`], `report_def::run`).
    pub fn plain(prj: &'a Project, an: &'a Analysis) -> Reader<'a> {
        Reader { prj, an, db: None, areas: &[], apart: false, slice: None }
    }

    /// A reader that records the reads in `db` (a query of a report or a check).
    pub(crate) fn recording(prj: &'a Project, an: &'a Analysis, db: &'a Db, areas: &'a [Area], slice: Option<&'a Slice>) -> Reader<'a> {
        Reader { prj, an, db: Some(db), areas, apart: false, slice }
    }

    /// A reader for a report computed outside the queries ([`ReportDb::table_apart`]).
    fn apart(prj: &'a Project, an: &'a Analysis, areas: &'a [Area]) -> Reader<'a> {
        Reader { prj, an, db: None, areas, apart: true, slice: None }
    }

    /// Has the table or the issues depend on every analysis, whatever else they read.
    pub(crate) fn each_analysis(&self) {
        if let Some(db) = self.db {
            db.input::<_, u64>("analysis", &()).ok();
        }
    }

    fn read(&self, area: Area) {
        if self.db.is_none() && !self.apart {
            return;
        }
        if !self.areas.contains(&area) {
            // Not declared: whatever the state of the inputs, the table depends on every analysis,
            // so it is never stale; the tests see the bug through `ReportDb::undeclared`.
            self.each_analysis();
            let mut v = UNDECLARED.take();
            v.push(area);
            UNDECLARED.set(v);
            return;
        }
        // Only the read is recorded; the value is in the project or the analysis.
        if let Some(db) = self.db {
            db.input::<_, u64>("area", &(area as u64)).ok();
        }
    }

    /// The project, for a report that reads only `areas` of it (and the language):
    /// it is computed again only when one of them changes. Reading more is a bug the
    /// tests of the report catch (an edit of another area must not change its table).
    /// [`Reader::view`] is the safe form.
    pub fn project(&self, areas: &[Area]) -> &'a Project {
        areas.iter().for_each(|a| self.read(*a));
        self.prj
    }

    /// A project that has only the project `areas` ([`Area::Layout`], [`Area::Parts`], [`Area::Pages`],
    /// [`Area::Rest`], [`Area::Forms`], [`Area::Template`], [`Area::Info`] and [`Area::Printing`]): a report or check cannot read more than it
    /// declared, the rest is empty. [`Area::Rest`] has of the forms only the plot frames and the default frame:
    /// one that reads the title blocks, the report forms or the parameters of the template declares
    /// [`Area::Forms`] or [`Area::Template`], one that reads the project information [`Area::Info`], one that
    /// prints the pages with their layers and revisions [`Area::Printing`]. The areas of
    /// the analysis are read by [`Reader::netlist`], [`Reader::open`], [`Reader::connections`], [`Reader::index`],
    /// [`Reader::ends`], [`Reader::routing`] and [`Reader::field`].
    pub fn view(&self, areas: &[Area]) -> Project {
        areas.iter().for_each(|a| self.read(*a));
        let mut view = if areas.contains(&Area::Rest) { rest(self.prj) } else { Project::default() };
        for a in areas {
            match a {
                Area::Layout => (view.layout, view.standards) = (self.prj.layout.clone(), self.prj.standards.clone()),
                Area::Parts => view.parts = self.prj.parts.clone(),
                Area::Pages => (view.pages, view.sections, view.page_types) = (self.prj.pages.clone(), self.prj.sections.clone(), self.prj.page_types.clone()),
                Area::Forms => (view.forms, view.standards) = (self.prj.forms.clone(), self.prj.standards.clone()),
                Area::Template => view.template = self.prj.template.clone(),
                Area::Info => view.info = self.prj.info.clone(),
                Area::Printing => (view.layers, view.default_layers, view.revisions) = (self.prj.layers.clone(), self.prj.default_layers.clone(), self.prj.revisions.clone()),
                Area::Rest | Area::Netlist | Area::Open | Area::Connections | Area::Index | Area::Ends | Area::Routing | Area::Field => {}
            }
        }
        view
    }

    /// The netlist of the analysis.
    pub fn netlist(&self) -> &'a Netlist {
        self.read(Area::Netlist);
        &self.an.netlist
    }

    /// The netlist with the terminal sides apart.
    pub fn open(&self) -> &'a Netlist {
        self.read(Area::Open);
        &self.an.open
    }

    /// The point-to-point connections of the analysis.
    pub fn connections(&self) -> &'a [Connection] {
        self.read(Area::Connections);
        &self.an.connections
    }

    /// The device index of the analysis.
    pub fn index(&self) -> &'a Index {
        self.read(Area::Index);
        &self.an.index
    }

    /// The wires ending at each connection point.
    pub fn ends(&self) -> &'a Ends {
        self.read(Area::Ends);
        &self.an.ends
    }

    /// The 3D routing of the analysis.
    pub fn routing(&self) -> &'a crate::routing3d::Routing {
        self.read(Area::Routing);
        &self.an.routing
    }

    /// The field plan of the analysis.
    pub fn field(&self) -> &'a crate::field::Plan {
        self.read(Area::Field);
        &self.an.field
    }

    /// The part of the project a check made with [`crate::ext::Check::declared`] reads.
    pub(crate) fn slice<V: 'static>(&self) -> &'a V {
        self.slice.expect("a slice is read by a check of Check::declared").get()
    }
}

/// The areas the report or check being computed read without declaring them, taken.
pub(crate) fn take_undeclared() -> Vec<Area> {
    UNDECLARED.take()
}

type Context = (*const Project, *const Analysis);

thread_local! {
    /// The project and analysis of the report being computed (a query is a plain
    /// function of the database, so they are handed over here).
    static CONTEXT: Cell<Option<Context>> = const { Cell::new(None) };
    /// What the report query is to do instead of computing the table ([`ReportDb::table_apart`]).
    static APART: RefCell<Apart> = const { RefCell::new(Apart::No) };
}

/// A report that declares its reads, computed outside the queries.
#[derive(Default)]
#[allow(clippy::large_enum_variant)]
enum Apart {
    /// The query computes the table.
    #[default]
    No,
    /// Only a table the queries hold is asked for: the query ends with an error, which keeps what they hold.
    Probe,
    /// The table was computed; with `true` it read an area it did not declare, so it depends on every analysis.
    Ready(Table, bool),
}

static REPORT: Query<String, Table> = Query { name: "report", run: report };

fn report(db: &Db, name: String) -> Result<Table, Error> {
    db.input::<_, String>("language", &())?;
    let (prj, an) = CONTEXT.with(Cell::get).expect("a report query runs inside ReportDb::table");
    // SAFETY: `ReportDb::table` sets the context from references that outlive the call and clears it before returning.
    let (prj, an) = unsafe { (&*prj, &*an) };
    let Some(r) = an.reports().iter().find(|r| r.name == name) else { return Ok(Table::default()) };
    let apart = APART.take();
    if matches!(apart, Apart::Probe) {
        return Err(Error::Cancelled);
    }
    db.input::<_, (usize, usize, u64)>("report_fn", &name)?;
    let table = match &r.reads {
        Some(reads) => {
            if r.areas.is_empty() {
                // Declares reads but no areas: nothing is synced for it, so every analysis is a change.
                db.input::<_, u64>("analysis", &())?;
            }
            if r.stamp.is_some() {
                db.input::<_, u64>("report_stamp", &name)?;
            }
            let rd = Reader::recording(prj, an, db, &r.areas, None);
            match apart {
                Apart::Ready(table, every) => {
                    rd.project(&r.areas);
                    if every {
                        rd.each_analysis();
                    }
                    Ok(table)
                }
                Apart::No | Apart::Probe => reads(&rd),
            }
        }
        None => {
            // Wrapped: reads everything, so every analysis is a change.
            db.input::<_, u64>("analysis", &())?;
            (r.run)(prj, an)
        }
    };
    // A failure may pass (a plugin that did not answer in time): the next analysis asks again.
    if !matches!(&table, Ok(t) if !t.failed) {
        db.input::<_, u64>("analysis", &())?;
    }
    Ok(table.unwrap_or_default())
}

/// The copies of what the declared reports or checks read, as they were last compared.
#[derive(Clone, Default)]
struct Copies {
    // The macros of the layout and the plot frames of the forms resolve through the standards
    // (`Project::resolve_with`): they are compared with them.
    layout: Option<Arc<(Layout, Standards)>>,
    parts: Option<Arc<Vec<Part>>>,
    pages: Option<Arc<Pages>>,
    rest: Option<Arc<Project>>,
    netlist: Option<Arc<Netlist>>,
    open: Option<Arc<Netlist>>,
    connections: Option<Arc<Vec<Connection>>>,
    index: Option<Arc<Index>>,
    ends: Option<Arc<Ends>>,
    forms: Option<Arc<(Forms, Standards)>>,
    template: Option<Arc<TemplateDefinition>>,
    info: Option<Arc<ProjectInfo>>,
    printing: Option<Arc<Printing>>,
    routing: Option<Arc<crate::routing3d::Routing>>,
    field: Option<Arc<crate::field::Plan>>,
}

/// What [`Area::Printing`] holds: the layers, the default layers and the revisions.
type Printing = (Vec<Layer>, DefaultLayers, Vec<Revision>);

/// Takes a new copy when `same` says the held one is not what the project has now; true when it did.
fn keep<V>(held: &mut Option<Arc<V>>, same: impl FnOnce(&V) -> bool, now: impl FnOnce() -> V) -> bool {
    if held.as_deref().is_some_and(same) {
        return false;
    }
    *held = Some(Arc::new(now()));
    true
}

/// Like [`keep`] for an area the analysis holds in an `Arc` it keeps while the area stays equal: the same `Arc` is
/// the same area, without a comparison; an equal one is taken without a copy, so the next comparison is by pointer.
fn keep_shared<V: PartialEq>(held: &mut Option<Arc<V>>, now: &Arc<V>) -> bool {
    let changed = match held {
        Some(h) if Arc::ptr_eq(h, now) => return false,
        Some(h) => **h != **now,
        None => true,
    };
    *held = Some(now.clone());
    changed
}

/// The areas of a project and its analysis as inputs of a query database: each area is the input
/// `area(n)`, a number raised whenever the area differs from the copy compared last.
#[derive(Clone, Default)]
pub(crate) struct Areas {
    copies: Copies,
    numbers: BTreeMap<Area, u64>,
    /// The analysis each copy was last compared for.
    compared: BTreeMap<Area, u64>,
}

impl Areas {
    /// Compares the copies of `areas` with `prj` and `an`, raising the number of each that changed. Each
    /// area is compared once for each analysis (always for an analysis that was not built): the tables and
    /// issues of an analysis stay those of the project it was built from, also while report pages are
    /// generated into the project (`report_blocks::follow`).
    pub(crate) fn sync(&mut self, prj: &Project, an: &Analysis, areas: &[Area]) {
        let c = &mut self.copies;
        for area in areas {
            if an.id != 0 && self.compared.insert(*area, an.id) == Some(an.id) {
                continue;
            }
            let new = match area {
                Area::Layout => keep(&mut c.layout, |(l, s)| *l == prj.layout && *s == prj.standards, || (prj.layout.clone(), prj.standards.clone())),
                Area::Parts => keep(&mut c.parts, |p| *p == prj.parts, || prj.parts.clone()),
                Area::Pages => keep(&mut c.pages, |(p, s, t)| *p == prj.pages && *s == prj.sections && *t == prj.page_types, || (prj.pages.clone(), prj.sections.clone(), prj.page_types.clone())),
                Area::Rest => {
                    let now = rest(prj);
                    let same = c.rest.as_deref() == Some(&now);
                    keep(&mut c.rest, |_| same, || now)
                }
                Area::Forms => keep(&mut c.forms, |(f, s)| *f == prj.forms && *s == prj.standards, || (prj.forms.clone(), prj.standards.clone())),
                Area::Template => keep(&mut c.template, |t| *t == prj.template, || prj.template.clone()),
                Area::Netlist => keep(&mut c.netlist, |v| *v == an.netlist, || an.netlist.clone()),
                Area::Open => keep(&mut c.open, |v| *v == an.open, || an.open.clone()),
                Area::Connections => keep_shared(&mut c.connections, &an.connections),
                Area::Index => keep(&mut c.index, |v| *v == an.index, || an.index.clone()),
                Area::Ends => keep(&mut c.ends, |v| *v == an.ends, || an.ends.clone()),
                Area::Info => keep(&mut c.info, |i| *i == prj.info, || prj.info.clone()),
                Area::Printing => keep(&mut c.printing, |(l, d, r)| *l == prj.layers && *d == prj.default_layers && *r == prj.revisions, || (prj.layers.clone(), prj.default_layers.clone(), prj.revisions.clone())),
                Area::Routing => keep(&mut c.routing, |v| *v == an.routing, || an.routing.clone()),
                Area::Field => keep(&mut c.field, |v| *v == an.field, || an.field.clone()),
            };
            if new {
                *self.numbers.entry(*area).or_default() += 1;
            }
        }
    }

    /// Sets the inputs of `areas` in `db` to their numbers.
    pub(crate) fn set(&self, db: &mut Db, areas: &[Area]) {
        for area in areas {
            db.set_input("area", &(*area as u64), self.numbers.get(area).copied().unwrap_or_default(), Durability::Low);
        }
    }
}

/// What was read without being declared: each name with each area once, however often it was read.
#[derive(Clone, Debug)]
pub struct Undeclared<A: Ord>(BTreeSet<(String, A)>);

impl<A: Ord> Default for Undeclared<A> {
    fn default() -> Self {
        Self(BTreeSet::new())
    }
}

impl<A: Ord + Clone> Undeclared<A> {
    /// Notes that `name` read `area`.
    pub fn record(&mut self, name: &str, area: A) {
        self.0.insert((name.to_string(), area));
    }

    /// The names and areas, sorted.
    pub fn list(&self) -> Vec<(String, A)> {
        self.0.iter().cloned().collect()
    }
}

#[derive(Default)]
struct Inner {
    db: Db,
    /// The analysis the inputs were last set for.
    synced: u64,
    areas: Areas,
    /// Areas declared reports read without declaring them, for tests.
    undeclared: Undeclared<Area>,
    /// How often the queries were asked for a table they did not hold ([`Apart::Probe`]).
    probed: usize,
}

/// The report queries of a project, shared by the analyses built one after the other
/// with the same [`crate::analysis::QueryDb`]. A clone is a handle to the same queries: a table one
/// analysis computed is kept for the analyses built on a copy of its `QueryDb` (beside the window).
#[derive(Default)]
pub struct ReportDb(Arc<Mutex<Inner>>);

impl Clone for ReportDb {
    fn clone(&self) -> Self {
        self.share()
    }
}

fn address<T: ?Sized>(f: &Arc<T>) -> usize {
    Arc::as_ptr(f) as *const () as usize
}

/// The function of a report as the input `report_fn`: its key, or the addresses of its functions
/// (never 0, so a keyed report never equals an addressed one).
fn function(r: &Report) -> (usize, usize, u64) {
    match r.key {
        Some(k) => (0, 0, k),
        None => (address(&r.run), r.reads.as_ref().map_or(0, address), 0),
    }
}

impl ReportDb {
    /// A handle to the same queries.
    pub fn share(&self) -> ReportDb {
        ReportDb(self.0.clone())
    }

    /// Tells the queries which functions the reports of the registry run now (the plugin
    /// set is an input: a report with another function is computed again).
    pub fn register(&self, reports: &[Report]) {
        let Ok(mut s) = self.0.lock() else { return };
        for r in reports {
            s.db.set_input("report_fn", &r.name, function(r), Durability::High);
        }
    }

    /// The table of `r` for `prj` and its analysis `an`; `None` when the queries cannot
    /// serve it (an analysis that was not built, a report asked for by a report).
    pub fn table(&self, prj: &Project, an: &Analysis, r: &Report) -> Option<Arc<Table>> {
        if an.id == 0 {
            return None;
        }
        Self::ask(&mut *self.0.try_lock().ok()?, prj, an, r, Apart::No)
    }

    /// [`ReportDb::table`] for a report that declares its reads and may take its time (an external program): the
    /// table the queries hold, else one computed while they are free for others, which they hold then. With `true`
    /// the table read an area the report did not declare.
    pub(crate) fn table_apart(&self, prj: &Project, an: &Analysis, r: &Report) -> (Arc<Table>, bool) {
        let held = || Self::ask(&mut *self.0.lock().ok()?, prj, an, r, Apart::Probe);
        let Some(reads) = r.reads.as_ref().filter(|_| an.id != 0) else { return (Arc::new((r.run)(prj, an).unwrap_or_default()), false) };
        if let Some(table) = held() {
            return (table, false);
        }
        let table = reads(&Reader::apart(prj, an, &r.areas)).unwrap_or_else(|_| Table { failed: true, ..Default::default() });
        let undeclared = UNDECLARED.take();
        let every = !undeclared.is_empty();
        let ready = Apart::Ready(table.clone(), every);
        UNDECLARED.set(undeclared);
        (self.0.lock().ok().and_then(|mut s| Self::ask(&mut s, prj, an, r, ready)).unwrap_or_else(|| Arc::new(table)), every)
    }

    /// Asks the queries of `s` for the table of `r`.
    fn ask(s: &mut Inner, prj: &Project, an: &Analysis, r: &Report, apart: Apart) -> Option<Arc<Table>> {
        let probe = matches!(apart, Apart::Probe);
        if s.synced != an.id {
            s.synced = an.id;
            s.db.set_input("analysis", &(), an.id, Durability::Low);
        }
        // The function of the report as it is now (a job of a registry before may have set another).
        s.db.set_input("report_fn", &r.name, function(r), Durability::High);
        s.areas.sync(prj, an, &r.areas);
        s.areas.set(&mut s.db, &r.areas);
        if let Some(stamp) = &r.stamp {
            s.db.set_input("report_stamp", &r.name, stamp(), Durability::Low);
        }
        s.db.set_input("language", &(), openecraft_i18n::lang().code().to_string(), Durability::High);
        CONTEXT.with(|c| c.set(Some((prj, an))));
        APART.set(apart);
        let table = s.db.get(&REPORT, r.name.clone());
        APART.take();
        CONTEXT.with(|c| c.set(None));
        s.probed += usize::from(probe && table.is_err());
        for a in UNDECLARED.take() {
            s.undeclared.record(&r.name, a);
        }
        table.ok()
    }

    /// How often a report was computed (not counting kept ones), for tests.
    pub fn recomputed(&self) -> usize {
        self.0.lock().map_or(0, |s| s.db.recomputed("report") - s.probed)
    }

    /// The reports that read an area they did not declare, with the area, each once (for tests: every
    /// entry is a bug of the report, the list must be empty).
    pub fn undeclared(&self) -> Vec<(String, Area)> {
        self.0.lock().map_or_else(|_| Vec::new(), |s| s.undeclared.list())
    }
}
