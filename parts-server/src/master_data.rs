//! The EPLAN symbol libraries the imports of uploaded EDZ files take the symbols from that
//! their macros only name: the exports (`.esl`) of the folder the server was started with
//! (`--master-data`, read only) and those uploaded on the web page (a folder beside the
//! database). Each can be switched off; the switched off ones are kept in a file beside
//! the database. An uploaded library is used before one of the folder with the same name.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The extension of a symbol library export.
const EXTENSION: &str = "esl";

/// Where a library comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Uploaded on the web page.
    Uploaded,
    /// The folder of the server's settings.
    Server,
}

/// A symbol library export the imports may use.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Library {
    /// `uploaded/<file>` or `server/<file>`.
    pub id: String,
    pub file: String,
    pub origin: Origin,
    pub bytes: u64,
    /// Seconds since 1970.
    pub modified: u64,
    pub enabled: bool,
}

/// The switched off libraries, by id.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Settings {
    disabled: BTreeSet<String>,
}

/// The symbol libraries of the server.
pub struct Libraries {
    server: Option<PathBuf>,
    uploaded: PathBuf,
    settings: PathBuf,
    lock: Mutex<()>,
}

impl Libraries {
    /// The libraries of the folder `server` and of those uploaded beside the database `data`.
    pub fn new(server: Option<PathBuf>, data: &Path) -> std::io::Result<Libraries> {
        let uploaded = data.with_extension("master-data");
        std::fs::create_dir_all(&uploaded)?;
        // Uploads an earlier run did not finish.
        for entry in std::fs::read_dir(&uploaded)?.flatten() {
            if entry.path().extension().is_some_and(|x| x == "part") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        Ok(Libraries { server, uploaded, settings: data.with_extension("master-data.json"), lock: Mutex::new(()) })
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn read_settings(&self) -> Settings {
        std::fs::read(&self.settings).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn write_settings(&self, settings: &Settings) -> Result<(), String> {
        let text = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
        let temp = self.settings.with_extension("json.part");
        std::fs::write(&temp, text).and_then(|()| std::fs::rename(&temp, &self.settings)).map_err(|e| format!("{}: {e}", self.settings.display()))
    }

    /// The exports of a folder, sorted by name; a folder that cannot be read has none.
    fn exports(dir: &Path, origin: Origin, disabled: &BTreeSet<String>) -> Vec<(Library, PathBuf)> {
        let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
        let mut out: Vec<(Library, PathBuf)> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case(EXTENSION)))
            .filter_map(|path| {
                let file = path.file_name()?.to_string_lossy().into_owned();
                let meta = std::fs::metadata(&path).ok()?;
                let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                let id = format!("{}/{file}", if origin == Origin::Uploaded { "uploaded" } else { "server" });
                let enabled = !disabled.contains(&id);
                Some((Library { id, file, origin, bytes: meta.len(), modified, enabled }, path))
            })
            .collect();
        out.sort_by_key(|(l, _)| l.file.to_lowercase());
        out
    }

    fn all(&self) -> Vec<(Library, PathBuf)> {
        let disabled = self.read_settings().disabled;
        let mut all = Libraries::exports(&self.uploaded, Origin::Uploaded, &disabled);
        if let Some(server) = &self.server {
            all.extend(Libraries::exports(server, Origin::Server, &disabled));
        }
        all
    }

    /// The libraries: the uploaded ones, then those of the server's folder.
    pub fn list(&self) -> Vec<Library> {
        let _g = self.guard();
        self.all().into_iter().map(|(l, _)| l).collect()
    }

    /// The files of the switched on libraries, in the order the import prefers them.
    pub fn sources(&self) -> Vec<PathBuf> {
        let _g = self.guard();
        self.all().into_iter().filter(|(l, _)| l.enabled).map(|(_, p)| p).collect()
    }

    /// Switches the library `id` on or off.
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<Library, String> {
        let _g = self.guard();
        let mut library = self.all().into_iter().map(|(l, _)| l).find(|l| l.id == id).ok_or_else(|| format!("no symbol library '{id}'"))?;
        let mut settings = self.read_settings();
        if enabled {
            settings.disabled.remove(id);
        } else {
            settings.disabled.insert(id.to_string());
        }
        self.write_settings(&settings)?;
        library.enabled = enabled;
        Ok(library)
    }

    /// Deletes the uploaded library `id`; those of the server's folder stay.
    pub fn delete(&self, id: &str) -> Result<(), String> {
        let _g = self.guard();
        let (library, path) = self.all().into_iter().find(|(l, _)| l.id == id).ok_or_else(|| format!("no symbol library '{id}'"))?;
        if library.origin != Origin::Uploaded {
            return Err(format!("'{}' is in the folder of the server's settings and cannot be deleted here", library.file));
        }
        std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut settings = self.read_settings();
        if settings.disabled.remove(id) {
            self.write_settings(&settings)?;
        }
        Ok(())
    }

    /// Where an upload of `file` ([`file_name`]) is written while it arrives.
    pub fn receiving(&self, file: &str) -> PathBuf {
        self.uploaded.join(format!("{file}.part"))
    }

    /// The upload of `file` arrived at `received`: it replaces an uploaded library of that
    /// name, switched on as it was.
    pub fn received(&self, file: &str, received: &Path) -> Result<Library, String> {
        let _g = self.guard();
        if !is_export(received) {
            let _ = std::fs::remove_file(received);
            return Err(format!("{file} is no EPLAN symbol library export"));
        }
        let target = self.uploaded.join(file);
        std::fs::rename(received, &target).map_err(|e| format!("{}: {e}", target.display()))?;
        let id = format!("uploaded/{file}");
        self.all().into_iter().map(|(l, _)| l).find(|l| l.id == id).ok_or_else(|| format!("no symbol library '{id}'"))
    }
}

/// The file begins as an EPLAN export (`<EplanPxfRoot`).
fn is_export(path: &Path) -> bool {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(4096).read_to_end(&mut head)).is_ok() && String::from_utf8_lossy(&head).contains("<EplanPxfRoot")
}

/// The name of an uploaded symbol library export without folders; other files are refused.
pub fn file_name(name: &str) -> Result<String, String> {
    let name = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let ext = format!(".{EXTENSION}");
    if name.len() <= ext.len() || !name.to_ascii_lowercase().ends_with(&ext) || name.starts_with('.') {
        return Err("only EPLAN symbol library exports (.esl) can be uploaded".into());
    }
    Ok(name.to_string())
}

#[cfg(test)]
mod tests;
