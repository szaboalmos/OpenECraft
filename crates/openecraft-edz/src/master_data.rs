//! The EPLAN master data of this computer: a folder of symbol library exports (`.esl`,
//! EPLAN's Master data › Symbols › Export) from which an import takes the definitions of
//! the symbols its macros could not map, so that they are mapped at the first import.
//! A library is known by the name of its export's root, else by the name of its file.
//! Exports are large (`IEC_symbol` about 100 MB): the symbol records of a library are
//! indexed once, by their place in the file, and only the records asked for are read.
use openecraft_core::symlib::ema::definitions::{self, Wanted};
use openecraft_core::symlib::UserSymbol;
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The extension of a symbol library export.
pub const EXTENSION: &str = "esl";

/// Folders of symbol library exports, or single exports, with the index of the libraries
/// read so far.
#[derive(Debug, Default)]
pub struct MasterData {
    sources: Vec<PathBuf>,
    indexed: HashMap<PathBuf, Index>,
}

/// The separator of the folders and exports in a list of master data (`a;b.esl`).
pub const LIST_SEPARATOR: char = ';';

/// Where the symbols of one export are: their records by number, for the file as it was.
#[derive(Debug)]
struct Index {
    stamp: (u64, Option<SystemTime>),
    records: BTreeMap<String, Range<u64>>,
}

/// What [`MasterData::definitions`] found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub definitions: Vec<UserSymbol>,
    /// The wanted symbols that are in no export of the folder, as `LIBRARY/NUMBER/VARIANT`.
    pub missing: Vec<String>,
    /// Why the folder could not be read (it is gone, an export cannot be read).
    pub error: Option<String>,
}

/// Reads a parts file (`read`, with the definitions it is given) with the definitions
/// `mappings`; when its macros leave symbols unmapped that `master` has, it is read again
/// with those too. A folder that cannot be read leaves the first reading.
pub fn read_with(
    mappings: &[UserSymbol],
    master: Option<&mut MasterData>,
    read: impl Fn(&[UserSymbol]) -> Result<crate::Edz, String>,
) -> Result<(crate::Edz, Found), String> {
    let first = read(mappings)?;
    let Some(master) = master else { return Ok((first, Found::default())) };
    let wanted: Vec<Wanted> = definitions::unresolved(first.parts.iter().flat_map(|p| &p.eplan_variants).map(|v| &**v))
        .into_iter()
        .filter(|w| !mappings.iter().any(|s| s.key == definitions::key(w)))
        .collect();
    if wanted.is_empty() {
        return Ok((first, Found::default()));
    }
    let found = match master.definitions(&wanted) {
        Ok(found) => found,
        Err(error) => return Ok((first, Found { missing: wanted.iter().map(name).collect(), error: Some(error), ..Found::default() })),
    };
    if found.definitions.is_empty() {
        return Ok((first, found));
    }
    let all: Vec<UserSymbol> = mappings.iter().chain(&found.definitions).cloned().collect();
    Ok((read(&all)?, found))
}

impl MasterData {
    pub fn new(dir: impl Into<PathBuf>) -> MasterData {
        MasterData::of(vec![dir.into()])
    }

    /// The master data of several folders and single exports; a library in more than one
    /// is taken from the first.
    pub fn of(sources: Vec<PathBuf>) -> MasterData {
        MasterData { sources, indexed: HashMap::new() }
    }

    /// The master data of a list of folders and exports separated by [`LIST_SEPARATOR`].
    pub fn from_list(list: &str) -> MasterData {
        MasterData::of(list.split(LIST_SEPARATOR).map(str::trim).filter(|p| !p.is_empty()).map(PathBuf::from).collect())
    }

    /// The first folder or export.
    pub fn dir(&self) -> &Path {
        self.sources.first().map_or(Path::new(""), PathBuf::as_path)
    }

    /// The exports of the folders by the library they hold. The folders are listed at every
    /// call, so that an export added or replaced meanwhile is found.
    pub fn libraries(&self) -> Result<BTreeMap<String, PathBuf>, String> {
        let mut files = Vec::new();
        for source in &self.sources {
            if source.is_file() {
                files.push(source.clone());
                continue;
            }
            let entries = std::fs::read_dir(source).map_err(|e| format!("{}: {e}", source.display()))?;
            let mut listed: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            listed.sort();
            files.extend(listed);
        }
        let mut out = BTreeMap::new();
        for path in files {
            if !path.is_file() || !path.extension().is_some_and(|x| x.eq_ignore_ascii_case(EXTENSION)) {
                continue;
            }
            let mut head = Vec::new();
            if std::fs::File::open(&path).and_then(|f| f.take(4096).read_to_end(&mut head)).is_err() {
                continue;
            }
            let name = definitions::library_name(&crate::decode_text(&head)).or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()));
            if let Some(name) = name {
                out.entry(name).or_insert(path);
            }
        }
        Ok(out)
    }

    /// The definitions of the `wanted` symbols (each with its variant) that the exports of
    /// the folder hold, and those they do not.
    pub fn definitions(&mut self, wanted: &[Wanted]) -> Result<Found, String> {
        let libraries = self.libraries()?;
        let mut found = Found::default();
        let mut by_library: BTreeMap<&str, Vec<Wanted>> = BTreeMap::new();
        for w in wanted {
            by_library.entry(&w.0).or_default().push(w.clone());
        }
        for (library, wanted) in by_library {
            let Some(file) = libraries.get(library) else {
                found.missing.extend(wanted.iter().map(name));
                continue;
            };
            let (definitions, missing) = self.read(library, file, &wanted)?;
            found.definitions.extend(definitions);
            found.missing.extend(missing);
        }
        Ok(found)
    }

    /// The wanted symbols of one library from its export `file`.
    fn read(&mut self, library: &str, file: &Path, wanted: &[Wanted]) -> Result<(Vec<UserSymbol>, Vec<String>), String> {
        let stamp = stamp(file)?;
        if self.indexed.get(file).is_none_or(|i| i.stamp != stamp) {
            let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
            self.indexed.insert(file.to_path_buf(), Index { stamp, records: records(&bytes) });
        }
        let index = &self.indexed[file];
        let mut ranges: Vec<&Range<u64>> = wanted.iter().filter_map(|w| index.records.get(&w.1)).collect();
        ranges.sort_by_key(|r| r.start);
        ranges.dedup();
        let mut body = String::new();
        let mut f = std::fs::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
        for r in ranges {
            let mut record = vec![0; usize::try_from(r.end - r.start).map_err(|e| e.to_string())?];
            f.seek(SeekFrom::Start(r.start)).and_then(|_| f.read_exact(&mut record)).map_err(|e| format!("{}: {e}", file.display()))?;
            body.push_str(&String::from_utf8_lossy(&record));
        }
        let text = format!(r#"<EplanPxfRoot Name="{}" Type="SymbolLibrary"><O46 A1="46/1">{body}</O46></EplanPxfRoot>"#, xml_attribute(library));
        definitions::read(&text, wanted)
    }
}

/// `LIBRARY/NUMBER/VARIANT` of a wanted symbol.
fn name(w: &Wanted) -> String {
    match w.2 {
        Some(v) => format!("{}/{}/{v}", w.0, w.1),
        None => format!("{}/{}", w.0, w.1),
    }
}

fn stamp(file: &Path) -> Result<(u64, Option<SystemTime>), String> {
    let meta = std::fs::metadata(file).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok((meta.len(), meta.modified().ok()))
}

fn xml_attribute(text: &str) -> String {
    text.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

/// The symbol records `O20` of an export (UTF-8, as EPLAN writes them) by their number
/// `A242`: from the start of their tag to the end of `</O20>`. An export in another
/// encoding has none.
fn records(bytes: &[u8]) -> BTreeMap<String, Range<u64>> {
    let mut out = BTreeMap::new();
    let Ok(text) = std::str::from_utf8(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)) else { return out };
    let offset = bytes.len() - text.len();
    let mut at = 0;
    while let Some(start) = text[at..].find("<O20 ").map(|i| at + i) {
        let Some(head) = text[start..].find('>').map(|h| start + h) else { break };
        at = head + 1;
        if text[..head].ends_with('/') {
            continue;
        }
        let Some(end) = text[at..].find("</O20>").map(|e| at + e + "</O20>".len()) else { break };
        let number = text[start..head].split(" A242=\"").nth(1).and_then(|s| s.split('"').next());
        if let Some(number) = number {
            out.entry(number.to_string()).or_insert((start + offset) as u64..(end + offset) as u64);
        }
        at = end;
    }
    out
}

#[cfg(test)]
mod tests;
