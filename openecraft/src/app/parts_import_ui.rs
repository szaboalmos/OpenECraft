use super::*;
use openecraft_edz::report::Report;
pub(crate) use openecraft_panes::app::parts_import_ui::*;
use super::edit_step as step;
use openecraft_edz::master_data::{Found, MasterData};

/// The storage key of the EPLAN master data folder.
pub(crate) const MASTER_DATA_KEY: &str = "eplan_master_data";

impl App {
    /// The EPLAN master data folder, when one is chosen; without waiting for an import that reads it.
    pub(super) fn master_data_dir(&self) -> Option<std::path::PathBuf> {
        self.master_data.as_ref().map(|(dir, _)| dir.clone())
    }

    /// Uses `dir` as the EPLAN master data folder (none: no folder).
    pub(super) fn set_master_data(&mut self, dir: Option<std::path::PathBuf>) {
        self.master_data = dir.map(|d| (d.clone(), std::sync::Arc::new(std::sync::Mutex::new(MasterData::new(d)))));
    }

    /// Asks for the EPLAN master data folder (`choose`), or stops using one.
    pub(super) fn choose_master_data(&mut self, choose: bool) {
        if !choose {
            self.set_master_data(None);
        } else if let Some(dir) = openecraft_ui::io::pick_folder() {
            self.set_master_data(Some(dir.into()));
        }
    }

    /// What the EPLAN master data has of the symbols the decoded macro `variants` could not
    /// map and the project does not define; none without a folder or with nothing to find.
    pub(super) fn master_data_for(&self, variants: &[openecraft_core::symlib::ema::Variant]) -> Option<Found> {
        use openecraft_core::symlib::ema::definitions;
        let json: Vec<serde_json::Value> = variants.iter().filter_map(|v| serde_json::to_value(v).ok()).collect();
        let symbols = &self.session.prj.symbols;
        let wanted: Vec<_> = definitions::unresolved(&json).into_iter().filter(|w| !symbols.iter().any(|s| s.key == definitions::key(w))).collect();
        if wanted.is_empty() {
            return None;
        }
        let mut master = self.master_data.as_ref()?.1.lock().ok()?;
        Some(master.definitions(&wanted).unwrap_or_else(|error| Found { error: Some(error), ..Found::default() }))
    }

    /// The definitions an import took from the EPLAN master data join the project, as one
    /// step, so that its macros map them too.
    pub(super) fn add_found(&mut self, ctx: &egui::Context, found: &Found) {
        if found.definitions.is_empty() {
            return;
        }
        let definitions = found.definitions.clone();
        let added = step(&mut self.session, "import_eplan_symbols", |prj| {
            Ok(openecraft_core::symlib::merge(&mut prj.symbols, openecraft_core::symlib::SymbolLibrary { symbols: definitions }))
        });
        if let Err(e) = added {
            self.notify_error(ctx, e);
        }
    }

    /// Shows the result of an import of parts: in the list of messages and in its dialog.
    pub(super) fn show_parts_import(&mut self, ctx: &egui::Context, report: Report) {
        self.post(ctx, message(&report));
        self.parts_import = Some(PartsImport::new(report));
    }

    /// The dialog of the last import of parts.
    pub(super) fn parts_import_window(&mut self, ctx: &egui::Context) {
        let Some(import) = &mut self.parts_import else { return };
        let (window, esc) = self.dialogs.window(ctx, tr("Parts import"), "parts_import", None);
        let mut open = true;
        let mut chosen = Chosen::Nothing;
        // The field, not `master_data_dir`: `import` borrows `self.parts_import`.
        let dir = self.master_data.as_ref().map(|(dir, _)| dir.clone());
        let folder = openecraft_ui::io::has_file_system().then_some(dir.as_deref());
        window.open(&mut open).default_width(520.0).show(ctx, |ui| chosen = form(ui, import, folder));
        match chosen {
            Chosen::Show(number) => {
                self.parts_ui.show_part(&number, false);
                open = false;
            }
            Chosen::ReportBug => {
                self.bug_report_about = Some(import.report.issue());
                self.bug_report_wanted = true;
            }
            Chosen::MasterData(choose) => self.choose_master_data(choose),
            Chosen::Close => open = false,
            Chosen::Nothing => {}
        }
        if !open || esc {
            self.parts_import = None;
        }
    }
}

#[cfg(test)]
mod tests;
