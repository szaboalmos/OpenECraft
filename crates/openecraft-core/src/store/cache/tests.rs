use super::*;
use crate::document::Document;
use crate::fsys::{Entry, Fs, MemoryFs, Stat};
use crate::model::{Page, PageKind, Shape};
use crate::sample::{demo_project, EXAMPLES};
use crate::store::layout::{with_open_cache, CacheFor, Opened, ProjectFolder, FOLDER_LAYOUT, OPENED_BUILD};
use crate::store::Loaded;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// A change of a cache, by what it changes.
type Change<T> = (&'static str, fn(&mut T));

fn ctx() -> Context {
    Context::new(b"the user's secret", "test build")
}

const MANIFEST: &str = "/mem/cache/plant/Plant.oecproj";

fn dir() -> &'static Path {
    Path::new(MANIFEST).parent().unwrap()
}

fn cache_path() -> PathBuf {
    dir().join(ctx().file())
}

/// A folder of `prj` on its own file system at `manifest`, read with the cache of [`ctx`].
fn folder_at(fs: &Fs, manifest: &str, prj: &Project) -> ProjectFolder {
    let mut folder = ProjectFolder::create_at_in(fs, Path::new(manifest), prj).unwrap();
    folder.cache = CacheFor::Given(ctx());
    folder
}

/// `folder` read with the cache of `cache`.
fn with_cache(folder: &ProjectFolder, cache: Option<Context>) -> ProjectFolder {
    let mut folder = folder.clone();
    folder.cache = cache.map_or(CacheFor::None, CacheFor::Given);
    folder
}

/// A file system in memory that records the files read, the folders listed and the times
/// taken, refuses to remove the files whose path ends with `refused`, gives the file whose
/// path ends with `future` a change time in the future, and before the next time is taken
/// in a folder (`stamps::CLOCK`) does what `before_clock` says.
#[derive(Debug, Default)]
struct Watched {
    inner: Arc<MemoryFs>,
    reads: Mutex<Vec<PathBuf>>,
    lists: Mutex<Vec<PathBuf>>,
    clocks: Mutex<usize>,
    refused: Mutex<Option<String>>,
    future: Mutex<Option<String>>,
    before_clock: Mutex<Option<Foreign>>,
}

/// Another program replaces `from` by `to` in the file `path`, then `wait` passes.
#[derive(Debug)]
struct Foreign {
    path: PathBuf,
    from: &'static str,
    to: &'static str,
    wait: std::time::Duration,
}

impl Watched {
    fn clock(&self, path: &Path) {
        if !path.ends_with(stamps::CLOCK) {
            return;
        }
        *self.clocks.lock().unwrap() += 1;
        if let Some(foreign) = self.before_clock.lock().unwrap().take() {
            let text = String::from_utf8(self.inner.read(&foreign.path).unwrap()).unwrap();
            assert!(text.contains(foreign.from));
            self.inner.write(&foreign.path, text.replacen(foreign.from, foreign.to, 1).as_bytes()).unwrap();
            self.inner.advance(foreign.wait);
        }
    }
}

impl Watched {
    /// `stat` of the file `path`, dated a day ahead when it is the `future` one.
    fn dated(&self, path: &Path, mut stat: Stat) -> Stat {
        if self.future.lock().unwrap().as_ref().is_some_and(|end| path.to_string_lossy().ends_with(end.as_str())) {
            stat.modified = stat.modified.map(|time| time + std::time::Duration::from_secs(86_400));
        }
        stat
    }
}

impl FileSystem for Watched {
    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        self.reads.lock().unwrap().push(path.to_path_buf());
        self.inner.read(path)
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.clock(path);
        self.inner.write(path, bytes)
    }
    fn create_new(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.clock(path);
        self.inner.create_new(path, bytes)
    }
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.inner.rename(from, to)
    }
    fn remove_file(&self, path: &Path) -> std::io::Result<()> {
        if self.refused.lock().unwrap().as_ref().is_some_and(|end| path.to_string_lossy().ends_with(end.as_str())) {
            return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "refused"));
        }
        self.inner.remove_file(path)
    }
    fn remove_dir(&self, path: &Path) -> std::io::Result<()> {
        self.inner.remove_dir(path)
    }
    fn create_dir_all(&self, path: &Path) -> std::io::Result<()> {
        self.inner.create_dir_all(path)
    }
    fn list(&self, dir: &Path) -> std::io::Result<Vec<Entry>> {
        self.lists.lock().unwrap().push(dir.to_path_buf());
        let mut entries = self.inner.list(dir)?;
        for entry in &mut entries {
            entry.stat = self.dated(&entry.path, entry.stat);
        }
        Ok(entries)
    }
    fn stat(&self, path: &Path) -> std::io::Result<Stat> {
        self.inner.stat(path).map(|stat| self.dated(path, stat))
    }
    fn flush(&self, path: &Path) -> std::io::Result<()> {
        self.inner.flush(path)
    }
    fn canonicalize(&self, path: &Path) -> std::io::Result<PathBuf> {
        self.inner.canonicalize(path)
    }
    fn link_target(&self, path: &Path) -> Option<PathBuf> {
        self.inner.link_target(path)
    }
    fn id(&self) -> u64 {
        self.inner.id()
    }
}

/// The project of the folder from its files, without a cache.
fn from_files(folder: &ProjectFolder) -> Project {
    with_cache(folder, None).peek().unwrap().project
}

/// The open of `folder` with its cache does what the open from its files does, and does
/// not take the project from the cache.
fn same_as_files(folder: &ProjectFolder) {
    let files = with_cache(folder, None).peek();
    match folder.open_project(true) {
        Ok((loaded, opened)) => {
            assert!(matches!(opened, Opened::Files | Opened::Written), "{opened:?}");
            assert!(loaded.project == files.unwrap().project);
        }
        Err(e) => assert_eq!(Err(e), files.map(|_| ())),
    }
}

fn with_document() -> Project {
    let mut prj = demo_project();
    let id = prj.new_id();
    let mut doc = Page::new(id, "8", "Data sheet", PageKind::Document);
    *doc.graphics_mut().document_mut() = Some(Document::new("sheet.pdf", b"%PDF-1.4 test"));
    prj.pages.push(doc);
    prj
}

/// The demo without definition points and with a plot frame of the standard IEC in front of
/// General: file format 9.
fn with_standards() -> Project {
    let mut prj = demo_project();
    prj.pages.iter_mut().for_each(|pg| pg.conn_defs.clear());
    let frame = crate::frame::PlotFrame { name: "Client".into(), ..Default::default() };
    prj.standards.libraries.entry("iec".into()).or_default().plot_frame.push(frame);
    prj.standards.order = vec!["iec".into()];
    prj.format = prj.file_format();
    prj
}

#[test]
fn the_project_of_the_cache_is_the_project_of_the_files() {
    let projects = [demo_project(), with_document(), with_standards()].into_iter().chain(EXAMPLES.iter().map(|e| (e.build)()));
    for prj in projects {
        let fs: Fs = MemoryFs::shared();
        let folder = folder_at(&fs, MANIFEST, &prj);
        let files = from_files(&folder);
        let (written, opened) = folder.open_project(true).unwrap();
        assert_eq!(opened, Opened::Written, "{}", prj.info.name);
        assert!(written.project == files, "{}", prj.info.name);
        let (cached, opened) = folder.open_project(true).unwrap();
        assert_eq!(opened, Opened::Cache, "{}", prj.info.name);
        assert!(cached.project == files, "{}: the project of the cache differs from that of the files", prj.info.name);
        assert_eq!((cached.changed, cached.conversion.from, cached.conversion.steps), (written.changed, written.conversion.from, written.conversion.steps));
        assert_eq!(cached.conversion.from, prj.file_format(), "{}: the format of the files", prj.info.name);
        // A save after an open from the cache knows the files: it changes none.
        let saved = folder.save(&cached.project).unwrap();
        assert_eq!((saved.changed, saved.foreign), (0, 0), "{}", prj.info.name);
    }
}

#[test]
fn a_saved_project_opens_from_the_cache_as_from_its_files() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &with_document());
    let mut prj = folder.load().unwrap().project;
    // A working copy keeps the counter of its client out of the files.
    prj.use_client(3);
    let id = prj.new_id();
    prj.pages.push(Page::new(id, "9", "Added", PageKind::Schematic));
    prj.pages[0].name.push_str(" (edited)");
    folder.save(&prj).unwrap();
    let (cached, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert!(cached.project == from_files(&folder));
}

#[test]
fn a_changed_file_patches_the_cache_and_writes_it_anew() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    folder.load().unwrap();
    let page = dir().join(format!("pages/{}.json", demo_project().pages[0].id));
    let text = String::from_utf8(fs.read(&page).unwrap()).unwrap().replacen("\"name\": \"", "\"name\": \"Renamed ", 1);
    fs.write(&page, text.as_bytes()).unwrap();
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched);
    assert!(loaded.project.pages[0].name.starts_with("Renamed "));
    let (cached, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert!(cached.project == from_files(&folder));
    // A page file removed.
    fs.remove_file(&page).unwrap();
    same_as_files(&folder);
}

#[test]
fn a_read_only_open_writes_no_cache_but_reads_one() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    assert_eq!(folder.open_project(false).unwrap().1, Opened::Files);
    assert!(!fs.exists(&cache_path()) && !fs.exists(&dir().join(DIR)));
    folder.load().unwrap();
    assert_eq!(folder.open_project(false).unwrap().1, Opened::Cache);
}

#[test]
fn a_folder_without_a_context_has_no_cache() {
    let fs: Fs = MemoryFs::shared();
    let folder = with_cache(&folder_at(&fs, MANIFEST, &demo_project()), None);
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Files);
    folder.save(&demo_project()).unwrap();
    assert!(!fs.exists(&cache_path()));
}

/// Writes the cache file with `body`, keyed as [`ctx`] keys it.
fn rewrite(fs: &Fs, body: &[u8]) {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(blake3::keyed_hash(&ctx().key, body).as_bytes());
    out.extend_from_slice(body);
    fs.write(&cache_path(), &out).unwrap();
}

/// The body of a cache file of `header` and `parts`.
fn body(header: &Header, parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let header = serde_json::to_vec(header).unwrap();
    let mut body = (header.len() as u32).to_le_bytes().to_vec();
    body.extend_from_slice(&header);
    for (_, bytes) in parts {
        body.extend_from_slice(bytes);
    }
    body
}

/// Rewrites the cache of the folder with `change` applied to its header, keyed as [`ctx`]
/// keys it: only the header tells it apart.
fn rewrite_header(fs: &Fs, change: impl FnOnce(&mut Header)) {
    let bytes = fs.read(&cache_path()).unwrap();
    let start = MAGIC.len() + HASH_LEN;
    let len = u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap()) as usize;
    let mut header: Header = serde_json::from_slice(&bytes[start + 4..start + 4 + len]).unwrap();
    change(&mut header);
    let rest = bytes[start + 4 + len..].to_vec();
    rewrite(fs, &body(&header, &[(String::new(), rest)]));
}

#[test]
fn a_cache_of_another_version_build_layout_or_folder_is_written_anew() {
    let changes: [Change<Header>; 7] = [
        ("cache format", |h| h.format += 1),
        ("program version", |h| h.version = "0.0.1".into()),
        ("build", |h| h.build = "another build".into()),
        ("split layout", |h| h.layout -= 1),
        ("folder layout", |h| h.folder_layout -= 1),
        ("model format", |h| h.model_format -= 1),
        ("folder", |h| h.folder = "/elsewhere/plant".into()),
    ];
    for (what, change) in changes {
        let fs: Fs = MemoryFs::shared();
        let folder = folder_at(&fs, MANIFEST, &demo_project());
        folder.load().unwrap();
        // Unchanged, the rewritten cache is read.
        rewrite_header(&fs, |_| {});
        assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache, "{what}");
        rewrite_header(&fs, change);
        let (loaded, opened) = folder.open_project(true).unwrap();
        assert_eq!(opened, Opened::Written, "{what}");
        assert!(loaded.project == from_files(&folder), "{what}");
        assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache, "{what}");
    }
}

#[test]
#[cfg(feature = "msgpack")]
fn the_codec_is_read_from_the_header() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &with_document());
    let mut prj = folder.load().unwrap().project;
    let files = read(&*fs, dir(), &ctx(), FOLDER_LAYOUT).unwrap().files;
    let encoded = sections::encode(&mut prj, Codec::MessagePack).unwrap().unwrap();
    let mut parts = vec![(FILES_PART.to_string(), Codec::MessagePack.encode(&Files { documents: encoded.documents, ..files }).unwrap())];
    parts.extend(encoded.sections);
    let header = Header { codec: Codec::MessagePack, parts: parts.iter().map(|(n, b)| (n.clone(), b.len() as u64)).collect(), ..header_of(&*fs, dir(), &ctx(), FOLDER_LAYOUT) };
    rewrite(&fs, &body(&header, &parts));
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert!(loaded.project == from_files(&folder));
}

#[test]
fn a_cache_of_another_user_or_folder_is_written_anew() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    folder.load().unwrap();
    let theirs = Context::new(b"another user's secret", "test build");
    let other = with_cache(&folder, Some(theirs.clone()));
    assert_eq!(other.open_project(true).unwrap().1, Opened::Written);
    assert_ne!(theirs.file(), ctx().file(), "a cache file each");
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache, "the cache of the other user leaves this one's");
    assert_eq!(other.open_project(true).unwrap().1, Opened::Cache);
    // The cache of the other user under this one's name.
    fs.write(&cache_path(), &fs.read(&dir().join(theirs.file())).unwrap()).unwrap();
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Written, "the cache of the other user is none of this one");
    // The folder copied with its cache.
    let copy = Path::new("/mem/copy/plant/Plant.oecproj");
    copy_dir(&fs, dir(), copy.parent().unwrap());
    assert!(fs.exists(&copy.parent().unwrap().join(ctx().file())));
    let copied = with_cache(&ProjectFolder::open_in(&fs, copy).unwrap(), Some(ctx()));
    assert_eq!(copied.open_project(true).unwrap().1, Opened::Written);
    assert_eq!(copied.open_project(true).unwrap().1, Opened::Cache);
}

fn copy_dir(fs: &Fs, from: &Path, to: &Path) {
    fs.create_dir_all(to).unwrap();
    for entry in fs.list(from).unwrap() {
        if entry.stat.is_dir {
            copy_dir(fs, &entry.path, &to.join(&entry.name));
        } else {
            fs.write(&to.join(&entry.name), &fs.read(&entry.path).unwrap()).unwrap();
        }
    }
}

#[test]
fn a_damaged_cache_is_written_anew_without_an_error() {
    let damages: [Change<Vec<u8>>; 4] = [
        ("cut short", |b| b.truncate(b.len() / 2)),
        ("a bit flipped", |b| {
            let at = b.len() * 2 / 3;
            b[at] ^= 0x10;
        }),
        ("empty", Vec::clear),
        ("one byte more", |b| b.push(0)),
    ];
    for (what, damage) in damages {
        let fs: Fs = MemoryFs::shared();
        let folder = folder_at(&fs, MANIFEST, &with_document());
        folder.load().unwrap();
        let mut bytes = fs.read(&cache_path()).unwrap();
        damage(&mut bytes);
        fs.write(&cache_path(), &bytes).unwrap();
        let (loaded, opened) = folder.open_project(true).unwrap();
        assert_eq!(opened, Opened::Written, "{what}");
        assert!(loaded.project == from_files(&folder), "{what}");
        assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache, "{what}");
    }
}

#[test]
fn a_section_that_does_not_decode_is_a_miss() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    folder.load().unwrap();
    let mut bytes = fs.read(&cache_path()).unwrap();
    // The last page section damaged under a hash that fits: a byte that starts no JSON value
    // (and no MessagePack one).
    let at = read(&*fs, dir(), &ctx(), FOLDER_LAYOUT).unwrap().sections.last().unwrap().1.start;
    bytes[at] = 0xc1;
    rewrite(&fs, &bytes[MAGIC.len() + HASH_LEN..]);
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Written);
    assert!(loaded.project == from_files(&folder));
}

#[test]
fn a_drawing_changed_patches_the_cache_and_an_embedded_file_gone_is_a_miss() {
    let fs: Fs = MemoryFs::shared();
    let prj = with_document();
    let folder = folder_at(&fs, MANIFEST, &prj);
    folder.load().unwrap();
    // The drawing that names the embedded file, the same content written anew.
    let drawing = dir().join(graphics::path(prj.pages.last().unwrap().id));
    let mut content = fs.read(&drawing).unwrap();
    content.push(b' ');
    fs.write(&drawing, &content).unwrap();
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched);
    assert!(loaded.project == from_files(&folder));
    let document = fs.list(&dir().join("documents")).unwrap().remove(0);
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    fs.remove_file(&document.path).unwrap();
    same_as_files(&folder);
}

#[test]
fn an_open_changes_no_file_git_tracks_and_the_cache_ignores_itself() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let ignore = dir().join(".gitignore");
    fs.write(&ignore, b"/journal/\n/backup.oecz\n").unwrap();
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Written);
    assert_eq!(fs.read(&ignore).unwrap(), b"/journal/\n/backup.oecz\n");
    assert_eq!(fs.read(&dir().join(DIR).join(".gitignore")).unwrap(), b"*\n");
    // A save adds no line for it either: `.cache/` ignores itself.
    folder.save(&demo_project()).unwrap();
    assert_eq!(fs.read(&ignore).unwrap(), b"/journal/
/backup.oecz
");
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
}

#[test]
fn an_empty_build_id_is_none() {
    assert_eq!(build_id_of(None), None);
    assert_eq!(build_id_of(Some("")), None);
    assert_eq!(build_id_of(Some("  ")), None);
    assert_eq!(build_id_of(Some("abc")), Some("abc"));
}

#[test]
fn the_key_is_the_users_and_never_printed() {
    assert_ne!(Context::new(b"a", "b").key, Context::new(b"c", "b").key);
    assert!(!format!("{:?}", ctx()).contains("key"), "the key is never printed");
}


#[test]
fn a_name_in_a_drawing_never_reads_outside_the_documents() {
    let watched = Arc::new(Watched::default());
    let fs: Fs = watched.clone();
    let mut prj = demo_project();
    let names = ["file:files/../outside.bin", "file:files//mem/outside.bin", "file:files/..", "file:files/C:outside.bin"];
    for name in names {
        let id = prj.new_id();
        prj.pages[0].graphics_mut().shapes_mut().push(Shape { id, layer: name.into(), ..Default::default() });
    }
    let folder = folder_at(&fs, MANIFEST, &prj);
    fs.write(&dir().join("outside.bin"), b"not of the project").unwrap();
    fs.write(Path::new("/mem/outside.bin"), b"not of the project").unwrap();
    let outside = |reads: &[PathBuf]| reads.iter().filter(|p| p.to_string_lossy().contains("outside") || p.ends_with("..")).cloned().collect::<Vec<_>>();
    for expected in [Opened::Written, Opened::Cache] {
        watched.reads.lock().unwrap().clear();
        let (loaded, opened) = folder.open_project(true).unwrap();
        assert_eq!(opened, expected);
        assert!(loaded.project.pages[0].graphics().shapes().iter().any(|s| s.layer == names[0]), "the text stays as it is");
        assert_eq!(outside(&watched.reads.lock().unwrap()), Vec::<PathBuf>::new(), "{expected:?}");
    }
}

#[test]
fn a_save_leaves_stamps_the_next_opens_find_clean() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &with_document());
    let mut prj = folder.load().unwrap().project;
    prj.pages[0].name.push_str(" (edited)");
    folder.save(&prj).unwrap();
    let saved = read(&*fs, dir(), &ctx(), FOLDER_LAYOUT).unwrap();
    assert!(saved.files.stamps.values().filter(|s| !s.hash.is_empty()).all(|s| s.taken.is_some()), "every file stamped with a time");
    // The clock of the memory file system counts writes (a microsecond each): past the
    // resolution of the times, as a person's next open is.
    for _ in 0..3_000 {
        fs.write(Path::new("/mem/tick"), b"").unwrap();
    }
    // The first open hashes what was written within the resolution of the save's time and
    // keeps the new stamps; from then on the files are clean.
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    let first = fs.read(&cache_path()).unwrap();
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    assert!(fs.read(&cache_path()).unwrap() == first, "no stamp to take anew: the files are clean");
}

/// The clock of the page of [`a_folder_on_the_mirror_of_the_browser_opens_from_the_cache`],
/// in milliseconds since 1970.
static PAGE_CLOCK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1_765_000_000_000);

/// Lets `ms` milliseconds pass on the page's clock.
fn pass(ms: u64) {
    PAGE_CLOCK.fetch_add(ms, std::sync::atomic::Ordering::Relaxed);
}

/// The files of the cache in `dir` whose stamps do not hold on `fs`: those an open hashes.
fn not_held(fs: &Fs) -> Vec<String> {
    let files = read(&**fs, dir(), &ctx(), FOLDER_LAYOUT).unwrap().files;
    let stats: Vec<(&String, Stat)> = files.stamps.iter().filter(|(_, s)| !s.hash.is_empty()).map(|(name, _)| (name, fs.stat(&dir().join(name)).unwrap())).collect();
    let resolution = stamps::resolution(stats.iter().map(|(_, stat)| stat));
    stats.into_iter().filter(|(name, stat)| !files.stamps[*name].holds(stat, resolution)).map(|(name, _)| name.clone()).collect()
}

/// The open cache in the browser (3.27 PR 12, the file system's side): the mirror of the
/// private file system dates its writes by the page's clock and the files of a load by the
/// times the worker read (`File.lastModified`), so the stamps of a folder hold without
/// hashing and the second open is served from the cache, also after a load of the page.
#[test]
fn a_folder_on_the_mirror_of_the_browser_opens_from_the_cache() {
    use crate::fsys::mirror::{self, Batch, MirrorFs};
    let clock = || PAGE_CLOCK.load(std::sync::atomic::Ordering::Relaxed);
    let page = Arc::new(MirrorFs::new(1).with_clock(clock));
    let fs: Fs = page.clone();
    let folder = folder_at(&fs, MANIFEST, &with_document());
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Written);
    pass(10_000);
    // The files written within the time step of the save are hashed once more.
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    assert_eq!(not_held(&fs), Vec::<String>::new(), "every file holds its stamp");
    let first = fs.read(&cache_path()).unwrap();
    pass(10_000);
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    assert!(fs.read(&cache_path()).unwrap() == first, "no stamp to take anew: the files are clean");

    // The worker makes the changes on the disk; the next load of the page reads the folder
    // back with the times of the disk.
    let disk = MemoryFs::shared();
    disk.advance(std::time::Duration::from_secs(1_700_000_000));
    let batch = Batch::decode(&page.take().encode().unwrap()).unwrap();
    for change in &batch.changes {
        mirror::apply(&*disk, change).unwrap();
    }
    pass(10_000);
    let reloaded = Arc::new(MirrorFs::new(2).with_clock(clock));
    let snapshot = mirror::encode_timed_snapshot(reloaded.id(), &mirror::snapshot(&*disk, dir()).unwrap(), &mirror::times(&*disk, dir()).unwrap()).unwrap();
    let (_, entries, times) = mirror::decode_snapshot(&snapshot).unwrap();
    reloaded.load_with_times(reloaded.id(), 0, entries, &times).unwrap();
    let fs: Fs = reloaded;
    let folder = with_cache(&ProjectFolder::open_in(&fs, Path::new(MANIFEST)).unwrap(), Some(ctx()));
    // The times of the disk are not those of the page's writes: hashed once, the same
    // content, so the cache serves the open and takes the new stamps.
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    assert_eq!(not_held(&fs), Vec::<String>::new());
    let restamped = fs.read(&cache_path()).unwrap();
    pass(10_000);
    let (cached, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert!(fs.read(&cache_path()).unwrap() == restamped, "the files are clean");
    assert!(cached.project == from_files(&folder));
    // A page changed on the mirror is read again, by its new time.
    let page_file = dir().join(sections::page_section(with_document().pages[0].id));
    let text = String::from_utf8(fs.read(&page_file).unwrap()).unwrap().replacen("\"name\": \"", "\"name\": \"Renamed ", 1);
    fs.write(&page_file, text.as_bytes()).unwrap();
    assert_eq!(not_held(&fs), vec![sections::page_section(with_document().pages[0].id)]);
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched);
    assert!(loaded.project.pages[0].name.starts_with("Renamed "));
}

/// The clock of [`a_stamp_on_the_mirror_fails_for_a_file_the_worker_wrote_after_it`], shared by
/// the page and the worker as in a browser, in milliseconds since 1970.
static SHARED_CLOCK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1_765_000_000_000);

fn shared_clock() -> u64 {
    SHARED_CLOCK.load(std::sync::atomic::Ordering::Relaxed)
}

/// `opfs.js` on a disk whose `lastModified` never moves: it makes the page's batches and dates
/// each file written or moved by the time it recorded, after every time it recorded or loaded
/// before (`latest`) and not before the clock.
struct RecordingWorker {
    disk: Fs,
    recorded: crate::fsys::mirror::Times,
    latest: u64,
}

impl RecordingWorker {
    fn apply(&mut self, page: &crate::fsys::mirror::MirrorFs) {
        use crate::fsys::mirror::{self, Batch, Change};
        let batch = Batch::decode(&page.take().encode().unwrap()).unwrap();
        let time = shared_clock().max(self.latest + 1);
        self.latest = time;
        for change in &batch.changes {
            if let Change::Write { path, .. } | Change::Append { path, .. } | Change::Rename { to: path, .. } = change {
                self.recorded.insert(path.clone(), std::time::UNIX_EPOCH + std::time::Duration::from_millis(time));
            }
            mirror::apply(&*self.disk, change).unwrap();
        }
    }

    /// The folder loaded into a new mirror of the page, each file with the latest time recorded
    /// for it or a folder it is in.
    fn load(&mut self, id: u64) -> Arc<crate::fsys::mirror::MirrorFs> {
        use crate::fsys::mirror::{self, MirrorFs, Times};
        let entries = mirror::snapshot(&*self.disk, dir()).unwrap();
        let mut times = Times::new();
        for (path, content) in &entries {
            if content.is_some() {
                if let Some(time) = path.ancestors().filter_map(|at| self.recorded.get(at)).max() {
                    times.insert(path.clone(), *time);
                    let ms = time.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
                    self.latest = self.latest.max(ms);
                }
            }
        }
        let page = Arc::new(MirrorFs::new(id).with_clock(shared_clock));
        page.load_with_times(page.id(), 0, entries, &times).unwrap();
        page
    }
}

/// The safety of the stamps on the mirror with the worker's times close to the page's (one
/// clock, as in a browser): the worker dates the writes of a batch in the millisecond the page
/// made them, the stamps hold after a load, and a file written again with the same length after
/// the stamps were taken is dated after them, also with the clock set back meanwhile.
#[test]
fn a_stamp_on_the_mirror_fails_for_a_file_the_worker_wrote_after_it() {
    use crate::fsys::mirror::MirrorFs;
    let pass = |ms: u64| SHARED_CLOCK.fetch_add(ms, std::sync::atomic::Ordering::Relaxed);
    let start = shared_clock();
    let page = Arc::new(MirrorFs::new(3).with_clock(shared_clock));
    let fs: Fs = page.clone();
    let folder = folder_at(&fs, MANIFEST, &with_document());
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Written);
    let mut worker = RecordingWorker { disk: MemoryFs::shared(), recorded: Default::default(), latest: 0 };
    worker.apply(&page);
    pass(10_000);
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    worker.apply(&page);

    // The page loaded again: the worker's times are those of the page's writes, so every stamp
    // holds and the open hashes nothing.
    let reloaded = worker.load(4);
    let fs: Fs = reloaded.clone();
    let folder = with_cache(&ProjectFolder::open_in(&fs, Path::new(MANIFEST)).unwrap(), Some(ctx()));
    assert_eq!(not_held(&fs), Vec::<String>::new(), "the worker's times are the page's");
    let kept = fs.read(&cache_path()).unwrap();
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    assert!(fs.read(&cache_path()).unwrap() == kept, "no stamp taken anew");

    // The clock set back to the time of the stamps; a page written again with the same length
    // in the next batch is dated after every time the worker recorded or loaded.
    SHARED_CLOCK.store(start, std::sync::atomic::Ordering::Relaxed);
    let page_file = dir().join(sections::page_section(with_document().pages[0].id));
    let mut bytes = fs.read(&page_file).unwrap();
    let at = String::from_utf8(bytes.clone()).unwrap().find("\"name\": \"").unwrap() + 9;
    bytes[at] = if bytes[at] == b'X' { b'Y' } else { b'X' };
    let renamed = bytes[at] as char;
    fs.write(&page_file, &bytes).unwrap();
    worker.apply(&reloaded);
    let fs: Fs = worker.load(5);
    let folder = with_cache(&ProjectFolder::open_in(&fs, Path::new(MANIFEST)).unwrap(), Some(ctx()));
    assert_eq!(not_held(&fs), vec![sections::page_section(with_document().pages[0].id)]);
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched);
    assert!(loaded.project.pages[0].name.starts_with(renamed), "{}", loaded.project.pages[0].name);
}

/// Moves the clock of the memory file system past the resolution of its times: it counts
/// writes (a microsecond each).
fn tick(fs: &Fs) {
    for _ in 0..3_000 {
        fs.write(Path::new("/mem/tick"), b"").unwrap();
    }
}

#[test]
fn a_file_dated_in_the_future_does_not_write_the_cache_at_every_open() {
    let watched = Arc::new(Watched::default());
    let fs: Fs = watched.clone();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    *watched.future.lock().unwrap() = Some(sections::page_section(demo_project().pages[0].id));
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Written);
    tick(&fs);
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    let first = fs.read(&cache_path()).unwrap();
    // The file is hashed at every open (its time is not before the time taken), but its
    // stamp taken anew would not spare the next open that: the cache stays as it is.
    for _ in 0..2 {
        assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
        assert!(fs.read(&cache_path()).unwrap() == first, "the cache is not written again");
    }
}

#[test]
fn an_open_after_a_change_lists_the_folder_and_takes_the_time_once() {
    let watched = Arc::new(Watched::default());
    let fs: Fs = watched.clone();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    folder.load().unwrap();
    let page = dir().join(sections::page_section(demo_project().pages[0].id));
    let text = String::from_utf8(fs.read(&page).unwrap()).unwrap().replacen("\"name\": \"", "\"name\": \"Renamed ", 1);
    fs.write(&page, text.as_bytes()).unwrap();
    watched.lists.lock().unwrap().clear();
    *watched.clocks.lock().unwrap() = 0;
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched);
    assert!(loaded.project.pages[0].name.starts_with("Renamed "));
    assert_eq!(*watched.clocks.lock().unwrap(), 1, "one time taken");
    let pages = watched.lists.lock().unwrap().iter().filter(|dir| dir.ends_with("pages")).count();
    assert_eq!(pages, 1, "the pages listed once");
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
}

#[test]
fn a_write_removes_the_old_caches_of_other_keys() {
    let memory = Arc::new(MemoryFs::new());
    let fs: Fs = memory.clone();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let key = |secret: &[u8]| Context::new(secret, "test build");
    let file = |ctx: &Context| dir().join(ctx.file());
    with_cache(&folder, Some(key(b"left"))).load().unwrap();
    let left_tmp = dir().join(DIR).join("open-00000000.bin.0123456789abcdef.tmp");
    fs.write(&left_tmp, b"a write that failed").unwrap();
    memory.advance(PRUNE_AFTER + std::time::Duration::from_secs(60));
    with_cache(&folder, Some(key(b"co-worker"))).load().unwrap();
    // Another program's temporary file of now: never removed by a write.
    let writing = dir().join(DIR).join("open-11111111.bin.fedcba9876543210.tmp");
    fs.write(&writing, b"being written").unwrap();
    with_cache(&folder, Some(ctx())).load().unwrap();
    assert!(!fs.exists(&file(&key(b"left"))), "a cache not written for 30 days goes");
    assert!(!fs.exists(&left_tmp), "a temporary file left as long ago goes");
    assert!(fs.exists(&file(&key(b"co-worker"))) && fs.exists(&writing), "recent files stay");
    assert!(fs.exists(&cache_path()) && fs.exists(&dir().join(DIR).join(".gitignore")));
    let names: Vec<String> = fs.list(&dir().join(DIR)).unwrap().into_iter().map(|e| e.name).filter(|n| n.ends_with(".tmp")).collect();
    assert_eq!(names, vec!["open-11111111.bin.fedcba9876543210.tmp".to_string()], "the writes left no temporary file");
}

#[test]
fn a_load_for_a_save_remembers_the_files_but_writes_no_cache() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let prj = folder.load_to_save().unwrap().project;
    assert!(!fs.exists(&dir().join(DIR)), "no cache for a read the save follows");
    let saved = folder.save(&prj).unwrap();
    assert_eq!((saved.changed, saved.foreign), (0, 0), "the files are known");
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache, "the save writes the cache");
}

#[test]
fn a_file_another_program_wrote_in_the_time_step_of_a_save_is_hashed_again() {
    // Time steps of 2 seconds: another program writes a page file the save wrote, with the
    // same size, in the time step of the save, and time passes before the save takes the
    // time for the stamps of its cache.
    let watched = Arc::new(Watched { inner: Arc::new(MemoryFs::coarse()), ..Default::default() });
    let fs: Fs = watched.clone();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let mut prj = folder.load().unwrap().project;
    prj.pages[0].name = "Saved".into();
    let page = dir().join(sections::page_section(prj.pages[0].id));
    *watched.before_clock.lock().unwrap() = Some(Foreign { path: page, from: "\"Saved\"", to: "\"Other\"", wait: std::time::Duration::from_secs(5) });
    folder.save(&prj).unwrap();
    assert!(watched.before_clock.lock().unwrap().is_none(), "the save took the time");
    watched.inner.advance(std::time::Duration::from_secs(5));
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched, "the stamp of the save is never taken for the file another program wrote");
    assert_eq!(loaded.project.pages[0].name, "Other");
}

#[test]
fn a_save_that_could_not_remove_a_file_writes_no_cache() {
    let watched = Arc::new(Watched::default());
    let fs: Fs = watched.clone();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let mut prj = folder.load().unwrap().project;
    let before = fs.read(&cache_path()).unwrap();
    let gone = prj.pages.remove(0);
    *watched.refused.lock().unwrap() = Some(format!("{}.json", gone.id));
    folder.save(&prj).unwrap();
    assert!(fs.exists(&dir().join(sections::page_section(gone.id))), "the file stayed");
    assert_eq!(fs.read(&cache_path()).unwrap(), before, "no cache of a folder the save did not leave as the project");
}

#[test]
fn pages_held_in_the_index_write_no_cache() {
    let fs: Fs = MemoryFs::shared();
    let mut prj = demo_project();
    // Pages that share an id stay in the index.
    let twin = prj.pages[0].clone();
    prj.pages.push(twin);
    let folder = folder_at(&fs, MANIFEST, &prj);
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Files);
    assert!(!fs.exists(&cache_path()));
}

#[test]
fn a_folder_of_an_older_layout_gets_no_cache() {
    let fs: Fs = MemoryFs::shared();
    folder_at(&fs, MANIFEST, &demo_project());
    let mut manifest: serde_json::Value = serde_json::from_slice(&fs.read(Path::new(MANIFEST)).unwrap()).unwrap();
    manifest["layout"] = (FOLDER_LAYOUT - 1).into();
    fs.write(Path::new(MANIFEST), manifest.to_string().as_bytes()).unwrap();
    let folder = with_cache(&ProjectFolder::open_in(&fs, Path::new(MANIFEST)).unwrap(), Some(ctx()));
    for _ in 0..2 {
        assert_eq!(folder.open_project(true).unwrap().1, Opened::Files);
        assert!(!fs.exists(&dir().join(DIR)), "an open of an older layout writes nothing");
    }
}

/// Renames the embedded file of the document page of `with_document` in the folder by
/// `rename` and gives it the content `content`, the drawing naming it as renamed.
fn change_document(fs: &Fs, rename: fn(&str) -> String, content: Option<&[u8]>) {
    let document = fs.list(&dir().join("documents")).unwrap().remove(0);
    let name = rename(&document.name);
    let bytes = content.map_or_else(|| fs.read(&document.path).unwrap(), <[u8]>::to_vec);
    fs.remove_file(&document.path).unwrap();
    fs.write(&dir().join("documents").join(&name), &bytes).unwrap();
    for page in fs.list(&dir().join("pages")).unwrap() {
        let text = String::from_utf8(fs.read(&page.path).unwrap()).unwrap();
        if text.contains(&document.name) {
            fs.write(&page.path, text.replace(&document.name, &name).as_bytes()).unwrap();
        }
    }
}

#[test]
fn a_document_under_a_name_of_another_version_opens_without_a_cache() {
    // A drawn document whose file has an extension in capitals: the cache would not read it.
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &with_document());
    change_document(&fs, |name| name.replace(".pdf", ".PDF"), None);
    for _ in 0..2 {
        let (loaded, opened) = folder.open_project(true).unwrap();
        assert_eq!(loaded.project.pages.last().unwrap().graphics().document().unwrap().bytes().unwrap(), b"%PDF-1.4 test");
        assert_eq!(opened, Opened::Files);
        assert!(!fs.exists(&dir().join(DIR)), "no `.cache/` for a cache not written");
    }
    // A document of the project data whose file holds another content than its name says:
    // its section names the file as the project data does.
    let mut prj = demo_project();
    prj.info.logo = Some(crate::model::forms::Picture { file: Document::new("logo.png", b"logo"), px: [1, 1] });
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &prj);
    change_document(&fs, str::to_string, Some(b"other logo"));
    for expected in [Opened::Written, Opened::Cache] {
        let (loaded, opened) = folder.open_project(true).unwrap();
        assert_eq!(loaded.project.info.logo.as_ref().unwrap().file.bytes().unwrap(), b"other logo");
        assert_eq!(opened, expected);
        assert!(loaded.project == from_files(&folder));
    }
}

#[test]
fn the_cache_never_writes_through_a_link_in_the_folder() {
    let memory = MemoryFs::shared();
    let fs: Fs = memory.clone();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    // Links where the cache writes its temporary files and its clock.
    fs.create_dir_all(&dir().join(DIR)).unwrap();
    let victims: Vec<PathBuf> = (0..3).map(|n| PathBuf::from(format!("/mem/victim{n}"))).collect();
    let planted = [stamps::CLOCK.to_string(), ".gitignore.tmp".into(), format!("{}.tmp", Path::new(&ctx().file()).file_name().unwrap().to_string_lossy())];
    for (victim, name) in victims.iter().zip(&planted) {
        fs.write(victim, b"not of the project").unwrap();
        memory.link(&dir().join(DIR).join(name), victim).unwrap();
    }
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Written);
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    folder.save(&demo_project()).unwrap();
    for victim in &victims {
        assert_eq!(fs.read(victim).unwrap(), b"not of the project");
    }
    // `.cache` itself a link: no cache.
    let memory = MemoryFs::shared();
    let fs: Fs = memory.clone();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let elsewhere = Path::new("/mem/elsewhere");
    fs.create_dir_all(elsewhere).unwrap();
    memory.link(&dir().join(DIR), elsewhere).unwrap();
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Files);
    folder.save(&demo_project()).unwrap();
    assert_eq!(fs.list(elsewhere).unwrap().len(), 0);
}

/// The manifest of the project folder `dir` on the disk.
fn manifest_in(dir: &Path) -> PathBuf {
    std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).find(|p| p.extension().is_some_and(|e| e == "oecproj")).unwrap()
}

/// The files below `dir` on the disk.
fn files_below(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(files_below(&path));
        } else {
            files.push(path);
        }
    }
    files.sort();
    files
}

#[test]
fn tools_that_only_read_a_folder_write_no_cache() {
    let dir = std::env::temp_dir().join(format!("openecraft-cache-{}-read-only", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    ProjectFolder::create(&dir.join("plant"), &demo_project()).unwrap();
    let manifest = manifest_in(&dir.join("plant"));
    let before = files_below(&dir.join("plant"));
    let (entry, after, loaded) = with_open_cache(ctx(), || {
        let entry = crate::projects::Entry::load(&manifest.to_string_lossy(), None);
        let folder = ProjectFolder::open(&manifest).unwrap();
        folder.export(&dir.join("plant.oec")).unwrap();
        folder.peek().unwrap();
        let after = files_below(&dir.join("plant"));
        folder.load().unwrap();
        (entry, after, files_below(&dir.join("plant")))
    });
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(entry.error, "");
    assert_eq!(after, before, "an index entry, an export and a peek read the folder only");
    assert!(loaded.len() > before.len(), "an open writes the cache");
}

#[test]
fn a_folder_opened_while_the_record_is_held_reads_its_cache_later() {
    // `recognise` opens the folder while it holds the computer's record (`whereabouts`): a
    // folder opened from its manifest in a build with an ID looks up the cache context when
    // the project is read, never when it is opened, or the open would wait for itself.
    working_copy::install(working_copy::Computer::new(|| 7), Some(working_copy::Store { read: Box::new(|| None), write: Box::new(|_| Ok(())) }));
    let dir = std::env::temp_dir().join(format!("openecraft-cache-{}-record", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    ProjectFolder::create(&dir.join("plant"), &demo_project()).unwrap();
    let manifest = manifest_in(&dir.join("plant"));
    let (done, wait) = std::sync::mpsc::channel();
    let opening = manifest.clone();
    std::thread::spawn(move || {
        // Only the folders of this thread have a build: those of the other tests keep none.
        OPENED_BUILD.with(|build| build.set(Some("test build")));
        let place = crate::store::layout::recognise(&opening);
        let folder = ProjectFolder::open(&opening).unwrap();
        let _ = done.send((place, folder.open_project(true).map(|(_, opened)| opened)));
    });
    let (place, opened) = wait.recv_timeout(std::time::Duration::from_secs(120)).expect("recognise and the open finish");
    // No record again, as before the test.
    working_copy::uninstall();
    assert_eq!(place, working_copy::Place::Known);
    assert_eq!(opened, Ok(Opened::Written));
    assert!(std::fs::read_dir(dir.join("plant").join(DIR)).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("open-")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Writes `prj` into the files of `folder` as another program does (a checkout, a merge):
/// the cache stays as it was.
fn checkout(folder: &ProjectFolder, prj: &Project) {
    with_cache(folder, None).save(prj).unwrap();
}

/// Takes the stamps of the files of `folder` anew past the resolution of the times, so
/// that the next open hashes only the files changed since (as a person's next open).
fn clean(folder: &ProjectFolder, fs: &Fs) {
    tick(fs);
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
}

/// The engineering files of pages `watched` read since it was cleared, without repeats.
fn page_files_read(watched: &Watched) -> BTreeSet<String> {
    let reads = watched.reads.lock().unwrap();
    reads.iter().map(|path| path.strip_prefix(dir()).unwrap_or(path).to_string_lossy().replace('\\', "/")).filter(|rel| sections::page_id(rel).is_some()).collect()
}

/// The open of `folder` takes the cache with the changed files (`Opened::Patched`), gives
/// the project of the files, and the next open takes the cache written so.
fn patched(folder: &ProjectFolder) -> Project {
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched);
    let files = from_files(folder);
    assert!(loaded.project == files, "the project of the patched cache differs from that of the files");
    let (again, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert!(again.project == files);
    loaded.project
}

#[test]
fn a_checkout_that_changes_three_pages_reads_three_page_files() {
    let watched = Arc::new(Watched::default());
    let fs: Fs = watched.clone();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let mut prj = folder.load().unwrap().project;
    clean(&folder, &fs);
    assert!(prj.pages.len() > 4);
    for pg in &mut prj.pages[1..4] {
        pg.name.push_str(" (checked out)");
    }
    checkout(&folder, &prj);
    watched.reads.lock().unwrap().clear();
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched);
    let three: BTreeSet<String> = prj.pages[1..4].iter().map(|pg| sections::page_section(pg.id)).collect();
    assert_eq!(page_files_read(&watched), three);
    assert!(loaded.project.pages[1..4].iter().all(|pg| pg.name.ends_with(" (checked out)")));
    assert!(loaded.project == from_files(&folder));
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
}

#[test]
fn what_only_a_file_put_back_uses_is_not_dropped_from_the_cache() {
    let fs: Fs = MemoryFs::shared();
    let mut prj = demo_project();
    prj.pages[0].function = "FX".into();
    let folder = folder_at(&fs, MANIFEST, &prj);
    // The page no longer names the structure row when the cache is written: the project drops
    // the row, its file still holds it.
    let page = dir().join(sections::page_section(prj.pages[0].id));
    let before = fs.read(&page).unwrap();
    let mut fields: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&before).unwrap();
    assert!(fields.remove("function").is_some());
    fs.write(&page, serde_json::to_string_pretty(&fields).unwrap().as_bytes()).unwrap();
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Written);
    assert!(loaded.project.structures.segments.iter().all(|row| row.identifier != "FX"));
    // The page put back (`git checkout` of the file): its row is there again.
    fs.write(&page, &before).unwrap();
    assert_eq!(patched(&folder).pages[0].function, "FX");
}

#[test]
fn a_field_of_a_drawing_this_version_does_not_know_stays_as_in_a_full_open() {
    let fs: Fs = MemoryFs::shared();
    let prj = with_document();
    let folder = folder_at(&fs, MANIFEST, &prj);
    let drawing = dir().join(graphics::path(prj.pages.last().unwrap().id));
    let mut fields: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&fs.read(&drawing).unwrap()).unwrap();
    fields.insert("of_a_later_version".into(), serde_json::json!([1, 2]));
    fs.write(&drawing, serde_json::to_string_pretty(&fields).unwrap().as_bytes()).unwrap();
    assert!(!from_files(&folder).pages.last().unwrap().extra.is_empty());
    for _ in 0..2 {
        same_as_files(&folder);
    }
}

#[test]
fn a_page_added_and_one_removed_patch_the_cache() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &with_document());
    let mut prj = folder.load().unwrap().project;
    let gone = prj.pages.remove(1);
    let id = prj.new_id();
    prj.pages.insert(2, Page::new(id, "99", "Added", PageKind::Schematic));
    checkout(&folder, &prj);
    let opened = patched(&folder);
    assert!(opened.pages.iter().all(|pg| pg.id != gone.id));
    assert_eq!(opened.pages[2].id, id);
}

#[test]
fn the_order_of_the_pages_changed_in_the_index_reads_no_page_file() {
    let watched = Arc::new(Watched::default());
    let fs: Fs = watched.clone();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let mut prj = folder.load().unwrap().project;
    clean(&folder, &fs);
    prj.pages.swap(0, 2);
    checkout(&folder, &prj);
    watched.reads.lock().unwrap().clear();
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched);
    assert_eq!(page_files_read(&watched), BTreeSet::new(), "only the index changed");
    let ids = |prj: &Project| prj.pages.iter().map(|pg| pg.id).collect::<Vec<_>>();
    assert_eq!(ids(&loaded.project), ids(&prj));
    assert!(loaded.project == from_files(&folder));
}

#[test]
fn a_group_file_changed_by_a_merge_patches_the_cache() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    assert!(!folder.load().unwrap().project.cables.is_empty());
    let group = fs.list(&dir().join("data/cables")).unwrap().into_iter().find(|e| e.name.ends_with(".json") && e.name != "order.json").unwrap();
    let mut records: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&fs.read(&group.path).unwrap()).unwrap();
    for record in records.values_mut() {
        record["description"] = "merged".into();
    }
    fs.write(&group.path, serde_json::to_string_pretty(&records).unwrap().as_bytes()).unwrap();
    let opened = patched(&folder);
    assert!(opened.cables.iter().any(|c| c.description == "merged"));
}

#[test]
fn a_structure_row_renamed_in_its_file_renames_it_on_every_page() {
    let watched = Arc::new(Watched::default());
    let fs: Fs = watched.clone();
    let mut prj = demo_project();
    for pg in &mut prj.pages {
        pg.function = "FX".into();
    }
    let folder = folder_at(&fs, MANIFEST, &prj);
    folder.load().unwrap();
    clean(&folder, &fs);
    let rows = dir().join("data/structures.json");
    let text = String::from_utf8(fs.read(&rows).unwrap()).unwrap();
    assert!(text.contains("\"FX\""));
    for pg in fs.list(&dir().join("pages")).unwrap() {
        assert!(!String::from_utf8(fs.read(&pg.path).unwrap()).unwrap().contains("\"FX\""), "the pages name the row by its id");
    }
    fs.write(&rows, text.replace("\"FX\"", "\"FY\"").as_bytes()).unwrap();
    watched.reads.lock().unwrap().clear();
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched);
    assert_eq!(page_files_read(&watched), BTreeSet::new(), "no page file changed");
    assert!(loaded.project.pages.iter().all(|pg| pg.function == "FY"));
    assert!(loaded.project == from_files(&folder));
}

#[test]
fn a_file_that_cannot_be_taken_alone_reads_every_file() {
    // A page file that holds its graphics, as one of a layout before graphics files.
    let fs: Fs = MemoryFs::shared();
    let prj = with_document();
    let folder = folder_at(&fs, MANIFEST, &prj);
    folder.load().unwrap();
    let id = prj.pages.last().unwrap().id;
    let (page, drawing) = (dir().join(sections::page_section(id)), dir().join(graphics::path(id)));
    let mut fields: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&fs.read(&page).unwrap()).unwrap();
    let drawn: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&fs.read(&drawing).unwrap()).unwrap();
    fields.extend(drawn);
    fs.write(&page, serde_json::to_string_pretty(&fields).unwrap().as_bytes()).unwrap();
    fs.remove_file(&drawing).unwrap();
    same_as_files(&folder);
    assert!(from_files(&folder).pages.last().unwrap().graphics().document().is_some(), "the drawing is read from the page file");
    // An index of an older layout.
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    folder.load().unwrap();
    let index = dir().join("project.json");
    let mut value: serde_json::Value = serde_json::from_slice(&fs.read(&index).unwrap()).unwrap();
    value["layout"] = (storage::LAYOUT - 1).into();
    fs.write(&index, serde_json::to_string_pretty(&value).unwrap().as_bytes()).unwrap();
    same_as_files(&folder);
}

#[test]
fn a_changed_file_with_merge_markers_is_refused_as_without_the_cache() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    folder.load().unwrap();
    let page = dir().join(sections::page_section(demo_project().pages[0].id));
    let text = String::from_utf8(fs.read(&page).unwrap()).unwrap();
    let merged = format!("<<<<<<< ours\n{text}=======\n{text}>>>>>>> theirs\n");
    fs.write(&page, merged.as_bytes()).unwrap();
    assert!(with_cache(&folder, None).peek().is_err());
    same_as_files(&folder);
}

#[test]
fn a_read_only_open_patches_the_cache_without_writing_it() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let mut prj = folder.load().unwrap().project;
    let before = fs.read(&cache_path()).unwrap();
    prj.pages[0].name.push_str(" (checked out)");
    checkout(&folder, &prj);
    let (loaded, opened) = folder.open_project(false).unwrap();
    assert_eq!(opened, Opened::Patched);
    assert!(loaded.project == from_files(&folder));
    assert_eq!(fs.read(&cache_path()).unwrap(), before, "a read-only open writes no cache");
}

#[test]
fn files_left_by_the_system_or_a_merge_tool_do_not_turn_off_the_patched_open() {
    let watched = Arc::new(Watched::default());
    let fs: Fs = watched.clone();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let mut prj = folder.load().unwrap().project;
    clean(&folder, &fs);
    prj.pages[0].name.push_str(" (checked out)");
    checkout(&folder, &prj);
    let page = sections::page_section(prj.pages[0].id);
    fs.write(&dir().join("pages/.DS_Store"), b"\0\0\0\x01Bud1").unwrap();
    fs.write(&dir().join(format!("{page}.orig")), b"<<<<<<< ours\n").unwrap();
    fs.write(&dir().join("data/x.json.orig"), b"<<<<<<< ours\n").unwrap();
    watched.reads.lock().unwrap().clear();
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched);
    assert_eq!(page_files_read(&watched), BTreeSet::from([page]));
    assert!(loaded.project.pages[0].name.ends_with(" (checked out)"));
    assert!(loaded.project == from_files(&folder));
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    // Only such files changed: the cache is taken with their stamps.
    fs.write(&dir().join("data/x.json.orig"), b"changed").unwrap();
    patched(&folder);
}

#[test]
fn page_files_the_index_does_not_list_take_the_same_place_as_in_a_full_open() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    folder.load().unwrap();
    let index = dir().join("project.json");
    let mut value: serde_json::Value = serde_json::from_slice(&fs.read(&index).unwrap()).unwrap();
    let pages = value["pages"].as_array_mut().unwrap();
    assert!(pages.len() > 3);
    // Two pages a merge left out of the order, as files of their own still there.
    let (first, third) = (pages[0].clone(), pages[2].clone());
    pages.retain(|stem| *stem != first && *stem != third);
    fs.write(&index, serde_json::to_string_pretty(&value).unwrap().as_bytes()).unwrap();
    let opened = patched(&folder);
    let ids = |prj: &Project| prj.pages.iter().map(|pg| pg.id).collect::<Vec<_>>();
    assert_eq!(ids(&opened), ids(&from_files(&folder)));
    let last: BTreeSet<String> = opened.pages[opened.pages.len() - 2..].iter().map(|pg| pg.id.to_string()).collect();
    assert_eq!(last, BTreeSet::from([first.as_str().unwrap().to_string(), third.as_str().unwrap().to_string()]), "the unlisted pages come last");
}

/// A file system in memory on a slow share: every call in `.cache/` sleeps, and waits while
/// the share is shut ([`Slow::shut`]).
#[derive(Debug, Default)]
struct Slow {
    inner: Arc<MemoryFs>,
    shut: Mutex<bool>,
    opened: std::sync::Condvar,
}

impl Slow {
    fn pass(&self, path: &Path) {
        if !path.components().any(|c| c.as_os_str() == DIR) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
        let mut shut = self.shut.lock().unwrap();
        while *shut {
            shut = self.opened.wait(shut).unwrap();
        }
    }

    fn shut(&self, shut: bool) {
        *self.shut.lock().unwrap() = shut;
        self.opened.notify_all();
    }
}

impl FileSystem for Slow {
    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        self.pass(path);
        self.inner.read(path)
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.pass(path);
        self.inner.write(path, bytes)
    }
    fn create_new(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.pass(path);
        self.inner.create_new(path, bytes)
    }
    fn append(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.pass(path);
        self.inner.append(path, bytes)
    }
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.pass(to);
        self.inner.rename(from, to)
    }
    fn remove_file(&self, path: &Path) -> std::io::Result<()> {
        self.pass(path);
        self.inner.remove_file(path)
    }
    fn remove_dir(&self, path: &Path) -> std::io::Result<()> {
        self.pass(path);
        self.inner.remove_dir(path)
    }
    fn create_dir_all(&self, path: &Path) -> std::io::Result<()> {
        self.pass(path);
        self.inner.create_dir_all(path)
    }
    fn list(&self, dir: &Path) -> std::io::Result<Vec<Entry>> {
        self.pass(dir);
        self.inner.list(dir)
    }
    fn stat(&self, path: &Path) -> std::io::Result<Stat> {
        self.pass(path);
        self.inner.stat(path)
    }
    fn flush(&self, path: &Path) -> std::io::Result<()> {
        self.inner.flush(path)
    }
    fn canonicalize(&self, path: &Path) -> std::io::Result<PathBuf> {
        self.inner.canonicalize(path)
    }
    fn link_target(&self, path: &Path) -> Option<PathBuf> {
        self.inner.link_target(path)
    }
    fn id(&self) -> u64 {
        self.inner.id()
    }
}

/// The writer of jobs on threads of their own, as the editor's.
fn on_threads() -> Writer {
    Writer::jobs(Runner::new(|work| drop(std::thread::spawn(work)), || {}))
}

/// Waits until the writes `writer` was handed are over.
fn finish(writer: &Writer) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while writer.busy() {
        assert!(std::time::Instant::now() < end, "the writes of the cache do not end");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// `folder` with its cache written by `writer`.
fn written_by(folder: &ProjectFolder, writer: &Writer) -> ProjectFolder {
    let mut folder = folder.clone();
    folder.writer = Some(writer.clone());
    folder
}

/// Runs the writes `writer` holds, in their order; their results.
fn run_held(writer: &Writer) -> Vec<Result<bool, String>> {
    writer.take_held().into_iter().map(|write| write.run(&|| false)).collect()
}

#[test]
fn the_window_never_waits_for_the_cache_on_a_slow_file_system() {
    let slow = Arc::new(Slow::default());
    let fs: Fs = slow.clone();
    let writer = on_threads();
    let folder = written_by(&folder_at(&fs, MANIFEST, &demo_project()), &writer);
    let mut prj = folder.load().unwrap().project;
    finish(&writer);
    let before = slow.inner.read(&cache_path()).unwrap();
    // The share stops answering for `.cache/`: the save of the window returns all the same.
    slow.shut(true);
    prj.pages[0].name.push_str(" (edited)");
    let (done, saved) = std::sync::mpsc::channel();
    let saving = folder.clone();
    std::thread::spawn(move || done.send(saving.save(&prj).map(|_| prj)).unwrap());
    let prj = saved.recv_timeout(std::time::Duration::from_secs(30)).expect("the save waited for the cache").unwrap();
    assert!(writer.busy(), "the cache is written beside the window");
    assert!(slow.inner.read(&cache_path()).unwrap() == before, "the cache before stays until the write is over");
    slow.shut(false);
    finish(&writer);
    let (cached, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert!(cached.project == from_files(&folder));
    assert!(cached.project.pages[0].name == prj.pages[0].name);
}

#[test]
fn a_write_cancelled_halfway_leaves_the_old_cache_valid() {
    let fs: Fs = MemoryFs::shared();
    let writer = Writer::held();
    let folder = written_by(&folder_at(&fs, MANIFEST, &with_document()), &writer);
    let mut prj = folder.load().unwrap().project;
    assert_eq!(run_held(&writer), [Ok(true)]);
    let before = fs.read(&cache_path()).unwrap();
    prj.pages[0].name.push_str(" (edited)");
    folder.save(&prj).unwrap();
    let mut held = writer.take_held();
    assert_eq!(held.len(), 1);
    // Cancelled after some of the sections went into the temporary file.
    let (asked, begun) = (std::cell::Cell::new(0), std::cell::Cell::new(false));
    let cancel = || {
        asked.set(asked.get() + 1);
        let temporary = fs.list(&dir().join(DIR)).unwrap().iter().any(|e| e.name.ends_with(".tmp"));
        begun.set(begun.get() || temporary);
        asked.get() > 3
    };
    assert_eq!(held.remove(0).run(&cancel), Err(STOPPED.to_string()));
    assert!(begun.get(), "the write had begun");
    assert!(fs.read(&cache_path()).unwrap() == before, "the cache before is as it was");
    let left: Vec<String> = fs.list(&dir().join(DIR)).unwrap().into_iter().map(|e| e.name).filter(|name| name.ends_with(".tmp")).collect();
    assert!(left.is_empty(), "temporary files left: {left:?}");
    // The old cache is read with the files the save changed.
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched);
    assert!(loaded.project == from_files(&folder));
}

#[test]
fn a_newer_write_of_a_folder_stops_the_older_one() {
    let fs: Fs = MemoryFs::shared();
    let writer = Writer::held();
    let folder = written_by(&folder_at(&fs, MANIFEST, &demo_project()), &writer);
    let mut prj = folder.load().unwrap().project;
    run_held(&writer);
    prj.pages[0].name.push_str(" (first)");
    folder.save(&prj).unwrap();
    prj.pages[1].name.push_str(" (second)");
    folder.save(&prj).unwrap();
    let mut held = writer.take_held();
    assert_eq!(held.len(), 2);
    let older = held.remove(0);
    assert_eq!(held.remove(0).run(&|| false), Ok(true));
    let newest = fs.read(&cache_path()).unwrap();
    assert_eq!(older.run(&|| false), Err(STOPPED.to_string()), "the older write never renames over the newer");
    assert!(fs.read(&cache_path()).unwrap() == newest);
    let (cached, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert!(cached.project.pages[1].name.ends_with(" (second)"));
}

#[test]
fn a_read_only_client_never_writes_the_cache() {
    let fs: Fs = MemoryFs::shared();
    let writer = Writer::held();
    let folder = written_by(&folder_at(&fs, MANIFEST, &demo_project()), &writer);
    // Reading a folder writes no cache, also when its files changed since a cache was written.
    let prj = folder.peek().unwrap().project;
    assert!(writer.take_held().is_empty() && !fs.exists(&dir().join(DIR)));
    folder.load().unwrap();
    run_held(&writer);
    let mut changed = prj.clone();
    changed.pages[0].name.push_str(" (checked out)");
    checkout(&folder, &changed);
    tick(&fs);
    let before = fs.read(&cache_path()).unwrap();
    assert!(folder.peek().unwrap().project == from_files(&folder));
    assert!(writer.take_held().is_empty() && fs.read(&cache_path()).unwrap() == before);
    // A folder this process only read has no saved state to write.
    let copy = Path::new("/mem/copy/plant/Plant.oecproj");
    copy_dir(&fs, dir(), copy.parent().unwrap());
    let reader = written_by(&with_cache(&ProjectFolder::open_in(&fs, copy).unwrap(), Some(ctx())), &writer);
    let read = reader.peek().unwrap().project;
    assert!(read == from_files(&reader) && reader.refresh_cache().is_none());
    // Nor does a folder without a cache.
    let without = written_by(&with_cache(&folder, None), &writer);
    without.save(&changed).unwrap();
    assert!(without.refresh_cache().is_none() && writer.take_held().is_empty());
}

#[test]
fn an_edit_after_a_save_then_a_cache_write_and_a_kill_reopens_with_the_files_project() {
    let fs: Fs = MemoryFs::shared();
    let writer = Writer::held();
    let folder = written_by(&folder_at(&fs, MANIFEST, &demo_project()), &writer);
    let read = folder.load().unwrap().project;
    run_held(&writer);
    let mut saved = read.clone();
    saved.pages[0].name.push_str(" (saved)");
    folder.save(&saved).unwrap();
    // An edit committed after the save, before the write of the save's cache runs.
    let mut edited = saved.clone();
    edited.pages[1].name.push_str(" (committed)");
    folder.commit(&crate::store::Changeset::between(Some(&saved), &edited).unwrap()).unwrap();
    assert_eq!(run_held(&writer), [Ok(true)], "the save's state is written");
    // An edit that never reached the files.
    let mut unsaved = edited.clone();
    unsaved.pages[2].name.push_str(" (not saved)");
    // The program is killed: a new one reopens the folder.
    drop(unsaved);
    let reopened = with_cache(&ProjectFolder::open_in(&fs, Path::new(MANIFEST)).unwrap(), Some(ctx()));
    let (loaded, opened) = reopened.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched, "the cache of the save with the file the commit changed");
    assert!(loaded.project == from_files(&folder));
    assert!(loaded.project.pages[1].name.ends_with(" (committed)") && !loaded.project.pages[2].name.ends_with(" (not saved)"));
    // The reopen kept the patched cache: a refresh from the files finds nothing to write.
    let commit = folder.refresh_cache().unwrap();
    assert_eq!(commit.run(&|| false), Ok(false));
    let (loaded, opened) = reopened.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert!(loaded.project == from_files(&folder));
}

#[test]
fn a_save_followed_by_an_open_reads_no_file() {
    let watched = Arc::new(Watched::default());
    let fs: Fs = watched.clone();
    let writer = Writer::held();
    let folder = written_by(&folder_at(&fs, MANIFEST, &demo_project()), &writer);
    let mut prj = folder.load().unwrap().project;
    run_held(&writer);
    prj.pages[0].name.push_str(" (edited)");
    folder.save(&prj).unwrap();
    // The write of the save's cache runs a moment later, beside the window.
    tick(&fs);
    assert_eq!(run_held(&writer), [Ok(true)]);
    watched.reads.lock().unwrap().clear();
    let (loaded, opened) = folder.open_project(true).unwrap();
    let reads = watched.reads.lock().unwrap().clone();
    assert_eq!(opened, Opened::Cache);
    assert!(loaded.project == from_files(&folder));
    let project_files: Vec<String> = reads
        .iter()
        .map(|path| path.strip_prefix(dir()).unwrap_or(path).to_string_lossy().replace('\\', "/"))
        // The cache only: no page, drawing or other file of the project, nor the journal of a
        // fold a crash stopped.
        .filter(|rel| !rel.starts_with(&format!("{DIR}/")) && !rel.starts_with("journal/") && rel != crate::store::fold::JOURNAL)
        .collect();
    assert!(project_files.is_empty(), "files read: {project_files:?}");
    assert!(writer.take_held().is_empty(), "nothing to write again");
}

#[test]
fn the_cache_after_a_commit_is_read_from_the_files_it_wrote() {
    let fs: Fs = MemoryFs::shared();
    let writer = Writer::held();
    let folder = written_by(&folder_at(&fs, MANIFEST, &demo_project()), &writer);
    let read = folder.load().unwrap().project;
    run_held(&writer);
    tick(&fs);
    let mut edited = read.clone();
    edited.pages[0].name.push_str(" (committed)");
    edited.pages[1].name.push_str(" (committed)");
    // Another program changed a file the commit would write: it is kept.
    let page = dir().join(sections::page_section(read.pages[0].id));
    let text = String::from_utf8(fs.read(&page).unwrap()).unwrap().replacen("\"name\": \"", "\"name\": \"Theirs ", 1);
    fs.write(&page, text.as_bytes()).unwrap();
    let saved = folder.commit(&crate::store::Changeset::between(Some(&read), &edited).unwrap()).unwrap();
    assert_eq!(saved.foreign, 1);
    assert!(writer.take_held().is_empty(), "a commit hands over no write of its own");
    // The folder holds their page and the committed one, not the project in memory.
    assert_eq!(folder.refresh_cache().unwrap().run(&|| false), Ok(true));
    let (cached, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert!(cached.project == from_files(&folder));
    assert!(cached.project.pages[0].name.starts_with("Theirs ") && cached.project.pages[1].name.ends_with(" (committed)"));
    // Nothing changed since: the refresh writes nothing.
    tick(&fs);
    folder.open_project(true).unwrap();
    run_held(&writer);
    let before = fs.read(&cache_path()).unwrap();
    assert_eq!(folder.refresh_cache().unwrap().run(&|| false), Ok(false));
    assert!(fs.read(&cache_path()).unwrap() == before);
}

/// What [`Hooked`] does once, before the first read or new file whose path it matches.
type Hook = (Box<dyn Fn(&Path) -> bool + Send>, Box<dyn FnOnce() + Send>);

/// A file system in memory where something else happens in the middle of a write or read
/// ([`Hooked::on`]): another write of the window, or of another thread.
#[derive(Default)]
struct Hooked {
    inner: Arc<MemoryFs>,
    hook: Mutex<Option<Hook>>,
}

impl fmt::Debug for Hooked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Hooked")
    }
}

impl Hooked {
    /// Runs `then` before the first read or new file whose path `at` matches.
    fn on(&self, at: impl Fn(&Path) -> bool + Send + 'static, then: impl FnOnce() + Send + 'static) {
        *self.hook.lock().unwrap() = Some((Box::new(at), Box::new(then)));
    }

    fn pass(&self, path: &Path) {
        let hook = {
            let mut hook = self.hook.lock().unwrap();
            if hook.as_ref().is_some_and(|(at, _)| at(path)) { hook.take() } else { None }
        };
        if let Some((_, then)) = hook {
            then();
        }
    }
}

impl FileSystem for Hooked {
    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        self.pass(path);
        self.inner.read(path)
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.inner.write(path, bytes)
    }
    fn create_new(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.pass(path);
        self.inner.create_new(path, bytes)
    }
    fn append(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.inner.append(path, bytes)
    }
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.inner.rename(from, to)
    }
    fn remove_file(&self, path: &Path) -> std::io::Result<()> {
        self.inner.remove_file(path)
    }
    fn remove_dir(&self, path: &Path) -> std::io::Result<()> {
        self.inner.remove_dir(path)
    }
    fn create_dir_all(&self, path: &Path) -> std::io::Result<()> {
        self.inner.create_dir_all(path)
    }
    fn list(&self, dir: &Path) -> std::io::Result<Vec<Entry>> {
        self.inner.list(dir)
    }
    fn stat(&self, path: &Path) -> std::io::Result<Stat> {
        self.inner.stat(path)
    }
    fn flush(&self, path: &Path) -> std::io::Result<()> {
        self.inner.flush(path)
    }
    fn canonicalize(&self, path: &Path) -> std::io::Result<PathBuf> {
        self.inner.canonicalize(path)
    }
    fn link_target(&self, path: &Path) -> Option<PathBuf> {
        self.inner.link_target(path)
    }
    fn id(&self) -> u64 {
        self.inner.id()
    }
}

#[test]
fn a_save_while_a_refresh_reads_the_files_stops_the_refresh() {
    let hooked = Arc::new(Hooked::default());
    let fs: Fs = hooked.clone();
    let writer = Writer::held();
    let folder = written_by(&folder_at(&fs, MANIFEST, &demo_project()), &writer);
    let read = folder.load().unwrap().project;
    run_held(&writer);
    tick(&fs);
    let mut edited = read.clone();
    edited.pages[0].name.push_str(" (committed)");
    folder.commit(&crate::store::Changeset::between(Some(&read), &edited).unwrap()).unwrap();
    let refresh = folder.refresh_cache().unwrap();
    // While the refresh reads the page the commit changed, the window saves the folder in full.
    let mut saved = edited.clone();
    saved.pages[1].name.push_str(" (saved)");
    let saving = folder.clone();
    let page = sections::page_section(read.pages[0].id);
    hooked.on(move |path| path.ends_with(&page), move || {
        saving.save(&saved).unwrap();
    });
    assert_eq!(refresh.run(&|| false), Err(STOPPED.to_string()), "the refresh handed out before the save stops");
    assert_eq!(run_held(&writer), [Ok(true)], "the save's write is the newest of the folder");
    let (cached, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert!(cached.project == from_files(&folder));
    assert!(cached.project.pages[0].name.ends_with(" (committed)") && cached.project.pages[1].name.ends_with(" (saved)"));
}

#[test]
fn a_refresh_cancelled_while_it_writes_leaves_the_old_cache() {
    let fs: Fs = MemoryFs::shared();
    let writer = Writer::held();
    let folder = written_by(&folder_at(&fs, MANIFEST, &demo_project()), &writer);
    let read = folder.load().unwrap().project;
    run_held(&writer);
    tick(&fs);
    let before = fs.read(&cache_path()).unwrap();
    let mut edited = read.clone();
    edited.pages[0].name.push_str(" (committed)");
    folder.commit(&crate::store::Changeset::between(Some(&read), &edited).unwrap()).unwrap();
    // The job of the refresh is cancelled once its temporary file was begun.
    let begun = || fs.list(&dir().join(DIR)).unwrap().iter().any(|e| e.name.ends_with(".tmp"));
    assert_eq!(folder.refresh_cache().unwrap().run(&begun), Err(STOPPED.to_string()));
    assert!(fs.read(&cache_path()).unwrap() == before, "the cache before is as it was");
    assert!(!begun(), "no temporary file is left");
}

#[test]
fn an_open_write_stopped_by_a_save_leaves_the_cache_folder_to_the_save() {
    let hooked = Arc::new(Hooked::default());
    let fs: Fs = hooked.clone();
    let writer = Writer::held();
    let folder = written_by(&folder_at(&fs, MANIFEST, &demo_project()), &writer);
    // The first open makes `.cache/` for its write.
    let mut prj = folder.load().unwrap().project;
    let mut held = writer.take_held();
    assert_eq!(held.len(), 1);
    let open = held.remove(0);
    prj.pages[0].name.push_str(" (saved)");
    folder.save(&prj).unwrap();
    // The open's write ends, stopped by the save's, just after the save's made `.cache/` again.
    hooked.on(
        |path| path.parent().is_some_and(|p| p.ends_with(DIR)) && path.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".gitignore")),
        move || assert_eq!(open.run(&|| false), Err(STOPPED.to_string())),
    );
    assert_eq!(run_held(&writer), [Ok(true)], "the save's write finds its folder");
    let (cached, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert!(cached.project.pages[0].name.ends_with(" (saved)"));
}

#[test]
fn a_refresh_stopped_by_a_newer_write_leaves_the_cache_folder_it_made() {
    let hooked = Arc::new(Hooked::default());
    let fs: Fs = hooked.clone();
    let writer = Writer::held();
    let folder = written_by(&folder_at(&fs, MANIFEST, &demo_project()), &writer);
    let read = folder.load().unwrap().project;
    run_held(&writer);
    // No cache yet, and a page file the refresh cannot read: it makes `.cache/` and writes nothing.
    for entry in fs.list(&dir().join(DIR)).unwrap() {
        fs.remove_file(&entry.path).unwrap();
    }
    fs.remove_dir(&dir().join(DIR)).unwrap();
    let page = sections::page_section(read.pages[0].id);
    fs.write(&dir().join(&page), b"{ not a page").unwrap();
    let refresh = folder.refresh_cache().unwrap();
    // While it reads, a save hands out the newest write, which begins in the `.cache/` there.
    let newer = folder.clone();
    hooked.on(move |path| path.ends_with(&page), move || drop(newer.refresh_cache()));
    assert!(refresh.run(&|| false).is_err());
    assert!(fs.is_dir(&dir().join(DIR)), "the stopped refresh left `.cache/` to the newer write");
}

/// [`with_document`] with a line drawn on every page.
fn drawn() -> Project {
    let mut prj = with_document();
    for i in 0..prj.pages.len() {
        let id = prj.new_id();
        prj.pages[i].graphics_mut().shapes_mut().push(Shape { id, ..Default::default() });
    }
    prj
}

/// The graphics files and the embedded files `watched` read since it was cleared.
fn drawings_read(watched: &Watched) -> Vec<String> {
    let reads = watched.reads.lock().unwrap();
    let rel = reads.iter().map(|path| path.strip_prefix(dir()).unwrap_or(path).to_string_lossy().replace('\\', "/"));
    rel.filter(|rel| rel.ends_with(graphics::EXT) || rel.starts_with("documents/")).collect()
}

/// Plan 3.27 PR 11: the cache knows the drawing of every page (the hash, the drawn IDs and the
/// embedded files it names), so an open from it reads no graphics file and keeps every
/// drawing on disk; showing a page reads its file alone.
#[test]
fn an_open_from_the_cache_reads_no_graphics_file() {
    let watched = Arc::new(Watched::default());
    let fs: Fs = watched.clone();
    let prj = drawn();
    let folder = folder_at(&fs, MANIFEST, &prj);
    folder.load().unwrap();
    clean(&folder, &fs);
    watched.reads.lock().unwrap().clear();
    let (mut loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert_eq!(drawings_read(&watched), Vec::<String>::new());
    assert!(loaded.project.pages.iter().all(|pg| pg.graphics_on_disk().is_some() && pg.graphics_if_loaded().is_none()), "every drawing stays on disk");
    loaded.project.normalize();
    let source = folder.graphics();
    assert_eq!(source.loaded(), 0, "the IDs come from the cache");
    assert!(loaded.project.pages.iter().zip(&prj.pages).all(|(pg, drawn)| pg.drawn_ids() == drawn.drawn_ids()), "the drawn IDs come from the cache");
    assert_eq!(source.loaded(), 0);
    let doc = loaded.project.pages.last().unwrap();
    assert_eq!(doc.graphics().document().map(|d| d.name.as_str()), Some("sheet.pdf"));
    assert_eq!((source.loaded(), drawings_read(&watched).len()), (1, 2), "the page shown reads its drawing and the file it names");
    assert!(loaded.project == from_files(&folder));
}

#[test]
fn a_drawing_changed_since_the_cache_is_the_only_one_read() {
    let watched = Arc::new(Watched::default());
    let fs: Fs = watched.clone();
    let prj = drawn();
    let folder = folder_at(&fs, MANIFEST, &prj);
    folder.load().unwrap();
    clean(&folder, &fs);
    let mut theirs = prj.clone();
    let id = theirs.new_id();
    theirs.pages[1].graphics_mut().shapes_mut().push(Shape { id, ..Default::default() });
    let changed = graphics::path(prj.pages[1].id);
    fs.write(&dir().join(&changed), &storage::graphics_file(theirs.pages[1].graphics()).unwrap()).unwrap();
    watched.reads.lock().unwrap().clear();
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Patched);
    assert_eq!(drawings_read(&watched).into_iter().collect::<BTreeSet<_>>(), BTreeSet::from([changed.clone()]));
    assert!(loaded.project.pages[1].drawn_ids().contains(&id), "the drawn IDs of the file read");
    assert!(loaded.project == from_files(&folder));
    clean(&folder, &fs);
    watched.reads.lock().unwrap().clear();
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    assert_eq!(drawings_read(&watched), Vec::<String>::new(), "the patched cache knows the drawing read");
}

#[test]
fn an_embedded_file_of_a_drawing_gone_since_the_cache_is_a_miss_without_reading_the_drawing() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &drawn());
    folder.load().unwrap();
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    let document = fs.list(&dir().join("documents")).unwrap().remove(0);
    fs.remove_file(&document.path).unwrap();
    same_as_files(&folder);
}

#[test]
fn a_cache_that_does_not_know_the_drawings_reads_them_and_learns_them() {
    let watched = Arc::new(Watched::default());
    let fs: Fs = watched.clone();
    let folder = folder_at(&fs, MANIFEST, &drawn());
    folder.load().unwrap();
    // A cache of the build before: no drawings in its files.
    let cached = read(&*fs, dir(), &ctx(), FOLDER_LAYOUT).unwrap();
    let files = Files { drawings: BTreeMap::new(), ..cached.files.clone() };
    write_parts(&*fs, dir(), &ctx(), FOLDER_LAYOUT, cached.codec(), &files, &cached.sections().collect::<Vec<_>>(), &|| false).unwrap();
    watched.reads.lock().unwrap().clear();
    let (loaded, opened) = folder.open_project(true).unwrap();
    assert!(matches!(opened, Opened::Cache), "{opened:?}");
    assert!(drawings_read(&watched).iter().any(|rel| rel.ends_with(graphics::EXT)), "the drawings are read for their IDs");
    assert!(loaded.project == from_files(&folder));
    // The open wrote the cache again with what it read.
    tick(&fs);
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    watched.reads.lock().unwrap().clear();
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Cache);
    assert_eq!(drawings_read(&watched), Vec::<String>::new());
}

/// Review of PR 11: the cache a save writes records the drawings as the next open makes them, a
/// damaged one and one shown whose file another program wrote in another form too, so that the
/// open after the save does not write the cache again.
#[test]
fn a_save_records_the_drawings_as_the_next_open_makes_them() {
    let fs: Fs = MemoryFs::shared();
    let writer = Writer::held();
    let prj = drawn();
    let folder = written_by(&folder_at(&fs, MANIFEST, &prj), &writer);
    fs.write(&dir().join(graphics::path(prj.pages[0].id)), b"{ damaged").unwrap();
    let other = dir().join(graphics::path(prj.pages[1].id));
    let mut content = fs.read(&other).unwrap();
    content.extend_from_slice(b"\n\n");
    fs.write(&other, &content).unwrap();
    let mut loaded = folder.load().unwrap().project;
    run_held(&writer);
    // Page 1 shown, not edited; page 2 edited.
    assert_eq!(loaded.pages[1].graphics().shapes().len(), 1);
    loaded.pages[2].name.push_str(" (edited)");
    folder.save(&loaded).unwrap();
    tick(&fs);
    assert_eq!(run_held(&writer), [Ok(true)]);
    let (_, opened) = folder.open_project(true).unwrap();
    assert_eq!(opened, Opened::Cache);
    assert!(writer.take_held().is_empty(), "nothing to write again");
}

/// Review of PR 11: the highest ID of a drawing known only from the cache (another program drew
/// it, the page stays on disk) is never handed out again, after the patched open and after an
/// open from the cache.
#[test]
fn an_id_of_a_drawing_left_on_disk_is_never_given_again() {
    let fs: Fs = MemoryFs::shared();
    let prj = drawn();
    let folder = folder_at(&fs, MANIFEST, &prj);
    folder.load().unwrap();
    clean(&folder, &fs);
    let mut theirs = prj.clone();
    for _ in 0..1_000 {
        theirs.new_id();
    }
    let id = theirs.new_id();
    theirs.pages[1].graphics_mut().shapes_mut().push(Shape { id, ..Default::default() });
    fs.write(&dir().join(graphics::path(prj.pages[1].id)), &storage::graphics_file(theirs.pages[1].graphics()).unwrap()).unwrap();
    let source = folder.graphics();
    for expected in [Opened::Patched, Opened::Cache] {
        let (loaded, opened) = folder.open_project(true).unwrap();
        assert_eq!(opened, expected);
        let mut prj = loaded.project;
        assert!(prj.pages[1].graphics_if_loaded().is_none(), "the drawing stays on disk");
        let new = prj.new_id();
        assert!(crate::objectid::counter_of(new) > crate::objectid::counter_of(id), "{new} after {id} ({expected:?})");
        tick(&fs);
    }
    assert_eq!(source.loaded(), 0);
}

/// Review of PR 11: the project a refresh reads (held while it writes the cache) keeps its pages
/// on disk with a source of its own, so that a save meanwhile loads only the drawings of the
/// pages the session holds, not those of the refresh.
#[test]
fn a_save_while_a_refresh_writes_the_cache_loads_no_drawing_of_the_refresh() {
    let hooked = Arc::new(Hooked::default());
    let fs: Fs = hooked.clone();
    let writer = Writer::held();
    let folder = written_by(&folder_at(&fs, MANIFEST, &drawn()), &writer);
    let read = folder.load().unwrap().project;
    run_held(&writer);
    tick(&fs);
    let mut edited = read.clone();
    let id = edited.new_id();
    edited.pages[1].graphics_mut().shapes_mut().push(Shape { id, ..Default::default() });
    let changes = crate::store::Changeset::between(Some(&read), &edited).unwrap();
    let source = folder.graphics();
    let loaded = source.loaded();
    // No cache: the refresh reads the files and writes the cache of the project it read.
    for entry in fs.list(&dir().join(DIR)).unwrap() {
        fs.remove_file(&entry.path).unwrap();
    }
    let refresh = folder.refresh_cache().unwrap();
    let saving = folder.clone();
    let is_cache_write = |path: &Path| path.extension().is_some_and(|e| e == "tmp") && !path.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".oecclock"));
    hooked.on(is_cache_write, move || {
        saving.commit(&changes).unwrap();
    });
    let _ = refresh.run(&|| false);
    assert!(hooked.hook.lock().unwrap().is_none(), "the save ran while the refresh wrote");
    assert_eq!(source.loaded(), loaded, "the save loads no drawing of the refresh's project");
    assert_eq!(ProjectFolder::open_in(&fs, Path::new(MANIFEST)).unwrap().load().unwrap().project.pages[1].graphics().shapes().len(), 2);
}

/// The open-time indexes in the cache of the folder.
fn cached_indexes(fs: &Fs) -> Vec<(String, Vec<u8>)> {
    let cached = read(&**fs, dir(), &ctx(), FOLDER_LAYOUT).unwrap();
    cached.indexes().map(|(name, bytes)| (name.to_string(), bytes.to_vec())).collect()
}

/// The open of `folder` and its phases (`crate::phases`).
fn open_measured(folder: &ProjectFolder) -> (Loaded, Opened, crate::phases::Phases) {
    let ((loaded, opened), phases) = crate::phases::measure(|| folder.open_project(true).unwrap());
    (loaded, opened, phases)
}

/// The project `opened` is bound to its devices and cables as `files`, that read from the
/// files: references take no part in `==`.
fn bound_alike(opened: &Project, files: &Project, what: &str) {
    let (mut opened, mut files) = (opened.clone(), files.clone());
    assert_eq!(opened.refs_agree(), (true, true, true, true), "{what}: the references agree with their texts");
    assert_eq!(opened.bound_ids(), files.bound_ids(), "{what}: bound as from the files");
    // Nor do the ids the rows of the device tables are kept under.
    assert!(files.device_tables_agree(), "{what}: the files keep the rows under the ids of their devices");
    assert!(opened.device_tables_agree(), "{what}: the rows of the device tables are kept under the ids of their devices");
}

#[test]
fn the_open_is_measured_in_phases() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let (loaded, opened, phases) = open_measured(&folder);
    assert_eq!(opened, Opened::Written);
    for phase in ["list", "read", "join", "convert", "convert/parse", "convert/resolve", "convert/normalise"] {
        assert!(phases.get(phase).is_some(), "{phase} in {phases}");
    }
    // The open of the files writes their sections as they stand, without indexes: a save writes them.
    assert!(cached_indexes(&fs).is_empty());
    folder.save(&loaded.project).unwrap();
    let (_, opened, phases) = open_measured(&folder);
    assert_eq!(opened, Opened::Cache);
    for phase in ["cache", "list", "check", "decode", "resolve", "indexes/normalised"] {
        assert!(phases.get(phase).is_some(), "{phase} in {phases}");
    }
    assert!(phases.get("read").is_none() && phases.get("normalise").is_none(), "an open from the cache reads no file and takes the normalised index: {phases}");
}

#[test]
fn the_indexes_of_the_cache_equal_those_of_the_files() {
    let projects = [demo_project(), with_document(), with_standards()].into_iter().chain(EXAMPLES.iter().map(|e| (e.build)()));
    for prj in projects {
        let fs: Fs = MemoryFs::shared();
        let folder = folder_at(&fs, MANIFEST, &prj);
        let files = from_files(&folder);
        let (read, opened) = folder.open_project(true).unwrap();
        assert_eq!(opened, Opened::Written, "{}", prj.info.name);
        // Sections of the files as they stand, which need not be normalised: no index until a save.
        assert!(cached_indexes(&fs).is_empty(), "{}", prj.info.name);
        folder.save(&read.project).unwrap();
        let built = indexes::build(&files);
        assert_eq!(built.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>(), [indexes::NORMALISED.part()], "{}: normalising the files changes nothing", prj.info.name);
        assert_eq!(cached_indexes(&fs), built, "{}", prj.info.name);
        let (cached, opened, phases) = open_measured(&folder);
        assert_eq!(opened, Opened::Cache, "{}", prj.info.name);
        assert!(phases.get("normalise").is_none(), "{}: {phases}", prj.info.name);
        assert!(cached.project == files, "{}: the project with the indexes of the cache differs from that of the files", prj.info.name);
        assert_eq!(cached.project.next_id, files.next_id, "{}", prj.info.name);
        bound_alike(&cached.project, &files, &prj.info.name);
        // A save writes them again, equal to those of the files.
        folder.save(&cached.project).unwrap();
        assert_eq!(cached_indexes(&fs), built, "{}", prj.info.name);
    }
}

#[test]
fn a_changed_file_rebuilds_the_indexes_it_feeds() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let mut prj = folder.load().unwrap().project;
    folder.save(&prj).unwrap();
    assert_eq!(cached_indexes(&fs).len(), indexes::INDEXES.len());
    clean(&folder, &fs);
    // A checkout changes a page: the open normalises the project, and the cache it writes
    // keeps no index the page feeds.
    prj.pages[1].name.push_str(" (checked out)");
    let id = prj.new_id();
    prj.pages.push(Page::new(id, "99", "Added", PageKind::Schematic));
    checkout(&folder, &prj);
    let (loaded, opened, phases) = open_measured(&folder);
    assert_eq!(opened, Opened::Patched);
    assert!(phases.get("normalise").is_some(), "{phases}");
    let files = from_files(&folder);
    assert!(loaded.project == files);
    assert!(cached_indexes(&fs).iter().all(|(name, _)| indexes::INDEXES.iter().any(|index| index.part() == *name && !index.feeds.fed_by("pages/1.json"))));
    // Until the cache is written whole, each open derives them again.
    let (again, opened, phases) = open_measured(&folder);
    assert_eq!(opened, Opened::Cache);
    assert!(phases.get("normalise").is_some(), "{phases}");
    assert!(again.project == files);
    assert_eq!(again.project.next_id, files.next_id);
    // A save writes the cache whole, with indexes equal to those of the files.
    folder.save(&again.project).unwrap();
    assert_eq!(cached_indexes(&fs), indexes::build(&files));
    let (saved, opened, phases) = open_measured(&folder);
    assert_eq!(opened, Opened::Cache);
    assert!(phases.get("normalise").is_none(), "{phases}");
    assert!(saved.project == files);
    bound_alike(&saved.project, &files, "saved");
}

/// Indexes of the pages and of the rest, added to those of the build (`indexes::with_indexes`).
static ADDED: [indexes::Index; 2] = [
    indexes::Index { name: "of_pages", version: 1, feeds: indexes::Feeds::Pages, build: |prj| Some(prj.pages.iter().map(|pg| pg.function.as_str()).collect::<Vec<_>>().join(",").into_bytes()) },
    indexes::Index { name: "of_rest", version: 1, feeds: indexes::Feeds::Rest, build: |prj| Some(prj.info.name.clone().into_bytes()) },
];

/// The names of the open-time indexes in the cache of the folder.
fn cached_names(fs: &Fs) -> Vec<String> {
    cached_indexes(fs).into_iter().map(|(name, _)| name).collect()
}

#[test]
fn an_open_with_changed_files_keeps_the_indexes_they_do_not_feed() {
    indexes::with_indexes(&ADDED, || {
        let fs: Fs = MemoryFs::shared();
        let mut prj = demo_project();
        for pg in &mut prj.pages {
            pg.function = "FX".into();
        }
        let folder = folder_at(&fs, MANIFEST, &prj);
        let mut prj = folder.load().unwrap().project;
        folder.save(&prj).unwrap();
        let all = cached_indexes(&fs);
        assert_eq!(cached_names(&fs), [indexes::NORMALISED.part(), ADDED[0].part(), ADDED[1].part()]);
        clean(&folder, &fs);
        // A page changed: the index of the rest is written again after the sections, and the
        // next open finds it there.
        prj.pages[1].name.push_str(" (checked out)");
        checkout(&folder, &prj);
        assert_eq!(folder.open_project(true).unwrap().1, Opened::Patched);
        assert_eq!(cached_indexes(&fs), [all[2].clone()]);
        let (again, opened) = folder.open_project(true).unwrap();
        assert_eq!(opened, Opened::Cache);
        assert!(again.project == from_files(&folder));
        assert_eq!(cached_indexes(&fs), [all[2].clone()]);
        // A row of the structure renamed in its file alone: the pages name it by id, so it
        // feeds the index of the pages as well as that of the rest.
        folder.save(&again.project).unwrap();
        assert_eq!(cached_names(&fs).len(), 3);
        clean(&folder, &fs);
        let rows = dir().join("data/structures.json");
        let text = String::from_utf8(fs.read(&rows).unwrap()).unwrap();
        fs.write(&rows, text.replace("\"FX\"", "\"FY\"").as_bytes()).unwrap();
        let (loaded, opened) = folder.open_project(true).unwrap();
        assert_eq!(opened, Opened::Patched);
        assert!(loaded.project.pages.iter().all(|pg| pg.function == "FY"));
        assert_eq!(cached_names(&fs), Vec::<String>::new(), "no index holds: {:?}", cached_names(&fs));
    });
}

#[test]
fn a_saved_project_normalising_changes_opens_normalised() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let mut prj = folder.load().unwrap().project;
    let sym = prj.pages.iter_mut().flat_map(|pg| pg.symbols.iter_mut()).find(|s| !s.pins.is_empty()).unwrap();
    sym.pins.clear();
    folder.save(&prj).unwrap();
    assert_eq!(cached_indexes(&fs), Vec::new(), "the sections are not of a normalised project");
    let (loaded, opened, phases) = open_measured(&folder);
    assert_eq!(opened, Opened::Cache);
    assert!(phases.get("normalise").is_some(), "{phases}");
    assert!(loaded.project == from_files(&folder));
}

#[test]
fn an_index_of_another_version_or_that_does_not_fit_is_rebuilt() {
    let changes: [Change<(String, Vec<u8>)>; 3] = [
        ("another version", |(name, _)| *name = name.replace("/1", "/0")),
        ("unknown", |(name, _)| *name = "index/unknown/1".into()),
        ("not the sections'", |(_, bytes)| *bytes = String::from_utf8(bytes.clone()).unwrap().replacen("\"pages\":", "\"pages\":1", 1).into_bytes()),
    ];
    for (what, change) in changes {
        let fs: Fs = MemoryFs::shared();
        let folder = folder_at(&fs, MANIFEST, &demo_project());
        folder.load().unwrap();
        let cached = read(&*fs, dir(), &ctx(), FOLDER_LAYOUT).unwrap();
        let mut parts = vec![(FILES_PART.to_string(), cached.codec().encode(&cached.files).unwrap())];
        parts.extend(cached.sections().map(|(n, b)| (n.to_string(), b.to_vec())));
        for (name, bytes) in cached.indexes() {
            let mut part = (name.to_string(), bytes.to_vec());
            change(&mut part);
            parts.push(part);
        }
        let header = Header { parts: parts.iter().map(|(n, b)| (n.clone(), b.len() as u64)).collect(), ..header_of(&*fs, dir(), &ctx(), FOLDER_LAYOUT) };
        rewrite(&fs, &body(&header, &parts));
        let (loaded, opened, phases) = open_measured(&folder);
        assert_eq!(opened, Opened::Cache, "{what}");
        assert!(phases.get("normalise").is_some(), "{what}: {phases}");
        assert!(loaded.project == from_files(&folder), "{what}");
    }
}

#[test]
fn a_saved_working_copy_opens_with_the_index_as_from_its_files() {
    let fs: Fs = MemoryFs::shared();
    let folder = folder_at(&fs, MANIFEST, &demo_project());
    let mut prj = folder.load().unwrap().project;
    // A working copy keeps the counter of its client out of the files.
    prj.use_client(3);
    let id = prj.new_id();
    prj.pages.push(Page::new(id, "9", "Added", PageKind::Schematic));
    folder.save(&prj).unwrap();
    let files = from_files(&folder);
    assert_eq!(cached_indexes(&fs), indexes::build(&files));
    let (loaded, opened, phases) = open_measured(&folder);
    assert_eq!(opened, Opened::Cache);
    assert!(phases.get("normalise").is_none(), "{phases}");
    assert!(loaded.project == files);
    assert_eq!(loaded.project.next_id, files.next_id);
    bound_alike(&loaded.project, &files, "working copy");
}
