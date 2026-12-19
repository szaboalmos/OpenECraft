//! Data of `crate::compare` that the project file holds (see `docs/architecture.md`).


use super::Project;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A named state of the whole project, as files before #1178 keep it: reading makes the one a
/// release stored the project of its revision and one saved by hand a checkpoint
/// ([`Project::take_baselines`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Baseline {
    pub name: String,
    pub date: String,
    pub author: String,
    pub description: String,
    /// Left out when it is the default project: the record of a baseline in a project folder names
    /// its snapshot instead.
    #[serde(skip_serializing_if = "Stored::is_default")]
    pub project: Stored,
    /// The name of the revision whose release stored it (plan 3.19 PR 2); empty for one made by
    /// hand and in files before. In a project folder of layout 18 the records of the released
    /// revision and of the baseline name the same snapshot, of the project.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub revision: String,
    /// The snapshot of a project folder that holds the project (`revisions/<snapshot>.json`, plan
    /// 3.19): its record on disk has no project then. Empty until a save of a folder takes it.
    /// Last, where a save of a folder writes it (the merge driver compares in this order).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub snapshot: String,
}

/// Stored project. Shared, so that undo snapshots stay cheap.
#[derive(Clone, Debug, Default)]
pub struct Stored(pub Arc<Project>);

/// A baseline has structure rows of its own: its pages keep their texts in the store form
/// ([`super::structure_refs::nested`]).
impl Serialize for Stored {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        super::structure_refs::nested(|| self.0.serialize(s))
    }
}

impl<'de> Deserialize<'de> for Stored {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Stored, D::Error> {
        super::structure_refs::nested(|| Arc::<Project>::deserialize(d)).map(Stored)
    }
}

impl Stored {
    /// Whether it is the project a record without one reads as.
    pub fn is_default(&self) -> bool {
        *self.0 == Project::default()
    }
}

impl PartialEq for Stored {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl Project {
    /// Leaves out the states of the whole project the revisions keep (#1178): the checkpoints and
    /// the projects of the releases (a compact archive).
    pub fn leave_out_kept_states(&mut self) {
        self.revisions.retain(|r| r.state != super::revision::State::Checkpoint);
        for r in &mut self.revisions {
            r.project = Stored::default();
            r.project_snapshot.clear();
        }
    }

    /// Turns the baselines of an older file into revisions (#1178): the project a release stored
    /// becomes the project of its revision ([`Baseline::revision`], in files before it the
    /// baseline of the date, author and description of the revision whose name ends its own),
    /// a baseline saved by hand a checkpoint, placed by its date, its name made unique among the
    /// revisions. A baseline of a project folder whose record names its snapshot gives the
    /// snapshot on; reading the folder fills it then.
    pub(crate) fn take_baselines(&mut self) {
        use super::revision::{Revision, Snapshot, State};
        for b in std::mem::take(&mut self.baselines) {
            let stored_by = |r: &Revision| match b.revision.is_empty() {
                false => b.revision == r.name,
                true => !r.name.trim().is_empty() && b.name.trim_end().ends_with(r.name.trim()) && (&b.date, &b.author, &b.description) == (&r.date, &r.author, &r.description),
            };
            let release = self.revisions.iter().position(|r| r.state == State::Released && r.project.is_default() && r.project_snapshot.is_empty() && stored_by(r));
            if let Some(i) = release {
                let r = &mut self.revisions[i];
                if b.project.is_default() && (b.snapshot.is_empty() || b.snapshot == r.snapshot) {
                    // Layout 18: the snapshot the revision names is the one of the whole project
                    // (named by the record of the baseline too, or by neither in its first form).
                    r.project_snapshot = std::mem::take(&mut r.snapshot);
                } else {
                    (r.project, r.project_snapshot) = (b.project, b.snapshot);
                }
                continue;
            }
            let mut name = b.name.clone();
            for n in 2.. {
                if !self.revisions.iter().any(|r| r.name == name) {
                    break;
                }
                name = format!("{} ({n})", b.name);
            }
            // A record of a folder that names its snapshot gets its pages as it is filled.
            let pages = if b.project.is_default() { Snapshot::default() } else { Snapshot(Arc::new(crate::properties::pages_with_rows(&b.project.0).into_owned())) };
            let at = self.revisions.iter().position(|r| r.date > b.date).unwrap_or(self.revisions.len());
            let checkpoint = Revision { name, date: b.date, author: b.author, description: b.description, pages, state: State::Checkpoint, project: b.project, project_snapshot: b.snapshot, ..Default::default() };
            self.revisions.insert(at, checkpoint);
        }
    }
}
