//! Client numbers of working copies (ADR 0001, roadmap 3.28). Copies of a project folder
//! under version control are edited apart and merged later, with no server to hand out
//! client numbers. Each computer takes a number of its own for the project, at random
//! among the unused ones of 1 to [`MAX_NUMBER`], and registers it in the client table
//! (`data/clients/<n>.json`) with an ID made from its computer ID (a random ID it made
//! once) and the project, so that the projects of one computer cannot be linked by it; a
//! reclone on the same computer finds the number there again. Client 0 is the project
//! from before client numbers, a single project file and the project server: a working
//! copy never takes it.
//!
//! The counter of a client starts at 0 and goes on from a record the computer keeps
//! outside git, in its local data folder ([`Computer`], by project and client number), so
//! that no id is given twice, also after a branch switch or a reclone that lost
//! objects never pushed. The record is written before the files that hold new ids; when
//! it cannot be written, neither are they. A run whose record cannot be kept at all (no
//! data folder, a browser without storage) takes an unused number for itself and
//! registers none.
//!
//! The record also keeps the folders each project folder was opened at, by project ID,
//! so that a folder copied by hand is recognised: a copy holds the ID of its original,
//! which is still where it was ([`Computer::place`]). The folder opened first counts as
//! the original. A folder in a git work tree is never told: it cannot be told from a
//! clone, which goes on as the same project, as the client numbers above expect.
//!
//! Two copies that took the same number before either pushed clash: a pull or merge
//! brings in the client file of that number with another computer, or objects of it this
//! copy does not have. Before the merge the local copy takes a new number and renumbers
//! the objects the merge base does not have, with every reference to them
//! ([`Project::resolve_clash`], [`resolve_here`]); what was pushed keeps its id.
//! shortcut: copies on one computer share its number; two edited at the same time each go on from the counter read when they were opened and can give the same ids, a number per open session is left to a later pull request of 3.28

use crate::fsys::{FileSystem, Native};
use crate::model::options::Item;
use crate::model::{ConnDef, Page, Project};
use crate::objectid::{Client, Clients};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Mutex;

/// Name of the record file in the local data folder of the apps.
pub const FILE: &str = "computer.json";

/// The highest client number a working copy takes: an id (`client × 2^47 + counter`)
/// stays below 2^53, a number JSON readers such as JavaScript keep exactly.
pub const MAX_NUMBER: u16 = 63;

/// The key of the projects without an ID of their own (split projects, folders whose
/// manifest has none): `store::layout::project_key` gives it to all of them.
pub const SHARED: &str = "*";

/// The name of the client of a working copy in the client table.
pub const NAME: &str = "working copy";

/// What a computer keeps of the working copies it edits, outside git.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Computer {
    /// A random ID made once: not a hardware or system ID.
    pub id: String,
    /// The next counter of each client number by project (`store::layout::project_key`).
    pub counters: BTreeMap<String, BTreeMap<u16, u64>>,
    /// The manifests each project folder was opened at by project ID (canonical paths,
    /// the first opened first), for [`Computer::place`]. The record on disk is the one
    /// that counts: a program adds the places it recorded (`added`) and takes out those
    /// it forgot (`forgotten`), a counter it keeps changes none.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub folders: BTreeMap<String, Vec<String>>,
    /// The client numbers each project gave up when a clash was resolved
    /// ([`Installed::retire`]): a program that still creates objects as one of them
    /// stops writing ([`Installed::keep`]) and none takes it again.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub retired: BTreeMap<String, BTreeSet<u16>>,
    /// The ID and the last sequence number of the revision lines of each working copy
    /// (`store::history`, roadmap 3.13) by project ID, then canonical folder path: a
    /// reclone at the same place finds them again, two folders never share one.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub copies: BTreeMap<String, BTreeMap<String, CopyRecord>>,
    /// The places [`Computer::place`] and [`Computer::accept`] recorded since the record
    /// was last written.
    #[serde(skip)]
    pub added: BTreeMap<String, Vec<String>>,
    /// The places [`Computer::place`] forgot since the record was last written.
    #[serde(skip)]
    pub forgotten: BTreeMap<String, Vec<String>>,
}

/// What the record keeps of the revision lines of a working copy ([`Computer::copies`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CopyRecord {
    /// A random name of 8 hex digits.
    pub id: String,
    /// The sequence number of the last line written.
    pub seq: u64,
}

/// What a recorded place of a project holds now ([`Computer::place`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// Its manifest has the project ID.
    Project,
    /// It is gone (its manifest is not there while its drive or share is) or holds
    /// another project.
    Gone,
    /// It cannot be told (a drive not mounted, a server offline, a file locked or
    /// damaged): it is kept.
    Unknown,
}

/// What opening a project folder tells of its place ([`Computer::place`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Nothing to tell: the place it was opened at before, its first on this computer,
    /// a clone in git or no project folder.
    Known,
    /// The folder moved: none of its earlier places holds the project any more.
    Moved,
    /// Another folder with the same project ID is still there (its manifest): this one
    /// is a copy made by hand.
    Copy { of: String },
}

impl Computer {
    /// A computer with a new random ID.
    pub fn new(mut random: impl FnMut() -> u64) -> Computer {
        Computer { id: format!("{:016x}{:016x}", random(), random()), ..Default::default() }
    }

    /// The record as written by [`Computer::to_json`]; none without an ID (no record,
    /// a damaged one).
    pub fn parse(bytes: Option<&[u8]>) -> Option<Computer> {
        bytes.and_then(|b| serde_json::from_slice::<Computer>(b).ok()).filter(|c| !c.id.is_empty())
    }

    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec_pretty(self).unwrap_or_default()
    }

    /// What to write for this record over `stored` (the record as the editor and the
    /// command line, which share it, left it): the larger counters of both and the
    /// places of both, without those forgotten here.
    pub fn merged(&self, stored: Option<&[u8]>) -> Vec<u8> {
        let mut all = self.clone();
        if let Some(stored) = Computer::parse(stored).filter(|c| c.id == self.id) {
            all.merge(&stored);
        }
        all.to_json()
    }

    /// Where the computer starts to look for a client number in `project`: from its ID
    /// in the project ([`Computer::id_in`]), as the browser has no random source of std.
    /// Each project starts elsewhere, so that two computers that meet in one project do
    /// not meet in every other one too.
    pub fn seed(&self, project: &str) -> u64 {
        seed_of(&self.id_in(project))
    }

    /// The ID this computer registers its number with in `project`: made from its own ID
    /// and the project, so that projects and archives of one computer do not share it.
    pub fn id_in(&self, project: &str) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(format!("{}\n{project}", self.id)).iter().take(16).map(|b| format!("{b:02x}")).collect()
    }

    /// Whether `project` gave up the client number `client` ([`Computer::retired`]).
    pub fn is_retired(&self, project: &str, client: u16) -> bool {
        self.retired.get(project).is_some_and(|r| r.contains(&client))
    }

    /// The counter `client` of `project` goes on from (0: none kept).
    pub fn next(&self, project: &str, client: u16) -> u64 {
        self.counters.get(project).and_then(|c| c.get(&client)).copied().unwrap_or(0)
    }

    /// Keeps `next` as the counter of `client` of `project` if it is larger than the one
    /// kept; returns whether it was.
    pub fn keep(&mut self, project: &str, client: u16, next: u64) -> bool {
        if project.is_empty() || next <= self.next(project, client) {
            return false;
        }
        self.counters.entry(project.into()).or_default().insert(client, next);
        true
    }

    /// The working copy of `project` at the canonical folder path `folder` ([`Computer::copies`]).
    pub fn copy(&self, project: &str, folder: &str) -> Option<&CopyRecord> {
        self.copies.get(project).and_then(|f| f.get(folder))
    }

    /// Keeps `copy` as the working copy of `project` at `folder`: the first ID kept for a
    /// place stays (another program of the computer may have drawn one first), its larger
    /// sequence number wins. Returns whether the record changed.
    pub fn keep_copy(&mut self, project: &str, folder: &str, copy: &CopyRecord) -> bool {
        if project.is_empty() || copy.id.is_empty() {
            return false;
        }
        let folders = self.copies.entry(project.into()).or_default();
        match folders.get_mut(folder) {
            None => {
                folders.insert(folder.into(), copy.clone());
                true
            }
            Some(kept) if kept.id == copy.id && copy.seq > kept.seq => {
                kept.seq = copy.seq;
                true
            }
            Some(_) => false,
        }
    }

    /// Takes the larger counters of `other` (the record as another program on this
    /// computer left it) and its places, with the places this record added or forgot
    /// since it was last written.
    pub fn merge(&mut self, other: &Computer) {
        for (project, counters) in &other.counters {
            for (client, next) in counters {
                self.keep(project, *client, *next);
            }
        }
        for (project, numbers) in &other.retired {
            self.retired.entry(project.clone()).or_default().extend(numbers);
        }
        for (project, folders) in &other.copies {
            for (folder, copy) in folders {
                self.keep_copy(project, folder, copy);
            }
        }
        self.folders = other.folders.clone();
        for (id, places) in &self.added {
            let known = self.folders.entry(id.clone()).or_default();
            for place in places {
                if !known.contains(place) {
                    known.push(place.clone());
                }
            }
        }
        for (id, places) in &self.forgotten {
            if let Some(known) = self.folders.get_mut(id) {
                known.retain(|p| !places.contains(p));
            }
        }
        self.folders.retain(|_, known| !known.is_empty());
    }

    /// Records the project folder with the ID `id` as opened at `at` (its manifest) and
    /// tells what that place is. `held` tells what a recorded place holds now, `same`
    /// whether a recorded place is the folder at `at` under another spelling.
    /// - A place that is gone (`Held::Gone`) is forgotten, and `at` is where the project
    ///   moved, also beside a copy that was kept.
    /// - Otherwise `at` is a copy when another place still holds the project, unless it
    ///   is that place under another spelling (recorded beside it) or a `clone` in git,
    ///   which goes on as the same project. A copy is not recorded, so that it is told
    ///   again until it gets an ID of its own or is kept ([`Computer::accept`]).
    /// - A place that cannot be told (`Held::Unknown`) is kept; when no other place says
    ///   more, `at` is not recorded either, so that it is told once the place is back.
    pub fn place(&mut self, id: &str, at: &str, clone: bool, held: impl Fn(&str) -> Held, same: impl Fn(&str) -> bool) -> Place {
        if id.is_empty() {
            return Place::Known;
        }
        let known = self.folders.get(id).cloned().unwrap_or_default();
        if known.iter().any(|p| p == at) {
            return Place::Known;
        }
        let (mut holding, mut gone, mut unknown) = (Vec::new(), Vec::new(), false);
        for p in known {
            match held(&p) {
                Held::Project => holding.push(p),
                Held::Gone => gone.push(p),
                Held::Unknown => unknown = true,
            }
        }
        for p in &gone {
            self.forget(id, p);
        }
        let place = if clone {
            Place::Known
        } else if !gone.is_empty() {
            Place::Moved
        } else if holding.iter().any(|p| same(p)) {
            Place::Known
        } else if let Some(of) = holding.into_iter().next() {
            return Place::Copy { of };
        } else if unknown {
            return Place::Known;
        } else {
            Place::Known
        };
        self.accept(id, at);
        place
    }

    /// Keeps the copy at `at` as a place of the project `id`: it is no longer told.
    pub fn accept(&mut self, id: &str, at: &str) {
        if id.is_empty() {
            return;
        }
        if let Some(gone) = self.forgotten.get_mut(id) {
            gone.retain(|p| p != at);
        }
        for list in [self.folders.entry(id.into()).or_default(), self.added.entry(id.into()).or_default()] {
            if !list.iter().any(|p| p == at) {
                list.push(at.into());
            }
        }
    }

    fn forget(&mut self, id: &str, at: &str) {
        for list in [self.folders.get_mut(id), self.added.get_mut(id)].into_iter().flatten() {
            list.retain(|p| p != at);
        }
        let gone = self.forgotten.entry(id.into()).or_default();
        if !gone.iter().any(|p| p == at) {
            gone.push(at.into());
        }
    }

    /// The record in the file `path`, made with a new ID and written there if there is
    /// none yet. A damaged record is kept beside (`.damaged`) and replaced; a file that
    /// cannot be read is an error and stays as it is.
    pub fn load(path: &Path) -> Result<Computer, String> {
        let _lock = lock(path)?;
        match Native.read(path) {
            Ok(bytes) => match Computer::parse(Some(&bytes)) {
                Some(computer) => {
                    make_private(path);
                    return Ok(computer);
                }
                None => {
                    let _ = Native.rename(path, &path.with_extension("json.damaged"));
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(openecraft_i18n::tr_fmt!("Cannot read {}: {}", path.display(), openecraft_i18n::io_error(&e))),
        }
        let computer = Computer::new(random);
        computer.write(path)?;
        Ok(computer)
    }

    /// Writes the record to `path` with the larger counters of what the file holds now
    /// (the editor and the command line share it).
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let _lock = lock(path)?;
        self.write(path)
    }

    /// [`Computer::save`] with the lock taken.
    fn write(&self, path: &Path) -> Result<(), String> {
        let stored = match Native.read(path) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(openecraft_i18n::tr_fmt!("Cannot read {}: {}", path.display(), openecraft_i18n::io_error(&e))),
        };
        let content = self.merged(stored.as_deref());
        // A temporary file of its own: another process writing at the same time has another (no
        // process id, which the browser lacks).
        let tmp = path.with_extension(format!("json.{:016x}.tmp", Native.nonce()));
        write_private(&tmp, &content).and_then(|()| Native.rename(&tmp, path)).map_err(|e| cannot_write(path, &e))
    }
}

/// Writes the file `path` readable by the user alone on Unix: the ID of the record keys what
/// the apps keep beside a project for this user ([`Installed::secret`]).
#[cfg(unix)]
fn write_private(path: &Path, content: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let _ = std::fs::remove_file(path);
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?.write_all(content)
}

#[cfg(not(unix))]
fn write_private(path: &Path, content: &[u8]) -> std::io::Result<()> {
    Native.write(path, content)
}

/// Makes the record at `path` readable by the user alone on Unix when an older version wrote
/// it readable by others; best effort.
#[cfg(unix)]
fn make_private(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.permissions().mode() & 0o077 != 0 {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(meta.permissions().mode() & !0o077));
        }
    }
}

#[cfg(not(unix))]
fn make_private(_path: &Path) {}

/// [`Computer::seed`] of the ID a computer has in a project.
fn seed_of(own: &str) -> u64 {
    own.get(..16).and_then(|h| u64::from_str_radix(h, 16).ok()).unwrap_or_default()
}

fn cannot_write(path: &Path, e: &std::io::Error) -> String {
    openecraft_i18n::tr_fmt!("Cannot write {}: {}", path.display(), openecraft_i18n::io_error(e))
}

/// Holds the lock of the record at `path` while it lives: the programs of a computer
/// read, merge and write it one after the other.
fn lock(path: &Path) -> Result<Box<dyn Send>, String> {
    let file = path.with_extension("json.lock");
    if let Some(dir) = path.parent() {
        Native.create_dir_all(dir).map_err(|e| cannot_write(&file, &e))?;
    }
    Native.hold(&file).map_err(|e| cannot_write(&file, &e))
}

/// A random number (the seed of the hash maps of this process, which differs from map
/// to map).
pub fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new().build_hasher().finish()
}

/// The client number of `computer` (its ID in the project, [`Computer::id_in`]) in
/// `clients`: the one registered to it, otherwise the first unused number of 1 to
/// [`MAX_NUMBER`] from `random` on (and none when all are taken).
pub fn choose(clients: &Clients, computer: &str, random: u64) -> Option<u16> {
    choose_without(clients, computer, &BTreeSet::new(), random)
}

/// [`choose`] without the numbers `retired` (given up in a clash): a number of the
/// computer that is one of them is not taken again.
pub fn choose_without(clients: &Clients, computer: &str, retired: &BTreeSet<u16>, random: u64) -> Option<u16> {
    if let Some(own) = clients.0.iter().find(|c| !computer.is_empty() && c.computer == computer && !retired.contains(&c.number)) {
        return Some(own.number);
    }
    let start = (random % u64::from(MAX_NUMBER)) as u16 + 1;
    (start..=MAX_NUMBER).chain(1..start).find(|n| clients.get(*n).is_none() && !retired.contains(n))
}

/// What makes a project a working copy: its client number, the client table with its
/// registration and the counter it goes on from ([`Project::working_copy`]).
#[derive(Clone, Debug)]
pub struct WorkingCopy {
    client: u16,
    clients: Clients,
    floor: u64,
}

impl Project {
    /// Makes this project a working copy of `project` on `computer`: it creates its
    /// objects as the computer's client number (registered in the client table when it
    /// is new) and goes on from the counter the computer kept. A subproject keeps to the
    /// ids reserved for it. Returns whether the number was registered just now.
    pub fn work_as(&mut self, computer: &Computer, project: &str, random: u64) -> bool {
        if self.subprojects.parent.is_some() || computer.id.is_empty() {
            return false;
        }
        let own = computer.id_in(project);
        let retired = computer.retired.get(project).cloned().unwrap_or_default();
        let Some(number) = choose_without(&self.clients, &own, &retired, random) else { return false };
        let new = self.clients.get(number).is_none();
        if new {
            self.clients.add(Client { number, name: NAME.into(), computer: own });
        }
        self.count_as(number, computer.next(project, number));
        new
    }

    /// Like [`Project::work_as`] for a run whose record cannot be kept: an unused number
    /// for this run alone, registered nowhere, so that runs that keep nothing do not
    /// fill the client table.
    pub fn work_for_run(&mut self, computer: &Computer, project: &str, random: u64) {
        if self.subprojects.parent.is_some() {
            return;
        }
        if let Some(number) = choose(&self.clients, "", random) {
            self.count_as(number, computer.next(project, number));
        }
    }

    fn count_as(&mut self, number: u16, next: u64) {
        if self.client != number {
            self.use_client(number);
        }
        self.id_floor.0 = self.id_floor.0.max(next);
    }

    /// Keeps the counter of this working copy in `computer`; returns whether it changed.
    pub fn keep_counter(&self, computer: &mut Computer, project: &str) -> bool {
        self.client != 0 && computer.keep(project, self.client, self.next_id.max(self.id_floor.0))
    }

    /// This project as it starts a project folder of its own (Save as, a copy into a new
    /// folder): client 0 with the counter of its client-0 ids, as a new project, so that
    /// neither the client number nor the counter of the working copy it was goes on
    /// under the new project ID.
    pub fn as_new_project(&self) -> std::borrow::Cow<'_, Project> {
        if self.client == 0 {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut prj = self.clone();
        prj.use_client(0);
        std::borrow::Cow::Owned(prj)
    }

    /// The working copy this project is, for [`Project::go_on_as`].
    pub fn working_copy(&self) -> WorkingCopy {
        WorkingCopy { client: self.client, clients: self.clients.clone(), floor: self.next_id.max(self.id_floor.0) }
    }

    /// Goes on as the working copy `copy` (a command replaced the whole project, the undo
    /// steps of a project that just became one): its client number, the numbers it knew
    /// taken (a number taken is never given back) and after the ids it gave.
    pub fn go_on_as(&mut self, copy: &WorkingCopy) {
        for c in &copy.clients.0 {
            if self.clients.get(c.number).is_none() {
                self.clients.add(c.clone());
            }
        }
        if self.client != copy.client {
            self.use_client(copy.client);
        }
        self.id_floor.0 = self.id_floor.0.max(copy.floor);
    }
}

/// The client numbers of this working copy (`ours`, on the computer whose ID in the project
/// is `own`, [`Computer::id_in`]) that the other side of a pull or merge (`theirs`) clashes
/// with: its own number and every number registered to the computer (an undone resolve
/// leaves the one given up registered). A number clashes when the other side registers it
/// to someone else, or, not registering it at all, holds objects of it that this copy does
/// not have.
fn clash(ours: &Project, ours_ids: &BTreeSet<u64>, theirs: &Project, theirs_ids: &BTreeSet<u64>, own: &str) -> Vec<u16> {
    if ours.subprojects.parent.is_some() {
        return Vec::new();
    }
    let mut numbers: BTreeSet<u16> = ours.clients.0.iter().filter(|c| !own.is_empty() && c.computer == own).map(|c| c.number).collect();
    numbers.insert(ours.client);
    numbers.remove(&0);
    numbers
        .into_iter()
        .filter(|n| match theirs.clients.get(*n) {
            Some(c) => own.is_empty() || c.computer != own,
            None => theirs_ids.iter().any(|id| crate::objectid::client_of(*id) == *n && !ours_ids.contains(id)),
        })
        .collect()
}

/// What [`Project::resolve_clash`] did: the client numbers given up, the one taken, the
/// objects renumbered (old id to new id) and the custom properties renumbered (old
/// property id to new one).
#[derive(Clone, Debug, PartialEq)]
pub struct Renumbered {
    pub from: Vec<u16>,
    pub to: u16,
    pub ids: BTreeMap<u64, u64>,
    pub props: BTreeMap<u32, u32>,
}

/// The lowest id of a client other than 0.
const FIRST_ID: u64 = 1 << crate::objectid::CLIENT_SHIFT;

/// The ids of the objects of a project of clients other than 0, taken from where the model
/// keeps them: the objects it lists ([`Project::object_ids`]) and every `id` field of its
/// JSON (`json`, the project's own file form), so that an object the list misses is found
/// too. Texts, property values and other numbers are never taken for ids.
fn object_ids_in(prj: &Project, json: &serde_json::Value) -> BTreeSet<u64> {
    fn walk(v: &serde_json::Value, found: &mut BTreeSet<u64>) {
        use serde_json::Value;
        match v {
            Value::Array(list) => list.iter().for_each(|x| walk(x, found)),
            Value::Object(fields) => {
                for (key, x) in fields {
                    match x {
                        Value::Number(n) if key == "id" => found.extend(n.as_u64()),
                        _ if VALUE_FIELDS.contains(&key.as_str()) => {}
                        _ => walk(x, found),
                    }
                }
            }
            _ => {}
        }
    }
    let mut found: BTreeSet<u64> = prj.object_ids().into_iter().collect();
    walk(json, &mut found);
    found.retain(|id| *id >= FIRST_ID);
    found
}

/// The project of one side of a pull or merge, given as its JSON, and the ids it holds.
fn read_side(json: &serde_json::Value) -> Result<(Project, BTreeSet<u64>), String> {
    let prj = Project::from_json(&json.to_string())?;
    let ids = object_ids_in(&prj, json);
    Ok((prj, ids))
}

/// The custom property ids of the client number `client` ([`crate::properties::PropId`]).
fn prop_range(client: u16) -> std::ops::Range<u32> {
    ((u32::from(client) + 1) << 16)..((u32::from(client) + 2) << 16)
}

/// The property ids a project defines or has values of.
fn prop_ids(prj: &Project) -> BTreeSet<u32> {
    prj.property_db.properties.iter().map(|d| d.id.0).chain(prj.property_rows.props().into_iter().map(|p| p.0)).collect()
}

/// The fields of a property value ([`crate::model::prop_rows`]): what they hold is the
/// user's, never an id.
const VALUE_FIELDS: [&str; 7] = ["text", "int", "real", "bool", "date", "datetime", "quantity"];

/// The maps of a project file keyed by the id of an object.
const ID_KEYED: [&str; 1] = ["page_links"];

/// The end of the keys of the export baseline that hold the id of a page as text
/// (`integration::baseline`, written by `openecraft-integration`).
const BASELINE_PAGE_ID: &str = "|page_id";

/// Replaces the ids of `map` in the JSON of a project: the whole numbers that hold one
/// (fields and references, which the model writes as numbers) and the keys of the maps
/// keyed by id ([`ID_KEYED`], `keyed`). Texts and property values stay as they are.
fn renumber_json(v: &mut serde_json::Value, map: &BTreeMap<u64, u64>, keyed: bool) {
    use serde_json::Value;
    match v {
        Value::Number(n) => {
            if let Some(new) = n.as_u64().and_then(|id| map.get(&id)) {
                *v = Value::from(*new);
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|x| renumber_json(x, map, false)),
        Value::Object(fields) => {
            let old = std::mem::take(fields);
            for (key, mut x) in old {
                if !VALUE_FIELDS.contains(&key.as_str()) {
                    renumber_json(&mut x, map, ID_KEYED.contains(&key.as_str()));
                }
                let key = match key.parse::<u64>().ok().filter(|_| keyed).and_then(|id| map.get(&id)) {
                    Some(new) => new.to_string(),
                    None => key,
                };
                fields.insert(key, x);
            }
        }
        _ => {}
    }
}

/// Replaces the custom property ids of `map` in the JSON of a project where the model keeps
/// them: the definitions (`property_db.properties[].id`), the names bound in their formats
/// (`format.bindings[].id`) and the value rows (`property_rows[].prop`).
fn renumber_props(json: &mut serde_json::Value, map: &BTreeMap<u32, u32>) {
    use serde_json::Value;
    let swap = |v: Option<&mut Value>| {
        if let Some(v) = v {
            if let Some(new) = v.as_u64().and_then(|p| u32::try_from(p).ok()).and_then(|p| map.get(&p)) {
                *v = Value::from(*new);
            }
        }
    };
    if let Some(defs) = json.pointer_mut("/property_db/properties").and_then(Value::as_array_mut) {
        for d in defs {
            swap(d.get_mut("id"));
            if let Some(bindings) = d.pointer_mut("/format/bindings").and_then(Value::as_array_mut) {
                bindings.iter_mut().for_each(|b| swap(b.get_mut("id")));
            }
        }
    }
    if let Some(rows) = json.get_mut("property_rows").and_then(Value::as_array_mut) {
        rows.iter_mut().for_each(|r| swap(r.get_mut("prop")));
    }
}

/// Replaces the ids of `map` where the project keeps one as text: the page ids of the export
/// baseline ([`BASELINE_PAGE_ID`]), the objects a check message accepted was about (the
/// last part of `Issue::finding_key`, `code:hash:items`) and the symbols a pre-planned definition
/// point connects ([`ConnDef::planned`]).
fn renumber_texts(prj: &mut Project, map: &BTreeMap<u64, u64>) {
    // The protections are keyed by id (roadmap 2.36).
    for m in [&mut prj.protection.objects, &mut prj.protection.devices] {
        *m = std::mem::take(m).into_iter().map(|(id, s)| (map.get(&id).copied().unwrap_or(id), s)).collect();
    }
    let new = |text: &str| text.parse::<u64>().ok().and_then(|id| map.get(&id)).map(u64::to_string);
    for values in prj.integration.baseline.values_mut() {
        for (_, value) in values.iter_mut().filter(|(k, _)| k.ends_with(BASELINE_PAGE_ID)) {
            if let Some(id) = new(value) {
                *value = id;
            }
        }
    }
    for accepted in &mut prj.check_settings.accepted {
        accepted.id = crate::issue::renumber_key(&accepted.id, |id| map.get(&id).copied());
    }
    let plan = |c: &mut ConnDef| [&mut c.from, &mut c.to].into_iter().flatten().for_each(|end| end.0 = map.get(&end.0).copied().unwrap_or(end.0));
    let plans = |pages: &[Page]| pages.iter().any(|pg| pg.conn_defs.iter().any(|c| c.from.is_some()));
    let in_pages = |pages: &mut [Page]| pages.iter_mut().flat_map(|pg| &mut pg.conn_defs).for_each(plan);
    in_pages(&mut prj.pages);
    for parked in prj.model_options.options.iter_mut().flat_map(|o| &mut o.parked) {
        match &mut parked.item {
            Item::Page(pg) => pg.conn_defs.iter_mut().for_each(plan),
            Item::ConnDef(c) => plan(c),
            _ => {}
        }
    }
    for r in prj.revisions.iter_mut().filter(|r| plans(&r.pages.0)) {
        in_pages(std::sync::Arc::make_mut(&mut r.pages.0).as_mut_slice());
    }
    for r in prj.revisions.iter_mut().filter(|r| plans(&r.project.0.pages)) {
        in_pages(&mut std::sync::Arc::make_mut(&mut r.project.0).pages);
    }
}

impl Project {
    /// Resolves a clash of this working copy with `theirs`, the other side of a pull or
    /// merge, before the merge: the copy goes on as a number of the computer (whose ID in
    /// the project is `own`) that does not clash (the one the other side registers to it,
    /// one it registered here, otherwise one that neither side uses), and its objects and
    /// custom properties of the clashing numbers that `base` (the common ancestor; none:
    /// nothing is shared) does not have get ids of that number, with every reference to
    /// them; the clashing numbers are no longer registered to it. `counters` are the
    /// counters the computer kept for the project by client number, `retired` the numbers
    /// it gave up in it ([`Installed::retire`]): never taken again. Both sides are given
    /// as their JSON, read once. `Ok(None)`: there is no clash; an error names why a clash
    /// cannot be resolved.
    pub fn resolve_clash(&mut self, theirs: &serde_json::Value, base: Option<&serde_json::Value>, own: &str, counters: &BTreeMap<u16, u64>, retired: &BTreeSet<u16>) -> Result<Option<Renumbered>, String> {
        use crate::objectid::{client_of, given_counter, make};
        use openecraft_i18n::{tr, tr_fmt};
        if own.is_empty() {
            return Err(tr("This computer has no ID in the project").into());
        }
        let (theirs, theirs_ids) = read_side(theirs)?;
        let registered = |clients: &Clients| clients.0.iter().any(|c| c.computer == own);
        if self.clients.get(self.client).is_some_and(|c| !c.computer.is_empty()) && !registered(&self.clients) && !registered(&theirs.clients) {
            return Err(tr("This computer is registered in the client table of neither side").into());
        }
        let mut json: serde_json::Value = serde_json::from_str(&self.to_json()).map_err(|e| e.to_string())?;
        let ours_ids = object_ids_in(self, &json);
        let from = clash(self, &ours_ids, &theirs, &theirs_ids, own);
        if from.is_empty() {
            // The clash of two other computers (the merge driver names it): resolved in a copy of one of them.
            for c in self.clients.0.iter().filter(|c| !c.computer.is_empty()) {
                if let Some(other) = theirs.clients.get(c.number).filter(|t| !t.computer.is_empty() && t.computer != c.computer) {
                    return Err(tr_fmt!("Client number {} is registered to the computer {} on this side and to the computer {} on the other: a copy of one of those two branches has to run resolve_client_clash before the merge", c.number, c.computer, other.computer));
                }
            }
            return Ok(None);
        }
        let (ours_props, theirs_props) = (prop_ids(self), prop_ids(&theirs));
        let free = |n: &u16| !from.contains(n) && !retired.contains(n);
        let mine = self.clients.0.iter().filter(|c| c.computer == own && free(&c.number)).map(|c| c.number).min();
        let registered = theirs.clients.0.iter().find(|c| c.computer == own && free(&c.number)).map(|c| c.number);
        let to = match registered.or(mine) {
            Some(to) => to,
            None => {
                let mut taken = self.clients.clone();
                for c in &theirs.clients.0 {
                    taken.add(c.clone());
                }
                for number in retired {
                    if taken.get(*number).is_none() {
                        taken.add(Client { number: *number, ..Default::default() });
                    }
                }
                let props = ours_props.iter().chain(&theirs_props).filter(|p| **p >= 1 << 16).map(|p| ((p >> 16) - 1) as u16);
                for number in ours_ids.iter().chain(&theirs_ids).map(|id| client_of(*id)).chain(props) {
                    if taken.get(number).is_none() {
                        taken.add(Client { number, ..Default::default() });
                    }
                }
                choose(&taken, "", seed_of(own).rotate_left(17)).ok_or_else(|| tr("No client number is left for this working copy"))?
            }
        };
        let (pushed, pushed_props) = match base {
            Some(base) => {
                let (base, ids) = read_side(base)?;
                (ids, prop_ids(&base))
            }
            None => Default::default(),
        };
        let used = ours_ids.iter().chain(&theirs_ids).filter(|id| client_of(**id) == to).filter_map(|id| Some(given_counter(*id)? + 1)).max();
        let start = counters.get(&to).copied().unwrap_or(0).max(used.unwrap_or(0));
        let ids: BTreeMap<u64, u64> = ours_ids.iter().filter(|id| from.contains(&client_of(**id)) && !pushed.contains(id)).zip(start..).map(|(old, counter)| (*old, make(to, counter))).collect();
        let range = prop_range(to);
        let first = ours_props.iter().chain(&theirs_props).filter(|p| range.contains(p)).max().map_or(range.start, |p| p + 1);
        let moved = ours_props.iter().filter(|p| from.iter().any(|n| prop_range(*n).contains(p)) && !pushed_props.contains(p));
        let props: BTreeMap<u32, u32> = moved.zip(first..range.end).map(|(old, new)| (*old, new)).collect();
        // The file of a subproject taken out keeps the old ids: inserted later it would bring them back.
        for child in self.subprojects.children.iter().filter(|c| c.out) {
            let first = (child.first_id >= FIRST_ID).then(|| client_of(child.first_id));
            if child.pages.iter().any(|p| ids.contains_key(p)) || first.is_some_and(|n| from.contains(&n)) {
                return Err(tr_fmt!("Subproject {} is taken out with ids of the clashing client number: insert it first, then resolve the clash", child.name));
            }
        }
        renumber_json(&mut json, &ids, false);
        renumber_props(&mut json, &props);
        let mut prj = Project::from_json(&json.to_string())?;
        renumber_texts(&mut prj, &ids);
        let mut clients = self.clients.clone();
        clients.0.retain(|c| !((from.contains(&c.number) && (c.computer == own || c.computer.is_empty())) || (retired.contains(&c.number) && c.computer == own)));
        if clients.get(to).is_none() {
            clients.add(Client { number: to, name: NAME.into(), computer: own.into() });
        }
        prj.clients = clients;
        prj.use_client(to);
        prj.id_floor.0 = prj.id_floor.0.max(start + ids.len() as u64);
        *self = prj;
        Ok(Some(Renumbered { from, to, ids, props }))
    }
}

/// [`Project::resolve_clash`] with the record put in place by [`install`]: the counters of
/// the project (`project`, refused when `own` is not the computer's ID in it; none: the project whose ID of this
/// computer is `own`) are read again from the record first, and the numbers given up are
/// recorded there ([`Installed::retire`]) before the project changes, so that the other
/// programs of the computer stop creating objects as them. The editor, the command line
/// and MCP clients all resolve through this.
pub fn resolve_here(prj: &mut Project, theirs: &serde_json::Value, base: Option<&serde_json::Value>, own: &str, project: Option<&str>, counters: &BTreeMap<u16, u64>) -> Result<Option<Renumbered>, String> {
    if let Some(key) = project {
        if with_installed(|r| r.computer().id_in(key) != own).unwrap_or(false) {
            return Err(openecraft_i18n::tr_fmt!("The computer ID does not belong to project {}", key));
        }
    }
    let key = project.map(str::to_string).or_else(|| with_installed(|r| r.project_of(own)).flatten());
    let mut counters = counters.clone();
    if let Some(kept) = key.as_deref().and_then(|key| with_installed(|r| r.counters(key))) {
        for (number, next) in kept {
            let c = counters.entry(number).or_default();
            *c = (*c).max(next);
        }
    }
    let retired = key.as_deref().and_then(|key| with_installed(|r| r.computer().retired.get(key).cloned().unwrap_or_default())).unwrap_or_default();
    let mut next = prj.clone();
    let Some(done) = next.resolve_clash(theirs, base, own, &counters, &retired)? else { return Ok(None) };
    if let Some(key) = &key {
        with_installed(|r| r.retire(key, &done.from)).transpose()?;
    }
    *prj = next;
    Ok(Some(done))
}

/// Reads and writes the record of this computer (a file in the local data folder, the
/// browser's storage).
pub struct Store {
    pub read: Box<dyn Fn() -> Option<Vec<u8>> + Send>,
    pub write: Box<WriteRecord>,
}

/// Writes the record; an error names why it could not.
pub type WriteRecord = dyn Fn(&Computer) -> Result<(), String> + Send;

/// The record of this computer and where it is kept, as the app put it in place.
pub struct Installed {
    computer: Computer,
    /// None: the record is kept for this run alone.
    store: Option<Store>,
    /// The last write failed: the next keep writes again.
    unsaved: bool,
}

impl Installed {
    pub fn new(computer: Computer, store: Option<Store>) -> Installed {
        Installed { computer, store, unsaved: false }
    }

    /// The random ID of the computer when its record is kept (none for a record of this
    /// run alone): a secret of the user, never written into a project, that keys what the
    /// apps keep beside a project for this user (the open cache, `store::cache`).
    pub fn secret(&self) -> Option<&str> {
        self.store.as_ref().map(|_| self.computer.id.as_str()).filter(|id| !id.is_empty())
    }

    /// The record as this program holds it.
    pub fn computer(&self) -> &Computer {
        &self.computer
    }

    /// Whether the record is kept beyond this run (a file, the browser's storage): without
    /// one the client number of a project is one for this run alone.
    pub fn keeps(&self) -> bool {
        self.store.is_some()
    }

    /// Records that `project` gave up the client numbers `numbers` (a clash was resolved):
    /// written at once, so that the other programs of the computer stop creating objects as
    /// them. Not for split projects ([`SHARED`]): they share one key, so a number given up
    /// by one would stop all the others; their open sessions are not stopped.
    pub fn retire(&mut self, project: &str, numbers: &[u16]) -> Result<(), String> {
        if project == SHARED || project.is_empty() {
            return Ok(());
        }
        self.reread();
        self.computer.retired.entry(project.into()).or_default().extend(numbers);
        self.write()
    }

    /// The project the computer has the ID `own` in ([`Computer::id_in`]), among those its
    /// record knows.
    pub fn project_of(&self, own: &str) -> Option<String> {
        let c = &self.computer;
        c.counters.keys().chain(c.retired.keys()).chain(c.folders.keys()).find(|key| c.id_in(key) == own).cloned()
    }

    /// The counters of `project` by client number, from the record read again first.
    pub fn counters(&mut self, project: &str) -> BTreeMap<u16, u64> {
        self.reread();
        self.computer.counters.get(project).cloned().unwrap_or_default()
    }

    /// Joins the record as another program of the computer left it.
    fn reread(&mut self) {
        let Some(store) = &self.store else { return };
        if let Some(stored) = Computer::parse((store.read)().as_deref()).filter(|c| c.id == self.computer.id) {
            self.computer.merge(&stored);
        }
    }

    /// [`Project::keep_counter`]; the record is written when the counter changed or the
    /// last write failed. An error means the files must not be written: also every time a
    /// working copy works as a number given up ([`Installed::retire`]), checked on the
    /// record read again before each save, so that a program stops at its next save.
    pub fn keep(&mut self, prj: &Project, project: &str) -> Result<(), String> {
        if prj.client != 0 {
            // Another program may have given the number up since (a clash resolved).
            self.reread();
            if self.computer.is_retired(project, prj.client) {
                return Err(openecraft_i18n::tr_fmt!("Client number {} of this working copy was given up when a clash was resolved: open the project again", prj.client));
            }
        }
        if prj.keep_counter(&mut self.computer, project) || self.unsaved {
            self.write()?;
        }
        Ok(())
    }

    /// The working copy of `project` at `folder` ([`Computer::copy`]), from the record read
    /// again first.
    pub fn copy(&mut self, project: &str, folder: &str) -> Option<CopyRecord> {
        self.reread();
        self.computer.copy(project, folder).cloned()
    }

    /// [`Computer::keep_copy`] on the record read again first; written when it changed.
    pub fn keep_copy(&mut self, project: &str, folder: &str, copy: &CopyRecord) -> Result<(), String> {
        self.reread();
        if self.computer.keep_copy(project, folder, copy) || self.unsaved {
            self.write()?;
        }
        Ok(())
    }

    fn write(&mut self) -> Result<(), String> {
        let Some(store) = &self.store else { return Ok(()) };
        let written = (store.write)(&self.computer);
        self.unsaved = written.is_err();
        if written.is_ok() {
            self.computer.added.clear();
            self.computer.forgotten.clear();
        }
        written
    }

    /// [`Computer::place`] on the record read again first (another program of the
    /// computer may have recorded places since); written when it changed.
    pub fn place(&mut self, id: &str, at: &str, clone: bool, held: impl Fn(&str) -> Held, same: impl Fn(&str) -> bool) -> Place {
        self.reread();
        let before = (self.computer.folders.get(id).cloned(), self.computer.forgotten.get(id).cloned());
        let place = self.computer.place(id, at, clone, held, same);
        if (self.computer.folders.get(id).cloned(), self.computer.forgotten.get(id).cloned()) != before {
            // The places are no ids: a record that cannot be written is tried again with the next counter.
            let _ = self.write();
        }
        place
    }

    /// [`Computer::accept`] on the record read again first; written when it changed.
    pub fn accept(&mut self, id: &str, at: &str) {
        self.reread();
        let before = self.computer.folders.get(id).cloned();
        self.computer.accept(id, at);
        if self.computer.folders.get(id) != before.as_ref() {
            let _ = self.write();
        }
    }

}

static THIS: Mutex<Option<Installed>> = Mutex::new(None);

/// Puts the record of this computer in place for [`Project::work_here`] and
/// [`keep_here`]; `store` reads and writes it (none: kept for this run alone). Without
/// one (tests, the website) projects stay client 0 as a single project file does.
pub fn install(computer: Computer, store: Option<Store>) {
    if let Ok(mut this) = THIS.lock() {
        *this = Some(Installed::new(computer, store));
    }
}

/// Takes the record [`install`] put in place away again: projects stay client 0 (tests).
pub fn uninstall() {
    if let Ok(mut this) = THIS.lock() {
        *this = None;
    }
}

/// Puts the record in the file `path` in place, the file the editor and the command line
/// share. Without a file that can be read and written, a record of this run alone is put
/// in place: the error says why (none without a folder).
pub fn install_file(path: Option<std::path::PathBuf>) -> Result<(), String> {
    let loaded = path.as_deref().map(Computer::load);
    match (path, loaded) {
        (Some(path), Some(Ok(computer))) => {
            let read = path.clone();
            install(computer, Some(Store { read: Box::new(move || Native.read(&read).ok()), write: Box::new(move |c| c.save(&path)) }));
            Ok(())
        }
        (_, loaded) => {
            install(Computer::new(random), None);
            loaded.transpose().map(|_| ())
        }
    }
}

impl Project {
    /// [`Project::work_as`] with the record `record`, read again first: another program
    /// of the computer may have gone on since. A record of this run alone registers
    /// nothing. Returns whether the client number was registered just now.
    pub fn work_with(&mut self, record: &mut Installed, project: &str) -> bool {
        let random = record.computer.seed(project);
        let Some(store) = &record.store else {
            self.work_for_run(&record.computer, project, random);
            return false;
        };
        if let Some(stored) = Computer::parse((store.read)().as_deref()).filter(|c| c.id == record.computer.id) {
            record.computer.merge(&stored);
        }
        self.work_as(&record.computer, project, random)
    }

    /// [`Project::work_with`] the record put in place by [`install`].
    pub fn work_here(&mut self, project: &str) -> bool {
        let Ok(mut this) = THIS.lock() else { return false };
        this.as_mut().is_some_and(|i| self.work_with(i, project))
    }
}

/// Runs `f` on the record put in place by [`install`]; none without one.
pub fn with_installed<R>(f: impl FnOnce(&mut Installed) -> R) -> Option<R> {
    let mut this = THIS.lock().ok()?;
    this.as_mut().map(f)
}

/// [`Project::keep_counter`] with the computer put in place by [`install`], which is
/// written when the counter changed: an error means the files with the new ids must not
/// be written.
pub fn keep_here(prj: &Project, project: &str) -> Result<(), String> {
    let Ok(mut this) = THIS.lock() else { return Ok(()) };
    match this.as_mut() {
        Some(i) => i.keep(prj, project),
        None => Ok(()),
    }
}
