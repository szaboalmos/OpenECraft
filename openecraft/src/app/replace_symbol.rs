use super::App;
use crate::dock::{Pane, ToolPane};
use openecraft_core::symlib;
use openecraft_i18n::{tr, tr_fmt};
pub(crate) use openecraft_panes::app::replace_symbol::*;

impl App {
    /// The selected symbols of the page Replace symbol exchanges.
    pub(super) fn replace_targets(&self) -> Vec<u64> {
        targets(&self.session.prj, self.session.page, &self.editor.selection)
    }

    /// The built-in symbol all the selected symbols are drawn with: Copy symbol into project copies it.
    pub(super) fn selected_builtin_symbol(&self) -> Option<&'static str> {
        let pg = self.session.prj.pages.get(self.session.page)?;
        let ids = self.replace_targets();
        let mut keys = pg.symbols.iter().filter(|s| ids.contains(&s.id)).map(|s| symlib::scale_of(&s.sym).0);
        let first = keys.next()?;
        if !keys.all(|k| k == first) {
            return None;
        }
        openecraft_core::symbols::builtin(first).map(|d| d.key)
    }

    /// Opens the symbol editor on the user symbol `key`, shown whole.
    pub(super) fn edit_symbol(&mut self, key: String) {
        self.symed.stop_drag();
        self.symed.sel = Some(key);
        self.symed.hit = None;
        self.symed.start = None;
        self.symed.fit_pending = true;
        self.show_pane(Pane::Tool(ToolPane::SymbolEditor));
    }

    /// Opens the picker of Replace symbol for the selected symbols; says why when none fits them.
    pub(super) fn open_replace_symbol(&mut self, ctx: &egui::Context) {
        self.open_replace_symbol_of(ctx, self.session.page, &self.editor.selection.clone());
    }

    /// Opens the picker of Replace symbol for the symbols `ids` of page `page`.
    pub(super) fn open_replace_symbol_of(&mut self, ctx: &egui::Context, page: usize, ids: &std::collections::BTreeSet<u64>) {
        match Picker::new(&self.session.prj, page, ids) {
            Ok(picker) => self.replace_symbol = Some(picker),
            Err(e) => self.notify_error(ctx, e),
        }
    }

    /// Copies the built-in symbol of the selected symbols into the project, draws them with the copy (one undo step,
    /// the command `copy_symbol_to_project`) and opens the copy in the symbol editor.
    pub(super) fn copy_symbol_to_project(&mut self, ctx: &egui::Context) {
        let Some(pg) = self.session.prj.pages.get(self.session.page) else { return };
        let args = serde_json::json!({ "page": openecraft_core::structure::page_full_name(pg), "ids": self.replace_targets() });
        if let Some(answer) = self.named_step(ctx, "copy_symbol_to_project", args) {
            if let Some(key) = answer["symbol"].as_str().map(str::to_string) {
                let name = self.session.prj.symbols.iter().find(|u| u.key == key).map(|u| u.name.clone()).unwrap_or_else(|| key.clone());
                self.notify(ctx, tr_fmt!("The selected symbols are drawn with {} now, a symbol of the project", name));
                self.edit_symbol(key);
            }
        }
    }

    /// The dialog of Replace symbol, while it is open; it stays open when the exchange is refused, saying why.
    pub(super) fn replace_symbol_window(&mut self, ctx: &egui::Context) {
        let Some(mut picker) = self.replace_symbol.take() else { return };
        let (window, esc) = self.dialogs.window(ctx, picker.title(), "replace_symbol_picker", None);
        if esc {
            return;
        }
        let mut open = true;
        let can_replace = self.plugins.command("update_symbol").is_some();
        let prj = &self.session.prj;
        let act = window
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| picker_ui(ui, prj, &mut picker, can_replace))
            .and_then(|r| r.inner)
            .flatten();
        match act {
            Some(Act::Cancel) => return,
            Some(Act::Replace(key)) => match replace_step(&mut self.session, &self.plugins, &picker, &key) {
                Ok(n) => {
                    let name = self.session.prj.symbol(&key).map_or(key.clone(), |d| tr(d.name).to_string());
                    self.notify(ctx, tr_fmt!("Symbols replaced by {}: {}", name, n));
                    return;
                }
                Err(e) => self.notify_error(ctx, e),
            },
            None => {}
        }
        if open {
            self.replace_symbol = Some(picker);
        }
    }
}
