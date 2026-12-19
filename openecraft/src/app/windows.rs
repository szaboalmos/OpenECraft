use super::*;
use crate::shortcuts::Shortcut;
use openecraft_core::analysis::{Progress, Step};
pub(crate) use openecraft_panes::app::windows::*;

impl App {
    /// Asks what becomes of the text sizes of a project made before they were heights of the
    /// capitals (ISO 3098): the command `upgrade_text_heights`, one undoable step.
    fn text_heights_window(&mut self, ctx: &egui::Context) {
        if !self.text_heights.contains(&self.current) || self.upgrade.pending().is_some() {
            return;
        }
        // Only who may edit the project is asked: a viewer of a shared one is not.
        if self.view_only() {
            self.text_heights.remove(&self.current);
            return;
        }
        let mut mode = None;
        egui::Modal::new(egui::Id::unique("text_heights")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(tr("This project was made before text sizes were heights of the capitals (ISO 3098): its texts now print about 11 % larger. What becomes of its text sizes?"));
            ui.add_space(8.0);
            if ui.button(tr("Scale to keep the printed height")).clicked() {
                mode = Some("scale");
            }
            if ui.button(tr("Scale and round to 0.1 mm")).clicked() {
                mode = Some("scale_round");
            }
            if ui.button(tr("Keep the values")).clicked() {
                mode = Some("keep");
            }
        });
        let Some(mode) = mode else { return };
        self.text_heights.remove(&self.current);
        let Some(c) = self.plugins.command("upgrade_text_heights").cloned() else { return };
        let mut args = serde_json::Map::new();
        args.insert("mode".into(), mode.into());
        if let Err(e) = self.session.run_command(&self.plugins, &c, openecraft_core::engine::Origin::Editor, &args) {
            self.notify_error(ctx, e);
        }
    }

    pub(super) fn closing_window(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.remote.poll_credentials();
        let credentials_busy = self.remote.sign_in.credential_changes_pending();
        let shutdown = self.shutdown.as_mut().expect("closing job");
        let complete = shutdown.poll();
        let step = shutdown.step();
        let mut cancel = false;
        egui::CentralPanel::default().show(ui, |_| {});
        egui::Modal::new(egui::Id::unique("closing_app")).show(&ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(tr("Closing OpenECraft"));
            ui.label(RichText::new(&self.session.prj.info.name).strong());
            if let Some(error) = &shutdown.error {
                ui.colored_label(crate::style::error(), tr("Could not prepare the recovery data."));
                ui.label(error);
                cancel = ui.button(tr("Cancel")).clicked();
            } else {
                if credentials_busy { ui.label(tr("Finishing the sign-in changes on this device…")); }
                ui.label(tr_fmt!("Step {} of {}: {}", step + 1, crate::shutdown::STEPS.len(), tr(crate::shutdown::STEPS[step])));
                ui.add(egui::ProgressBar::new(step as f32 / crate::shutdown::STEPS.len() as f32).animate(true));
                ui.spinner();
            }
        });
        if cancel {
            self.shutdown = None;
            self.shell.discarded = false;
            self.updater.restart = false;
        } else if complete && !credentials_busy {
            self.closing = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }

    pub(super) fn windows(&mut self, ctx: &egui::Context) {
        self.discard_window(ctx);
        self.upgrade_window(ctx);
        self.text_heights_window(ctx);
        self.raised_window(ctx);
        self.reconnect_window(ctx);
        self.server_project_window(ctx);
        self.delete_page_window(ctx);
        self.pick_folder_window(ctx);
        self.remove_layout_window(ctx);
        self.export_form_window(ctx);
        self.import_form_window(ctx);
        self.save_layout_window(ctx);
        self.manage_layouts_window(ctx);
        self.project_properties_window(ctx);
        self.parts_management_and_part_selection_window(ctx);
        self.page_properties_request();
        self.section_properties_window(ctx);
        self.whats_new_window(ctx);
        self.template_windows(ctx);
        self.wizard_window(ctx);
        self.library_sync_window(ctx);
    }

    /// What is done while a project opens (its analysis is built in the background):
    /// the project, the step and how far it is, instead of the panes.
    pub(super) fn opening_window(&mut self, ui: &mut egui::Ui, progress: Progress) {
        let ctx = ui.ctx().clone();
        // Not a modal: the title bar stays usable (moving, minimizing, closing).
        self.bare_title_bar(ui);
        egui::CentralPanel::default().show(ui, |_| {});
        let steps = Step::ALL;
        let i = steps.iter().position(|s| *s == progress.step).unwrap_or(0);
        let within = if progress.total > 0 { progress.done as f32 / progress.total as f32 } else { 0.0 };
        let step = if progress.total > 0 { tr_fmt!("{} ({} of {})", progress.step.title(), progress.done + 1, progress.total) } else { progress.step.title().to_string() };
        let id = egui::Id::unique("opening_project");
        egui::Area::new(id).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).order(egui::Order::Foreground).show(&ctx, |ui| egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(420.0);
            ui.heading(tr("Opening the project"));
            ui.label(RichText::new(&self.session.prj.info.name).strong());
            if let Some(file) = &self.session.file_name {
                ui.weak(openecraft_ui::io::short_name(file));
            }
            ui.add_space(8.0);
            ui.label(tr_fmt!("Step {} of {}: {}", i + 1, steps.len(), step));
            ui.add(egui::ProgressBar::new((i as f32 + within) / steps.len() as f32).animate(true));
        }));
        // Laid out unseen in its first frame, then faded in: this frame drew it fully
        // once the fade is over (without threads the build stops the window after it).
        let faded = egui::AreaState::load(&ctx, id).and_then(|a| a.last_became_visible_at).is_some_and(|t| ctx.input(|i| i.time) - t >= f64::from(ctx.global_style().animation_time));
        if faded {
            self.session.opening_shown();
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }

    /// Shown while the project folder `name` is read beside the window
    /// ([`App::read_folder`]): the window stays responsive. Cancel keeps the open project,
    /// as a read on a share that stopped answering may never end.
    pub(super) fn reading_window(&mut self, ui: &mut egui::Ui, name: &str) {
        let ctx = ui.ctx().clone();
        self.bare_title_bar(ui);
        egui::CentralPanel::default().show(ui, |_| {});
        let mut cancel = false;
        egui::Area::new(egui::Id::unique("reading_project_folder")).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).order(egui::Order::Foreground).show(&ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(420.0);
                ui.heading(tr("Opening the project"));
                ui.weak(openecraft_ui::io::short_name(name));
                ui.add_space(8.0);
                ui.label(tr("Reading the project folder"));
                ui.add(egui::ProgressBar::new(0.0).animate(true));
                ui.add_space(8.0);
                cancel = ui.button(tr("Cancel")).clicked();
            })
        });
        if cancel {
            self.cancel_reading(&ctx);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }

    /// Asks before a new or opened project replaces one with unsaved changes or the
    /// window closes. After Save the action runs once the project is saved.
    fn discard_window(&mut self, ctx: &egui::Context) {
        if self.discard.pending().is_none() {
            return;
        }
        // A project dropped onto a window: the question, a save and the replace are about
        // the project of that window, though the question is answered in the main window.
        if let Some(Replace::Dropped(project, ..)) = self.discard.pending() {
            let project = *project;
            self.bring_to_front(project);
        }
        let saving = self.discard.saving();
        let close = matches!(self.discard.pending(), Some(Replace::Close { .. }));
        let names = self.unsaved_projects(close).iter().filter_map(|n| self.session_of(*n)).map(|s| s.prj.info.name.clone()).collect::<Vec<_>>().join(", ");
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("confirm_discard")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(tr_fmt!("{} has unsaved changes. Discard them?", names));
            if saving {
                ui.weak(tr("Saving…"));
            } else if self.discard.not_saved {
                ui.colored_label(crate::style::error(), tr("The project was not saved."));
            }
            if !self.remote.kept_here().is_empty() {
                ui.label(tr("Some of your changes were not taken by the project server. Your version stays in the Project server pane, also after discarding."));
            }
            ui.add_space(8.0);
            ui.add_enabled_ui(!saving, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(tr("Save")).clicked() {
                        answer = Some(Some(true));
                    }
                    if ui.button(tr("Discard changes")).clicked() {
                        answer = Some(Some(false));
                    }
                    if ui.button(tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        answer = Some(None);
                    }
                });
            });
        });
        match answer {
            Some(Some(true)) => {
                self.discard.save();
                let before = self.current;
                for n in self.unsaved_projects(close) {
                    self.activate(n);
                    self.run(ctx, Cmd::Save);
                }
                self.activate(before);
            }
            Some(Some(false)) => self.discard_changes(ctx, close),
            Some(None) => self.discard_cancelled(ctx),
            None => {}
        }
    }

    /// Discard changes in the question about unsaved changes; `close`: of every project.
    pub(super) fn discard_changes(&mut self, ctx: &egui::Context, close: bool) {
        for n in self.unsaved_projects(close) {
            self.with_project(n, |app| app.session.discard_unfolded());
        }
        if let Some(r) = self.discard.discard() {
            self.perform(ctx, r);
        }
    }

    /// Cancel in the question about unsaved changes.
    pub(super) fn discard_cancelled(&mut self, ctx: &egui::Context) {
        self.discard.cancel();
        // What was read for the cancelled open belongs to no project.
        self.opened = None;
        // The start's project is not opened: its page waits no more.
        self.pending_page = None;
        // A close that stopped reading the folder of the last session again: it is read again.
        self.resume_reopen(ctx);
    }

    /// Asks before a project of an older file format is upgraded as it opens (D-R5);
    /// Cancel keeps the open project as it is.
    fn upgrade_window(&mut self, ctx: &egui::Context) {
        let Some(up) = self.upgrade.pending() else { return };
        let question = up.question.clone();
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("confirm_upgrade")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(question);
            ui.label(tr("Earlier versions of OpenECraft cannot open the upgraded project."));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Upgrade")).clicked() {
                    answer = Some(true);
                }
                if ui.button(tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    answer = Some(false);
                }
            });
        });
        match (answer, answer.and_then(|_| self.upgrade.discard())) {
            (Some(true), Some(up)) => self.agree_upgrade(ctx, up),
            (Some(false), Some(up)) => (up.decline)(self),
            _ => {}
        }
    }

    /// Asks before a save raises the file or folder of a project to the newest file format
    /// (D-R5); Cancel leaves the project unsaved.
    fn raised_window(&mut self, ctx: &egui::Context) {
        // Its window was closed meanwhile.
        while self.raised.first().is_some_and(|r| self.session_of(r.project).is_none()) {
            self.raised.remove(0);
        }
        let Some(question) = self.raised.first().map(|r| r.question.clone()) else { return };
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("confirm_raised")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(question);
            ui.label(tr("The project now holds data the older file format cannot keep: connection numbers, planned connections, or further placements or auxiliary functions of a device."));
            ui.label(tr("Earlier versions of OpenECraft cannot open the upgraded project."));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Upgrade")).clicked() {
                    answer = Some(true);
                }
                if ui.button(tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => {
                let r = self.raised.remove(0);
                self.agree_raised(ctx, r);
            }
            Some(false) => {
                self.raised.remove(0);
                self.notify_warning(ctx, tr("The project was not saved."));
            }
            None => {}
        }
    }

    /// Asks for the folder of a split project whose index was picked in the browser
    /// (a picker opens only on a click).
    fn pick_folder_window(&mut self, ctx: &egui::Context) {
        let Some((index, start)) = self.pick_folder.clone() else { return };
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("pick_project_folder")).show(ctx, |ui| {
            ui.set_width(380.0);
            let manifest = openecraft_core::store::layout::is_manifest(std::path::Path::new(&index));
            ui.label(if manifest {
                tr_fmt!("{} belongs to a project folder. Choose that folder: the browser asks to read its files, keeps a copy of the project in its own file system and opens it there. The folder on your computer stays as it is.", crate::io::short_name(&index))
            } else {
                tr_fmt!("{} belongs to a split project, a folder of files. Choose that folder to open the project; the browser asks to read its files.", crate::io::short_name(&index))
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Choose folder…")).clicked() {
                    answer = Some(true);
                }
                if ui.button(tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    answer = Some(false);
                }
            });
        });
        if let Some(choose) = answer {
            self.pick_folder = None;
            if choose {
                let name = index.clone();
                if openecraft_core::store::layout::is_manifest(std::path::Path::new(&index)) {
                    // Every file of the project folder: it is copied whole.
                    self.io.open_folder(ctx, crate::io::Purpose::Project, &index, start, move |paths| crate::browser_projects::picked_files(crate::io::short_name(&name), paths).map(|picked| picked.into_iter().map(|(at, _)| at).collect()).unwrap_or_default());
                } else {
                    self.io.open_folder(ctx, crate::io::Purpose::Project, &index, start, move |paths| crate::io::folder_files(&name, paths));
                }
            }
            // The picker took the folder to start at already.
            self.release_handles();
        }
    }

    /// Asks before a page with contents is deleted.
    fn delete_page_window(&mut self, ctx: &egui::Context) {
        let Some((id, items)) = self.confirm_delete_page else { return };
        let Some(page) = self.session.prj.pages.iter().position(|p| p.id == id) else {
            self.confirm_delete_page = None;
            return;
        };
        let name = self.session.prj.pages[page].name.clone();
        // Counted again while the drawn fields are loaded (the page may have changed since the command,
        // by a merge or an agent); otherwise the count of the command.
        let items = self.session.page_items_ready(page).unwrap_or(items);
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("confirm_delete_page")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(if items == 1 { tr_fmt!("Delete page {}? It holds 1 item.", name) } else { tr_fmt!("Delete page {}? It holds {} items.", name, items) });
            ui.weak(tr("Undo brings the page back."));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Delete page")).clicked() {
                    answer = Some(true);
                }
                if ui.button(tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    answer = Some(false);
                }
            });
        });
        if let Some(delete) = answer {
            self.confirm_delete_page = None;
            if delete && self.session.may_delete_page(page, self.page_held_by_other(page)) {
                self.delete_page(ctx, page);
            }
        }
    }

    /// The Reports pane: the reports of the registry on the left, the table on the right.
    #[allow(clippy::too_many_lines)]
    pub(super) fn reports_pane(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        let mut jump = None;
        let mut probe_row: Option<usize> = None;
        let mut export = None;
        let mut export_xlsx = None;
        let mut add_page = None;
        egui::Panel::left("report_list").resizable(true).default_size(220.0).min_size(140.0).frame(egui::Frame::NONE.inner_margin(egui::Margin { right: 6, ..Default::default() })).show(ui, |ui| {
            openecraft_ui::ui_kit::card(ui, |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.report_filter).hint_text(tr("Filter…")).desired_width(f32::INFINITY))
                    .on_hover_text(tr("Title or standard, e.g. VDE 0100-600"));
                let reports = self.report_list(&self.report_filter);
                egui::ScrollArea::vertical().id_salt("report_list").auto_shrink([false, false]).show(ui, |ui| {
                    for (k, title) in &reports {
                        ui.selectable_value(&mut self.report_kind, *k, title);
                    }
                });
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 6, ..Default::default() })).show(ui, |ui| {
            let kind = self.report_kind;
            openecraft_ui::ui_kit::toolbar(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    openecraft_ui::ui_kit::card_header(ui, &self.report_title(kind));
                    ui.separator();
                    if icons::text_button(ui, Icon::Download, tr("Export CSV")).clicked() {
                        export = Some(kind);
                    }
                    if icons::text_button(ui, Icon::Download, tr("Export Excel")).clicked() {
                        export_xlsx = Some(kind);
                    }
                    if icons::text_button(ui, Icon::FileNew, tr("Insert as report page")).clicked() {
                        add_page = Some(kind);
                    }
                    if icons::text_button(ui, Icon::Forms, tr("Form…")).on_hover_text(tr("Columns, filter, sort order and rows of the report pages")).clicked() {
                        self.forms_ui.open_report(kind);
                    }
                    if icons::text_button(ui, Icon::Report, tr("Report blocks…")).on_hover_text(tr("Generate report pages per strip, plug, cable or device")).clicked() {
                        self.report_blocks_ui.open = true;
                    }
                });
            });
            let Some(table) = self.session.report(kind) else {
                if self.session.report_pending(kind) {
                    ui.spinner();
                } else {
                    ui.weak(tr("(no entries)"));
                }
                return;
            };
            openecraft_ui::ui_kit::card(ui, |ui| {
                egui::ScrollArea::both().id_salt("report_table").auto_shrink([false, false]).show(ui, |ui| {
                    egui::Grid::new("report").striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                        for h in table.header_texts() {
                            ui.label(RichText::new(h).strong());
                        }
                        ui.end_row();
                        // A row is looked up in the bill of materials of the analysis shown: only a table made for it can be clicked.
                        let is_bom = kind == ReportKind::BillOfMaterials.into() && self.session.report_current(kind);
                        let bom = if is_bom { openecraft_integration::integration::bom(&self.session.prj, &self.session.analysis) } else { Vec::new() };
                        let shown = self.session.probe.shown(&self.session.prj, &self.session.analysis, self.session.page, &bom, &[]);
                        // `integration::bom` leaves out the rows without a part: count the lines it keeps.
                        let mut line = 0;
                        for (row, target) in table.rows.iter().zip(&table.targets) {
                            let index = (is_bom && row.len() > 7 && !row[3].is_empty()).then(|| {
                                line += 1;
                                line - 1
                            });
                            let here = index.is_some_and(|i| shown.bom.contains(&i));
                            for (i, cell) in row.iter().enumerate() {
                                if is_bom && i == 3 {
                                    let text = if here { RichText::new(cell).strong() } else { RichText::new(cell) };
                                    if ui.selectable_label(here, text).clicked() {
                                        probe_row = index;
                                    }
                                } else if i == 0 && target.is_some() {
                                    if ui.link(cell).clicked() {
                                        jump = *target;
                                    }
                                } else {
                                    ui.label(cell);
                                }
                            }
                            ui.end_row();
                        }
                    });
                    if table.rows.is_empty() {
                        ui.weak(tr("(no entries)"));
                    }
                });
            });
        });
        if let Some((pg, id)) = jump {
            self.goto(pg, id);
        }
        if let Some(index) = probe_row {
            self.probe_bom_line(index);
        }
        if let Some(kind) = export_xlsx {
            self.session.analysis_now(&self.plugins);
            if let Some(t) = self.session.analysis.report(&self.session.prj, kind) {
                let title = self.report_title(kind);
                let bytes = openecraft_core::xlsx::write(&[(title.clone(), t.sheet_rows())]);
                let name = format!("{}.xlsx", title.replace(' ', "_").to_lowercase());
                self.export_bytes(ctx, name, ("Excel", "xlsx"), &bytes);
            }
        }
        if let Some(kind) = export {
            self.session.analysis_now(&self.plugins);
            if let Some(t) = self.session.analysis.report(&self.session.prj, kind) {
                let csv = t.to_csv_bom();
                let name = format!("{}.csv", self.report_title(kind).replace(' ', "_").to_lowercase());
                self.export(ctx, name, ("CSV", "csv"), csv);
            }
        }
        if let Some(kind) = add_page {
            self.add_page(PageKind::Report(kind));
        }
    }

    /// Project properties: drawn on copies of the project's fields, then what the user typed is an edit that stays
    /// open and a click or a choice is one undo step (`project_step`).
    pub(super) fn project_properties_window(&mut self, ctx: &egui::Context) {
    if self.show_project {
        let (window, esc) = self.dialogs.window(ctx, tr("Project properties"), "project_properties", None);
        let mut open = !esc;
        let prj_tb_names = openecraft_core::forms::names(&self.session.prj);
        let mut choose_logo = false;
        let cover_page = self.session.prj.pages.iter().position(|p| p.kind == PageKind::Cover).unwrap_or(0);
        let cover_place = openecraft_core::render::cover_logo_place(&self.session.prj, &openecraft_core::frame::of_page(&self.session.prj, cover_page));
        let mut info = self.session.prj.info.clone();
        let mut grid = self.session.prj.grid.clone();
        let mut steps = Vec::new();
        window.open(&mut open).default_width(520.0).min_width(360.0).show(ctx, |ui| {
            egui::Grid::new("prj").num_columns(2).show(ui, |ui| {
                info_rows(ui, &mut info);
                ui.label(tr("Logo")).on_hover_text(tr("Shown on the cover page and by the image elements of title blocks that show the project logo"));
                ui.horizontal(|ui| {
                    match &info.logo {
                        Some(logo) => ui.label(&logo.file.name),
                        None => ui.weak(tr("None")),
                    };
                    if ui.button(tr("Choose image…")).clicked() {
                        choose_logo = true;
                    }
                    if info.logo.is_some() && icons::text_button(ui, Icon::Delete, tr("Remove")).clicked() {
                        steps.push(ProjectStep::RemoveLogo);
                    }
                });
                ui.end_row();
                if info.logo.is_some() {
                    ui.label(tr("Logo on the cover page"));
                    ui.vertical(|ui| {
                        let mut own = info.cover_logo.is_some();
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut own, false, tr("Above the project name"));
                            ui.selectable_value(&mut own, true, tr("Own place"));
                        });
                        if own != info.cover_logo.is_some() {
                            steps.push(ProjectStep::CoverLogo(own.then_some(cover_place)));
                        }
                        if let Some(c) = &mut info.cover_logo {
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut c.x).speed(0.5).prefix("x ").suffix(" mm"));
                                ui.add(egui::DragValue::new(&mut c.y).speed(0.5).prefix("y ").suffix(" mm"));
                            })
                            .response
                            .on_hover_text(tr("From the top left corner of the drawing area"));
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut c.width).speed(0.5).range(1.0..=2000.0).clamp_existing_to_range(false).prefix("↔ ").suffix(" mm"));
                                ui.add(egui::DragValue::new(&mut c.height).speed(0.5).range(1.0..=2000.0).clamp_existing_to_range(false).prefix("↕ ").suffix(" mm"));
                            })
                            .response
                            .on_hover_text(tr("The logo is fitted into this area keeping its aspect ratio"));
                        }
                    });
                    ui.end_row();
                }
                ui.label(tr("Title block"));
                let forms = &self.session.prj.forms;
                let current = if forms.default_title_block.is_empty() { openecraft_core::forms::STANDARD.to_string() } else { forms.default_title_block.clone() };
                egui::ComboBox::from_id_salt("prjtb").selected_text(&current).show_ui(ui, |ui| {
                    for n in prj_tb_names.iter().cloned() {
                        if ui.selectable_label(n == current, &n).clicked() && n != current {
                            steps.push(ProjectStep::TitleBlock(n));
                        }
                    }
                });
                ui.end_row();
            });
            ui.separator();
            // A country or an operator chosen is a step; the site and the reserve are typed.
            let chosen = (grid.country.clone(), grid.operator.clone());
            super::wizard_ui::grid_connection(ui, &mut grid);
            if (grid.country.clone(), grid.operator.clone()) != chosen {
                steps.push(ProjectStep::Grid(Box::new(std::mem::replace(&mut grid, self.session.prj.grid.clone()))));
            }
            ui.separator();
            // The list fills the height the user gives the dialog (at least a few rows)
            // and scrolls; the slack below keeps the window from growing with it.
            let height = (ui.available_height() - 2.0 * ui.spacing().interact_size.y).max(PROPERTY_LIST_HEIGHT);
            steps.extend(property_list(ui, &mut info.properties, height).into_iter().map(ProjectStep::Property));
        });
        self.show_project = open;
        let opened = [open_info(&mut self.session, info), open_grid(&mut self.session, grid)];
        for e in opened.into_iter().filter_map(Result::err) {
            self.notify_error(ctx, e);
        }
        for step in steps {
            if let Err(e) = project_step(&mut self.session, step) {
                self.notify_error(ctx, e);
            }
        }
        if choose_logo {
            self.io.open(ctx, crate::io::Purpose::Logo);
        }
    }

    }

    /// The part selection and the small dialogs of the tools (they stay windows).
    pub(super) fn parts_management_and_part_selection_window(&mut self, ctx: &egui::Context) {
        // Closed, the selection draws nothing; open, it only reads the project and the chosen part is a step.
        if self.parts_ui.selector_open() {
            if let Some((tag, number)) = self.parts_ui.selector(ctx, &self.parts_db, &self.session.prj) {
                if let Err(e) = assign_part(&mut self.session, &self.parts_db, &tag, &number) {
                    self.notify_error(ctx, e);
                }
            }
        }
        self.rename_device_window(ctx);
        self.rename_cable_window(ctx);
        self.replace_symbol_window(ctx);
        self.format_window(ctx);
        self.released_window(ctx);
        self.parts_import_window(ctx);
        self.bug_report_window(ctx);
        self.numbering_windows(ctx);
        self.maintenance_window(ctx);
        self.arrange_windows(ctx);
        self.copied_folder_window(ctx);
        self.copy_project_window(ctx);
        self.save_macro_dialog(ctx);
        self.new_strip_dialog(ctx);
        self.macro_properties_dialog(ctx);
        self.save_template_window(ctx);
        self.plugins_windows(ctx);
        self.properties_float_window(ctx);
        self.settings_window(ctx);
        self.command_search_window(ctx);
        self.command_menu_window(ctx);
        self.floating_panes(ctx);
    }

    /// The parts management (database and project parts) as a pane.
    pub(super) fn parts_pane(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.parts_ui.no_project = self.closed;
        // Built only for a search, so that an edit does not read the part files.
        // Kept per state, built again when the pane edited the text of a part between commits.
        let narrowing = if self.parts_ui.filters_project_text() { self.session.parts_narrowing() } else { None };
        // Drawn on a copy of the project: what the pane changed in the project's parts is an edit that stays open.
        let may_edit = view_may_edit(&ctx, ui.max_rect());
        let prj = self.view_copy.get(&self.session);
        let actions = self.parts_ui.manager(ui, &mut self.parts_db, prj, narrowing.as_deref());
        if let Err(e) = self.view_copy.finish(&mut self.session, may_edit) {
            self.notify_error(&ctx, e);
        }
        self.parts_actions(&ctx, actions);
    }

    /// The data portal (parts server) as a pane.
    pub(super) fn portal_pane(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.parts_ui.portal.show_logos = self.shell.catalog_logos;
        let actions = self.parts_ui.portal(ui, &mut self.parts_db);
        self.parts_actions(&ctx, actions);
    }

    /// Page properties asked for a page (navigator, page tabs, properties): that page
    /// is opened and the pane shows it.
    pub(super) fn page_properties_request(&mut self) {
        if let Some(pi) = self.page_props.take() {
            if pi != self.session.page {
                self.goto_page(pi, 0);
            }
            self.show_pane(Pane::Tool(ToolPane::PageProperties));
        }
    }

    /// Page properties of the current page, as a tab beside the properties at the right:
    /// choosing another page shows its properties. Drawn on a copy of the page's fields: what
    /// the user typed or dragged is an edit that stays open (`open_page`), a click or a choice
    /// one undo step (`page_step`), both refused when the row holds another page by then.
    #[allow(clippy::too_many_lines)]
    pub(super) fn page_properties_pane(&mut self, ui: &mut egui::Ui) {
    let ctx = &ui.ctx().clone();
    {
        let pi = self.session.page;
        let mut steps = Vec::new();
        let mut document_action = None;
        let mut move_to = None;
        let mut ref_action = None;
        let mut edited = None;
        let ref_folder = self.ref_folder();
        let report_info = report_page_ui::report_info(&self.session.prj, &self.session.analysis, pi);
        if pi < self.session.prj.pages.len() {
            let tb_names = openecraft_core::forms::names(&self.session.prj);
            let frame_names = openecraft_core::frame::names(&self.session.prj);
            let page_aspects = self.session.prj.structures.page_aspects();
            let structure_entries = self.session.prj.structures.entries().cloned().collect::<Vec<_>>();
            let structures = self.session.prj.structures.clone();
            let reports = self.report_list("");
            let levels: Vec<(u64, String)> = self.session.prj.layout.buildings.iter().flat_map(|b| b.levels.iter().map(move |l| (l.id, format!("{} {}", b.name, l.name)))).collect();
            let sections = (!self.session.prj.sections.is_empty()).then(|| (self.section_choices(), openecraft_core::sections::of_page(&self.session.prj, pi)));
            // The same rule as the Grid size menu and `set_page --grid`.
            let grid_editable = self.page_editable();
            let prj = &self.session.prj;
            let page = PageAt::of(prj, pi);
            let real = &prj.pages[pi];
            // The copy drawn on keeps no grid size: the row shows the page's own.
            let own_grid = real.own_grid();
            let (empty, document) = (real.is_empty(), real.graphics_ready().map(|g| g.document().map(|doc| (doc.name.clone(), doc.kind().title(), openecraft_core::document::size_text(doc.size())))));
            let before = PageFields::of(real);
            let mut pg = before.page(real);
            let pg = &mut pg;
            let page_title = structure::page_full_name(pg);
            egui::ScrollArea::vertical().id_salt("page_properties").auto_shrink([false, false]).show(ui, |ui| {
                openecraft_ui::ui_kit::identity_header(ui, Icon::PageProperties, &page_title, &pg.kind.label(), None, |_| {});
                ui.add_space(6.0);
                openecraft_ui::ui_kit::card(ui, |ui| {
                    egui::Grid::new("pgprops").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        ui.label(tr("Page name / number"));
                        ui.add(egui::TextEdit::singleline(&mut pg.name).desired_width(ui.available_width().max(140.0)));
                        ui.end_row();
                        move_to = sections.as_ref().and_then(|(choices, current)| sections_ui::section_row(ui, choices, *current, !pg.locked));
                        ui.label(tr("Description"));
                        ui.add(egui::TextEdit::singleline(&mut pg.description).desired_width(ui.available_width().max(140.0)));
                        ui.end_row();
                        ui.label(tr("Page type"));
                        let mut kind = pg.kind;
                        egui::ComboBox::from_id_salt("pgkind").selected_text(kind.label()).show_ui(ui, |ui| {
                            ui.selectable_value(&mut kind, PageKind::Schematic, PageKind::Schematic.label());
                            ui.selectable_value(&mut kind, PageKind::Overview, PageKind::Overview.label());
                            ui.selectable_value(&mut kind, PageKind::Graphic, PageKind::Graphic.label());
                            ui.selectable_value(&mut kind, PageKind::Document, PageKind::Document.label());
                            ui.selectable_value(&mut kind, PageKind::Cover, PageKind::Cover.label());
                            for (k, title) in &reports {
                                ui.selectable_value(&mut kind, PageKind::Report(*k), tr_fmt!("Report: {}", title));
                            }
                            for e in &prj.layout.enclosures {
                                ui.selectable_value(&mut kind, PageKind::Mounting(e.id), tr_fmt!("Mounting layout {}", e.name));
                            }
                            for e in &prj.layout.enclosures {
                                ui.selectable_value(&mut kind, PageKind::Drilling(e.id), tr_fmt!("Drilling pattern {}", e.name));
                            }
                            for e in &prj.layout.enclosures {
                                ui.selectable_value(&mut kind, PageKind::Model(e.id), tr_fmt!("Model view {}", e.name));
                            }
                            // One entry; the level is chosen below with the other options of the plan.
                            if let Some(&(first, _)) = levels.first() {
                                let plan = matches!(kind, PageKind::InstallationPlan(_));
                                if ui.selectable_label(plan, PageKind::InstallationPlan(first).label()).clicked() && !plan {
                                    kind = PageKind::InstallationPlan(first);
                                }
                            }
                        });
                        if kind != pg.kind {
                            steps.push(PageStep::Kind(kind));
                        }
                        ui.end_row();
                        ui.label(tr("Title block"));
                        let mut title_block = pg.title_block.clone();
                        let shown = if title_block.is_empty() { tr("(project default)").to_string() } else { title_block.clone() };
                        egui::ComboBox::from_id_salt("pgtb").selected_text(shown).show_ui(ui, |ui| {
                            ui.selectable_value(&mut title_block, String::new(), tr("(project default)"));
                            for n in &tb_names {
                                ui.selectable_value(&mut title_block, n.clone(), n);
                            }
                        });
                        if title_block != pg.title_block {
                            steps.push(PageStep::TitleBlock(title_block));
                        }
                        ui.end_row();
                        ui.label(tr("Plot frame"));
                        let mut frame = pg.frame.clone();
                        let shown = if frame.is_empty() { tr("(project default)").to_string() } else { openecraft_core::frame::display_name(&frame) };
                        egui::ComboBox::from_id_salt("pgframe").selected_text(shown).show_ui(ui, |ui| {
                            ui.selectable_value(&mut frame, String::new(), tr("(project default)"));
                            for n in &frame_names {
                                ui.selectable_value(&mut frame, n.clone(), openecraft_core::frame::display_name(n));
                            }
                        });
                        if frame != pg.frame {
                            steps.push(PageStep::Frame(frame));
                        }
                        ui.end_row();
                        if pg.kind.is_drawing() {
                            ui.label(tr("Scale"));
                            ui.horizontal_wrapped(|ui| {
                                let mut scale = pg.scale;
                                egui::ComboBox::from_id_salt("pgscale").selected_text(openecraft_core::graphics::scale_text(scale)).show_ui(ui, |ui| {
                                    for s in openecraft_core::graphics::SCALES {
                                        ui.selectable_value(&mut scale, s, openecraft_core::graphics::scale_text(s));
                                    }
                                });
                                if scale.to_bits() != pg.scale.to_bits() {
                                    steps.push(PageStep::Scale(scale));
                                }
                                ui.add(egui::DragValue::new(&mut pg.scale).range(0.001..=100_000.0).clamp_existing_to_range(false).speed(0.5).prefix("1 : "))
                                    .on_hover_text(tr("Real length per millimetre on the page: the sizes of shapes are shown in it, new dimensions measure in it"));
                            });
                            ui.end_row();
                            ui.label(tr("Grid"));
                            if let (_, Some(grid)) = page_grid_field(ui, own_grid, grid_editable) {
                                steps.push(PageStep::Grid(grid));
                            }
                            ui.end_row();
                        }
                    });
                    if matches!(pg.kind, PageKind::Overview | PageKind::Graphic) {
                        openecraft_ui::ui_kit::hairline(ui);
                        ui.weak(tr("Symbols and wires on this page are drawn but not evaluated (no devices, connections or reports)."));
                    } else if !pg.kind.is_drawing() && !empty {
                        openecraft_ui::ui_kit::hairline(ui);
                        ui.colored_label(crate::style::lock(), tr("This page contains schematic content which is not evaluated on non-schematic pages."));
                    }
                    if pg.generated {
                        openecraft_ui::ui_kit::hairline(ui);
                        let mut generated = true;
                        ui.checkbox(&mut generated, tr("Generated by the configurator"))
                            .on_hover_text(tr("Replaced when the configurator generates again; switch off to keep the page"));
                        if !generated {
                            steps.push(PageStep::Generated(false));
                        }
                    }
                });
                let has_kind_card = matches!(pg.kind, PageKind::InstallationPlan(_) | PageKind::Model(_) | PageKind::Document) || report_info.is_some();
                if has_kind_card {
                    ui.add_space(6.0);
                    openecraft_ui::ui_kit::card(ui, |ui| {
                        if let PageKind::InstallationPlan(level) = pg.kind {
                            plan_page_options(ui, pg, &prj.layout, level);
                        }
                        model_page_options(ui, pg, &prj.layout);
                        let report_before = pg.report.clone();
                        if let Some(action) = report_info.as_ref().and_then(|info| report_page_ui::report_page_options(ui, pg, info)) {
                            // The report part goes with the action into one step, not into the edit that stays open.
                            let after = std::mem::replace(&mut pg.report, report_before.clone());
                            steps.push(PageStep::Report { action, before: Box::new(report_before), after: Box::new(after) });
                        }
                        if pg.kind == PageKind::Document {
                            ui.horizontal_wrapped(|ui| {
                                // Painted every frame: never waits for the drawn fields, shows the file once they are loaded.
                                match &document {
                                    Some(Some((name, kind, size))) => {
                                        ui.label(RichText::new(name).strong());
                                        ui.weak(format!("{kind}, {size}"));
                                        if ui.button(tr("Save file…")).clicked() {
                                            document_action = Some(false);
                                        }
                                    }
                                    Some(None) => {
                                        ui.weak(tr("No document embedded"));
                                    }
                                    None => {}
                                }
                                if ui.button(tr("Choose file…")).on_hover_text(tr("Embeds the file in the project (replaces the current one)")).clicked() {
                                    document_action = Some(true);
                                }
                            });
                        }
                    });
                }
                ui.add_space(6.0);
                openecraft_ui::ui_kit::card(ui, |ui| {
                    if let Some((dt, move_devices)) = page_structure_ui(ui, pg, pi, &page_aspects, &structure_entries) {
                        steps.push(PageStep::Structure(dt, move_devices));
                    }
                    if let Some((kind, code)) = page_aspects_ui(ui, pg, pi, &structures) {
                        steps.push(PageStep::Aspect(kind, code));
                    }
                });
                ui.add_space(6.0);
                openecraft_ui::ui_kit::card(ui, |ui| {
                    ref_action = ref_drawings_ui::section(ui, prj, openecraft_core::ref_drawing::Owner::Page(pi), ref_folder.as_deref());
                });
            });
            edited = Some((page, before, PageFields::of(pg)));
        }
        if let Some((page, before, after)) = edited {
            if let Err(e) = open_page(&mut self.session, page, &before, &after) {
                self.notify_error(ctx, e);
            }
            for step in steps {
                if let Err(e) = page_step(&mut self.session, page, step) {
                    self.notify_error(ctx, e);
                }
            }
        }
        if let Some(a) = ref_action {
            self.ref_drawing_action(ctx, a);
        }
        match document_action {
            Some(true) => {
                self.pages_ui.replace_document = Some(pi);
                self.io.open(ctx, Purpose::Document);
            }
            Some(false) => self.save_document(ctx, pi),
            None => {}
        }
        if let Some(id) = move_to {
            self.section_action(ctx, sections_ui::SectionAction::MovePage(pi, id));
        }
    }

    }

    /// Takes the next key press (with modifiers) as the shortcut of the binding being
    /// recorded; Esc cancels. Key presses do not reach the editor meanwhile.
    pub(super) fn record_shortcut(&mut self, ctx: &egui::Context) {
        let Some(id) = self.recording else { return };
        let pressed = ctx.input_mut(|i| {
            let key = i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            });
            i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)));
            key
        });
        match pressed {
            Some((Key::Escape, m)) if m.is_none() => self.recording = None,
            Some((key, m)) => {
                let s = Shortcut { command: m.command, shift: m.shift, alt: m.alt, key };
                self.editor.shortcuts.set(id, vec![s]);
                self.recording = None;
            }
            None => {}
        }
    }
}

/// The field *Grid* of the page properties: the grid size the page keeps (`own`, none: the user's applies), changed only
/// where the page may be edited (`editable`). Gives the response of its combo box and the size chosen (0: none of its
/// own), if one other than `own` was.
fn page_grid_field(ui: &mut egui::Ui, own: Option<f32>, editable: bool) -> (egui::Response, Option<f32>) {
    let shown = |g: f32| if g > 0.0 { format!("{g} mm") } else { tr("(your grid size)").to_string() };
    let own = own.unwrap_or(0.0);
    let mut chosen = own;
    let r = ui.add_enabled_ui(editable, |ui| {
        egui::ComboBox::from_id_salt("pggrid").selected_text(shown(own)).show_ui(ui, |ui| {
            ui.selectable_value(&mut chosen, 0.0, shown(0.0));
            for g in Page::GRIDS {
                ui.selectable_value(&mut chosen, g, shown(g));
            }
        }).response.on_hover_text(tr("A grid size the page keeps as its own; (your grid size): the page uses yours"))
    }).inner;
    (r, (chosen != own).then_some(chosen))
}

#[cfg(test)]
mod tests;
