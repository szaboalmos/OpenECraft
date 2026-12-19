//! The project behind one interface: [`ProjectStore`] loads a project, takes
//! [`Changeset`]s of files and hands out single pages and embedded files. The units
//! are those of the split format (`storage`): pages, records, embedded files.
//! [`MemoryStore`] keeps them in memory (the browser and the website); [`FolderStore`]
//! also keeps a split project folder (`storage::folder`) up to date;
//! [`ProjectFolderStore`] keeps a project folder. Every store runs the same
//! [`conformance`] suite.

use crate::archive::Conversion;
use crate::changes::{ChangeSet, Input};
use crate::fsys::{self, Fs};
use crate::model::{FileFormat, Page, Project, FORMAT, NEWEST_FORMAT};
use crate::storage::{self, folder, Files};
use openecraft_i18n::tr_fmt;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub mod cache;
pub mod conformance;
pub mod fold;
pub mod history;
pub mod journal_history;
pub mod integrity;
pub mod journal;
pub mod layout;
pub mod library_sync;
pub mod library_watch;
pub mod parts_index;
pub mod replay;

pub use crate::storage::folder::Saved;
pub use layout::{ProjectFolder, ProjectFolderStore};

/// The split project folder with the tracking of foreign changes (`Tracked`). The one
/// place that names `storage::folder`: callers reach it here (a convention test). A save
/// that compares with the files read (`save_tracked`) is not a commit of the trait yet.
/// shortcut: facade over the folder functions, fold `Tracked` into `FolderStore` with the session commit (PR 5)
pub use crate::storage::folder as split_folder;

/// The path names the index file of a split project (`.oecp`).
pub fn is_split_index(path: &Path) -> bool {
    folder::is_index(path)
}

/// The files of the split project of `index` as its reader lists them, read without finishing
/// a save that was stopped: for tools that check the files themselves.
pub fn split_files(index: &Path) -> Result<Files, String> {
    folder::files_of(index)
}

/// The journal of a save of the split project of `index` that was stopped (its name in the
/// folder), which the next open finishes; none when there is none.
pub fn split_stopped_save(index: &Path) -> Option<&'static str> {
    folder::stopped_save(index).then_some(folder::JOURNAL)
}

/// Keeps the original of a project of an older format before it is written over: a
/// project folder or split project as a copy of its folder (`<folder>.format<N>.bak`), a
/// project file or archive as `<file>.format<N>.bak` ([`backup_path`]). `read`: the bytes
/// of the file as they were read and converted; without them the file is read now. Returns
/// the copy, or none when nothing was converted or there is no file.
pub fn backup_original(path: &Path, conv: &Conversion, read: Option<&[u8]>) -> Result<Option<PathBuf>, String> {
    use fsys::FileSystem as _;
    if !conv.converted() {
        return Ok(None);
    }
    if is_folder(path) {
        return layout::backup_original(path, conv);
    }
    if let Some(bytes) = read {
        return crate::archive::keep_bytes(path, bytes, conv.from).map(Some);
    }
    match fsys::Native.read(path) {
        Ok(bytes) => crate::archive::backup_original(path, &bytes, conv),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(tr_fmt!("Cannot read {}: {}", path.display(), openecraft_i18n::io_error(&e))),
    }
}

/// Where [`backup_original`] keeps the original of `path` of the format `from` (`read`:
/// the bytes of a file as they were read). Refused for a folder at the root of a drive.
pub fn backup_path(path: &Path, from: FileFormat, read: &[u8]) -> Result<PathBuf, String> {
    if is_folder(path) { layout::backup_path(path, from) } else { Ok(crate::archive::backup_path(path, from, read)) }
}

/// Whether writing `prj` over a file of the format `from` raises it to the newest format, which
/// the versions that wrote it cannot open. A file older than [`FORMAT`] was asked about when it
/// was opened ([`Conversion::converted`]) and does not count.
pub fn raises(from: FileFormat, prj: &Project) -> bool {
    raises_to(from, prj.file_format(), NEWEST_FORMAT)
}

/// [`raises`] for a project written in `written` by a build whose newest format is `newest`.
fn raises_to(from: FileFormat, written: FileFormat, newest: FileFormat) -> bool {
    (FORMAT..newest).contains(&from) && written == newest
}

/// The format the project at `path` has on the disk when writing `prj` there raises it
/// ([`raises`]); none when it does not, or there is no project yet.
pub fn raised_from(fs: &dyn fsys::FileSystem, path: &Path, prj: &Project) -> Option<FileFormat> {
    // The disk is read only for a project that needs the newest format.
    if prj.file_format() != NEWEST_FORMAT {
        return None;
    }
    let from = if layout::is_manifest(path) {
        layout::format_on_disk(fs, path)?
    } else {
        let bytes = fs.read(path).ok()?;
        if is_split_index(path) { storage::index_format(&bytes)? } else { crate::archive::file_format(&bytes) }
    };
    raises(from, prj).then_some(from)
}

/// Keeps the project at `path`, of the format `from`, as it is on the disk before it is written
/// over in a newer format, beside it as [`backup_original`] does. Returns the copy.
pub fn keep_original(path: &Path, from: FileFormat) -> Result<PathBuf, String> {
    use fsys::FileSystem as _;
    if is_folder(path) {
        return layout::keep_original(path, from);
    }
    let bytes = fsys::Native.read(path).map_err(|e| tr_fmt!("Cannot read {}: {}", path.display(), openecraft_i18n::io_error(&e)))?;
    crate::archive::keep_bytes(path, &bytes, from)
}

/// A project folder or split project: kept as a copy of its folder.
fn is_folder(path: &Path) -> bool {
    layout::is_manifest(path) || is_split_index(path)
}

/// Counts the commits of a store; a store opened from storage starts at 0.
pub type Revision = u64;

/// A project as a store hands it out.
pub struct Loaded {
    pub project: Project,
    pub conversion: Conversion,
    /// Files changed since this app last wrote the store (a git merge or pull, another
    /// program), by path; empty when nothing is known (`integrity`). Run the project data
    /// check (`check_project_data`) when there are any.
    pub changed: Vec<String>,
}

/// What a store holds besides the project.
#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub revision: Revision,
    /// Version of the file layout (`storage::LAYOUT`).
    pub layout: u32,
    pub files: usize,
}

/// The rows to change in one commit. Paths are those of the split format.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changeset {
    /// `pages/<id>.json` and `pages/<id>.graphics.json` (`storage::graphics`).
    pub pages: Files,
    /// The index and the `data/` files.
    pub records: Files,
    /// Paths that no longer exist.
    pub removed: BTreeSet<String>,
    /// `files/<sha256>.<ext>`: embedded files.
    pub files: Files,
    /// The files of the grouped kinds (`data/cables/…`) as the store held them before (the split
    /// of `old`): a folder merges a copy another program changed with them record by record.
    pub bases: Files,
    /// The files of the snapshots of revisions and baselines a project folder writes beside the
    /// records that name them (`storage::snapshots`, `revisions/…`): named by their content, never
    /// changed or removed by a commit.
    pub snapshots: Files,
}

impl Changeset {
    /// The changes that turn the stored `old` into `new`; without `old` all of `new`.
    /// Only what differs is serialized (`storage::split_since`). Embedded files that
    /// `new` no longer uses stay in the store: they are named by their content.
    pub fn between(old: Option<&Project>, new: &Project) -> Result<Changeset, String> {
        Changeset::between_as(old, new, false)
    }

    /// [`Changeset::between`]; with `upgrade`, `old` was read from files of an older layout or
    /// format, or with other rows (`storage::pages_stale`): every file is written. For a store
    /// without files of its own yet; a store that has files commits [`ProjectStore::changes`].
    pub fn between_as(old: Option<&Project>, new: &Project, upgrade: bool) -> Result<Changeset, String> {
        Changeset::between_in(old, new, upgrade, &storage::nothing_present)
    }

    /// [`Changeset::between_as`] for a store whose files `present` names: a large record keeps
    /// the file of its own it has there (`storage::split_in`). [`ProjectStore::changes`].
    pub fn between_in(old: Option<&Project>, new: &Project, upgrade: bool, present: storage::Present) -> Result<Changeset, String> {
        let (changed, kept) = storage::split_since_in(new, old, upgrade, present)?;
        // shortcut: removed found by splitting all of old, O(project); `Changeset::touched_in` splits only what changed
        let before = old.map(|old| storage::split_in(old, present)).transpose()?.unwrap_or_default();
        Ok(Changeset::assemble(old, new, changed, &kept, before, present))
    }

    /// [`Changeset::between_in`] after operations that changed the inputs `set` since the store
    /// held `old` (a fold of the operation journal, plan 3.26 PR 2): only the pages they touched
    /// are compared and written, and only those pages and the fields that differ of `old` are
    /// split to find the files that go, so the cost follows what changed, not the project. The
    /// whole project is compared when `set` does not name the pages ([`touched_pages`]).
    pub fn touched_in(old: &Project, new: &Project, set: &ChangeSet, present: storage::Present) -> Result<Changeset, String> {
        let Some(pages) = touched_pages(old, new, set) else { return Changeset::between_in(Some(old), new, false, present) };
        let (changed, kept) = storage::split_touched_in(new, old, &pages, present)?;
        let fields = storage::other_fields(new, old);
        let before = storage::split_scope(old, &pages, &fields, present)?;
        Ok(Changeset::assemble(Some(old), new, changed, &kept, before, present))
    }

    /// The changeset of the files `changed` of `new` (the others `kept`) over those `before` of
    /// `old` that the split of `old` gave for them.
    fn assemble(old: Option<&Project>, new: &Project, mut changed: Files, kept: &storage::Kept, before: Files, present: storage::Present) -> Changeset {
        let mut gone: BTreeSet<String> = before.keys().filter(|name| !changed.contains_key(*name) && !kept.covers(name)).cloned().collect();
        // Files of the grouped kinds the store has that the split of `old` does not name: a copy of a
        // record a merge left in another file, a record file of an older layout.
        let projects: Vec<&Project> = old.into_iter().chain([new]).collect();
        gone.extend(storage::grouped_leftovers(&projects, &changed, kept).into_iter().filter(|name| present(name)));
        // A group file whose last record went stays, empty (`storage::emptied_groups`).
        let emptied = storage::emptied_groups(gone.iter(), &changed);
        gone.retain(|name| !emptied.contains_key(name));
        changed.extend(emptied);
        let bases: Files = before.into_iter().filter(|(name, _)| storage::group_kind(name).is_some() && changed.contains_key(name)).collect();
        // A page removed takes its graphics file along, also an empty one the split of `old` does not name.
        let ids: BTreeSet<u64> = new.pages.iter().map(|pg| pg.id).collect();
        gone.extend(old.iter().flat_map(|old| &old.pages).filter(|pg| !ids.contains(&pg.id)).map(|pg| storage::graphics::path(pg.id)));
        // The graphics file of a page that stays stays too (`storage::graphics::stay`).
        let page_stays = |page: &String| changed.contains_key(page) || kept.covers(page);
        let (stay, removed): (Vec<String>, Vec<String>) = gone.into_iter().partition(|name| storage::graphics::page_file(name).is_some_and(|page| page_stays(&page)));
        changed.extend(stay.into_iter().map(|name| (name, storage::graphics::empty_file())));
        let removed: BTreeSet<String> = removed.into_iter().collect();
        let mut set = Changeset { removed, bases, ..Default::default() };
        for (path, content) in changed {
            set.file_set(&path).insert(path, content);
        }
        set
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty() && self.records.is_empty() && self.removed.is_empty() && self.files.is_empty() && self.snapshots.is_empty()
    }

    fn file_set(&mut self, path: &str) -> &mut Files {
        if path.starts_with("pages/") {
            &mut self.pages
        } else if path.starts_with("files/") {
            &mut self.files
        } else {
            &mut self.records
        }
    }
}

/// The pages operations that changed `set` may have changed between `old` and `new`: those
/// `set` names, and those added or removed. None when the pages are to be compared whole:
/// `set` does not know what changed, the rows of the structures changed (every page names its
/// identifiers by them), or page ids repeat (the pages are kept in the index then).
pub fn touched_pages(old: &Project, new: &Project, set: &ChangeSet) -> Option<BTreeSet<u64>> {
    if set.contains(Input::All) || set.contains(Input::Area("structures")) || old.structures.segments != new.structures.segments {
        return None;
    }
    let ids = |prj: &Project| -> Option<BTreeSet<u64>> {
        let ids: BTreeSet<u64> = prj.pages.iter().map(|pg| pg.id).collect();
        (ids.len() == prj.pages.len()).then_some(ids)
    };
    let (was, now) = (ids(old)?, ids(new)?);
    let mut pages: BTreeSet<u64> = set.iter().filter_map(|input| if let Input::Page(id) = input { Some(id) } else { None }).collect();
    pages.extend(was.symmetric_difference(&now));
    Some(pages)
}

pub trait ProjectStore {
    /// The stored project.
    fn load(&self) -> Result<Loaded, String>;
    /// Applies the changes as one step: all or nothing.
    fn commit(&mut self, changes: &Changeset) -> Result<Revision, String>;
    /// The page with this id, if the store has it.
    fn read_page(&self, id: u64) -> Result<Option<Page>, String>;
    /// Stores an embedded file; returns its hash (SHA-256, hex).
    fn put_file(&mut self, ext: &str, bytes: &[u8]) -> Result<String, String>;
    fn get_file(&self, hash: &str) -> Result<Option<Vec<u8>>, String>;
    /// The content of a stored file by its path in the split format.
    fn read_file(&self, path: &str) -> Result<Option<Vec<u8>>, String>;
    fn meta(&self) -> Meta;
    /// What the last [`ProjectStore::commit`] or [`ProjectStore::save`] did: the files written or removed
    /// and the files another program had changed, which were kept (a store that cannot see
    /// that counts none). Zero after a failed call that wrote nothing.
    fn saved(&self) -> Saved;

    /// Makes the store hold `prj`: one commit of what differs from the stored project.
    fn save(&mut self, prj: &Project) -> Result<Revision, String> {
        let Loaded { project: old, conversion, .. } = self.load()?;
        let stale = conversion.converted() || self.pages_stale(&old)?;
        let changes = self.changes(Some(&old), prj, stale)?;
        self.commit(&changes)
    }

    /// [`Changeset::between_as`] for this store: a large record keeps the file of its own it has
    /// in the store (`storage::split_in`).
    fn changes(&self, old: Option<&Project>, new: &Project, upgrade: bool) -> Result<Changeset, String> {
        Changeset::between_in(old, new, upgrade, &|path| self.read_file(path).is_ok_and(|file| file.is_some()))
    }

    /// [`Changeset::touched_in`] for this store: the changes of operations that changed the
    /// inputs `set` since the store held `old`.
    fn touched(&self, old: &Project, new: &Project, set: &ChangeSet) -> Result<Changeset, String> {
        Changeset::touched_in(old, new, set, &|path| self.read_file(path).is_ok_and(|file| file.is_some()))
    }

    /// Whether the files of the store are of an older layout or format, or name other rows than `base`
    /// has (`storage::pages_stale`): the next commit writes every file. Ask once after the project was
    /// read and pass the answer to [`ProjectStore::changes`].
    fn pages_stale(&self, base: &Project) -> Result<bool, String> {
        let (index, structures) = (self.read_file(storage::INDEX)?, self.read_file("data/structures.json")?);
        Ok(storage::pages_stale(index.as_deref(), structures.as_deref(), base))
    }

    /// [`ProjectStore::commit`] with the counts. Files another program changed are counted
    /// in `foreign`, not an error: the rest of the changes is stored, the caller reads the
    /// project again.
    fn commit_counted(&mut self, changes: &Changeset) -> Result<Saved, String> {
        let result = self.commit(changes);
        counted(result, self.saved())
    }

    /// [`ProjectStore::save`] with the counts, as [`ProjectStore::commit_counted`].
    fn save_counted(&mut self, prj: &Project) -> Result<Saved, String> {
        let result = self.save(prj);
        counted(result, self.saved())
    }
}

fn counted(result: Result<Revision, String>, saved: Saved) -> Result<Saved, String> {
    match result {
        Ok(_) => Ok(saved),
        Err(_) if saved.foreign > 0 => Ok(saved),
        Err(e) => Err(e),
    }
}

/// The files of a store and the commits made.
#[derive(Default)]
struct Core {
    files: Files,
    revision: Revision,
    last: Saved,
}

impl Core {
    fn from_project(prj: &Project) -> Result<Core, String> {
        Ok(Core { files: storage::split(prj)?, ..Default::default() })
    }

    fn apply(&mut self, changes: &Changeset) -> Revision {
        // The empty group files of a kind that has no records left go with its order.
        let emptied = storage::groups_of_emptied_kinds(self.files.keys(), &changes.removed, &changes.records);
        for name in changes.removed.iter().chain(&emptied) {
            self.files.remove(name);
        }
        for set in [&changes.pages, &changes.records, &changes.files] {
            self.files.extend(set.iter().map(|(path, content)| (path.clone(), content.clone())));
        }
        self.revision += 1;
        self.last = Saved { changed: changes.removed.len() + emptied.len() + changes.pages.len() + changes.records.len() + changes.files.len(), foreign: 0 };
        self.revision
    }

    fn load(&self) -> Result<Loaded, String> {
        storage::join(&self.files).map(|(project, conversion)| Loaded { project, conversion, changed: Vec::new() })
    }

    fn read_page(&self, id: u64) -> Result<Option<Page>, String> {
        Ok(self.load()?.project.pages.into_iter().find(|pg| pg.id == id))
    }

    /// The hash of an embedded file and the changes that add it (none: the store has it).
    fn file_changes(&self, ext: &str, bytes: &[u8]) -> (String, Option<Changeset>) {
        let (hash, path) = storage::embedded_path(ext, bytes);
        if self.get_file(&hash).is_some() {
            return (hash, None);
        }
        let mut set = Changeset::default();
        set.files.insert(path, bytes.to_vec());
        (hash, Some(set))
    }

    fn read_file(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(path).cloned()
    }

    fn get_file(&self, hash: &str) -> Option<Vec<u8>> {
        let prefix = format!("files/{hash}.");
        self.files.range(prefix.clone()..).next().filter(|(path, _)| path.starts_with(&prefix)).map(|(_, content)| content.clone())
    }

    fn meta(&self) -> Meta {
        Meta { revision: self.revision, layout: storage::LAYOUT, files: self.files.len() }
    }
}

/// A store that lives in memory.
#[derive(Default)]
pub struct MemoryStore(Core);

impl MemoryStore {
    pub fn new(prj: &Project) -> Result<MemoryStore, String> {
        Core::from_project(prj).map(MemoryStore)
    }
}

/// A store backed by a split project folder: every commit makes the folder hold
/// the files of the store (`storage::folder::write` writes only what differs).
pub struct FolderStore {
    fs: Fs,
    index: PathBuf,
    core: Core,
}

impl FolderStore {
    /// Opens the project of an index file.
    pub fn open(index: &Path) -> Result<FolderStore, String> {
        FolderStore::open_in(&fsys::native(), index)
    }

    /// [`FolderStore::open`] on the file system `fs`.
    pub fn open_in(fs: &Fs, index: &Path) -> Result<FolderStore, String> {
        Ok(FolderStore { fs: fs.clone(), index: index.to_path_buf(), core: Core { files: folder::read_in(&**fs, index)?, ..Default::default() } })
    }

    /// Writes the project into the folder of the index file and opens it.
    pub fn create(index: &Path, prj: &Project) -> Result<FolderStore, String> {
        FolderStore::create_in(&fsys::native(), index, prj)
    }

    /// [`FolderStore::create`] on the file system `fs`.
    pub fn create_in(fs: &Fs, index: &Path, prj: &Project) -> Result<FolderStore, String> {
        let core = Core::from_project(prj)?;
        folder::write_in(&**fs, index, &core.files)?;
        Ok(FolderStore { fs: fs.clone(), index: index.to_path_buf(), core })
    }
}

impl ProjectStore for MemoryStore {
    fn load(&self) -> Result<Loaded, String> {
        self.0.load()
    }
    fn commit(&mut self, changes: &Changeset) -> Result<Revision, String> {
        Ok(self.0.apply(changes))
    }
    fn read_page(&self, id: u64) -> Result<Option<Page>, String> {
        self.0.read_page(id)
    }
    fn put_file(&mut self, ext: &str, bytes: &[u8]) -> Result<String, String> {
        let (hash, set) = self.0.file_changes(ext, bytes);
        if let Some(set) = set {
            self.0.apply(&set);
        }
        Ok(hash)
    }
    fn get_file(&self, hash: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.0.get_file(hash))
    }
    fn read_file(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.0.read_file(path))
    }
    fn meta(&self) -> Meta {
        self.0.meta()
    }
    fn saved(&self) -> Saved {
        self.0.last
    }
}

impl ProjectStore for FolderStore {
    fn load(&self) -> Result<Loaded, String> {
        self.core.load()
    }
    fn commit(&mut self, changes: &Changeset) -> Result<Revision, String> {
        // Write first: a failed write leaves the store as it was.
        let mut next = Core { files: self.core.files.clone(), revision: self.core.revision, last: Saved::default() };
        let revision = next.apply(changes);
        self.core.last = Saved::default();
        folder::write_in(&*self.fs, &self.index, &next.files).map_err(|e| tr_fmt!("The commit failed: {}", e))?;
        self.core = next;
        Ok(revision)
    }
    fn read_page(&self, id: u64) -> Result<Option<Page>, String> {
        self.core.read_page(id)
    }
    fn put_file(&mut self, ext: &str, bytes: &[u8]) -> Result<String, String> {
        let (hash, set) = self.core.file_changes(ext, bytes);
        if let Some(set) = set {
            self.commit(&set)?;
        }
        Ok(hash)
    }
    fn get_file(&self, hash: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.core.get_file(hash))
    }
    fn read_file(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.core.read_file(path))
    }
    fn meta(&self) -> Meta {
        self.core.meta()
    }
    fn saved(&self) -> Saved {
        self.core.last
    }
}

#[cfg(test)]
mod tests;
