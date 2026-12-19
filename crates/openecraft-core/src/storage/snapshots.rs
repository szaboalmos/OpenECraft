//! Snapshots of the revisions and baselines of a project folder (plan 3.19, PR 1). A snapshot
//! is a list of file hashes, `revisions/<snapshot>.json`: the path of each file of the project
//! it keeps (as [`super::split`] names them, `models/` beside them) and the BLAKE3 hash of the
//! file. The files are in `revisions/files/<h2>/<hash>.<ext>`, each written once: the first
//! snapshot stores every file, each later one only those that changed. The snapshot is named
//! by the hash of its list, so taking the same state twice costs nothing.
//!
//! In a folder the record of a revision (`data/revisions.json`) names the snapshots of its
//! pages and of its project instead of holding them ([`fold`]); reading fills them again
//! ([`fill`]). In memory nothing changes. A split project, an archive and the project server
//! keep the pages and projects in the records.
//!
//! A revision that keeps the whole project (a release or a checkpoint, #1178) names one
//! snapshot, of the project, while its pages are those of the project ([`pages_with_rows`]):
//! reading gives it the pages of that project. It names a snapshot of its pages beside it when
//! they differ (a page added by `revision::start_next`). Folders of layouts 16 to 18 kept the
//! baselines in `data/baselines/`; reading turns them into revisions
//! (`Project::take_baselines`) before the snapshots are filled.

use super::canonical::{written, Node};
use super::{stamps, Files};
use crate::model::compare::Stored;
use crate::properties::pages_with_rows;
use crate::model::revision::Snapshot;
use crate::model::{Page, Project};
use openecraft_i18n::tr_fmt;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};

/// The folder of the snapshots.
pub const DIR: &str = "revisions";
/// The folder of the files of the snapshots, by their hash.
const STORE: &str = "revisions/files";
const REVISIONS: &str = "data/revisions.json";
const SNAPSHOT: &str = "snapshot";
const PROJECT_SNAPSHOT: &str = "project_snapshot";

/// Path → BLAKE3 hash of the file.
type List = BTreeMap<String, String>;

/// The list of the snapshot `id`.
pub fn list_path(id: &str) -> String {
    format!("{DIR}/{id}.json")
}

/// Whether `name` (in a project folder) is the list of a snapshot, `revisions/<id>.json`.
pub fn is_list(name: &str) -> bool {
    name.strip_prefix(&format!("{DIR}/")).is_some_and(|rest| !rest.contains('/') && rest.ends_with(".json"))
}

/// Whether `id` can name a snapshot: a BLAKE3 hash in lowercase hex (a merge may bring in any text).
fn is_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The files of snapshots in the order to write them: each list after the files, so that a list
/// on disk names files that are there.
pub fn in_write_order(files: &Files) -> Vec<(&String, &Vec<u8>)> {
    let mut out: Vec<(&String, &Vec<u8>)> = files.iter().collect();
    out.sort_by_key(|(name, _)| is_list(name));
    out
}

/// Where the file `path` with the hash `hash` is kept: by its hash, with the extension of its name.
fn file_path(path: &str, hash: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').map(|(_, ext)| ext).filter(|ext| !ext.is_empty() && ext.bytes().all(|b| b.is_ascii_alphanumeric())).map(|ext| format!(".{}", ext.to_ascii_lowercase())).unwrap_or_default();
    format!("{STORE}/{}/{hash}{ext}", &hash[..2.min(hash.len())])
}

/// The snapshot of `files`: its ID and the files that keep it (its list and each file).
pub fn take(files: &Files) -> Result<(String, Files), String> {
    let list: List = files.iter().map(|(path, content)| (path.clone(), stamps::hash(content))).collect();
    let bytes = super::canonical(&list)?;
    let id = stamps::hash(&bytes);
    let mut out: Files = files.iter().map(|(path, content)| (file_path(path, &list[path]), content.clone())).collect();
    out.insert(list_path(&id), bytes);
    Ok((id, out))
}

/// The files of the snapshot `id` by their paths, each read by `read` (a path in the folder).
pub fn files(id: &str, read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Files, String> {
    let at = list_path(id);
    let bytes = read(&at).ok_or_else(|| super::missing_file(&at))?;
    let list: List = serde_json::from_slice(&bytes).map_err(|e| tr_fmt!("Not a valid project file: {}", format!("{at}: {e}")))?;
    let mut out = Files::new();
    for (path, hash) in list {
        if !is_id(&hash) || path.split('/').any(|part| part.is_empty() || part == "..") {
            return Err(tr_fmt!("Not a valid project file: {}", at));
        }
        let kept = file_path(&path, &hash);
        let content = read(&kept).filter(|content| stamps::hash(content) == hash).ok_or_else(|| super::missing_file(&kept))?;
        out.insert(path, content);
    }
    Ok(out)
}

/// The snapshots this process took or read, by the pages or project they keep: a save takes a
/// snapshot of a revision again only when its pages or project are others.
static PAGES: Mutex<Vec<(Weak<Vec<Page>>, String)>> = Mutex::new(Vec::new());
static PROJECTS: Mutex<Vec<(Weak<Project>, String)>> = Mutex::new(Vec::new());

fn known<T>(cache: &Mutex<Vec<(Weak<T>, String)>>, of: &Arc<T>) -> Option<String> {
    let mut cache = cache.lock().ok()?;
    cache.retain(|(weak, _)| weak.strong_count() > 0);
    cache.iter().find(|(weak, _)| weak.upgrade().is_some_and(|held| Arc::ptr_eq(&held, of))).map(|(_, id)| id.clone())
}

fn remember<T>(cache: &Mutex<Vec<(Weak<T>, String)>>, of: &Arc<T>, id: &str) {
    if let Ok(mut cache) = cache.lock() {
        cache.retain(|(weak, _)| weak.strong_count() > 0 && !weak.upgrade().is_some_and(|held| Arc::ptr_eq(&held, of)));
        cache.push((Arc::downgrade(of), id.to_string()));
    }
}

/// Pages of revisions and their projects found to agree ([`agree`]), while both live.
type Pair = (Weak<Vec<Page>>, Weak<Project>);
static PAIRED: Mutex<Vec<Pair>> = Mutex::new(Vec::new());

/// Whether the pages `r` are those of the project `b` ([`pages_with_rows`]).
fn agree(r: &Snapshot, b: &Stored) -> bool {
    let held = |pairs: &Vec<Pair>| pairs.iter().any(|(p, q)| p.upgrade().is_some_and(|p| Arc::ptr_eq(&p, &r.0)) && q.upgrade().is_some_and(|q| Arc::ptr_eq(&q, &b.0)));
    if PAIRED.lock().is_ok_and(|pairs| held(&pairs)) {
        return true;
    }
    let same = *pages_with_rows(&b.0) == **r.0;
    if same {
        pair(r, b);
    }
    same
}

fn pair(r: &Snapshot, b: &Stored) {
    if let Ok(mut pairs) = PAIRED.lock() {
        pairs.retain(|(p, q)| p.strong_count() > 0 && q.strong_count() > 0);
        pairs.push((Arc::downgrade(&r.0), Arc::downgrade(&b.0)));
    }
}

/// The project a revision's snapshot keeps: its pages.
fn pages_project(pages: &[Page]) -> Project {
    Project { pages: pages.to_vec(), ..Default::default() }
}

/// The ID of the snapshot of `project` (made by `make` when it is no known one, or its list is not
/// `present`), its files added to `out` when not `present`.
fn snapshot_of<T>(cache: &Mutex<Vec<(Weak<T>, String)>>, of: &Arc<T>, make: impl FnOnce() -> Project, beside: &dyn Fn() -> Files, present: &dyn Fn(&str) -> bool, out: &mut Files) -> Result<String, String> {
    // A list is written after its files: one that is there names files that are there.
    if let Some(id) = known(cache, of).filter(|id| present(&list_path(id)) || out.contains_key(&list_path(id))) {
        return Ok(id);
    }
    let mut files = super::split(&make())?;
    files.extend(beside());
    let (id, kept) = take(&files)?;
    out.extend(kept.into_iter().filter(|(path, _)| !present(path)));
    remember(cache, of, &id);
    Ok(id)
}

/// Puts the record `node` (a map) in the form of a folder: without pages and project, naming the
/// snapshots `pages` and `project`.
fn name_snapshots(node: &mut Node, pages: Option<String>, project: Option<String>) {
    if let Node::Map(fields) = node {
        fields.retain(|(key, _)| !["pages", "project", SNAPSHOT, PROJECT_SNAPSHOT].contains(&key.as_str()));
        fields.extend(pages.map(|id| (SNAPSHOT.into(), Node::Value(id.into()))));
        fields.extend(project.map(|id| (PROJECT_SNAPSHOT.into(), Node::Value(id.into()))));
    }
}

/// The files of a save of a project folder: `files` (the split of `prj`) with the records of the
/// revisions among them in the form of a folder, naming their snapshots; returns the files of the
/// snapshots that are not `present` yet. The files `beside` gives (`models/`) go into every
/// snapshot taken: a snapshot holds what the project needs.
pub fn fold(prj: &Project, files: &mut Files, beside: &dyn Fn() -> Files, present: &dyn Fn(&str) -> bool) -> Result<Files, String> {
    let mut out = Files::new();
    // Read once, and only for a snapshot that is taken.
    let read = std::cell::OnceCell::new();
    let beside = || read.get_or_init(beside).clone();
    let beside: &dyn Fn() -> Files = &beside;
    let Some(content) = files.get(REVISIONS) else { return Ok(out) };
    let mut node: Node = serde_json::from_slice(content).map_err(|e| e.to_string())?;
    if let Node::List(records) = &mut node {
        if records.len() == prj.revisions.len() {
            for (record, r) in records.iter_mut().zip(&prj.revisions) {
                // A record whose snapshot could not be read keeps naming it.
                let project = if !r.project.is_default() {
                    Some(snapshot_of(&PROJECTS, &r.project.0, || (*r.project.0).clone(), beside, present, &mut out)?)
                } else {
                    Some(r.project_snapshot.clone()).filter(|id| is_id(id))
                };
                let pages = if r.pages.is_empty() && is_id(&r.snapshot) {
                    Some(r.snapshot.clone())
                } else if project.is_some() && (r.pages.is_empty() || (!r.project.is_default() && agree(&r.pages, &r.project))) {
                    None
                } else {
                    Some(snapshot_of(&PAGES, &r.pages.0, || pages_project(&r.pages.0), beside, present, &mut out)?)
                };
                name_snapshots(record, pages, project);
            }
            files.insert(REVISIONS.into(), written(&node));
        }
    }
    Ok(out)
}

/// Fills the revisions of `prj` read from a project folder whose records name their snapshots:
/// each snapshot is read from the files `read` gives (paths in the folder) by `open`
/// (`store::layout::read_files`). A revision keeps the project of its project snapshot and the
/// pages of its snapshot, the pages of its project without one. A record whose snapshot is
/// missing or damaged keeps what it holds and names the snapshot still, so that a save keeps the
/// name (the file check names a missing list).
pub fn fill(prj: &mut Project, read: &dyn Fn(&str) -> Option<Vec<u8>>, open: &dyn Fn(&Files) -> Result<Project, String>) {
    let mut read_ids: BTreeMap<String, Arc<Project>> = BTreeMap::new();
    let mut project = |id: &str| -> Option<Arc<Project>> {
        if let Some(found) = read_ids.get(id) {
            return Some(found.clone());
        }
        let kept = Some(id).filter(|id| is_id(id)).and_then(|id| files(id, read).ok())?;
        let opened = Arc::new(open(&kept).ok()?);
        read_ids.insert(id.to_string(), opened.clone());
        Some(opened)
    };
    for r in prj.revisions.iter_mut() {
        if !r.project_snapshot.is_empty() && r.project.is_default() {
            if let Some(kept) = project(&r.project_snapshot) {
                r.project = Stored(kept);
                remember(&PROJECTS, &r.project.0, &r.project_snapshot);
                if r.snapshot.is_empty() && r.pages.is_empty() {
                    r.pages = Snapshot(Arc::new(pages_with_rows(&r.project.0).into_owned()));
                    pair(&r.pages, &r.project);
                }
            }
        }
        if !r.snapshot.is_empty() && r.pages.0.is_empty() {
            if let Some(kept) = project(&r.snapshot) {
                // Taken of pages with their rows as values (`properties::pages_with_rows`), or of the
                // whole project at release, whose pages read with their rows: read back alike.
                r.pages = Snapshot(Arc::new(pages_with_rows(&kept).into_owned()));
                remember(&PAGES, &r.pages.0, &r.snapshot);
            }
        }
    }
}

#[cfg(test)]
mod tests;
