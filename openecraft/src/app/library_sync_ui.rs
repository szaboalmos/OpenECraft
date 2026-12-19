use super::App;
use openecraft_i18n::{tr, tr_fmt};
pub(crate) use openecraft_panes::app::library_sync_ui::*;

/// Seconds between two looks at the library files of the project folder.
const LIBRARY_POLL: f64 = 2.0;

impl App {
    /// Looks at the library files of the project folder every [`LIBRARY_POLL`] seconds and
    /// reads those another program changed back as one undo step (roadmap 3.5). Not for a
    /// folder on the app's own file system (the browser's): only the app writes there.
    pub(super) fn watch_library(&mut self, ctx: &egui::Context) {
        if self.session.on_own_file_system() || !self.session.saves_per_operation() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(LIBRARY_POLL));
        let now = ctx.input(|i| i.time);
        if (now - self.library_polled).abs() < LIBRARY_POLL {
            return;
        }
        self.library_polled = now;
        let Some(seen) = self.session.poll_library() else { return };
        if !seen.applied.is_empty() {
            self.session.refresh_analysis(&self.plugins);
            self.notify_ok(ctx, tr_fmt!("Library files changed by another program were applied ({}): {}", seen.applied.len(), seen.applied.join(", ")));
        }
        for invalid in seen.invalid {
            self.notify_warning(ctx, invalid);
        }
    }

    /// Synchronize library…: asks for the folder to synchronize from and shows the plan.
    pub(super) fn start_library_sync(&mut self, ctx: &egui::Context) {
        let Some(folder) = openecraft_ui::io::pick_folder() else { return };
        match SyncDialog::read(openecraft_core::fsys::native(), &mut self.session, std::path::Path::new(&folder)) {
            Ok(dialog) => {
                self.library_sync.dialog = Some(dialog);
                self.library_sync.error = None;
            }
            Err(e) => self.notify_error(ctx, e),
        }
    }

    /// The dialog of the sync while it has a plan.
    pub(super) fn library_sync_window(&mut self, ctx: &egui::Context) {
        if self.library_sync.dialog.is_none() {
            return;
        }
        let (window, esc) = self.dialogs.window(ctx, tr("Synchronize library"), "library_sync", None);
        let mut open = !esc;
        let mut action = None;
        window.open(&mut open).default_size([820.0, 520.0]).resizable(true).show(ctx, |ui| {
            action = library_sync_body(&mut self.library_sync, ui);
        });
        match action {
            Some(Action::Apply) => {
                let Some(dialog) = self.library_sync.dialog.as_mut() else { return };
                match dialog.apply(&mut self.session) {
                    Ok(n) => {
                        self.library_sync = LibrarySyncUi::default();
                        self.session.refresh_analysis(&self.plugins);
                        self.notify_ok(ctx, tr_fmt!("{} library items synchronized", n));
                    }
                    Err(e) => self.library_sync.error = Some(e),
                }
            }
            Some(Action::Choose) => self.start_library_sync(ctx),
            Some(Action::Close) => open = false,
            None => {}
        }
        if !open {
            self.library_sync = LibrarySyncUi::default();
        }
    }
}
