//! Replace symbol: picks the symbol the selected symbols of a page are drawn with instead, with previews, and
//! exchanges it by the command `update_symbol` (`ops::replace_symbol`).

use crate::editor::symbol_icon;
use crate::session::Session;
use egui::{RichText, Vec2};
use openecraft_api::Plugins;
use openecraft_core::model::*;
use openecraft_core::symbols::Category;
use openecraft_core::{ops, symlib};
use openecraft_i18n::{tr, tr_fmt};
use serde_json::json;
use std::collections::BTreeSet;

/// The size of a tile of the picker and of the preview in it.
const TILE: Vec2 = Vec2::new(96.0, 84.0);
const TILE_PREVIEW: Vec2 = Vec2::new(88.0, 58.0);
/// The largest width of the tiles (five in a row) and their height.
const LIST_WIDTH: f32 = 5.0 * 100.0 + 20.0;
const LIST_HEIGHT: f32 = 380.0;

/// A symbol the picker offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub key: String,
    pub name: &'static str,
    pub category: Category,
    pub letter: String,
    /// The number of its connection points.
    pub pins: usize,
}

/// The state of the dialog.
pub struct Picker {
    /// The page (its id) and the symbols on it that are exchanged.
    pub page: u64,
    pub ids: Vec<u64>,
    /// The symbol they are drawn with (its key without a scale), when they share one.
    pub current: Option<String>,
    /// The number of their connection points, when they all have as many.
    pub pins: Option<usize>,
    /// Their device tag, when they share one.
    pub tag: String,
    /// The symbols they can be exchanged for: those of the category of the current symbol first.
    pub choices: Vec<Choice>,
    pub query: String,
    /// Only the symbols with as many connection points as the current one.
    pub same_pins: bool,
    pub chosen: Option<String>,
    /// The search field takes the focus when the dialog opens.
    pub focus: bool,
}

/// What the user did in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Replace(String),
    Cancel,
}

/// The symbols of the selection `selection` on page `page` that Replace symbol exchanges: all but device boxes.
pub fn targets(prj: &Project, page: usize, selection: &BTreeSet<u64>) -> Vec<u64> {
    let Some(pg) = prj.pages.get(page) else { return Vec::new() };
    pg.symbols.iter().filter(|s| selection.contains(&s.id) && !openecraft_core::device_boxes::is_box(s) && prj.symbol(&s.sym).is_some()).map(|s| s.id).collect()
}

impl Picker {
    /// The picker for the selected symbols of page `page`; refused, saying why, when there is nothing to exchange or no
    /// symbol fits them.
    pub fn new(prj: &Project, page: usize, selection: &BTreeSet<u64>) -> Result<Self, String> {
        let ids = targets(prj, page, selection);
        let pg = prj.pages.get(page).filter(|_| !ids.is_empty()).ok_or_else(|| tr("Select a placed symbol").to_string())?;
        let placed: Vec<&SymbolInst> = pg.symbols.iter().filter(|s| ids.contains(&s.id)).collect();
        let first = |f: &dyn Fn(&SymbolInst) -> String| Some(f(placed[0])).filter(|v| placed.iter().all(|s| f(s) == *v));
        let current = first(&|s| symlib::scale_of(&s.sym).0.to_string());
        let counts: Vec<usize> = placed.iter().map(|s| prj.symbol(&s.sym).map_or(0, |d| d.pins.len())).collect();
        let pins = Some(counts[0]).filter(|n| counts.iter().all(|m| m == n));
        let tag = first(&|s| s.tag.clone()).unwrap_or_default();
        let category = current.as_deref().and_then(|k| prj.symbol(k)).map(|d| d.category);
        let mut choices: Vec<Choice> = ops::replacements(prj, page, &ids)
            .into_iter()
            .filter_map(|r| prj.symbol(&r.key).map(|d| Choice { name: d.name, category: d.category, letter: d.letter.to_string(), pins: r.pins, key: r.key }))
            .collect();
        if choices.is_empty() {
            return Err(tr("No other symbol fits the selected symbols").to_string());
        }
        // The category of the symbol first, then the categories in their order; within one the order of the library.
        choices.sort_by_key(|c| (Some(c.category) != category, Category::ALL.iter().position(|x| *x == c.category)));
        let same_pins = pins.is_some_and(|n| choices.iter().any(|c| c.pins == n));
        Ok(Self { page: pg.id, ids, current, pins, tag, choices, query: String::new(), same_pins, chosen: None, focus: true })
    }

    /// The choices the search and the filter of the connection points leave.
    pub fn shown(&self) -> Vec<&Choice> {
        self.choices.iter().filter(|c| !self.same_pins || self.pins.is_none_or(|n| c.pins == n)).filter(|c| self.matches(c)).collect()
    }

    /// Whether every word of the search is found in the name (also translated), key, letter or category of `c`
    /// (`*` and `?` as placeholders).
    fn matches(&self, c: &Choice) -> bool {
        let texts = [c.name, tr(c.name), c.key.as_str(), c.letter.as_str(), c.category.title()].join(" ");
        let all = format!("{texts} {}", openecraft_core::keywords::keywords(&texts));
        self.query.split_whitespace().all(|w| crate::commands::wildcard_match(w, &all))
    }

    /// What happens at the connection points when the symbols take `c`; none when it has as many.
    pub fn pins_note(&self, c: &Choice) -> Option<String> {
        match self.pins {
            Some(n) if c.pins < n => Some(tr_fmt!("Connection points not on the new symbol, their wires stay open: {}", n - c.pins)),
            Some(n) if c.pins > n => Some(tr_fmt!("Connection points the new symbol has in addition: {}", c.pins - n)),
            Some(_) => None,
            None => Some(tr("The selected symbols have different numbers of connection points").to_string()),
        }
    }

    /// The title of the dialog.
    pub fn title(&self) -> String {
        match (self.ids.len(), self.tag.is_empty()) {
            (1, true) => tr("Replace symbol").to_string(),
            (1, false) => tr_fmt!("Replace the symbol of {}", self.tag),
            (n, true) => tr_fmt!("Replace the symbol of {} symbols", n),
            (n, false) => tr_fmt!("Replace the symbol of {} symbols of {}", n, self.tag),
        }
    }
}

fn stale() -> String {
    tr("The selected symbols changed while this dialog was open. Select them again.").to_string()
}

/// Draws the symbols of `picker` with `key` instead, by the command `update_symbol` of the drawing plugin: all of them
/// as one undo step (an edit still open committed first). Gives how many. A page or a symbol gone meanwhile is refused,
/// so is the plugin switched off; nothing changes then, nor when the command refuses a symbol.
pub fn replace_step(session: &mut Session, plugins: &Plugins, picker: &Picker, key: &str) -> Result<usize, String> {
    let command = plugins.command("update_symbol").ok_or_else(|| tr("The plugin of this command is switched off").to_string())?;
    let pg = session.prj.pages.iter().find(|pg| pg.id == picker.page).filter(|pg| picker.ids.iter().all(|id| pg.symbols.iter().any(|s| s.id == *id))).ok_or_else(stale)?;
    let page = openecraft_core::structure::page_full_name(pg);
    let batch: openecraft_api::Batch = picker
        .ids
        .iter()
        .map(|id| (command.clone(), json!({ "page": page, "id": id, "symbol": key }).as_object().cloned().unwrap_or_default()))
        .collect();
    session.run_batch(plugins, &batch, openecraft_core::engine::Origin::Editor)?;
    Ok(picker.ids.len())
}

/// The body of the dialog: the current symbol, the search, the tiles of the choices by category and the preview of the
/// chosen one with its buttons. A tile is chosen by a click, taken by a double click or Enter.
pub fn picker_ui(ui: &mut egui::Ui, prj: &Project, picker: &mut Picker, can_replace: bool) -> Option<Act> {
    let mut act = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Drawn with")).weak());
        match picker.current.as_deref().and_then(|k| prj.symbol(k).map(|d| (k, d))) {
            Some((key, def)) => {
                symbol_icon(ui, prj, key, Vec2::new(40.0, 28.0));
                ui.label(RichText::new(tr(def.name)).strong());
                ui.label(RichText::new(key).monospace().weak());
            }
            None => {
                ui.label(tr("different symbols"));
            }
        }
        if let Some(n) = picker.pins {
            openecraft_ui::ui_kit::chip(ui, &tr_fmt!("Connection points: {}", n));
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        openecraft_ui::icons::show(ui, openecraft_ui::icons::Icon::Find, 16.0);
        let search = ui.add(egui::TextEdit::singleline(&mut picker.query).hint_text(tr("Search (* and ? as placeholders)…")).desired_width(260.0));
        if std::mem::take(&mut picker.focus) {
            search.request_focus();
        }
        if let Some(n) = picker.pins {
            ui.checkbox(&mut picker.same_pins, tr_fmt!("Only with {} connection points", n)).on_hover_text(tr("Symbols with other numbers of connection points move the wires they have in their order"));
        }
    });
    let shown = picker.shown();
    // Enter takes the chosen symbol, or the only one found.
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
    if enter && can_replace {
        let only = (shown.len() == 1).then(|| shown[0].key.clone());
        if let Some(key) = picker.chosen.clone().filter(|k| shown.iter().any(|c| c.key == *k)).or(only) {
            act = Some(Act::Replace(key));
        }
    }
    ui.separator();
    let details_width = 230.0;
    let height = LIST_HEIGHT;
    let mut chosen = picker.chosen.clone();
    let mut hovered: Option<String> = None;
    // The row as high as the list: its separator would reach down the whole window.
    let row = Vec2::new(ui.available_width().min(LIST_WIDTH + details_width + 16.0), height);
    ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Min), |ui| {
        let list_width = (ui.available_width() - details_width - 16.0).clamp(TILE.x * 3.0, LIST_WIDTH);
        // Top down, or the categories would follow each other along the row.
        ui.allocate_ui_with_layout(Vec2::new(list_width, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(list_width);
            egui::ScrollArea::vertical().id_salt("replace_symbol_tiles").auto_shrink([false, false]).max_height(height).show(ui, |ui| {
                if shown.is_empty() {
                    ui.weak(tr("No symbol found. Change the search, or show the symbols with other numbers of connection points."));
                }
                let mut at = 0;
                while at < shown.len() {
                    let category = shown[at].category;
                    let end = shown[at..].iter().position(|c| c.category != category).map_or(shown.len(), |n| at + n);
                    ui.label(RichText::new(category.title()).strong());
                    ui.horizontal_wrapped(|ui| {
                        for c in &shown[at..end] {
                            let r = tile(ui, prj, c, chosen.as_deref() == Some(c.key.as_str()));
                            let r = r.on_hover_ui(|ui| {
                                ui.label(RichText::new(tr(c.name)).strong());
                                ui.label(RichText::new(&c.key).monospace().weak());
                                ui.label(tr_fmt!("Connection points: {}", c.pins));
                            });
                            if r.hovered() {
                                hovered = Some(c.key.clone());
                            }
                            if r.clicked() {
                                chosen = Some(c.key.clone());
                            }
                            if r.double_clicked() && can_replace {
                                act = Some(Act::Replace(c.key.clone()));
                            }
                        }
                    });
                    ui.add_space(6.0);
                    at = end;
                }
            });
        });
        ui.separator();
        ui.vertical(|ui| {
            ui.set_width(details_width);
            let key = chosen.clone().or(hovered.clone());
            match key.as_deref().and_then(|k| picker.choices.iter().find(|c| c.key == k)) {
                Some(c) => {
                    symbol_icon(ui, prj, &c.key, Vec2::new(details_width, 150.0));
                    ui.label(RichText::new(tr(c.name)).strong());
                    ui.label(RichText::new(&c.key).monospace().weak());
                    ui.label(c.category.title());
                    ui.label(tr_fmt!("Connection points: {}", c.pins));
                    if let Some(note) = picker.pins_note(c) {
                        ui.colored_label(crate::style::warning(), note);
                    }
                    ui.add_space(4.0);
                    ui.weak(tr("The device tag, the designation, the function text, the connection point designations, the properties and the parts stay; the wires follow the connection points in their order."));
                }
                None => {
                    ui.weak(tr("Choose the symbol to draw instead. A double click replaces at once."));
                }
            }
        });
    });
    picker.chosen = chosen;
    ui.separator();
    ui.horizontal(|ui| {
        let target = picker.chosen.clone();
        let button = ui.add_enabled(target.is_some() && can_replace, egui::Button::new(tr("Replace")));
        let button = if can_replace { button } else { button.on_disabled_hover_text(tr("The plugin of this command is switched off")) };
        if button.clicked() {
            act = target.map(Act::Replace);
        }
        if ui.button(tr("Cancel")).clicked() {
            act = Some(Act::Cancel);
        }
    });
    act
}

/// A tile of the picker: the preview of the symbol and its name, highlighted when it is `chosen`.
fn tile(ui: &mut egui::Ui, prj: &Project, c: &Choice, chosen: bool) -> egui::Response {
    let bg = ui.painter().add(egui::Shape::Noop);
    let inner = ui.allocate_ui_with_layout(TILE, egui::Layout::top_down(egui::Align::Center), |ui| {
        ui.set_min_size(TILE);
        let icon = symbol_icon(ui, prj, &c.key, TILE_PREVIEW);
        let name = ui.add(egui::Label::new(RichText::new(tr(c.name)).small()).truncate().sense(egui::Sense::click()));
        icon.union(name)
    });
    let r = inner.inner;
    let rect = inner.response.rect;
    let visuals = ui.visuals();
    let fill = if chosen { Some(visuals.selection.bg_fill) } else if r.hovered() { Some(visuals.widgets.hovered.weak_bg_fill) } else { None };
    if let Some(fill) = fill {
        ui.painter().set(bg, egui::Shape::rect_filled(rect, 4.0, fill.gamma_multiply(if chosen { 0.35 } else { 1.0 })));
    }
    r
}

#[cfg(test)]
mod tests;
