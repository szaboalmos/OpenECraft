//! The library files of the project folder changed by another program, read back as one undo
//! step (roadmap 3.5 PR 1, `openecraft_core::store::library_watch`).

use super::Session;
use openecraft_core::engine::{Op, Origin};
use openecraft_core::store::library_watch;

/// The command of the undo step that reads changed library files back.
pub const LIBRARY_FILES: &str = "library_files";

/// What a look at the library folder applied and refused.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryFiles {
    /// The items changed, added or removed (`<kind>:<key>`) in one undo step.
    pub applied: Vec<String>,
    /// A message for every file not applied.
    pub invalid: Vec<String>,
}

impl Session {
    /// Looks at the library files of the project folder and reads those another program
    /// changed, added or removed into the project as one undo step [`LIBRARY_FILES`]; none when
    /// nothing changed. Nothing while the project is in no folder or an edit is open. The last
    /// change wins: a file changed after an edit of its item in the editor replaces it, and an
    /// undo brings the edit back.
    pub fn poll_library(&mut self) -> Option<LibraryFiles> {
        let manifest = self.stored_at.clone()?;
        if self.stored.is_none() || self.lost || self.has_open_ops() {
            return None;
        }
        let fs = self.file_system();
        let changes = self.library_watch.scan(&fs, &manifest);
        if changes.is_empty() {
            return None;
        }
        let applied = library_watch::apply(&self.prj, &changes);
        let mut out = LibraryFiles { applied: Vec::new(), invalid: applied.invalid };
        if let Some(mut next) = applied.project {
            next.follow_library_ids(&self.prj);
            let ops = openecraft_core::engine::diff(&self.prj, &next);
            // Seen before the step, so that the fold it makes writes the items over these files.
            library_watch::see(&fs, &manifest, &applied.taken, false);
            if ops.is_empty() {
                return (!out.invalid.is_empty()).then_some(out);
            }
            match self.edit_ops(Origin::Editor, LIBRARY_FILES, ops.into_iter().map(Op::Typed).collect()) {
                Ok(()) => out.applied = applied.items,
                Err(e) => {
                    library_watch::see(&fs, &manifest, &applied.taken, true);
                    out.invalid.push(e.to_string());
                }
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests;
