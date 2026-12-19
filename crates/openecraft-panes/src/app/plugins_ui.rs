//! Plugins menu and windows: commands of the plugins with a form for their parameters,
//! plugin reports and exports, and the plugin manager (enable / disable, load errors).

use crate::jobs::Job;
use openecraft_api::params::Param;
use openecraft_api::{Command, PluginPane, Table};
use openecraft_core::model::Project;
use openecraft_i18n::{tr, tr_fmt, Lang};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// Storage key of the disabled plugin ids.
pub const STORAGE_KEY: &str = "disabled_plugins";
pub const FOLDERS_KEY: &str = "plugin_folders";

#[derive(Default)]
pub struct PluginsUi {
    /// Plugin manager window.
    pub open: bool,
    pub folder: String,
    pub folders: Vec<String>,
    /// Command whose parameters are entered, with the text typed per parameter.
    pub command: Option<(Command, Vec<String>)>,
    /// Answer of the last command run.
    pub result: Option<Result<String, String>>,
    /// Report shown: its title and table.
    pub report: Option<(String, String, Result<Table, String>)>,
    /// Pane chosen in Plugin panes.
    pub pane: String,
    /// The tables of the panes shown, and the jobs making them.
    pane_tables: HashMap<PaneKey, (MadeOf, Result<Table, String>)>,
    pane_jobs: HashMap<PaneKey, (MadeOf, Job<Result<Table, String>>)>,
}

impl PluginsUi {
    pub fn with_folders(folders: Vec<String>) -> Self {
        Self { folders, ..Default::default() }
    }

    /// Drops what the panes of the plugins showed of the project of a window that was closed.
    pub fn forget_project(&mut self, project: u32) {
        self.pane_tables.retain(|(p, _), _| *p != project);
        self.pane_jobs.retain(|(p, _), _| *p != project);
    }

    pub fn folders(&self) -> &[String] {
        &self.folders
    }

    pub fn load_folder(&mut self, plugins: &mut openecraft_api::Plugins) -> bool {
        let folder = self.folder.trim();
        if folder.is_empty() || self.folders.iter().any(|p| p == folder) {
            return false;
        }
        let errors = plugins.errors.len();
        let loaded = plugins.list().len();
        plugins.load_dir(std::path::Path::new(folder));
        if plugins.errors.len() != errors && plugins.list().len() == loaded {
            return false;
        }
        self.folders.push(folder.to_string());
        true
    }
}

/// The first texts of the form of a command opened from the page `page` (its name) with the items `selection` selected:
/// the required parameters `page`, `id` (one item selected) and `ids` are filled in with them, the others left empty.
pub fn prefill(params: &[Param], page: Option<&str>, selection: &[u64]) -> Vec<String> {
    use openecraft_api::params::Kind;
    params
        .iter()
        .map(|p| match (p.required, &*p.name, &p.kind, page, selection) {
            (true, "page", Kind::Str, Some(page), _) => page.to_string(),
            (true, "id", Kind::Int, _, [id]) => id.to_string(),
            (true, "ids", Kind::Ids, _, ids) => ids.iter().map(u64::to_string).collect::<Vec<_>>().join(","),
            _ => String::new(),
        })
        .collect()
}

/// Arguments from the texts of the form; empty fields are left out.
pub fn form_args(params: &[Param], texts: &[String]) -> Result<Map<String, Value>, String> {
    let mut out = Map::new();
    for (p, t) in params.iter().zip(texts) {
        if t.trim().is_empty() {
            continue;
        }
        let v = p.kind.parse(t).ok_or_else(|| tr_fmt!("Parameter {} has the wrong type", p.name))?;
        out.insert(p.name.to_string(), v);
    }
    Ok(out)
}

/// One parameter of an import as it is filled in (the project import and the import into
/// the open project): a checkbox for a yes or no, else a text field with its name. Gives
/// whether the value was committed: ticked, or its field left.
pub fn param_row(ui: &mut egui::Ui, p: &Param, t: &mut String) -> bool {
    use openecraft_api::params::{text, Kind};
    if p.kind == Kind::Bool {
        let mut on = t.trim() == "true";
        let changed = ui.checkbox(&mut on, text(&p.help)).changed();
        if changed {
            *t = on.to_string();
        }
        return changed;
    }
    ui.horizontal(|ui| {
        ui.label(super::ribbon_ui::humanize(&p.name)).on_hover_text(text(&p.help));
        ui.add(egui::TextEdit::singleline(t).hint_text(text(&p.help)).desired_width(320.0)).lost_focus()
    })
    .inner
}

/// Runs the command `name` of `plugins` as one undo step of the editor (an edit still open is
/// committed first, see `Session::run_command`); a command that is not there, as when its
/// plugin is switched off, is an error.
pub fn run_named(session: &mut crate::session::Session, plugins: &openecraft_api::Plugins, name: &str, args: Value) -> Result<Value, String> {
    let command = plugins.command(name).ok_or_else(|| tr_fmt!("Unknown command: {}", name))?;
    session.run_command(plugins, command, openecraft_core::engine::Origin::Editor, &args.as_object().cloned().unwrap_or_default())
}

/// The arguments `args` of a move command with the item to put it before; without one: the end.
pub fn move_args(mut args: Value, before: Option<String>) -> Value {
    if let Some(b) = before {
        args["before"] = b.into();
    }
    args
}

/// Which pane of a plugin a table is of: the project window it was asked in and the name of the pane.
type PaneKey = (u32, String);

/// What the table of a pane was made of: the state of the project (`Prj::generation`) and the language.
type MadeOf = (u64, Lang);

/// Takes the tables that are ready, and has the one of `pane` made beside the window when it is not of `made_of`: an
/// external plugin may take its time, or hang. A pane is asked once at a time, and not while the mouse is down; what
/// changed meanwhile is asked for afterwards. Answers whether the table is of the project as it is now.
fn refresh_pane(ctx: &egui::Context, st: &mut PluginsUi, pane: &PluginPane, key: &PaneKey, prj: &Project, made_of: MadeOf) -> bool {
    let tables = &mut st.pane_tables;
    st.pane_jobs.retain(|key, (made_of, job)| match job.take() {
        Some(done) => {
            tables.insert(key.clone(), (*made_of, done.unwrap_or_else(Err)));
            false
        }
        None => true,
    });
    if tables.get(key).is_some_and(|(of, _)| *of == made_of) {
        return true;
    }
    if !st.pane_jobs.contains_key(key) && !ctx.input(|i| i.pointer.any_down()) {
        let (prj, run, lang) = (prj.clone(), pane.run.clone(), made_of.1);
        let work = move || openecraft_i18n::with_lang(lang, || run(&prj));
        st.pane_jobs.insert(key.clone(), (made_of, Job::start(pane.name.clone(), ctx, work)));
    }
    false
}

/// Plugin panes: the table of the chosen pane of a plugin, made again when the `generation` of the project in the
/// window `project` changes; the earlier one is shown meanwhile. Answers the row link clicked.
pub fn plugin_panes(ui: &mut egui::Ui, st: &mut PluginsUi, plugins: &openecraft_api::Plugins, project: u32, prj: &Project, generation: u64) -> Option<(usize, u64)> {
    let panes: Vec<&PluginPane> = plugins.panes().collect();
    let Some(first) = panes.first() else {
        ui.weak(tr("No plugin adds a pane."));
        return None;
    };
    if !panes.iter().any(|p| p.name == st.pane) {
        st.pane = first.name.clone();
    }
    let shown = panes.iter().find(|p| p.name == st.pane)?;
    let current = ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("plugin_pane").selected_text(openecraft_api::params::text(&shown.title)).show_ui(ui, |ui| {
            for p in &panes {
                ui.selectable_value(&mut st.pane, p.name.clone(), openecraft_api::params::text(&p.title)).on_hover_text(openecraft_api::params::text(&p.help));
            }
        });
        let pane = panes.iter().find(|p| p.name == st.pane)?;
        let current = refresh_pane(ui.ctx(), st, pane, &(project, pane.name.clone()), prj, (generation, openecraft_i18n::lang()));
        if !current {
            ui.spinner();
        }
        Some(current)
    });
    let current = current.inner?;
    ui.separator();
    let mut jump = None;
    match &st.pane_tables.get(&(project, st.pane.clone()))?.1 {
        Ok(t) if t.rows.is_empty() => {
            ui.weak(tr("Nothing to show."));
        }
        Ok(t) => {
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| crate::app::electrical_ui::table_rows(ui, "plugin_pane_grid", t, &mut jump));
        }
        Err(e) => {
            ui.label(egui::RichText::new(e).color(crate::style::error()));
        }
    }
    // The rows of an earlier state of the project may lead to other pages by now.
    jump.filter(|_| current)
}


/// Add plugin symbols: the symbols of the enabled plugins that the project cannot draw yet go into its library, as one
/// step. Answers how many.
pub fn add_plugin_symbols(session: &mut crate::session::Session, plugins: &openecraft_api::Plugins) -> Result<usize, String> {
    let symbols = plugins.symbols_to_add(&session.prj, None);
    let n = symbols.len();
    if n > 0 {
        crate::app::edit_copy(session, "add_plugin_symbols", |prj| {
            openecraft_core::symlib::merge(&mut prj.symbols, openecraft_core::symlib::SymbolLibrary { symbols });
            Ok(())
        })?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests;
