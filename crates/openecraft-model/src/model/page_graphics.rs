//! What is only drawn of a page behind accessors (plan 3.27 / 3.3, section 6): the document,
//! shapes, dimensions, images and reference drawings. Readers go through [`Page::graphics`]
//! and the other accessors, so that the drawn fields can stay on disk until a page is shown.
//! Only this module and `model` itself name the fields (`graphics_fields.txt` of the
//! conventions tests counts them); the reader list is in `docs/architecture/storage.md`.
//!
//! A page is loaded (the private fields hold its drawing) or on disk (PR 8): a [`DiskCell`]
//! names its graphics file through a [`GraphicsSource`], with the stamp's hash and a
//! [`Summary`] (the IDs and counts of the drawn items, read at the open). The cell is shared
//! by every clone of the page (undo steps, the history's base, the query inputs), so loading
//! through any clone loads it for all of them, and two clones are equal without loading. An
//! edit (`graphics_mut`) takes the drawing into the fields; a file that cannot be read keeps
//! the cell as a mark that its graphics file is never written (`graphics_failed`).

use super::document::Document;
use super::{Dimension, ImageItem, Page, RefDrawing, Shape};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

/// The drawn fields of a page, for reading.
#[derive(Clone, Copy)]
pub struct PageGraphics<'a> {
    parts: Parts<'a>,
}

/// The drawn fields of a page, all at once: the one list of them that comparison, `Debug`,
/// [`PageGraphics::is_empty`], [`PageGraphicsMut::assign`] and the graphics file of a page
/// (`storage::graphics`) are built on, in the order of [`PageGraphics::FIELDS`].
pub type Parts<'a> = (Option<&'a Document>, &'a [Shape], &'a [Dimension], &'a [ImageItem], &'a [RefDrawing]);

impl PartialEq for PageGraphics<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.parts() == other.parts()
    }
}

impl std::fmt::Debug for PageGraphics<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (document, shapes, dimensions, images, ref_drawings) = self.parts();
        let [d, s, m, i, r] = PageGraphics::FIELDS;
        f.debug_struct("PageGraphics").field(d, &document).field(s, &shapes).field(m, &dimensions).field(i, &images).field(r, &ref_drawings).finish()
    }
}

impl<'a> PageGraphics<'a> {
    /// Names of the drawn fields of [`Page`]: those of the graphics side of its split files
    /// (`storage::graphics`, whose test compares the two).
    pub const FIELDS: [&'static str; 5] = ["document", "shapes", "dimensions", "images", "ref_drawings"];

    /// The drawn fields, in the order of [`Self::FIELDS`].
    pub fn parts(&self) -> Parts<'a> {
        self.parts
    }

    /// File of a document page.
    pub fn document(&self) -> Option<&'a Document> {
        self.parts.0
    }

    pub fn shapes(&self) -> &'a [Shape] {
        self.parts.1
    }

    pub fn dimensions(&self) -> &'a [Dimension] {
        self.parts.2
    }

    pub fn images(&self) -> &'a [ImageItem] {
        self.parts.3
    }

    /// Reference drawings under the page.
    pub fn ref_drawings(&self) -> &'a [RefDrawing] {
        self.parts.4
    }

    /// No drawn content: no document and no drawn object.
    pub fn is_empty(&self) -> bool {
        let (document, shapes, dimensions, images, ref_drawings) = self.parts();
        document.is_none() && shapes.is_empty() && dimensions.is_empty() && images.is_empty() && ref_drawings.is_empty()
    }

    /// What a page on disk knows of these graphics without loading them.
    pub fn summary(&self) -> Summary {
        let (document, shapes, dimensions, images, ref_drawings) = self.parts();
        let mut ids: Vec<u64> = shapes.iter().map(|x| x.id).collect();
        ids.extend(dimensions.iter().map(|x| x.id));
        ids.extend(images.iter().map(|x| x.id));
        ids.extend(ref_drawings.iter().map(|x| x.id));
        let layers = [layers_of(shapes.iter().map(|x| &x.layer)), layers_of(dimensions.iter().map(|x| &x.layer)), layers_of(images.iter().map(|x| &x.layer))];
        Summary { ids, counts: [shapes.len(), dimensions.len(), images.len(), ref_drawings.len()], document: document.is_some(), layers, unread: false }
    }

    /// The layers of the shapes, dimensions and images ([`Summary::layers`]).
    pub fn layers(&self) -> [Vec<(String, usize)>; 3] {
        [layers_of(self.shapes().iter().map(|x| &x.layer)), layers_of(self.dimensions().iter().map(|x| &x.layer)), layers_of(self.images().iter().map(|x| &x.layer))]
    }

    /// A copy of the drawn fields.
    pub fn to_drawing(&self) -> Drawing {
        let (document, shapes, dimensions, images, ref_drawings) = self.parts();
        Drawing { document: document.cloned(), shapes: shapes.to_vec(), dimensions: dimensions.to_vec(), images: images.to_vec(), ref_drawings: ref_drawings.to_vec() }
    }
}

/// The drawn fields of a page, owned: what a [`GraphicsSource`] reads from a graphics file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    pub document: Option<Document>,
    pub shapes: Vec<Shape>,
    pub dimensions: Vec<Dimension>,
    pub images: Vec<ImageItem>,
    pub ref_drawings: Vec<RefDrawing>,
}

impl Drawing {
    pub fn graphics(&self) -> PageGraphics<'_> {
        PageGraphics { parts: (self.document.as_ref(), &self.shapes, &self.dimensions, &self.images, &self.ref_drawings) }
    }
}

/// What is known of the drawing of a page on disk without loading it: read from its graphics
/// file at the open (`storage::graphics::summary`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Summary {
    /// The IDs of the drawn items: shapes, dimensions, images and reference drawings, in this
    /// order (that of `options::item_ids`).
    pub ids: Vec<u64>,
    /// How many shapes, dimensions, images and reference drawings.
    pub counts: [usize; 4],
    /// Whether it holds the document of a document page.
    pub document: bool,
    /// The layers of the shapes, dimensions and images, each with how many items use it, in
    /// the order of their first use: what the layer lists read without loading.
    pub layers: [Vec<(String, usize)>; 3],
    /// The file could not be read at the open: what it holds is not known (not empty).
    pub unread: bool,
}

impl Summary {
    /// What is known of a graphics file that cannot be read.
    pub fn unread() -> Summary {
        Summary { unread: true, ..Default::default() }
    }

    pub fn is_empty(&self) -> bool {
        !self.unread && !self.document && self.counts.iter().all(|n| *n == 0)
    }
}

/// The layers of `layers` with how many use each, in the order of their first use.
pub fn layers_of<'a>(layers: impl Iterator<Item = &'a String>) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for layer in layers {
        match out.iter_mut().find(|(l, _)| l == layer) {
            Some((_, n)) => *n += 1,
            None => out.push((layer.clone(), 1)),
        }
    }
    out
}

/// The counters above the drawn IDs a source read from graphics files another program changed
/// after the open, by client: shared by the source, the project of its pages on disk and the
/// clones of that project, so that [`crate::model::Project::new_id`] never gives one of them,
/// whenever and through whichever clone the page is loaded.
#[derive(Clone, Debug, Default)]
pub struct DrawnIds(Arc<Mutex<BTreeMap<u16, u64>>>);

impl DrawnIds {
    /// Notes the IDs `ids`, in use from now on.
    pub fn pass(&self, ids: impl IntoIterator<Item = u64>) {
        let mut floors = self.0.lock().unwrap_or_else(|e| e.into_inner());
        for id in ids {
            let floor = floors.entry(crate::objectid::client_of(id)).or_default();
            *floor = (*floor).max(crate::objectid::counter_of(id) + 1);
        }
    }

    /// The counter above every ID of `client` noted.
    pub fn floor(&self, client: u16) -> u64 {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).get(&client).copied().unwrap_or(0)
    }

    /// Whether both are the same.
    pub fn is(&self, other: &DrawnIds) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Where the graphics of pages on disk come from: the folder a project was read from.
pub trait GraphicsSource: Send + Sync {
    /// Reads the drawing of page `page`, whose graphics file had the hash `hash` when the page
    /// was put on disk. Gives the drawing and the hash of the file read: another hash when a
    /// program changed the file since (the source reports it), an empty one when there is no
    /// file (no file is no drawing). An error: the file cannot be read or is damaged.
    fn load(&self, page: u64, hash: &str) -> Result<(Drawing, String), String>;

    /// A page is put on disk with `cell` (by the open, or unloaded again): the cell it takes,
    /// `cell` or one of the same file not loaded yet, so that the copies of a page (the project,
    /// its history, the copy of the folder) read the file once and hold the same drawing.
    fn register(&self, cell: Arc<DiskCell>) -> Arc<DiskCell> {
        cell
    }

    /// The hash its graphics files would have with the drawing `g` (that of a stamp): what a page
    /// on disk is compared with without loading it. None: not known, the drawings are compared.
    fn file_hash(&self, _g: PageGraphics<'_>) -> Option<String> {
        None
    }

    /// Whether the graphics file of page `page` is still the one of hash `hash` as far as the
    /// source knows (what it last read or wrote of it): a drawing loaded from it can be dropped
    /// and read again. False after a save wrote another drawing (an undo then holds the older one).
    fn holds(&self, _page: u64, _hash: &str) -> bool {
        true
    }

    /// The cells of the pages on disk it reads that something still holds (pages, undo steps,
    /// copies): what [`DiskCell::rebind`] moves to another folder after Save as.
    fn cells(&self) -> Vec<Arc<DiskCell>> {
        Vec::new()
    }

    /// `cell` reads another source from now on ([`DiskCell::rebind`]): it leaves the list of [`GraphicsSource::cells`].
    fn forget(&self, _cell: &DiskCell) {}
}

/// What [`super::Project::bind_graphics`] asks of a page whose drawing is in memory: the source
/// and the hash of a file that holds it, and whether it stays loaded; none: it stays as it is.
pub type Binder<'a> = dyn Fn(&Page) -> Option<(Arc<dyn GraphicsSource>, String, bool)> + 'a;

/// The drawing of a page on disk: its file and, once loaded, its content. Shared by the clones
/// of the page. Its file can change folder ([`DiskCell::rebind`]: Save as), for every clone.
pub struct DiskCell {
    bound: RwLock<Bound>,
    page: u64,
    summary: Summary,
    state: OnceLock<Result<(Drawing, String), String>>,
    /// Held while the file is read, by a load and by a read that keeps nothing (a job's export):
    /// a save loads the cell before it writes the file over ([`DiskCell::load`]), so a read on
    /// another thread gets the file as it was, never the one written after.
    reading: std::sync::Mutex<()>,
}

/// The source that reads the file of a [`DiskCell`] and the hash of the file when the cell was
/// made or rebound.
struct Bound {
    source: Arc<dyn GraphicsSource>,
    hash: String,
}

impl std::fmt::Debug for DiskCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiskCell").field("page", &self.page).field("hash", &self.stamp()).field("loaded", &self.state.get().map(|s| s.is_ok())).finish()
    }
}

impl DiskCell {
    /// The cell of a page put on disk, not loaded ([`GraphicsSource::register`]).
    fn new(source: Arc<dyn GraphicsSource>, page: u64, hash: String, summary: Summary) -> Arc<DiskCell> {
        let cell = Arc::new(DiskCell { bound: RwLock::new(Bound { source: source.clone(), hash }), page, summary, state: OnceLock::new(), reading: std::sync::Mutex::new(()) });
        source.register(cell)
    }

    fn bound(&self) -> std::sync::RwLockReadGuard<'_, Bound> {
        self.bound.read().unwrap_or_else(|e| e.into_inner())
    }

    /// The source that reads its file.
    pub fn source(&self) -> Arc<dyn GraphicsSource> {
        self.bound().source.clone()
    }

    /// The hash of the file when the cell was made or rebound.
    fn stamp(&self) -> String {
        self.bound().hash.clone()
    }

    /// The page whose graphics file it reads (the ID the page had when it was put on disk).
    pub fn page(&self) -> u64 {
        self.page
    }

    pub fn is_loaded(&self) -> bool {
        self.state.get().is_some()
    }

    /// Loads the drawing once, for every clone of the page.
    pub fn load(&self) {
        self.loaded();
    }

    fn loaded(&self) -> &Result<(Drawing, String), String> {
        if let Some(state) = self.state.get() {
            return state;
        }
        let _reading = self.reading.lock().unwrap_or_else(|e| e.into_inner());
        if self.state.get().is_none() {
            let _ = self.state.set(self.read_file());
        }
        self.state.get().expect("set above")
    }

    /// Runs `f` with the drawing: the loaded one, else read from the file without keeping it
    /// (`Page::with_graphics`), while no load reads it ([`DiskCell::reading`]). A file that cannot
    /// be read marks the cell failed.
    fn peek<R>(&self, f: impl FnOnce(Result<&Drawing, &str>) -> R) -> R {
        let reading = self.reading.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(state) = self.state.get() {
            drop(reading);
            return f(state.as_ref().map(|(drawing, _)| drawing).map_err(String::as_str));
        }
        match self.read_file() {
            Ok((drawing, _)) => {
                drop(reading);
                f(Ok(&drawing))
            }
            Err(e) => {
                let _ = self.state.set(Err(e));
                drop(reading);
                f(Err(self.failed().unwrap_or_default()))
            }
        }
    }

    /// Reads the drawing from the file without keeping it.
    pub fn read(&self) -> Result<(Drawing, String), String> {
        let _reading = self.reading.lock().unwrap_or_else(|e| e.into_inner());
        match self.state.get() {
            Some(state) => state.clone(),
            None => self.read_file(),
        }
    }

    fn read_file(&self) -> Result<(Drawing, String), String> {
        let (source, hash) = {
            let bound = self.bound();
            (bound.source.clone(), bound.hash.clone())
        };
        source.load(self.page, &hash)
    }

    fn drawing(&self) -> Option<&Drawing> {
        self.loaded().as_ref().ok().map(|(drawing, _)| drawing)
    }

    /// The hash of the graphics file the drawing is: that of the file read, or the stamp's
    /// while it is not loaded (empty: no file).
    pub fn file_hash(&self) -> String {
        match self.state.get() {
            Some(Ok((_, hash))) => hash.clone(),
            _ => self.stamp(),
        }
    }

    /// Why the file could not be read, once a load failed.
    pub fn failed(&self) -> Option<&str> {
        match self.state.get() {
            Some(Err(e)) => Some(e),
            _ => None,
        }
    }

    pub fn summary(&self) -> &Summary {
        &self.summary
    }

    /// Whether `source` reads it.
    pub fn is_of(&self, source: &Arc<dyn GraphicsSource>) -> bool {
        self.address() == address(source)
    }

    fn address(&self) -> usize {
        address(&self.bound().source)
    }

    /// The hash the graphics file of drawing `g` would have in this cell's source
    /// ([`GraphicsSource::file_hash`]).
    pub fn hash_of(&self, g: PageGraphics<'_>) -> Option<String> {
        self.source().file_hash(g)
    }

    /// Reads the drawing from the graphics file of the page in `source` from now on, a file of
    /// hash `hash` that holds the drawing of this cell (the caller compared them: Save as wrote
    /// it), for every clone of the page. Refused (false) for a cell whose file could not be read
    /// and for one loaded from a file of another hash; such a cell keeps what it has.
    pub fn rebind(self: &Arc<Self>, source: &Arc<dyn GraphicsSource>, hash: &str) -> bool {
        match self.state.get() {
            Some(Err(_)) => return false,
            Some(Ok((_, read))) if read != hash => return false,
            _ => {}
        }
        let old = {
            let mut bound = self.bound.write().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *bound, Bound { source: source.clone(), hash: hash.to_string() }).source
        };
        if address(&old) != address(source) {
            old.forget(self);
        }
        // Held elsewhere: registered as it is, never swapped for another cell.
        let _ = source.register(self.clone());
        true
    }

    /// The same graphics file with the same content: equal without loading.
    fn same_file(&self, other: &DiskCell) -> bool {
        std::ptr::eq(self, other) || (self.address() == other.address() && self.page == other.page && self.file_hash() == other.file_hash())
    }
}

fn address(source: &Arc<dyn GraphicsSource>) -> usize {
    Arc::as_ptr(source) as *const () as usize
}

thread_local! {
    /// The source whose pages on disk keep their graphics files ([`graphics_left_on`]).
    static LEFT_ON: Cell<usize> = const { Cell::new(0) };
    /// While [`drawings_read`] runs: the first page whose drawing was read and could not be.
    static UNREADABLE: RefCell<Option<Option<String>>> = const { RefCell::new(None) };
}

/// Runs `work` (an export) and fails, naming the page, when it read a drawing whose graphics
/// file cannot be read: it would have written the page without its drawing.
pub fn drawings_read<R>(work: impl FnOnce() -> R) -> Result<R, String> {
    struct Restore(Option<Option<String>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let before = self.0.take();
            UNREADABLE.with(|u| *u.borrow_mut() = before);
        }
    }
    let restore = Restore(UNREADABLE.with(|u| u.replace(Some(None))));
    let r = work();
    let found = UNREADABLE.with(|u| u.borrow_mut().take()).flatten();
    drop(restore);
    match found {
        Some(e) => {
            note_unreadable(|| e.clone());
            Err(e)
        }
        None => Ok(r),
    }
}

fn note_unreadable(e: impl FnOnce() -> String) {
    UNREADABLE.with(|u| {
        if let Some(slot @ None) = &mut *u.borrow_mut() {
            *slot = Some(e());
        }
    });
}

/// Runs `work` (the save of the split files of a folder) with the graphics of the pages on disk
/// of `source` left as their files are: [`Page::graphics_stay`]. Without it a save loads every
/// drawing it writes (Save as, `.oec`, `.oecp`, archives).
pub fn graphics_left_on<R>(source: &Arc<dyn GraphicsSource>, work: impl FnOnce() -> R) -> R {
    struct Restore(usize);
    impl Drop for Restore {
        fn drop(&mut self) {
            LEFT_ON.with(|f| f.set(self.0));
        }
    }
    let _restore = Restore(LEFT_ON.with(|f| f.replace(address(source))));
    work()
}

/// The drawn fields of a page, for an edit. Each `…_mut` hands out one field; take
/// `graphics_mut()` again for the next.
pub struct PageGraphicsMut<'a> {
    pg: &'a mut Page,
}

impl<'a> PageGraphicsMut<'a> {
    pub fn document_mut(self) -> &'a mut Option<Document> {
        &mut self.pg.document
    }

    pub fn shapes_mut(self) -> &'a mut Vec<Shape> {
        &mut self.pg.shapes
    }

    pub fn dimensions_mut(self) -> &'a mut Vec<Dimension> {
        &mut self.pg.dimensions
    }

    pub fn images_mut(self) -> &'a mut Vec<ImageItem> {
        &mut self.pg.images
    }

    pub fn ref_drawings_mut(self) -> &'a mut Vec<RefDrawing> {
        &mut self.pg.ref_drawings
    }

    /// Replaces every drawn field with a copy of those of `from`.
    pub fn assign(self, from: PageGraphics<'_>) {
        self.pg.set_fields(from.to_drawing());
    }
}

impl Serialize for Page {
    /// The form of `Page::serialize`; a page on disk is written with its drawing (loaded for
    /// the call, [`Page::with_graphics`]) unless the drawing is left out (`graphics_apart`). One
    /// whose file cannot be read is not written: an error names it ([`Page::try_with_graphics`]).
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.disk.as_deref() {
            Some(_) if !super::apart() => {
                let drawing = self.try_with_graphics(|g| g.to_drawing()).map_err(serde::ser::Error::custom)?;
                let mut whole = self.clone();
                whole.disk = None;
                whole.set_fields(drawing);
                Page::serialize(&whole, s)
            }
            _ => Page::serialize(self, s),
        }
    }
}

impl<'de> Deserialize<'de> for Page {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Page, D::Error> {
        Page::deserialize(d)
    }
}

impl PartialEq for Page {
    fn eq(&self, other: &Page) -> bool {
        self.same_engineering(other) && self.same_graphics(other)
    }
}

impl Page {
    /// The drawn fields as the page holds them (empty while on disk).
    fn fields(&self) -> PageGraphics<'_> {
        let Page { document, shapes, dimensions, images, ref_drawings, .. } = self;
        PageGraphics { parts: (document.as_ref(), shapes, dimensions, images, ref_drawings) }
    }

    fn set_fields(&mut self, drawing: Drawing) {
        let Drawing { document, shapes, dimensions, images, ref_drawings } = drawing;
        (self.document, self.shapes, self.dimensions, self.images, self.ref_drawings) = (document, shapes, dimensions, images, ref_drawings);
    }

    /// The drawn fields of a page not on disk or loaded (its fields after a failed load), for the
    /// accessors that never load: nothing is noted for [`drawings_read`].
    fn held(&self) -> PageGraphics<'_> {
        match self.disk.as_deref().and_then(|cell| cell.state.get()) {
            Some(Ok((drawing, _))) => drawing.graphics(),
            _ => self.fields(),
        }
    }

    /// The cell of a page on disk whose drawing is not loaded.
    fn unloaded(&self) -> Option<&DiskCell> {
        self.disk.as_deref().filter(|cell| !cell.is_loaded())
    }

    /// The drawn fields; for jobs, commands and exports: a page on disk loads them (once, for
    /// every clone of the page). One whose file cannot be read gives its fields (the edits)
    /// and fails a [`drawings_read`] around the call.
    pub fn graphics(&self) -> PageGraphics<'_> {
        match self.disk.as_deref().map(DiskCell::loaded) {
            Some(Ok((drawing, _))) => drawing.graphics(),
            Some(Err(e)) => {
                note_unreadable(|| self.unreadable(e));
                self.fields()
            }
            None => self.fields(),
        }
    }

    /// The drawn fields for an edit: a page on disk loads them and holds them from then on.
    pub fn graphics_mut(&mut self) -> PageGraphicsMut<'_> {
        self.hold_graphics();
        PageGraphicsMut { pg: self }
    }

    /// Takes the drawing of a page on disk into the page. One whose file could not be read
    /// keeps its cell: the fields are edited, the file is not written over.
    fn hold_graphics(&mut self) {
        let Some(drawing) = self.disk.as_deref().and_then(DiskCell::drawing).cloned() else { return };
        self.set_fields(drawing);
        self.disk = None;
    }

    /// The drawn fields if they are loaded, else none and a load requested, after which the
    /// front end repaints: what drawing uses. For now it loads at once (one graphics file; the
    /// load in the background comes with the browser's file system, plan 3.27 PR 12).
    pub fn graphics_ready(&self) -> Option<PageGraphics<'_>> {
        Some(self.graphics())
    }

    /// The drawn fields if they are loaded, without loading them; none for a page on disk not
    /// loaded or whose file could not be read.
    pub fn graphics_if_loaded(&self) -> Option<PageGraphics<'_>> {
        match self.disk.as_deref() {
            None => Some(self.fields()),
            Some(cell) => match cell.state.get() {
                Some(Ok((drawing, _))) => Some(drawing.graphics()),
                _ => None,
            },
        }
    }

    /// The drawn fields for a writer of the whole page (another folder, a file, an archive):
    /// [`Page::graphics`], or an error naming the page when its file cannot be read, so that
    /// nothing writes it without its drawing.
    pub fn graphics_checked(&self) -> Result<PageGraphics<'_>, String> {
        let g = self.graphics();
        match self.graphics_failed() {
            Some(e) => Err(self.unreadable(e)),
            None => Ok(g),
        }
    }

    fn unreadable(&self, e: &str) -> String {
        openecraft_i18n::tr_fmt!("The drawing of page {} cannot be read: {}", self.name, e)
    }

    /// Whether the drawing on disk is not known: its file could not be read, at the open or
    /// since ([`Summary::unread`]).
    pub fn drawn_unread(&self) -> bool {
        self.disk.as_deref().is_some_and(|cell| cell.failed().is_some() || (!cell.is_loaded() && cell.summary.unread))
    }

    /// Whether the page has drawn content, without loading it.
    pub fn has_graphics(&self) -> bool {
        if self.drawn_unread() {
            return true;
        }
        match self.unloaded() {
            Some(cell) => !cell.summary.is_empty(),
            None => !self.held().is_empty(),
        }
    }

    /// Runs `f` with the drawn fields; what was not loaded before is not kept loaded after
    /// (whole-project readers: exports, archives, comparisons). A file that cannot be read marks
    /// the drawing failed, as [`Page::graphics`] does.
    pub fn with_graphics<R>(&self, f: impl FnOnce(PageGraphics<'_>) -> R) -> R {
        match self.disk.as_deref() {
            Some(cell) => cell.peek(|read| match read {
                Ok(drawing) => f(drawing.graphics()),
                Err(e) => {
                    note_unreadable(|| self.unreadable(e));
                    f(self.fields())
                }
            }),
            None => f(self.fields()),
        }
    }

    /// [`Page::with_graphics`] for a writer of the whole page: an error naming the page when its
    /// file cannot be read ([`Page::graphics_checked`]), which also fails a [`drawings_read`]
    /// around the call.
    pub fn try_with_graphics<R>(&self, f: impl FnOnce(PageGraphics<'_>) -> R) -> Result<R, String> {
        match self.disk.as_deref() {
            Some(cell) => cell.peek(|read| match read {
                Ok(drawing) => Ok(f(drawing.graphics())),
                Err(e) => {
                    let unreadable = self.unreadable(e);
                    note_unreadable(|| unreadable.clone());
                    Err(unreadable)
                }
            }),
            None => Ok(f(self.fields())),
        }
    }

    /// The layers of the drawn shapes, dimensions and images with how many items use each
    /// ([`Summary::layers`]), without loading.
    pub fn drawn_layers(&self) -> [Vec<(String, usize)>; 3] {
        match self.unloaded() {
            Some(cell) => cell.summary.layers.clone(),
            None => self.held().layers(),
        }
    }

    /// The IDs of the drawn items (in the order of [`PageGraphics::summary`]), without loading.
    pub fn drawn_ids(&self) -> Vec<u64> {
        match self.unloaded() {
            Some(cell) => cell.summary.ids.clone(),
            None => self.held().summary().ids,
        }
    }

    /// How many shapes, dimensions, images and reference drawings, without loading.
    pub fn drawn_counts(&self) -> [usize; 4] {
        match self.unloaded() {
            Some(cell) => cell.summary.counts,
            None => {
                let g = self.held();
                [g.shapes().len(), g.dimensions().len(), g.images().len(), g.ref_drawings().len()]
            }
        }
    }

    /// Whether a drawn item of the page may have the ID `id`: false only for a page on disk
    /// whose drawing has none, which a search by ID skips without loading.
    pub fn may_hold_drawn(&self, id: u64) -> bool {
        self.unloaded().is_none_or(|cell| cell.summary.ids.contains(&id))
    }

    /// Puts the drawing of the page on disk: the graphics file of the page that `source`
    /// reads, of the hash `hash` (empty: none), holding what `summary` says. The fields are
    /// emptied.
    pub fn put_on_disk(&mut self, source: Arc<dyn GraphicsSource>, hash: String, summary: Summary) {
        self.set_fields(Drawing::default());
        self.disk = Some(DiskCell::new(source, self.id, hash, summary));
    }

    /// Forgets that the drawing of the page could not be read, so that the next reader tries its
    /// file again (a network drive that is back, a file repaired). A page whose fields hold edits
    /// keeps them and the error. Returns whether it forgot one.
    pub fn retry_graphics(&mut self) -> bool {
        let Some(cell) = self.disk.as_deref().filter(|cell| cell.failed().is_some()) else { return false };
        if !self.fields().is_empty() {
            return false;
        }
        let (source, page, hash, summary) = (cell.source(), cell.page, cell.stamp(), cell.summary.clone());
        self.disk = Some(DiskCell::new(source, page, hash, summary));
        true
    }

    /// Drops the drawing of a page on disk of `of` (the folder the project is saved to) that is
    /// loaded and still that of its file (not edited, and the file not written with another
    /// drawing since: [`GraphicsSource::holds`]): the page is on disk again, unloaded. Clones
    /// that hold the loaded cell (undo steps) keep it. A drawing of another folder (one saved
    /// as, or a page copied from another project) stays loaded: that folder may change or go.
    /// Returns whether it was dropped.
    pub fn unload_graphics(&mut self, of: &Arc<dyn GraphicsSource>) -> bool {
        let Some(cell) = self.disk.as_deref().filter(|cell| cell.is_of(of)) else { return false };
        let Some(Ok((drawing, hash))) = cell.state.get() else { return false };
        let source = cell.source();
        if !source.holds(cell.page, hash) {
            return false;
        }
        let (hash, summary, page) = (hash.clone(), drawing.graphics().summary(), cell.page);
        self.disk = Some(DiskCell::new(source, page, hash, summary));
        true
    }

    /// For a page an external plugin answered with, `sent` the page it was sent as: takes the
    /// drawing of `sent` as `sent` holds it (on disk stays on disk) when the answer holds none and
    /// the plugin got the engineering form (`engineering`), or when the drawing answered is the
    /// graphics file of `sent` by its hash. Loads nothing. Returns whether it took it.
    pub fn keep_drawing_of(&mut self, sent: &Page, engineering: bool) -> bool {
        let answered = self.held();
        let same = (engineering && answered.is_empty())
            || sent.disk.as_deref().is_some_and(|cell| cell.failed().is_none() && cell.hash_of(answered).is_some_and(|hash| hash == cell.file_hash()));
        if same {
            self.set_fields(sent.fields().to_drawing());
            self.disk = sent.disk.clone();
        }
        same
    }

    /// Puts the drawing the page holds in memory on disk: the graphics file of the page that
    /// `source` reads, of hash `hash`, which the caller found to hold this drawing (a save wrote
    /// it). With `keep` the drawing stays loaded in the cell, else it leaves memory. False for a
    /// page already on disk.
    pub fn bind_graphics(&mut self, source: Arc<dyn GraphicsSource>, hash: String, keep: bool) -> bool {
        if self.disk.is_some() {
            return false;
        }
        let drawing = self.fields().to_drawing();
        self.set_fields(Drawing::default());
        let cell = DiskCell::new(source, self.id, hash.clone(), drawing.graphics().summary());
        if keep {
            let _ = cell.state.set(Ok((drawing, hash)));
        }
        self.disk = Some(cell);
        true
    }

    /// The cell of a page on disk, loaded or not.
    pub fn graphics_on_disk(&self) -> Option<&DiskCell> {
        self.disk.as_deref()
    }

    /// Why the drawing of the page could not be read (its graphics file is never written).
    pub fn graphics_failed(&self) -> Option<&str> {
        self.disk.as_deref().and_then(DiskCell::failed)
    }

    /// Whether a save of the split files leaves the graphics file of the page as it is: the
    /// page is on disk, not loaded or its file damaged, under its own ID, in the folder being saved
    /// ([`graphics_left_on`]).
    pub fn graphics_stay(&self) -> bool {
        let kept = self.disk.as_deref().filter(|cell| !cell.is_loaded() || cell.failed().is_some());
        kept.is_some_and(|cell| cell.page == self.id && LEFT_ON.with(|f| f.get()) == cell.address())
    }

    /// Whether two pages hold the drawing of the same graphics file, known without loading.
    pub fn same_drawing_on_disk(&self, other: &Page) -> bool {
        matches!((self.disk.as_deref(), other.disk.as_deref()), (Some(a), Some(b)) if a.same_file(b) && a.failed().is_none() && b.failed().is_none())
    }

    /// The same drawing: by the cell when both are the same file, else by content (the edits of
    /// a page whose file failed are in its fields, on either side).
    fn same_graphics(&self, other: &Page) -> bool {
        if let (Some(a), Some(b)) = (self.disk.as_deref(), other.disk.as_deref()) {
            if a.same_file(b) {
                return (a.failed().is_none() && b.failed().is_none()) || self.fields() == other.fields();
            }
        }
        // One side on disk and not loaded, the other in memory: by the hash of the file, without loading.
        for (disk, held) in [(self, other), (other, self)] {
            if let (Some(cell), None) = (disk.unloaded(), held.unloaded()) {
                if held.graphics_failed().is_none() && cell.hash_of(held.held()).is_some_and(|h| h == cell.file_hash()) {
                    return true;
                }
            }
        }
        self.graphics() == other.graphics()
    }

    /// Whether everything but the drawn fields is the same: the engineering of two pages (the
    /// engineering file of the split files, `storage::graphics`). Every field is named, so a
    /// new field of [`Page`] does not compile here until it has a side: drawn (one of
    /// [`PageGraphics::FIELDS`], left out) or engineering (compared); `disk`, where the drawn
    /// ones are, is left out with them.
    pub fn same_engineering(&self, other: &Page) -> bool {
        let Page {
            id,
            name,
            description,
            section,
            assignment,
            function,
            installation,
            location,
            other: other_aspect,
            product,
            designation,
            locked,
            generated,
            condition,
            title_block,
            frame,
            scale,
            grid,
            document: _,
            kind,
            type_key,
            plan,
            model,
            mounting_face,
            report,
            symbols,
            wires,
            texts,
            shapes: _,
            dimensions: _,
            images: _,
            ref_drawings: _,
            conn_defs,
            cable_defs,
            junctions,
            values,
            macro_boxes,
            structure_boxes,
            regions,
            moved_lines,
            extra,
            disk: _,
        } = self;
        *id == other.id
            && *name == other.name
            && *description == other.description
            && *section == other.section
            && *assignment == other.assignment
            && *function == other.function
            && *installation == other.installation
            && *location == other.location
            && *other_aspect == other.other
            && *product == other.product
            && *designation == other.designation
            && *locked == other.locked
            && *generated == other.generated
            && *condition == other.condition
            && *title_block == other.title_block
            && *frame == other.frame
            && *scale == other.scale
            && *grid == other.grid
            && *kind == other.kind
            && *type_key == other.type_key
            && *plan == other.plan
            && *model == other.model
            && *mounting_face == other.mounting_face
            && *report == other.report
            && *symbols == other.symbols
            && *wires == other.wires
            && *texts == other.texts
            && *conn_defs == other.conn_defs
            && *cable_defs == other.cable_defs
            && *junctions == other.junctions
            && *values == other.values
            && *macro_boxes == other.macro_boxes
            && *structure_boxes == other.structure_boxes
            && *regions == other.regions
            && *moved_lines == other.moved_lines
            && *extra == other.extra
    }
}

impl super::Project {
    /// Drops the loaded drawings of the pages on disk for which `keep` is false
    /// ([`Page::unload_graphics`]); returns how many.
    pub fn unload_graphics(&mut self, of: &Arc<dyn GraphicsSource>, keep: impl Fn(u64) -> bool) -> usize {
        self.pages.iter_mut().filter(|pg| !keep(pg.id)).map(|pg| usize::from(pg.unload_graphics(of))).sum()
    }

    /// Puts the drawings the pages hold in memory on disk where `binder` names a file that holds
    /// them ([`Page::bind_graphics`]: the source, the hash of the file and whether the drawing
    /// stays loaded); returns how many.
    pub fn bind_graphics(&mut self, binder: &Binder<'_>) -> usize {
        let mut bound = 0;
        for pg in self.pages.iter_mut().filter(|pg| pg.disk.is_none()) {
            if let Some((source, hash, keep)) = binder(pg) {
                bound += usize::from(pg.bind_graphics(source, hash, keep));
            }
        }
        bound
    }

    /// [`Page::retry_graphics`] of the page `id`.
    pub fn retry_graphics(&mut self, id: u64) -> bool {
        self.pages.iter_mut().find(|pg| pg.id == id).is_some_and(Page::retry_graphics)
    }
}

/// The pages shown last, most recent first: those whose drawings stay loaded (plan 3.27,
/// section 6, question 5: 32 on desktops).
#[derive(Clone, Debug)]
pub struct RecentPages {
    pages: std::collections::VecDeque<u64>,
    limit: usize,
}

impl Default for RecentPages {
    fn default() -> Self {
        RecentPages::new(RecentPages::DESKTOP)
    }
}

impl RecentPages {
    /// How many pages keep their drawings on desktops.
    pub const DESKTOP: usize = 32;

    pub fn new(limit: usize) -> RecentPages {
        RecentPages { pages: Default::default(), limit: limit.max(1) }
    }

    /// The page `page` is shown; true when another page left the list (its drawing can go).
    pub fn show(&mut self, page: u64) -> bool {
        if self.pages.front() == Some(&page) {
            return false;
        }
        self.pages.retain(|p| *p != page);
        self.pages.push_front(page);
        let dropped = self.pages.len() > self.limit;
        self.pages.truncate(self.limit);
        dropped
    }

    /// The page shown last.
    pub fn last(&self) -> Option<u64> {
        self.pages.front().copied()
    }

    /// Whether `page` is among the pages shown last.
    pub fn holds(&self, page: u64) -> bool {
        self.pages.contains(&page)
    }
}

impl super::Project {
    /// For a project an external plugin answered with, `sent` the project it was sent as:
    /// [`Page::keep_drawing_of`] of every page, those parked by model options and those of
    /// revisions and their projects too, matched with the page sent by id (pages and parked pages
    /// across both, in their order where ids repeat; the pages of a revision or its project with
    /// those of the one sent it is paired with ([`pairs`]), only those, and the pages of a new
    /// one with the pages sent). Revisions and projects that
    /// stay as sent share theirs again. Loads nothing. In the engineering form an answered page
    /// with a drawing of its own whose page was sent without one is an error: the name of the page.
    pub fn keep_drawings_of(&mut self, sent: &super::Project, engineering: bool) -> Result<(), String> {
        keep_in(self, sent, &Pool::default(), engineering)
    }
}

/// The pages sent by id: in their order where ids repeat.
#[derive(Default)]
struct Pool<'a>(std::collections::HashMap<u64, std::collections::VecDeque<&'a Page>>);

impl<'a> Pool<'a> {
    fn of(pages: impl IntoIterator<Item = &'a Page>) -> Pool<'a> {
        let mut pool = Pool::default();
        for pg in pages {
            pool.0.entry(pg.id).or_default().push_back(pg);
        }
        pool
    }

    fn take(&mut self, id: u64) -> Option<&'a Page> {
        self.0.get_mut(&id).and_then(|pages| pages.pop_front())
    }

    fn first(&self, id: u64) -> Option<&'a Page> {
        self.0.get(&id).and_then(|pages| pages.front().copied())
    }
}

/// The pages of a project and those parked by its model options.
fn live(prj: &super::Project) -> impl Iterator<Item = &Page> {
    prj.pages.iter().chain(prj.model_options.options.iter().flat_map(|o| &o.parked).filter_map(|p| match &p.item {
        super::options::Item::Page(pg) => Some(&**pg),
        _ => None,
    }))
}

fn live_mut(prj: &mut super::Project) -> impl Iterator<Item = &mut Page> {
    prj.pages.iter_mut().chain(prj.model_options.options.iter_mut().flat_map(|o| &mut o.parked).filter_map(|p| match &mut p.item {
        super::options::Item::Page(pg) => Some(&mut **pg),
        _ => None,
    }))
}

fn keep_page(pg: &mut Page, sent: Option<&Page>, engineering: bool) -> Result<(), String> {
    match sent {
        Some(sent) if !pg.keep_drawing_of(sent, engineering) && engineering => Err(pg.name.clone()),
        _ => Ok(()),
    }
}

/// [`super::Project::keep_drawings_of`] of `prj`, `outer` the pages sent of the project whose
/// baseline it is (none: the project itself or a baseline that was sent).
fn keep_in(prj: &mut super::Project, sent: &super::Project, outer: &Pool<'_>, engineering: bool) -> Result<(), String> {
    let here = Pool::of(live(sent));
    let mut pool = Pool::of(live(sent));
    for pg in live_mut(prj) {
        let id = pg.id;
        keep_page(pg, pool.take(id).or_else(|| outer.first(id)), engineering)?;
    }
    let fallback = |id: u64| here.first(id).or_else(|| outer.first(id));
    let paired = pairs(prj.revisions.iter().map(|r| r.name.as_str()), sent.revisions.iter().map(|r| r.name.as_str()));
    for (rev, was) in prj.revisions.iter_mut().zip(paired) {
        let was = was.map(|i| &sent.revisions[i]);
        let mut own = Pool::of(was.into_iter().flat_map(|r| r.pages.0.iter()));
        for pg in Arc::make_mut(&mut rev.pages.0) {
            let id = pg.id;
            let from = if was.is_some() { own.take(id) } else { fallback(id) };
            keep_page(pg, from, engineering)?;
        }
        if let Some(was) = was.filter(|was| was.pages == rev.pages) {
            rev.pages = was.pages.clone();
        }
    }
    let both = Pool::of(live(sent).chain(outer.0.values().flatten().copied()));
    // The project of a revision (#1178) is matched like a project of its own.
    let paired = pairs(prj.revisions.iter().map(|r| r.name.as_str()), sent.revisions.iter().map(|r| r.name.as_str()));
    for (b, was) in prj.revisions.iter_mut().zip(paired).filter(|(r, _)| !r.project.is_default()) {
        let was = was.map(|i| &sent.revisions[i]);
        let empty;
        let (from, around) = match was {
            Some(w) => (&*w.project.0, &Pool::default()),
            None => {
                empty = super::Project::default();
                (&empty, &both)
            }
        };
        keep_in(Arc::make_mut(&mut b.project.0), from, around, engineering)?;
        if let Some(was) = was.filter(|was| was.project == b.project) {
            b.project = was.project.clone();
        }
    }
    Ok(())
}

/// For every revision answered, the index of the one sent it stands for: the next
/// one sent of its name not yet taken, else (renamed) the next one sent not taken by name; none
/// for one the plugin added. Names repeat, so a name alone does not say which one it is.
fn pairs<'a>(answered: impl Iterator<Item = &'a str>, sent: impl Iterator<Item = &'a str>) -> Vec<Option<usize>> {
    let sent: Vec<&str> = sent.collect();
    let mut taken = vec![false; sent.len()];
    let mut paired: Vec<Option<usize>> = answered
        .map(|name| {
            let i = (0..sent.len()).find(|&i| !taken[i] && sent[i] == name)?;
            taken[i] = true;
            Some(i)
        })
        .collect();
    let mut left = (0..sent.len()).filter(|&i| !taken[i]);
    for p in paired.iter_mut().filter(|p| p.is_none()) {
        *p = left.next();
    }
    paired
}

#[cfg(test)]
mod tests;
