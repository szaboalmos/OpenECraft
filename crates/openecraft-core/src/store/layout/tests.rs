use super::*;
use crate::document::Document;
use crate::model::{Page, PageKind};
use crate::sample::demo_project;
use crate::zip::ZipWriter;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openecraft-layout-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn with_document() -> Project {
    let mut prj = demo_project();
    let id = prj.new_id();
    let mut doc = Page::new(id, "8", "Data sheet", PageKind::Document);
    *doc.graphics_mut().document_mut() = Some(Document::new("sheet.pdf", b"%PDF-1.4 test"));
    prj.pages.push(doc);
    prj
}

/// The demo as the JSON of an older format.
fn old_json(format: u32) -> String {
    let mut v: serde_json::Value = serde_json::from_str(&demo_project().to_json()).unwrap();
    v["format"] = format.into();
    serde_json::to_string(&v).unwrap()
}

#[test]
fn manifests_are_known_by_their_extension() {
    assert!(is_manifest(Path::new("plant/Plant.oecproj")) && is_manifest(Path::new("PLANT.OECPROJ")));
    assert!(!is_manifest(Path::new("plant.oecp")) && !is_manifest(Path::new("plant.oec")));
}

#[test]
fn a_project_round_trips_through_a_folder() {
    let dir = temp_dir("round-trip").join("plant");
    let prj = with_document();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let manifest = dir.join(format!("{}.oecproj", file_stem(&prj.info.name)));
    assert!(manifest.is_file() && dir.join("models").is_dir() && dir.join("pages").is_dir());
    assert!(dir.join(".gitattributes").is_file() && dir.join("project.json").is_file());
    // The embedded file is in documents/ by its hash.
    let docs: Vec<_> = std::fs::read_dir(dir.join("documents")).unwrap().flatten().collect();
    assert_eq!(docs.len(), 1);
    assert!(docs[0].file_name().to_string_lossy().ends_with(".pdf") && !dir.join("files").exists());

    let reopened = ProjectFolder::open(&manifest).unwrap();
    assert_eq!(reopened, folder);
    assert_eq!((reopened.manifest.name.as_str(), reopened.manifest.format), (prj.info.name.as_str(), prj.file_format()));
    assert_eq!(reopened.manifest.id.len(), 32);
    assert_eq!(reopened.manifest.standards, ["general"]);
    let loaded = reopened.load().unwrap();
    assert!(loaded.project == prj && !loaded.conversion.converted());
    // The same project changes no file; an edit changes one page; a removed page loses its file.
    assert_eq!(reopened.save(&prj).unwrap().changed, 0);
    let mut edited = prj.clone();
    edited.pages[0].name.push_str(" (edited)");
    assert_eq!(reopened.save(&edited).unwrap().changed, 1);
    edited.pages.remove(1);
    assert!(reopened.save(&edited).unwrap().changed >= 1);
    assert!(reopened.load().unwrap().project == edited);
    // The standards of the project and the items of IEC come back.
    assert!(!std::fs::read_to_string(dir.join("project.json")).unwrap().contains("\"standards\""));
    // (Without the points placed for wire numbers, which need a newer format.)
    let mut standards = edited.clone();
    standards.pages.iter_mut().for_each(|pg| pg.conn_defs.clear());
    standards.standards.libraries.entry("iec".into()).or_default().plot_frame.push(crate::frame::PlotFrame { name: "Client".into(), ..Default::default() });
    standards.standards.order = vec!["iec".into()];
    standards.format = standards.file_format();
    reopened.save(&standards).unwrap();
    let index = std::fs::read_to_string(dir.join("project.json")).unwrap();
    assert!(index.contains("\"standards\"") && index.contains(&format!("\"format\": {},", crate::model::STANDARDS_FORMAT)));
    assert!(reopened.load().unwrap().project == standards);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_folder_of_others_is_not_taken() {
    let dir = temp_dir("not-empty");
    std::fs::write(dir.join("notes.txt"), "mine").unwrap();
    assert!(ProjectFolder::create(&dir, &demo_project()).is_err());
    assert_eq!(std::fs::read_to_string(dir.join("notes.txt")).unwrap(), "mine");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_newer_layout_is_refused() {
    let dir = temp_dir("newer");
    let manifest = dir.join("a.oecproj");
    std::fs::write(&manifest, format!("{{\"layout\": {}}}", FOLDER_LAYOUT + 2)).unwrap();
    let err = ProjectFolder::open(&manifest).unwrap_err();
    assert!(!err.contains("oecdb"), "a newer layout is not taken for a database folder: {err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_database_folder_of_a_develop_build_is_refused_with_its_backup() {
    let base = temp_dir("db-layout");
    let dir = base.join("plant");
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = dir.join("plant.oecproj");
    std::fs::write(&manifest, format!("{{\"layout\": {DB_LAYOUT}}}")).unwrap();
    std::fs::write(dir.join("project.oecdb"), b"x").unwrap();
    let error = ProjectFolder::open(&manifest).err().unwrap();
    assert!(error.contains("project.oecdb") && error.contains(&format!("{}.split.bak", dir.display())), "{error}");
    // The layout of a folder with library files is another one: a stray database file does not matter.
    assert_ne!(FOLDER_LAYOUT, DB_LAYOUT);
    std::fs::write(&manifest, format!("{{\"layout\": {FOLDER_LAYOUT}}}")).unwrap();
    assert!(ProjectFolder::open(&manifest).is_ok());
    // Without its database the develop layout is still none this version writes.
    std::fs::write(&manifest, format!("{{\"layout\": {DB_LAYOUT}}}")).unwrap();
    std::fs::remove_file(dir.join("project.oecdb")).unwrap();
    let error = ProjectFolder::open(&manifest).err().unwrap();
    assert!(error.contains(&format!("file layout {DB_LAYOUT}")), "{error}");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn old_files_become_a_folder_with_a_backup() {
    let dir = temp_dir("import");
    let prj = with_document();
    // .oec of format 2: converted, so the original is backed up.
    let oec = dir.join("old.oec");
    std::fs::write(&oec, old_json(2)).unwrap();
    let (folder, conv, backup) = ProjectFolder::import(&oec, &dir.join("from-oec")).unwrap();
    assert!(conv.converted() && conv.from == 2);
    assert!(backup.is_some_and(|b| b.is_file()) && oec.is_file());
    assert_eq!(folder.load().unwrap().project.pages.len(), demo_project().pages.len());
    // .oec of the current format: no conversion, no backup.
    let current = dir.join("current.oec");
    std::fs::write(&current, prj.to_json()).unwrap();
    let (folder, conv, backup) = ProjectFolder::import(&current, &dir.join("from-current")).unwrap();
    assert!(!conv.converted() && backup.is_none());
    assert!(folder.load().unwrap().project == prj);
    // .oecz of this version and of version 1 (one project file, format 2).
    let oecz = dir.join("new.oecz");
    std::fs::write(&oecz, archive::archive_with(&prj, &Default::default(), Vec::new()).unwrap()).unwrap();
    let (folder, conv, _) = ProjectFolder::import(&oecz, &dir.join("from-oecz")).unwrap();
    assert!(!conv.converted() && folder.load().unwrap().project.pages.len() == prj.pages.len());
    let mut zip = ZipWriter::new("2026-01-01");
    zip.add("project.oec", old_json(2).as_bytes());
    zip.add("manifest.json", b"{\"version\": 1}");
    let v1 = dir.join("v1.oecz");
    std::fs::write(&v1, zip.finish()).unwrap();
    let (folder, conv, backup) = ProjectFolder::import(&v1, &dir.join("from-v1")).unwrap();
    assert!(conv.from == 2 && backup.is_some_and(|b| b.is_file()));
    assert_eq!(folder.load().unwrap().project.pages.len(), demo_project().pages.len());
    // .oecp split project.
    let index = dir.join("split").join("plant.oecp");
    split_folder::save(&index, &prj).unwrap();
    let (folder, conv, backup) = ProjectFolder::import(&index, &dir.join("from-split")).unwrap();
    assert!(!conv.converted() && backup.is_none());
    assert!(folder.load().unwrap().project == prj);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_exports_to_an_oec_file_that_still_opens() {
    let dir = temp_dir("export");
    let prj = with_document();
    let folder = ProjectFolder::create(&dir.join("plant"), &prj).unwrap();
    let file = dir.join("out.oec");
    folder.export(&file).unwrap();
    let (back, conv) = archive::read_project(&std::fs::read(&file).unwrap()).unwrap();
    assert!(back == prj && !conv.converted());
    let _ = std::fs::remove_dir_all(&dir);
}

fn page_files(dir: &Path) -> Vec<PathBuf> {
    walk(&fsys::Native, &dir.join("pages"))
}

#[test]
fn changes_of_others_survive_a_save() {
    let dir = temp_dir("foreign").join("plant");
    let prj = demo_project();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let mut mine = folder.load().unwrap().project;
    let files = page_files(&dir);
    // Another program (a pull) changes one page, adds one and the project is saved meanwhile.
    let changed = std::fs::read_to_string(&files[0]).unwrap().replacen("\"name\"", "\"name\": \"x\", \"name_was\"", 1);
    std::fs::write(&files[0], &changed).unwrap();
    std::fs::write(dir.join("pages").join("999999.json"), "{}").unwrap();
    mine.info.name.push_str(" (mine)");
    let saved = folder.save(&mine).unwrap();
    assert_eq!(saved.foreign, 2, "the changed and the new page");
    assert_eq!(std::fs::read_to_string(&files[0]).unwrap(), changed);
    assert!(dir.join("pages").join("999999.json").is_file());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_peek_leaves_the_files_a_load_read() {
    let dir = temp_dir("peek").join("plant");
    let folder = ProjectFolder::create(&dir, &demo_project()).unwrap();
    assert!(folder.is_current());
    let mut mine = folder.load().unwrap().project;
    let files = page_files(&dir);
    let changed = std::fs::read_to_string(&files[0]).unwrap().replacen("\"name\"", "\"name\": \"x\", \"name_was\"", 1);
    std::fs::write(&files[0], &changed).unwrap();
    // A tool that only reads the folder meanwhile: the save still finds the change of the other program.
    ProjectFolder::open(&folder.manifest_path).unwrap().peek().unwrap();
    mine.info.name.push_str(" (mine)");
    assert_eq!(folder.save(&mine).unwrap().foreign, 1);
    assert_eq!(std::fs::read_to_string(&files[0]).unwrap(), changed);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_replaced_document_is_removed_and_not_read() {
    let dir = temp_dir("documents").join("plant");
    let prj = with_document();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let mut mine = folder.load().unwrap().project;
    let page = mine.pages.iter_mut().find(|p| p.graphics().document().is_some()).unwrap();
    *page.graphics_mut().document_mut() = Some(Document::new("sheet.pdf", b"%PDF-1.4 replaced"));
    assert!(folder.save(&mine).unwrap().changed >= 1);
    let names: Vec<_> = std::fs::read_dir(dir.join("documents")).unwrap().flatten().collect();
    assert_eq!(names.len(), 1, "the old file is gone");
    // A file nobody names is not read.
    std::fs::write(dir.join("documents").join("orphan.pdf"), b"x").unwrap();
    assert!(folder.load().unwrap().project == mine);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_converted_folder_is_backed_up_as_a_whole() {
    let dir = temp_dir("backup").join("plant");
    let folder = ProjectFolder::create(&dir, &with_document()).unwrap();
    // Make the project of the folder look like an older format.
    let index = dir.join("project.json");
    let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
    json["project"]["format"] = 2.into();
    let old = serde_json::to_string_pretty(&json).unwrap();
    std::fs::write(&index, &old).unwrap();
    let loaded = folder.load().unwrap();
    assert!(loaded.conversion.converted());
    let backup = backup_original(&dir.join("x.oecproj"), &loaded.conversion).unwrap().unwrap();
    assert_eq!(std::fs::read_to_string(backup.join("project.json")).unwrap(), old);
    assert!(backup.join("documents").is_dir());
    // Upgraded again without a change (opened, not written): the copy of the same files is kept once.
    assert_eq!(backup_original(&dir.join("x.oecproj"), &loaded.conversion).unwrap().unwrap(), backup);
    let next = backup.with_file_name("plant.format2.1.bak");
    assert!(!next.exists());
    // Another original gets a copy of its own; the earlier one stays.
    std::fs::write(dir.join("documents").join("added.txt"), b"x").unwrap();
    assert_eq!(backup_original(&dir.join("x.oecproj"), &loaded.conversion).unwrap().unwrap(), next);
    assert!(next.join("documents").join("added.txt").is_file() && !backup.join("documents").join("added.txt").exists());
    // A folder in the current format needs none.
    let current = ProjectFolder::create(&dir.parent().unwrap().join("current"), &demo_project()).unwrap();
    assert!(backup_original(&current.manifest_path, &current.load().unwrap().conversion).unwrap().is_none());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_chosen_manifest_gets_a_folder_of_its_own() {
    let dir = temp_dir("place");
    assert_eq!(place(&dir.join("a.oecproj")), dir.join("a.oecproj"));
    std::fs::write(dir.join("other.txt"), "x").unwrap();
    assert_eq!(place(&dir.join("a")), dir.join("a").join("a.oecproj"));
    let _ = std::fs::remove_dir_all(&dir);
}

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = ZipWriter::new("2026-12-01");
    for (name, content) in entries {
        z.add(name, content);
    }
    z.finish()
}

#[test]
fn a_folder_round_trips_through_an_archive() {
    let base = temp_dir("oecz");
    let prj = with_document();
    let dir = base.join("plant");
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    // Files that belong to the folder and files that never go into an archive.
    std::fs::create_dir_all(dir.join("library")).unwrap();
    std::fs::write(dir.join("library/macro.json"), b"{}").unwrap();
    std::fs::write(dir.join("models/part.stl"), b"solid").unwrap();
    for name in [".lock", "pages/p.json.tmp", "models/x.db-journal", ".cache/c", "output/o.pdf", "history/h.json"] {
        std::fs::create_dir_all(dir.join(name).parent().unwrap()).unwrap();
        std::fs::write(dir.join(name), "x").unwrap();
    }
    let opts = ArchiveOptions { comment: "Handover".into(), date: "2026-12-01".into(), pdf: Some(|_, _| "%PDF-1.4 test".into()), compact: false };
    let bytes = folder.archive_with(&prj, &opts, Vec::new()).unwrap();
    let info = archive::manifest(&bytes).unwrap();
    assert_eq!((info.version, info.name.as_str(), info.pages), (archive::ARCHIVE_VERSION, prj.info.name.as_str(), prj.pages.len()));
    for gone in [".lock", ".tmp", "journal", ".cache", "output/"] {
        assert!(!info.files.iter().any(|f| f.contains(gone)), "{gone}");
    }
    for kept in ["project.json", "library/macro.json", "models/part.stl", ".gitignore", "project.pdf", "history/h.json"] {
        assert!(info.files.iter().any(|f| f == kept), "{kept}");
    }
    assert!(info.files.iter().any(|f| f.starts_with("documents/")) && !info.files.iter().any(|f| f.starts_with("files/")));
    let names: Vec<String> = zip::read_zip(&bytes).unwrap().into_iter().map(|(n, _)| n).collect();
    assert!(!names.iter().any(|n| n.contains(".lock") || n.contains(".tmp")));

    let copy = base.join("copy");
    let (unpacked, conv) = ProjectFolder::unpack(&bytes, &copy).unwrap();
    assert!(!conv.converted());
    assert_eq!(unpacked.manifest, folder.manifest);
    assert!(unpacked.load().unwrap().project == prj);
    assert_eq!(std::fs::read(copy.join("library/macro.json")).unwrap(), b"{}");
    assert_eq!(std::fs::read(copy.join("history/h.json")).unwrap(), b"x");
    assert!(!copy.join(".lock").exists() && !copy.join("output").exists() && !copy.join("manifest.json").exists() && !copy.join("project.pdf").exists());
    // The archive is read as a project too.
    let (back, m, _) = archive::restore(&bytes).unwrap();
    assert!(back == prj && m.version == archive::ARCHIVE_VERSION);
    // An import of the archive keeps the id.
    let file = base.join("plant.oecz");
    std::fs::write(&file, &bytes).unwrap();
    let (imported, _, backup) = ProjectFolder::import(&file, &base.join("imported")).unwrap();
    assert!(backup.is_none() && imported.manifest == folder.manifest);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn unpacking_needs_an_empty_folder_and_safe_names() {
    let base = temp_dir("oecz-refuse");
    let prj = with_document();
    let folder = ProjectFolder::create(&base.join("plant"), &prj).unwrap();
    let bytes = folder.archive_with(&prj, &ArchiveOptions::default(), Vec::new()).unwrap();
    let busy = base.join("busy");
    std::fs::create_dir_all(&busy).unwrap();
    std::fs::write(busy.join("mine.txt"), "keep").unwrap();
    assert!(ProjectFolder::unpack(&bytes, &busy).unwrap_err().contains("not empty"));
    assert_eq!(std::fs::read_to_string(busy.join("mine.txt")).unwrap(), "keep");
    for name in ["../evil.txt", "pages/../../evil.txt", "/evil.txt", "C:/evil.txt", "pages\\evil.json"] {
        let evil = zip_of(&[("Plant.oecproj", b"{}"), (name, b"x")]);
        let target = base.join("evil");
        assert!(ProjectFolder::unpack(&evil, &target).unwrap_err().contains("leaves the folder"), "{name}");
        assert!(!target.exists() && !base.join("evil.txt").exists());
    }
    assert!(ProjectFolder::unpack(&zip_of(&[("a.txt", b"x")]), &base.join("none")).is_err());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn unpacking_skips_directory_entries_and_refuses_a_newer_archive() {
    let base = temp_dir("oecz-dirs");
    let prj = with_document();
    let folder = ProjectFolder::create(&base.join("plant"), &prj).unwrap();
    let bytes = folder.archive_with(&prj, &ArchiveOptions::default(), Vec::new()).unwrap();
    let entries = crate::zip::read_zip(&bytes).unwrap();
    let mut all: Vec<(&str, &[u8])> = vec![("pages/", b""), ("models/", b"")];
    all.extend(entries.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
    let (opened, _) = ProjectFolder::unpack(&zip_of(&all), &base.join("copy")).unwrap();
    assert_eq!(opened.manifest, folder.manifest);
    let newer = zip_of(&[("manifest.json", br#"{"version":99}"#), ("Plant.oecproj", b"{}")]);
    let target = base.join("newer");
    assert!(ProjectFolder::unpack(&newer, &target).unwrap_err().contains("newer version"));
    assert!(!target.exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn older_archives_are_still_read() {
    let prj = demo_project();
    let bytes = archive::archive_with(&prj, &ArchiveOptions::default(), Vec::new()).unwrap();
    assert_eq!(archive::manifest(&bytes).unwrap().version, 2);
    assert!(archive::restore(&bytes).unwrap().0 == prj);
    let v1 = zip_of(&[("project.oec", prj.to_json().as_bytes())]);
    assert!(archive::read_project(&v1).unwrap().0 == prj);
}

/// The demo with two title blocks (not in the order of their names) and a plot frame.
fn with_items() -> Project {
    let mut prj = demo_project();
    for name in ["TB2", "TB1"] {
        prj.forms.title_blocks.push(crate::model::forms::Form { name: name.into(), ..Default::default() });
    }
    prj.forms.frames.push(serde_json::from_str(r#"{"name": "F1"}"#).unwrap());
    prj.sync_device_ids();
    prj
}

fn library_files(dir: &Path) -> Vec<String> {
    walk(&fsys::Native, &dir.join("library")).iter().map(|p| rel_path(dir, p)).collect()
}

fn disk(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    // The daily backup is no file of the project.
    walk(&fsys::Native, dir).iter().map(|p| (rel_path(dir, p), std::fs::read(p).unwrap())).filter(|(rel, _)| rel != integrity::BACKUP).collect()
}

/// Makes the folder look as an older version wrote it: the items in the data files.
fn without_library(dir: &Path, prj: &Project) {
    let _ = std::fs::remove_dir_all(dir.join("library"));
    for (name, content) in storage::split(prj).unwrap().into_iter().filter(|(n, _)| n.starts_with("data/")) {
        std::fs::create_dir_all(dir.join(&name).parent().unwrap()).unwrap();
        std::fs::write(dir.join(name), content).unwrap();
    }
}

#[test]
fn library_items_are_files_with_stable_bytes() {
    let dir = temp_dir("library").join("plant");
    let prj = with_items();
    assert!(!prj.parts.is_empty());
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let files = library_files(&dir);
    for kind in ["part", "title_block", "plot_frame"] {
        assert!(files.iter().any(|f| f.starts_with(&format!("library/general/{kind}/"))), "{kind}");
    }
    assert!(files.iter().any(|f| f == "library/general/title_block.order.json"));
    // The items are out of the data files.
    assert!(!dir.join("data/parts").exists());
    let forms = std::fs::read_to_string(dir.join("data/forms.json")).unwrap();
    assert!(!forms.contains("title_blocks") && !forms.contains("TB1"));
    // The envelope: the order of the canonical writer, one value per line.
    let part = files.iter().find(|f| f.starts_with("library/general/part/")).unwrap();
    let text = std::fs::read_to_string(dir.join(part)).unwrap();
    let keys: Vec<&str> = text.lines().filter(|l| l.starts_with("  \"")).map(|l| l.trim().split('"').nth(1).unwrap()).collect();
    assert_eq!(keys, ["id", "name", "format", "kind", "standard", "key", "item"]);
    assert!(text.lines().count() > 10 && text.ends_with("}\n"));
    // Reload equal (also the order of the title blocks); a repeated save changes nothing.
    let before = disk(&dir);
    let loaded = folder.load().unwrap();
    assert!(loaded.project == prj);
    assert_eq!(loaded.project.forms.title_blocks.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["TB2", "TB1"]);
    assert_eq!(folder.save(&prj).unwrap().changed, 0);
    assert_eq!(disk(&dir), before);
    // Only the item that changed is rewritten.
    let mut edited = prj.clone();
    edited.parts[0].description.push_str(" (edited)");
    assert_eq!(folder.save(&edited).unwrap().changed, 1);
    assert!(folder.load().unwrap().project == edited);
    // A removed item loses its file.
    let removed = edited.parts.remove(0);
    edited.forms.frames.clear();
    folder.save(&edited).unwrap();
    assert!(folder.load().unwrap().project == edited);
    assert!(!library_files(&dir).iter().any(|f| f.contains("plot_frame") || f.ends_with(&format!("{}.json", storage::file_stem(&removed.number)))));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_folder_without_a_library_opens_and_migrates_on_save() {
    let dir = temp_dir("library-old").join("plant");
    let prj = with_items();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    without_library(&dir, &prj);
    assert!(dir.join("data/parts").is_dir() && !dir.join("library").exists());
    let reopened = ProjectFolder::open(&dir.join(format!("{}.oecproj", file_stem(&prj.info.name)))).unwrap();
    assert!(reopened.load().unwrap().project == prj);
    let saved = reopened.save(&prj).unwrap();
    assert!(saved.changed > 0 && saved.foreign == 0);
    assert!(walk(&fsys::Native, &dir.join("data/parts")).is_empty() && library_files(&dir).len() > 3);
    assert!(folder.load().unwrap().project == prj);
    assert_eq!(folder.save(&prj).unwrap().changed, 0);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_leftover_temporary_file_is_ignored_and_a_stray_file_kept() {
    let dir = temp_dir("library-tmp").join("plant");
    let prj = with_items();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let part = library_files(&dir).into_iter().find(|f| f.starts_with("library/general/part/")).unwrap();
    std::fs::write(dir.join(format!("{part}.tmp")), "{ half").unwrap();
    std::fs::create_dir_all(dir.join("library/other/part")).unwrap();
    std::fs::write(dir.join("library/other/part/x.json"), "{}").unwrap();
    std::fs::write(dir.join("library/macro.json"), "{}").unwrap();
    assert!(folder.load().unwrap().project == prj);
    let mut edited = prj.clone();
    edited.parts.clear();
    assert_eq!(folder.save(&edited).unwrap().foreign, 0);
    assert!(folder.load().unwrap().project == edited);
    assert!(dir.join("library/other/part/x.json").is_file() && dir.join("library/macro.json").is_file());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn an_item_file_changed_by_another_program_survives_a_save() {
    let dir = temp_dir("library-foreign").join("plant");
    let prj = with_items();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let mut mine = folder.load().unwrap().project;
    let part = library_files(&dir).into_iter().find(|f| f.starts_with("library/general/part/")).unwrap();
    let theirs = std::fs::read_to_string(dir.join(&part)).unwrap().replacen("\"name\": \"", "\"name\": \"theirs ", 1);
    std::fs::write(dir.join(&part), &theirs).unwrap();
    // The project changes the same item; another item is dropped.
    mine.parts[0].description.push_str(" (mine)");
    mine.forms.frames.clear();
    let saved = folder.save(&mine).unwrap();
    assert_eq!(saved.foreign, 1);
    assert_eq!(std::fs::read_to_string(dir.join(&part)).unwrap(), theirs);
    assert!(!library_files(&dir).iter().any(|f| f.contains("plot_frame")));
    // A new item file of another program is counted and kept as well.
    let added = format!("{}/zzz.json", part.rsplit_once('/').unwrap().0);
    std::fs::write(dir.join(&added), "{}").unwrap();
    assert_eq!(folder.save(&mine).unwrap().foreign, 2);
    assert!(dir.join(&added).is_file());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn commits_write_library_files_and_move_old_items() {
    let dir = temp_dir("library-commit").join("plant");
    let prj = with_items();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let mut edited = folder.load().unwrap().project;
    edited.parts[0].description.push_str(" (edited)");
    edited.forms.title_blocks.remove(0);
    edited.forms.title_blocks[0].name = "TB3".into();
    let saved = folder.commit(&crate::store::Changeset::between(Some(&prj), &edited).unwrap()).unwrap();
    assert_eq!(saved.foreign, 0);
    assert!(!dir.join("data/parts").exists());
    assert!(folder.load().unwrap().project == edited);
    assert_eq!(library_files(&dir).iter().filter(|f| f.starts_with("library/general/title_block/")).count(), 1);
    // A folder written before: the commit of one part moves it, the others stay readable.
    let old = temp_dir("library-commit-old").join("plant");
    let again = ProjectFolder::create(&old, &prj).unwrap();
    without_library(&old, &prj);
    let mut changed = again.load().unwrap().project;
    changed.parts[0].description.push_str(" (edited)");
    again.commit(&crate::store::Changeset::between(Some(&prj), &changed).unwrap()).unwrap();
    assert!(again.load().unwrap().project == changed);
    let last = changed.clone();
    changed.parts.remove(0);
    again.commit(&crate::store::Changeset::between(Some(&last), &changed).unwrap()).unwrap();
    assert!(again.load().unwrap().project == changed);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    let _ = std::fs::remove_dir_all(old.parent().unwrap());
}

#[test]
fn a_commit_of_forms_keeps_their_other_fields_and_macros_are_files() {
    let dir = temp_dir("library-forms-fields").join("plant");
    let mut prj = with_items();
    prj.forms.default_title_block = "TB1".into();
    prj.layout.macros.push(crate::panel::PanelMacro { name: "Row".into(), ..Default::default() });
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    assert!(library_files(&dir).iter().any(|f| f.starts_with("library/general/macro/")));
    let mut edited = folder.load().unwrap().project;
    assert!(edited == prj);
    edited.forms.title_blocks[0].name = "TB3".into();
    folder.commit(&crate::store::Changeset::between(Some(&prj), &edited).unwrap()).unwrap();
    assert!(dir.join("data/forms.json").exists());
    assert!(folder.load().unwrap().project == edited);
    let last = edited.clone();
    edited.layout.macros.clear();
    folder.commit(&crate::store::Changeset::between(Some(&last), &edited).unwrap()).unwrap();
    assert!(!library_files(&dir).iter().any(|f| f.starts_with("library/general/macro/")));
    assert!(folder.load().unwrap().project == edited);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn library_items_round_trip_through_an_archive() {
    let base = temp_dir("library-oecz");
    let prj = with_items();
    let dir = base.join("plant");
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let mut edited = prj.clone();
    edited.parts[0].description.push_str(" (unsaved)");
    // The archive holds the items of the project it is made of, not those on disk.
    let bytes = folder.archive_with(&edited, &ArchiveOptions::default(), Vec::new()).unwrap();
    let names: Vec<String> = zip::read_zip(&bytes).unwrap().into_iter().map(|(n, _)| n).collect();
    assert!(names.iter().any(|n| n.starts_with("library/general/part/")) && !names.iter().any(|n| n.starts_with("data/parts/")));
    let copy = base.join("copy");
    let (unpacked, _) = ProjectFolder::unpack(&bytes, &copy).unwrap();
    assert!(unpacked.load().unwrap().project == edited);
    assert_eq!(library_files(&copy).len(), names.iter().filter(|n| n.starts_with("library/")).count());
    assert!(archive::restore(&bytes).unwrap().0 == edited);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_failed_library_write_leaves_the_items_in_the_data_files() {
    let dir = temp_dir("library-order").join("plant");
    let prj = with_items();
    ProjectFolder::create(&dir, &prj).unwrap();
    without_library(&dir, &prj);
    let before = disk(&dir);
    // A file where the folder goes: every library write fails.
    std::fs::write(dir.join("library"), b"x").unwrap();
    let folder = ProjectFolder::open(&dir.join(format!("{}.oecproj", file_stem(&prj.info.name)))).unwrap();
    assert!(folder.save(&prj).is_err());
    let after = disk(&dir);
    for name in before.keys().filter(|n| n.starts_with("data/")) {
        assert_eq!(after.get(name), before.get(name), "{name}");
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_folder_with_library_files_needs_the_newer_layout() {
    let dir = temp_dir("library-layout").join("plant");
    let prj = with_items();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    assert_eq!(folder.manifest.layout, FOLDER_LAYOUT);
    const { assert!(FOLDER_LAYOUT > storage::LAYOUT, "the library files need a version the split and archive formats do not have") };
    let path = dir.join(format!("{}.oecproj", file_stem(&prj.info.name)));
    // A folder written before the library files is still read and gets the new version with them.
    without_library(&dir, &prj);
    std::fs::write(&path, r#"{"layout": 1}"#).unwrap();
    let old = ProjectFolder::open(&path).unwrap();
    old.save(&prj).unwrap();
    assert_eq!(ProjectFolder::open(&path).unwrap().manifest.layout, FOLDER_LAYOUT);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn removing_the_only_arrangement_removes_its_library_file() {
    let dir = temp_dir("library-arrangement").join("plant");
    let mut prj = demo_project();
    prj.property_db = Default::default();
    prj.property_db.schemes.push(crate::model::props::Scheme { name: "Only".into(), pin_labels: Some(Default::default()), ..Default::default() });
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    assert!(library_files(&dir).iter().any(|f| f.starts_with("library/general/property_scheme/")));
    let mut edited = folder.load().unwrap().project;
    edited.property_db.schemes.clear();
    folder.commit(&crate::store::Changeset::between(Some(&prj), &edited).unwrap()).unwrap();
    assert!(!library_files(&dir).iter().any(|f| f.starts_with("library/general/property_scheme/")), "{:?}", library_files(&dir));
    assert!(folder.load().unwrap().project == edited);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_new_project_writes_no_database() {
    let dir = temp_dir("no-database").join("plant");
    let prj = demo_project();
    let manifest = dir.join("Plant.oecproj");
    let mut store = ProjectFolderStore::create(&manifest, &prj).unwrap();
    store.load().unwrap();
    let mut edited = prj.clone();
    edited.pages[0].name.push_str(" (edited)");
    store.commit(&Changeset::between(Some(&prj), &edited).unwrap()).unwrap();
    store.save(&edited).unwrap();
    let all: Vec<String> = walk(&fsys::Native, &dir).iter().map(|p| rel_path(&dir, p)).collect();
    assert!(all.iter().all(|f| !f.contains("oecdb") && !f.ends_with(".split.bak")), "{all:?}");
    assert!(all.contains(&"project.json".to_string()) && all.iter().any(|f| f.starts_with("pages/")) && all.iter().any(|f| f.starts_with("data/")));
    let ignore = std::fs::read_to_string(dir.join(".gitignore")).unwrap();
    let ignored: Vec<&str> = ignore.lines().filter(|l| !l.starts_with('#')).collect();
    for entry in ["/journal/", "/.cache/", "/.session/", "/.save/", ".lock", "/output/", "/backup.oecz", "*.tmp"] {
        assert!(ignored.contains(&entry), "{entry} is ignored");
    }
    assert!(ignored.iter().all(|l| !l.contains("history")), "history/ is committed");
    let attributes = std::fs::read_to_string(dir.join(".gitattributes")).unwrap();
    assert!(attributes.lines().any(|l| l == "history/** -text") && attributes.lines().any(|l| l == "*.jsonl -text"));
    assert!(!attributes.contains("oecdb") && !ignore.contains("oecdb"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_store_on_a_memory_file_system_writes_nothing_to_disk() {
    let memory = fsys::MemoryFs::shared();
    let mem: Fs = memory.clone();
    let dir = std::env::temp_dir().join(format!("openecraft-layout-{}-memory-only", std::process::id())).join("plant");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    let manifest = dir.join("Plant.oecproj");
    let prj = demo_project();
    let mut store = ProjectFolderStore::create_in(&mem, &manifest, &prj).unwrap();
    store.load().unwrap();
    let mut edited = prj.clone();
    edited.pages[0].name.push_str(" (edited)");
    store.commit(&Changeset::between(Some(&prj), &edited).unwrap()).unwrap();
    let files = memory.files();
    assert!(files.contains(&manifest) && files.contains(&dir.join("project.json")), "{files:?}");
    assert!(ProjectFolderStore::open_in(&mem, &manifest).unwrap().load().unwrap().project == edited);
    assert!(!manifest.exists() && !dir.exists() && !dir.parent().unwrap().exists());
}

#[test]
fn folders_of_two_file_systems_at_one_path_keep_apart() {
    let (a, b): (Fs, Fs) = (fsys::MemoryFs::shared(), fsys::MemoryFs::shared());
    let manifest = PathBuf::from("/mem/twins/plant/Plant.oecproj");
    let prj = demo_project();
    let mut first = ProjectFolderStore::create_in(&a, &manifest, &prj).unwrap();
    let mut second = ProjectFolderStore::create_in(&b, &manifest, &prj).unwrap();
    let hashes = manifest.parent().unwrap().join(integrity::HASHES);
    assert!(a.is_file(&hashes) && b.is_file(&hashes), "each folder gets its own record");
    let mut theirs = prj.clone();
    theirs.pages[0].name.push_str(" (second)");
    second.commit(&Changeset::between(Some(&prj), &theirs).unwrap()).unwrap();
    // What the second folder read and wrote is no reason to keep a file of the first.
    let mut ours = prj.clone();
    ours.pages[0].name.push_str(" (first)");
    first.commit(&Changeset::between(Some(&prj), &ours).unwrap()).unwrap();
    assert_eq!(first.saved().foreign, 0);
    assert!(first.load().unwrap().project == ours && second.load().unwrap().project == theirs);
}

#[test]
fn folders_of_two_file_systems_at_one_path_are_not_equal() {
    let (a, b): (Fs, Fs) = (fsys::MemoryFs::shared(), fsys::MemoryFs::shared());
    let manifest = PathBuf::from("/mem/equal/plant/Plant.oecproj");
    let folder = ProjectFolder::create_at_in(&a, &manifest, &demo_project()).unwrap();
    assert_eq!(ProjectFolder::open_in(&a, &manifest).unwrap(), folder);
    let elsewhere = ProjectFolder { fs: b, ..folder.clone() };
    assert_ne!(elsewhere, folder, "the same path on another file system is another folder");
}

#[test]
fn an_import_on_a_memory_file_system_keeps_its_backup_there() {
    let memory = fsys::MemoryFs::shared();
    let mem: Fs = memory.clone();
    let oec = PathBuf::from("/mem/import/old.oec");
    mem.create_dir_all(oec.parent().unwrap()).unwrap();
    mem.write(&oec, old_json(2).as_bytes()).unwrap();
    let (folder, conv, backup) = ProjectFolder::import_in(&mem, &oec, Path::new("/mem/import/plant")).unwrap();
    assert!(conv.converted());
    let backup = backup.unwrap();
    assert!(backup.ends_with("old.oec.format2.bak") && mem.read(&backup).unwrap() == old_json(2).as_bytes());
    assert!(memory.files().contains(&backup) && !backup.exists());
    assert_eq!(folder.load().unwrap().project.pages.len(), demo_project().pages.len());
}

/// Seconds of noon on a day of December 2026.
fn december(day: u64) -> u64 {
    // 2026-12-01T12:00:00Z
    1_796_126_400 + (day - 1) * 86_400
}

#[test]
fn a_damaged_or_half_merged_file_is_named_on_open() {
    let dir = temp_dir("damaged").join("plant");
    let prj = demo_project();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    assert!(dir.join(integrity::HASHES).is_file(), "the save records the hashes");
    let page = page_files(&dir)[0].clone();
    let rel = rel_path(&dir, &page);
    let good = std::fs::read_to_string(&page).unwrap();
    // A git merge that left both versions in the page.
    let theirs = good.replacen("\"name\": \"", "\"name\": \"theirs ", 1);
    assert_ne!(theirs, good);
    std::fs::write(&page, format!("<<<<<<< HEAD
{good}
=======
{theirs}
>>>>>>> theirs
")).unwrap();
    let e = folder.load().err().unwrap();
    assert!(e.contains(&rel) && e.contains("merge conflict"), "{e}");
    // A file cut short (a full disk, a copy that broke off).
    std::fs::write(&page, &good[..good.len() / 2]).unwrap();
    let e = folder.load().err().unwrap();
    assert!(e.contains(&rel) && e.contains("damaged"), "{e}");
    // A damaged manifest is named as well.
    let manifest = dir.join(format!("{}.oecproj", file_stem(&prj.info.name)));
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, format!("<<<<<<< HEAD\n{text}=======\n{text}>>>>>>> theirs\n")).unwrap();
    assert!(ProjectFolder::open(&manifest).unwrap_err().contains("merge conflict"));
    std::fs::write(&manifest, &text).unwrap();
    // Repaired, it opens; the backup of the day is named with a damaged file.
    std::fs::write(&page, &good).unwrap();
    assert!(folder.load().unwrap().project == prj);
    assert!(folder.backup_at(december(3)).unwrap());
    std::fs::write(&page, "{").unwrap();
    let e = folder.load().err().unwrap();
    assert!(e.contains("2026-12-03") && e.contains(integrity::BACKUP), "{e}");
    // A half-merged manifest names the backup too.
    std::fs::write(&page, &good).unwrap();
    std::fs::write(&manifest, format!("<<<<<<< HEAD\n{text}=======\n{text}>>>>>>> theirs\n")).unwrap();
    let e = ProjectFolder::open(&manifest).unwrap_err();
    assert!(e.contains("merge conflict") && e.contains("2026-12-03") && e.contains(integrity::BACKUP), "{e}");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn files_changed_since_the_last_save_are_listed_on_open() {
    let dir = temp_dir("changed").join("plant");
    let prj = demo_project();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    assert!(folder.load().unwrap().changed.is_empty());
    // A merge brings a page of another branch with an id this project uses already.
    let pages = page_files(&dir);
    let id = |text: &str| text.split(',').next().unwrap().to_string();
    let (first, second) = (std::fs::read_to_string(&pages[0]).unwrap(), std::fs::read_to_string(&pages[1]).unwrap());
    assert!(id(&first).starts_with("{\n  \"id\": "), "{first}");
    std::fs::write(&pages[1], second.replacen(&id(&second), &id(&first), 1)).unwrap();
    let loaded = folder.load().unwrap();
    assert_eq!(loaded.changed, [rel_path(&dir, &pages[1])]);
    let found = crate::verify::verify_with(&loaded.project, &crate::analysis::Analysis::default());
    assert!(!found.passed(), "the project data check finds the id used twice");
    // Listed again on every open until this app writes the folder.
    assert_eq!(folder.load().unwrap().changed, loaded.changed);
    // Saved here, the files are this app's again.
    folder.save(&loaded.project).unwrap();
    assert!(folder.load().unwrap().changed.is_empty());
    // A folder without a record (a fresh clone) lists nothing.
    std::fs::remove_file(dir.join(integrity::HASHES)).unwrap();
    assert!(folder.load().unwrap().changed.is_empty());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// The manifest of the backup of a folder.
fn backup_of(dir: &Path) -> archive::Manifest {
    archive::manifest(&std::fs::read(dir.join(integrity::BACKUP)).unwrap()).unwrap()
}

#[test]
fn one_daily_backup_is_kept_and_old_ones_are_pruned() {
    let base = temp_dir("daily-backup");
    let dir = base.join("plant");
    let prj = with_document();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    assert!(folder.backup_at(december(1)).unwrap());
    let first = backup_of(&dir);
    assert_eq!((first.archived.as_str(), first.keep_until.as_str()), ("2026-12-01", ""));
    assert!(!first.files.iter().any(|f| f.contains("journal/") || f == integrity::BACKUP));
    // The backup is the project: it unpacks to the same project.
    let (copy, _) = ProjectFolder::unpack(&std::fs::read(dir.join(integrity::BACKUP)).unwrap(), &base.join("copy")).unwrap();
    assert!(copy.load().unwrap().project == prj);
    // Once a day: the same day again writes nothing, the next day replaces it.
    assert!(!folder.backup_at(december(1) + 3_600).unwrap());
    assert!(folder.backup_at(december(2)).unwrap());
    assert_eq!(backup_of(&dir).archived, "2026-12-02");
    assert_eq!(std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".oecz")).count(), 1);
    // A backup of another version: the state before the upgrade is taken and kept a week.
    let mut old = backup_of(&dir);
    old.generator = "OpenECraft 0.0.1".into();
    std::fs::write(dir.join(integrity::BACKUP), zip_of(&[("manifest.json", serde_json::to_string(&old).unwrap().as_bytes())])).unwrap();
    assert!(folder.backup_at(december(3)).unwrap());
    let held = backup_of(&dir);
    assert_eq!((held.archived.as_str(), held.keep_until.as_str(), held.generator), ("2026-12-03", "2026-12-10", integrity::generator()));
    for day in [4, 6, 9] {
        assert!(!folder.backup_at(december(day)).unwrap(), "day {day}");
        assert_eq!(backup_of(&dir).archived, "2026-12-03");
    }
    // After the week the daily backup takes its place again.
    assert!(folder.backup_at(december(10)).unwrap());
    assert_eq!((backup_of(&dir).archived.as_str(), backup_of(&dir).keep_until.as_str()), ("2026-12-10", ""));
    // A damaged file keeps the backup there is.
    std::fs::write(page_files(&dir)[0].clone(), "{").unwrap();
    assert!(folder.backup_at(december(11)).is_err());
    assert_eq!(backup_of(&dir).archived, "2026-12-10");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_save_takes_the_backup_of_the_day_first() {
    let dir = temp_dir("backup-save").join("plant");
    let prj = demo_project();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    assert!(!dir.join(integrity::BACKUP).exists(), "a new folder has nothing to back up");
    let mut edited = prj.clone();
    edited.pages[0].name.push_str(" (edited)");
    folder.save(&edited).unwrap();
    // The backup holds the project as it was before the first save of the day.
    let (copy, _) = ProjectFolder::unpack(&std::fs::read(dir.join(integrity::BACKUP)).unwrap(), &dir.with_file_name("copy")).unwrap();
    assert!(copy.load().unwrap().project == prj);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_save_after_a_failed_open_keeps_the_half_merged_file() {
    let dir = temp_dir("failed-open").join("plant");
    let prj = demo_project();
    ProjectFolder::create(&dir, &prj).unwrap();
    let manifest = dir.join(format!("{}.oecproj", file_stem(&prj.info.name)));
    let page = page_files(&dir)[0].clone();
    let good = std::fs::read_to_string(&page).unwrap();
    let merged = format!("<<<<<<< HEAD\n{good}\n=======\n{good}\n>>>>>>> theirs\n");
    std::fs::write(&page, &merged).unwrap();
    std::fs::write(dir.join(INDEX_FILE), "{").unwrap();
    // Another process (the editor restoring its last project at start) fails to open the
    // folder, so it never read it; then the user saves the project it has in memory.
    SEEN.lock().unwrap().remove(&(0, manifest.clone()));
    let folder = ProjectFolder::open(&manifest).unwrap();
    assert!(folder.load().is_err());
    SEEN.lock().unwrap().remove(&(0, manifest.clone()));
    let mut edited = prj.clone();
    edited.info.name.push_str(" (edited)");
    let saved = ProjectFolderStore::save_to(&manifest, &edited, None).unwrap();
    assert!(saved.foreign >= 2, "{saved:?}");
    assert_eq!(std::fs::read_to_string(&page).unwrap(), merged);
    assert_eq!(std::fs::read_to_string(dir.join(INDEX_FILE)).unwrap(), "{");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_project_is_kept_in_the_computers_record_by_the_id_of_its_folder() {
    let dir = temp_dir("project-key");
    ProjectFolder::create(&dir.join("a"), &demo_project()).unwrap();
    let manifest = std::fs::read_dir(dir.join("a")).unwrap().flatten().map(|e| e.path()).find(|p| is_manifest(p)).unwrap();
    let id = ProjectFolder::open(&manifest).unwrap().manifest.id;
    assert_eq!(project_key(&manifest), Some(id));
    // Split projects and folders not readable here share one key: a counter per client.
    assert_eq!(project_key(Path::new("clone/plant.oecp")).as_deref(), Some(SHARED_KEY));
    assert_eq!(project_key(Path::new("plant.oecproj")).as_deref(), Some(SHARED_KEY));
    assert_eq!(project_key(Path::new("plant.oec")), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_the_gitignore_lists_is_volatile_and_history_is_not() {
    for line in IGNORE.lines().filter(|l| !l.starts_with('#')) {
        let sample = match line {
            "*.tmp" => "pages/p.json.tmp".to_string(),
            _ => line.trim_start_matches('/').to_string() + if line.ends_with('/') { "x" } else { "" },
        };
        assert!(volatile(&sample), "{line}");
    }
    assert!(!volatile("history/x") && in_folder("history/x"));
    assert!(!volatile("models/output/x.step") && !volatile("models/backup.oecz"));
}

#[test]
fn a_commit_that_changes_the_file_format_changes_the_manifest_and_the_backup_too() {
    let dir = temp_dir("format-commit").join("plant");
    // Without the points placed for wire numbers, which need the newest format.
    let mut prj = demo_project();
    prj.pages.iter_mut().for_each(|pg| pg.conn_defs.clear());
    prj.format = prj.file_format();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let format = || ProjectFolder::open(&folder.manifest_path).unwrap().manifest.format;
    assert_eq!(format(), crate::model::FORMAT);
    let mut standards = prj.clone();
    standards.standards.libraries.entry("iec".into()).or_default().plot_frame.push(crate::frame::PlotFrame { name: "Client".into(), ..Default::default() });
    standards.standards.order = vec!["iec".into()];
    let saved = folder.commit(&crate::store::Changeset::between(Some(&prj), &standards).unwrap()).unwrap();
    assert_eq!(saved.foreign, 0);
    assert_eq!(format(), crate::model::STANDARDS_FORMAT);
    // The backup of the folder names the format of its files, not the one it was opened with.
    let backup = folder.backup_archive("2026-12-01", String::new(), crate::zip::MAX_UNPACKED).unwrap();
    assert_eq!(archive::manifest(&backup).unwrap().format, crate::model::STANDARDS_FORMAT);
    folder.commit(&crate::store::Changeset::between(Some(&standards), &prj).unwrap()).unwrap();
    assert_eq!(format(), crate::model::FORMAT);
    // A manifest left damaged (a merge with conflict markers) is kept and counted, the commit goes through.
    let damaged = "<<<<<<< ours\n{}\n=======\n{}\n>>>>>>> theirs\n";
    std::fs::write(&folder.manifest_path, damaged).unwrap();
    let saved = folder.commit(&crate::store::Changeset::between(Some(&prj), &standards).unwrap()).unwrap();
    assert_eq!(saved.foreign, 1);
    assert_eq!(std::fs::read_to_string(&folder.manifest_path).unwrap(), damaged);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_folder_too_large_to_read_back_gets_no_backup() {
    let dir = temp_dir("backup-large").join("plant");
    let folder = ProjectFolder::create(&dir, &demo_project()).unwrap();
    let e = folder.backup_archive("2026-12-01", String::new(), 1_000).unwrap_err();
    assert!(e.contains("too large"), "{e}");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn the_open_cache_is_in_no_backup_or_archive() {
    let memory = fsys::MemoryFs::shared();
    let fs: Fs = memory.clone();
    let manifest = PathBuf::from("/mem/cache-backup/plant/Plant.oecproj");
    let dir = manifest.parent().unwrap().to_path_buf();
    let prj = with_document();
    let mut folder = ProjectFolder::create_at_in(&fs, &manifest, &prj).unwrap();
    let ctx = Context::new(b"secret", "build");
    folder.cache = CacheFor::Given(ctx.clone());
    assert_eq!(folder.open_project(true).unwrap().1, Opened::Written);
    assert!(fs.is_file(&dir.join(ctx.file())));
    let _ = fs.remove_file(&dir.join(integrity::BACKUP));
    let backup = folder.backup_archive("2026-12-01", String::new(), zip::MAX_UNPACKED).unwrap();
    let archive = folder.archive_with(&prj, &ArchiveOptions::default(), Vec::new()).unwrap();
    for bytes in [backup, archive] {
        let names: Vec<String> = zip::read_zip(&bytes).unwrap().into_iter().map(|(n, _)| n).collect();
        assert!(names.iter().any(|n| n.starts_with("pages/")) && !names.iter().any(|n| n.contains(".cache")), "{names:?}");
    }
}

#[test]
fn the_backup_holds_only_the_files_of_the_project() {
    let base = temp_dir("backup-files");
    let dir = base.join("plant");
    let prj = with_document();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    // Files beside the project: a stale export, the gitdir pointer of a worktree, JSON
    // with comments, a copy of the manifest, a note.
    for (name, content) in [("project.oec", "{}"), (".git", "gitdir: ../.git/worktrees/plant"), ("tsconfig.json", "{ // comment\n}"), ("Copy.oecproj", "{}"), ("notes.txt", "x")] {
        std::fs::write(dir.join(name), content).unwrap();
    }
    std::fs::create_dir_all(dir.join("history")).unwrap();
    std::fs::write(dir.join("history/1.json"), "{}").unwrap();
    assert!(folder.backup_at(december(1)).unwrap());
    let info = backup_of(&dir);
    for gone in ["project.oec", ".git", "tsconfig.json", "Copy.oecproj", "notes.txt", "journal/"] {
        assert!(!info.files.iter().any(|f| f == gone || (gone.ends_with('/') && f.starts_with(gone))), "{gone}: {:?}", info.files);
    }
    for kept in ["project.json", ".gitignore", ".gitattributes", "history/1.json"] {
        assert!(info.files.iter().any(|f| f == kept), "{kept}");
    }
    // The backup opens as the project of the folder.
    let (copy, _, _) = ProjectFolder::import(&dir.join(integrity::BACKUP), &base.join("copy")).unwrap();
    assert!(copy.load().unwrap().project == prj);
    assert!(archive::restore(&std::fs::read(dir.join(integrity::BACKUP)).unwrap()).unwrap().0 == prj);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_failed_record_does_not_fail_the_commit_nor_the_next_one() {
    let dir = temp_dir("record-fails").join("plant");
    let prj = demo_project();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let loaded = folder.load().unwrap().project;
    // `journal` is a file: the record cannot be written.
    std::fs::remove_dir_all(dir.join("journal")).unwrap();
    std::fs::write(dir.join("journal"), "x").unwrap();
    let mut edited = loaded.clone();
    edited.pages[0].name.push_str(" (1)");
    assert_eq!(folder.commit(&Changeset::between(Some(&loaded), &edited).unwrap()).unwrap().foreign, 0);
    let last = edited.clone();
    edited.pages[0].name.push_str(" (2)");
    assert_eq!(folder.commit(&Changeset::between(Some(&last), &edited).unwrap()).unwrap().foreign, 0, "the page written before is this app's");
    assert!(folder.load().unwrap().project == edited);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn an_older_gitignore_gets_the_lines_of_the_backup_and_the_record() {
    let dir = temp_dir("old-ignore").join("plant");
    let prj = demo_project();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let loaded = folder.load().unwrap().project;
    std::fs::write(dir.join(".gitignore"), ".lock\n*.tmp\n*.oecdb-wal\n*.oecdb-shm").unwrap();
    BACKED.lock().unwrap().remove(&folder.key());
    let mut edited = loaded.clone();
    edited.pages[0].name.push_str(" (edited)");
    folder.commit(&Changeset::between(Some(&loaded), &edited).unwrap()).unwrap();
    let ignore = std::fs::read_to_string(dir.join(".gitignore")).unwrap();
    assert_eq!(ignore, ".lock\n*.tmp\n*.oecdb-wal\n*.oecdb-shm\n/journal/\n/backup.oecz\n");
    // Lines without the leading slash count as well; nothing is added twice.
    std::fs::write(dir.join(".gitignore"), "journal/\nbackup.oecz\n").unwrap();
    folder.save(&edited).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join(".gitignore")).unwrap(), "journal/\nbackup.oecz\n");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn an_unchanged_record_is_not_written_again() {
    let dir = temp_dir("record-same").join("plant");
    let folder = ProjectFolder::create(&dir, &demo_project()).unwrap();
    let seen = hash_disk(&crate::fsys::Native, &dir);
    folder.record(&seen).unwrap();
    let path = dir.join(integrity::HASHES);
    std::fs::write(&path, "kept").unwrap();
    folder.record(&seen).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "kept");
    let mut other = seen.clone();
    other.insert("pages/x.json".into(), Stamp { hash: "h".into(), ..Stamp::default() }, b"x", None);
    folder.record(&other).unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("pages/x.json"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_damaged_file_is_named_in_a_folder_without_a_record() {
    let dir = temp_dir("damaged-unrecorded").join("plant");
    let folder = ProjectFolder::create(&dir, &demo_project()).unwrap();
    std::fs::remove_file(dir.join(integrity::HASHES)).unwrap();
    let page = page_files(&dir)[0].clone();
    let good = std::fs::read_to_string(&page).unwrap();
    std::fs::write(&page, &good[..good.len() / 2]).unwrap();
    let e = folder.load().err().unwrap();
    assert!(e.contains(&rel_path(&dir, &page)) && e.contains("damaged"), "{e}");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn the_first_backup_of_a_folder_without_a_record_is_held() {
    let dir = temp_dir("backup-unrecorded").join("plant");
    let folder = ProjectFolder::create(&dir, &demo_project()).unwrap();
    // Written last by a version without the record and the backup.
    std::fs::remove_file(dir.join(integrity::HASHES)).unwrap();
    assert!(folder.backup_at(december(1)).unwrap());
    assert_eq!(backup_of(&dir).keep_until, "2026-12-08");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_half_merged_manifest_is_not_written_over() {
    let dir = temp_dir("manifest-merged").join("plant");
    let prj = demo_project();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let loaded = folder.load().unwrap().project;
    let manifest = dir.join(format!("{}.oecproj", file_stem(&prj.info.name)));
    let text = std::fs::read_to_string(&manifest).unwrap();
    let merged = format!("<<<<<<< HEAD\n{text}=======\n{text}>>>>>>> theirs\n");
    std::fs::write(&manifest, &merged).unwrap();
    let mut edited = loaded.clone();
    edited.info.name.push_str(" (edited)");
    assert!(folder.save(&edited).unwrap().foreign >= 1);
    assert_eq!(std::fs::read_to_string(&manifest).unwrap(), merged);
    assert!(folder.stamp(FOLDER_LAYOUT + 1).is_err());
    assert_eq!(std::fs::read_to_string(&manifest).unwrap(), merged);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_failed_backup_is_tried_again_the_same_day() {
    let dir = temp_dir("backup-retry").join("plant");
    let folder = ProjectFolder::create(&dir, &demo_project()).unwrap();
    let page = page_files(&dir)[0].clone();
    let good = std::fs::read(&page).unwrap();
    std::fs::write(&page, "{").unwrap();
    assert!(folder.backup_at(december(1)).is_err());
    std::fs::write(&page, &good).unwrap();
    assert!(!folder.backup_at(december(1) + 60).unwrap(), "not at every commit");
    assert!(folder.backup_at(december(1) + BACKUP_RETRY).unwrap());
    assert!(!folder.backup_at(december(1) + 2 * BACKUP_RETRY).unwrap(), "taken for the day");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn the_lines_added_to_an_older_gitignore_are_those_of_the_backup_and_the_record() {
    let lines: Vec<&str> = IGNORE.lines().collect();
    assert!(OWN_FILES.iter().all(|own| lines.contains(own)), "{OWN_FILES:?}");
    assert!(OWN_FILES.contains(&format!("/{NON_PROJECT_FILE}").as_str()));
    let journal = integrity::HASHES.split('/').next().unwrap();
    assert!(NON_PROJECT_DIRS.contains(&journal) && OWN_FILES.contains(&format!("/{journal}/").as_str()));
    // The caches (`.cache/parts-index.json`) ignore themselves: a tracked `.gitignore` is not changed for them.
    assert!(NON_PROJECT_DIRS.contains(&CACHE) && lines.contains(&format!("/{CACHE}/").as_str()) && !OWN_FILES.contains(&format!("/{CACHE}/").as_str()));
}

/// The folder of the library files of the parts.
const PART_FILES: &str = "library/general/part/";

/// Writes the files of `prj` into its folder as layout 2 wrote them: the files of the project
/// on one line with every default written out, the library files as pretty JSON with the
/// keys of the item sorted, the manifest of 2. Returns the files of this layout.
fn to_layout_2(dir: &Path, manifest: &Path, prj: &Project) -> BTreeMap<String, Vec<u8>> {
    #[derive(Serialize, Deserialize)]
    struct Envelope {
        format: u32,
        id: String,
        kind: String,
        standard: String,
        key: String,
        name: String,
        item: serde_json::Value,
    }
    let canonical = disk(dir);
    let mut old = storage::layout_2_files(prj);
    library::extract(&mut old).unwrap();
    // The records of the grouped kinds were one file each before layout 5, the part files had
    // other names before layout 6.
    let older = |rel: &str| storage::group_kind(rel).is_some() || rel.starts_with(PART_FILES);
    for rel in canonical.keys().filter(|rel| older(rel)) {
        std::fs::remove_file(dir.join(rel)).unwrap();
    }
    for (name, content) in old.iter().filter(|(name, _)| !name.starts_with(EMBEDDED)) {
        let content = if !library::is_file(name) {
            let value: serde_json::Value = serde_json::from_slice(content).unwrap();
            serde_json::to_string(&value).unwrap()
        } else if name.ends_with(".order.json") {
            serde_json::to_string_pretty(&serde_json::from_slice::<Vec<String>>(content).unwrap()).unwrap()
        } else {
            serde_json::to_string_pretty(&serde_json::from_slice::<Envelope>(content).unwrap()).unwrap()
        };
        let rel = disk_name(name);
        assert!(canonical.contains_key(&rel) || older(&rel), "{rel}");
        std::fs::create_dir_all(dir.join(&rel).parent().unwrap()).unwrap();
        std::fs::write(dir.join(rel), content + "\n").unwrap();
    }
    // The page files of layout 2 hold the whole page.
    for rel in canonical.keys().filter(|rel| rel.ends_with(storage::graphics::EXT)) {
        std::fs::remove_file(dir.join(rel)).unwrap();
    }
    std::fs::write(manifest, r#"{"layout": 2}"#).unwrap();
    canonical
}

/// The JSON files of the project and its library in a folder.
fn json_files(files: &BTreeMap<String, Vec<u8>>) -> Vec<(&String, &Vec<u8>)> {
    files.iter().filter(|(rel, _)| rel.ends_with(".json") && (rel.starts_with("pages/") || rel.starts_with("data/") || rel.starts_with("library/") || *rel == INDEX_FILE)).collect()
}

#[test]
fn a_folder_of_one_line_files_of_layout_2_loads_and_is_written_canonically() {
    let dir = temp_dir("one-line").join("plant");
    let prj = demo_project();
    let manifest = ProjectFolder::create(&dir, &prj).unwrap().manifest_path;
    let canonical = to_layout_2(&dir, &manifest, &prj);
    let page = String::from_utf8(std::fs::read(dir.join(format!("pages/{}.json", prj.pages[1].id))).unwrap()).unwrap();
    assert!(!page.trim_end().contains('\n') && page.contains("\"rot\":0") && page.contains(".0,"), "{page}");
    let library = json_files(&disk(&dir)).into_iter().filter(|(rel, _)| rel.starts_with("library/") && !rel.ends_with(".order.json")).count();
    assert!(library > 0, "a folder with library files");
    let old = ProjectFolder::open(&manifest).unwrap();
    assert_eq!(old.manifest.layout, 2);
    assert!(old.load().unwrap().project == prj);
    // The next save writes the files of this layout and raises the folder's.
    old.save(&prj).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    let again = disk(&dir);
    for (rel, content) in json_files(&canonical) {
        assert!(again.get(rel) == Some(content), "{rel}");
    }
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn the_first_commit_to_a_folder_of_layout_2_writes_every_file_canonically() {
    use crate::store::ProjectStore;
    let dir = temp_dir("one-line-commit").join("plant");
    let prj = demo_project();
    let manifest = ProjectFolderStore::create(&dir.join("plant.oecproj"), &prj).unwrap().folder.manifest_path;
    let canonical = to_layout_2(&dir, &manifest, &prj);
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    let stale = store.pages_stale(&base).unwrap();
    assert!(stale, "files of an older layout");
    // One change, as the editor and the command line commit it.
    let mut edited = base.clone();
    edited.pages[1].description = "Changed".into();
    let changes = store.changes(Some(&base), &edited, stale).unwrap();
    store.commit(&changes).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    let files = disk(&dir);
    let json = json_files(&files);
    assert!(json.len() > 10 && json.iter().any(|(rel, _)| rel.starts_with("library/")));
    for (rel, content) in json {
        let node: storage::canonical::Node = serde_json::from_slice(content).unwrap();
        assert!(storage::canonical::written(&node) == *content, "{rel}");
        // The files the change did not touch as this layout writes them.
        assert!(*rel == format!("pages/{}.json", edited.pages[1].id) || canonical.get(rel) == Some(content), "{rel}");
    }
    assert!(!store.pages_stale(&edited).unwrap());
    assert!(store.load().unwrap().project == edited);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn old_files_of_layout_3_are_converted_on_load_and_written_with_graphics_files() {
    let dir = temp_dir("layout-3").join("plant");
    let mut prj = with_document();
    let id = prj.new_id();
    prj.pages[0].graphics_mut().shapes_mut().push(crate::model::Shape { id, ..Default::default() });
    let manifest = ProjectFolder::create(&dir, &prj).unwrap().manifest_path;
    let new = disk(&dir);
    let drawn: Vec<&String> = new.keys().filter(|rel| rel.ends_with(storage::graphics::EXT)).collect();
    assert_eq!(drawn.len(), 2, "a drawn page and a document page");
    // Split layout 3: each page whole in its file, no graphics files, the folder layout 6.
    let mut old = storage::layout_3_files(&prj);
    library::extract(&mut old).unwrap();
    for rel in &drawn {
        std::fs::remove_file(dir.join(rel)).unwrap();
    }
    for (name, content) in old.iter().filter(|(name, _)| name.starts_with("pages/") || *name == storage::INDEX) {
        std::fs::write(dir.join(disk_name(name)), content).unwrap();
    }
    std::fs::write(&manifest, r#"{"layout": 6}"#).unwrap();
    let folder = ProjectFolder::open(&manifest).unwrap();
    assert_eq!(folder.manifest.layout, 6);
    assert!(folder.load().unwrap().project == prj);
    // The next save writes the files of this layout and raises the folder's.
    folder.save(&prj).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    let again = disk(&dir);
    assert_eq!(json_files(&again), json_files(&new));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// A folder of layout 6 whose page file another program changed while it was open: the first
/// commit writes every file, but not the graphics file beside their page file of layout 3.
#[test]
fn a_page_file_of_layout_3_another_program_changed_keeps_its_drawing() {
    use crate::store::ProjectStore;
    let dir = temp_dir("layout-3-theirs").join("plant");
    let mut prj = demo_project();
    let id = prj.new_id();
    prj.pages[1].graphics_mut().shapes_mut().push(crate::model::Shape { id, ..Default::default() });
    let manifest = ProjectFolderStore::create(&dir.join("plant.oecproj"), &prj).unwrap().folder.manifest_path;
    let drawn = storage::graphics::path(prj.pages[1].id);
    let old = storage::layout_3_files(&prj);
    std::fs::remove_file(dir.join(&drawn)).unwrap();
    for (name, content) in old.iter().filter(|(name, _)| name.starts_with("pages/") || *name == storage::INDEX) {
        std::fs::write(dir.join(disk_name(name)), content).unwrap();
    }
    std::fs::write(&manifest, r#"{"layout": 6}"#).unwrap();
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    assert!(base == prj);
    let stale = store.pages_stale(&base).unwrap();
    // Another program changes the drawing of page 2, in its file of layout 3.
    let mut theirs = base.clone();
    theirs.pages[1].graphics_mut().shapes_mut()[0].dashed = true;
    let page = format!("pages/{}.json", prj.pages[1].id);
    std::fs::write(dir.join(&page), &storage::layout_3_files(&theirs)[&page]).unwrap();
    let mut edited = base.clone();
    edited.pages[2].description = "Changed".into();
    let changes = store.changes(Some(&base), &edited, stale).unwrap();
    let saved = store.commit_counted(&changes).unwrap();
    assert!(saved.foreign >= 2, "their page file and the graphics file beside it: {saved:?}");
    assert!(!dir.join(&drawn).exists());
    let now = store.load().unwrap().project;
    assert!(now.pages[1].graphics().shapes()[0].dashed && now.pages[2].description == "Changed");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_renamed_item_keeps_its_id_through_the_folder() {
    let dir = temp_dir("library-ids").join("plant");
    let mut prj = with_items();
    prj.sync_library_ids(&Project::default());
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let id = prj.library_ids["title_block"]["TB1"].clone();
    let before = disk(&dir);
    assert_eq!(folder.save(&prj).unwrap().changed, 0);
    assert_eq!(disk(&dir), before);
    let loaded = folder.load().unwrap().project;
    assert!(loaded == prj);
    let mut edited = loaded.clone();
    edited.forms.title_blocks.iter_mut().find(|f| f.name == "TB1").unwrap().name = "TB9".into();
    edited.follow_library_ids(&loaded);
    folder.commit(&crate::store::Changeset::between(Some(&prj), &edited).unwrap()).unwrap();
    let loaded = folder.load().unwrap().project;
    assert!(loaded == edited);
    assert_eq!(loaded.library_ids["title_block"]["TB9"], id);
    let file = |name: &str| dir.join(format!("library/general/title_block/{}.json", storage::file_stem(name)));
    assert!(std::fs::read_to_string(file("TB9")).unwrap().contains(&id) && !file("TB1").exists());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// A folder of an older version: its item files name ids derived from their keys.
#[test]
fn the_first_rename_in_a_folder_of_derived_ids_keeps_the_id_and_the_files_of_the_other_items() {
    let dir = temp_dir("library-derived").join("plant");
    let prj = with_items();
    assert!(prj.library_ids.is_empty());
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let derived = Project::derived_library_id("title_block", "TB1");
    let file = |name: &str| format!("library/general/title_block/{}.json", storage::file_stem(name));
    let before = disk(&dir);
    assert!(std::str::from_utf8(&before[&file("TB1")]).unwrap().contains(&derived));
    let loaded = folder.load().unwrap().project;
    assert!(loaded == prj && loaded.library_ids.is_empty());
    let mut edited = loaded.clone();
    edited.forms.title_blocks.iter_mut().find(|f| f.name == "TB1").unwrap().name = "TB9".into();
    edited.follow_library_ids(&loaded);
    assert_eq!(edited.library_ids["title_block"]["TB9"], derived);
    folder.commit(&crate::store::Changeset::between(Some(&loaded), &edited).unwrap()).unwrap();
    let now = disk(&dir);
    assert!(std::str::from_utf8(&now[&file("TB9")]).unwrap().contains(&derived) && !now.contains_key(&file("TB1")));
    // The files of the other items are as they were.
    for rel in library_files(&dir).iter().filter(|rel| **rel != file("TB9") && !rel.ends_with(".order.json")) {
        assert_eq!(now.get(rel), before.get(rel), "{rel}");
    }
    let reloaded = folder.load().unwrap().project;
    assert!(reloaded == edited);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// Old files are converted on load: a folder of layout 5 has its page templates, layers, function and property
/// definitions and replacement tables in `project.json` and `data/`.
#[test]
fn a_folder_of_layout_5_loads_and_its_first_commit_writes_the_files_of_layout_6() {
    use crate::store::ProjectStore;
    let dir = temp_dir("layout-5").join("plant");
    let mut prj = with_items();
    prj.property_db.schemes.clear();
    prj.property_db.functions.push(crate::model::functions::FunctionDef { key: "user.fn".into(), name: "Fn".into(), ..Default::default() });
    prj.property_db.properties.push(crate::model::properties::PropDef { key: "user.p".into(), name: "P".into(), ..Default::default() });
    prj.property_db.replacements.push(crate::model::properties::ReplacementTable { name: "colours".into(), ..Default::default() });
    prj.page_templates.push(serde_json::from_str(r#"{"name": "PT"}"#).unwrap());
    prj.layers.push(serde_json::from_str(r#"{"name": "LY1"}"#).unwrap());
    let manifest = ProjectFolderStore::create(&dir.join("plant.oecproj"), &prj).unwrap().folder.manifest_path;
    // As read: the definitions have their ids.
    let prj = ProjectFolderStore::open(&manifest).unwrap().load().unwrap().project;
    let new_kinds = ["page_template", "layer", "function_definition", "property", "table"];
    let split = storage::split(&prj).unwrap();
    for kind in new_kinds {
        let _ = std::fs::remove_dir_all(dir.join(format!("library/general/{kind}")));
        let _ = std::fs::remove_file(dir.join(format!("library/general/{kind}.order.json")));
    }
    for name in [storage::INDEX, "data/property_db.json", "data/page_templates.json"] {
        std::fs::write(dir.join(disk_name(name)), &split[name]).unwrap();
    }
    std::fs::write(&manifest, r#"{"layout": 5}"#).unwrap();
    assert!(!dir.join("library/general/layer").exists() && dir.join("data/page_templates.json").exists());
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    assert!(base == prj);
    let stale = store.pages_stale(&base).unwrap();
    assert!(stale, "a folder of layout 5");
    let mut edited = base.clone();
    edited.pages[1].description = "Changed".into();
    let changes = store.changes(Some(&base), &edited, stale).unwrap();
    store.commit(&changes).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    assert!(!dir.join("data/page_templates.json").exists());
    for kind in new_kinds {
        assert!(library_files(&dir).iter().any(|rel| rel.starts_with(&format!("library/general/{kind}/"))), "{kind}");
    }
    let index = std::fs::read_to_string(dir.join(INDEX_FILE)).unwrap();
    assert!(!index.contains("\"LY1\""), "{index}");
    let db = std::fs::read_to_string(dir.join("data/property_db.json")).unwrap();
    assert!(!db.contains("user.p") && !db.contains("colours"), "{db}");
    assert!(store.load().unwrap().project == edited);
    assert!(!ProjectFolderStore::open(&manifest).unwrap().pages_stale(&edited).unwrap());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_folder_whose_index_became_a_newer_format_is_not_written() {
    let dir = temp_dir("index-of-a-newer-format").join("plant");
    let prj = demo_project();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    folder.load().unwrap();
    // A pull brings the project upgraded by a newer version.
    let index = dir.join(INDEX_FILE);
    let mut file: serde_json::Value = serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
    file["project"]["format"] = (crate::model::NEWEST_FORMAT + 1).into();
    std::fs::write(&index, serde_json::to_vec(&file).unwrap()).unwrap();
    let page = dir.join("pages").join(format!("{}.json", prj.pages[0].id));
    let before = std::fs::read(&page).unwrap();
    let mut edited = prj.clone();
    edited.pages[0].description = "Ours".into();
    assert!(folder.save(&edited).unwrap_err().contains("newer version"));
    let changes = crate::store::Changeset::between(Some(&prj), &edited).unwrap();
    assert!(folder.commit(&changes).unwrap_err().contains("newer version"));
    assert_eq!(std::fs::read(&page).unwrap(), before);
}

/// The manifest of the project folder in `dir`.
fn manifest_in(dir: &Path) -> PathBuf {
    std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).find(|p| is_manifest(p)).unwrap()
}

/// The canonical path of a manifest as the record names it.
fn canonical(manifest: &Path) -> String {
    std::fs::canonicalize(manifest).unwrap().display().to_string()
}

#[test]
fn save_as_gives_a_new_project_id_and_starts_as_client_0() {
    let dir = temp_dir("save-as");
    let source = ProjectFolder::create(&dir.join("plant"), &demo_project()).unwrap();
    // The project as a working copy edits it: a client number and objects of its own.
    let mut prj = source.load().unwrap().project;
    prj.work_as(&working_copy::Computer::new(|| 1), &source.manifest.id, 4);
    let given = prj.new_id();
    prj.pages.push(Page::new(given, "9", "New", PageKind::Schematic));
    assert_ne!(prj.client, 0);
    let path = dir.join("copy/Plant copy.oecproj");
    ProjectFolderStore::save_to(&path, &prj, None).unwrap();
    let copy = ProjectFolder::open(&path).unwrap();
    assert!(!copy.manifest.id.is_empty());
    assert_ne!(copy.manifest.id, source.manifest.id, "never the ID of the source");
    // Written as a new project: client 0 with its counter in the files.
    assert!(dir.join("copy/data/next_id.json").is_file());
    let read = copy.load().unwrap().project;
    assert!(read.object_ids().contains(&given));
    assert_eq!(read.clients, prj.clients, "the numbers taken stay taken");
    // On this computer the new ID has no counter: the copy takes a number of its own.
    let mut again = read.clone();
    let c = working_copy::Computer::new(|| 1);
    again.work_as(&c, &copy.manifest.id, 4);
    assert_ne!(again.client, prj.client, "not the number of the working copy it was");
    assert_eq!(c.next(&copy.manifest.id, again.client), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_copied_by_hand_is_recognised_and_a_moved_one_is_not() {
    let dir = temp_dir("copied");
    let mut record = working_copy::Installed::new(working_copy::Computer::new(|| 1), None);
    ProjectFolder::create(&dir.join("plant"), &demo_project()).unwrap();
    let original = manifest_in(&dir.join("plant"));
    assert_eq!(recognise_in(&mut record, &original), Place::Known, "opened for the first time");
    copy_dir(&fsys::Native, &dir.join("plant"), &dir.join("plant copy")).unwrap();
    let copy = manifest_in(&dir.join("plant copy"));
    assert_eq!(recognise_in(&mut record, &copy), Place::Copy { of: canonical(&original) });
    assert_eq!(recognise_in(&mut record, &original), Place::Known, "the original stays itself");
    // The copy is kept; then the original moves beside it: a move, not a copy of the kept one.
    keep_place_in(&mut record, &copy);
    assert_eq!(recognise_in(&mut record, &copy), Place::Known, "kept");
    std::fs::rename(dir.join("plant"), dir.join("moved")).unwrap();
    let moved = manifest_in(&dir.join("moved"));
    assert_eq!(recognise_in(&mut record, &moved), Place::Moved);
    assert_eq!(recognise_in(&mut record, &moved), Place::Known, "the record names the new place");
    assert_eq!(recognise_in(&mut record, &copy), Place::Known, "the kept copy stays kept");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder on a drive or share that is not there: a drive letter without a drive on
/// Windows, a mount point without its file system (an empty folder) elsewhere.
fn missing_volume(dir: &Path) -> PathBuf {
    let letter = (b'D'..=b'Z').rev().map(|l| PathBuf::from(format!("{}:\\", l as char))).find(|root| cfg!(windows) && !root.exists());
    if let Some(root) = letter {
        return root.join("projects");
    }
    let mount = dir.join("mnt");
    std::fs::create_dir_all(&mount).unwrap();
    mount
}

#[test]
fn a_place_is_gone_only_when_its_drive_or_share_is_there() {
    let dir = temp_dir("held");
    ProjectFolder::create(&dir.join("plant"), &demo_project()).unwrap();
    let manifest = canonical(&manifest_in(&dir.join("plant")));
    let id = ProjectFolder::open(Path::new(&manifest)).unwrap().manifest.id;
    assert_eq!(held(&manifest, &id), working_copy::Held::Project);
    assert_eq!(held(&manifest, "another"), working_copy::Held::Gone, "another project");
    // Damaged or half merged: kept.
    let bytes = std::fs::read(&manifest).unwrap();
    std::fs::write(&manifest, b"{ nope").unwrap();
    assert_eq!(held(&manifest, &id), working_copy::Held::Unknown);
    std::fs::write(&manifest, &bytes).unwrap();
    // Moved or deleted while the folder around it is there: gone.
    std::fs::rename(dir.join("plant"), dir.join("moved")).unwrap();
    assert_eq!(held(&manifest, &id), working_copy::Held::Gone);
    // Moved with the folder around it (a customer folder moved to the archive): gone too.
    ProjectFolder::create(&dir.join("customer/plant"), &demo_project()).unwrap();
    let deeper = canonical(&manifest_in(&dir.join("customer/plant")));
    let deeper_id = ProjectFolder::open(Path::new(&deeper)).unwrap().manifest.id;
    std::fs::rename(dir.join("customer"), dir.join("archive")).unwrap();
    assert_eq!(held(&deeper, &deeper_id), working_copy::Held::Gone);
    // A drive or share that is not there: kept.
    let offline = missing_volume(&dir).join("plant/Plant.oecproj");
    assert_eq!(held(&offline.display().to_string(), &id), working_copy::Held::Unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn one_folder_under_two_spellings_is_no_copy_of_itself() {
    let dir = temp_dir("spellings");
    ProjectFolder::create(&dir.join("plant"), &demo_project()).unwrap();
    copy_dir(&fsys::Native, &dir.join("plant"), &dir.join("copy")).unwrap();
    let manifest = canonical(&manifest_in(&dir.join("plant")));
    let name = Path::new(&manifest).file_name().unwrap().to_owned();
    let other = dir.join("plant").join(".").join(&name).display().to_string();
    assert_ne!(other, manifest);
    assert!(same_folder(&manifest, &other));
    assert!(!same_folder(&manifest, &canonical(&manifest_in(&dir.join("copy")))));
    let left = std::fs::read_dir(dir.join("plant")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("oecprobe"));
    assert!(!left, "the probe is removed");
    // Recorded under the other spelling, the folder is known, not a copy of itself.
    let mut record = working_copy::Installed::new(working_copy::Computer::new(|| 1), None);
    let id = ProjectFolder::open(Path::new(&manifest)).unwrap().manifest.id;
    record.accept(&id, &other);
    assert_eq!(recognise_in(&mut record, Path::new(&manifest)), Place::Known);
    assert_eq!(recognise_in(&mut record, &manifest_in(&dir.join("copy"))), Place::Copy { of: other });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_clone_in_git_goes_on_as_the_same_project() {
    let dir = temp_dir("clone");
    let mut record = working_copy::Installed::new(working_copy::Computer::new(|| 1), None);
    ProjectFolder::create(&dir.join("plant"), &demo_project()).unwrap();
    assert_eq!(recognise_in(&mut record, &manifest_in(&dir.join("plant"))), Place::Known);
    std::fs::create_dir_all(dir.join("clone/.git")).unwrap();
    copy_dir(&fsys::Native, &dir.join("plant"), &dir.join("clone/plant")).unwrap();
    assert_eq!(recognise_in(&mut record, &manifest_in(&dir.join("clone/plant"))), Place::Known);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_project_id_keeps_the_project_and_ends_the_copy() {
    let dir = temp_dir("new-id");
    let mut record = working_copy::Installed::new(working_copy::Computer::new(|| 1), None);
    ProjectFolder::create(&dir.join("plant"), &with_document()).unwrap();
    let original = manifest_in(&dir.join("plant"));
    recognise_in(&mut record, &original);
    copy_dir(&fsys::Native, &dir.join("plant"), &dir.join("copy")).unwrap();
    let copy = manifest_in(&dir.join("copy"));
    assert!(matches!(recognise_in(&mut record, &copy), Place::Copy { .. }));
    let before = ProjectFolder::open(&copy).unwrap();
    let id = renew_id(&copy).unwrap();
    let after = ProjectFolder::open(&copy).unwrap();
    assert_ne!(id, before.manifest.id);
    assert_eq!(after.manifest, Manifest { id, ..before.manifest.clone() }, "only the ID changed");
    assert_eq!(after.load().unwrap().project.to_json(), before.load().unwrap().project.to_json());
    assert_eq!(project_key(&copy).as_deref(), Some(after.manifest.id.as_str()));
    assert_eq!(recognise_in(&mut record, &copy), Place::Known, "a project of its own");
    assert_eq!(recognise_in(&mut record, &original), Place::Known);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn old_folders_without_a_record_open_without_a_notice() {
    let dir = temp_dir("no-record");
    ProjectFolder::create(&dir.join("plant"), &demo_project()).unwrap();
    copy_dir(&fsys::Native, &dir.join("plant"), &dir.join("copy")).unwrap();
    // A computer that recorded no place yet (a version before the places): nothing to tell.
    let mut record = working_copy::Installed::new(working_copy::Computer::new(|| 1), None);
    assert_eq!(recognise_in(&mut record, &manifest_in(&dir.join("copy"))), Place::Known);
    // A folder whose manifest names no ID tells nothing either.
    let old = dir.join("old/Old.oecproj");
    std::fs::create_dir_all(dir.join("old")).unwrap();
    std::fs::write(&old, br#"{ "name": "Old", "format": 1, "layout": 1 }"#).unwrap();
    assert_eq!(recognise_in(&mut record, &old), Place::Known);
    assert!(recognise_in(&mut record, &dir.join("missing/Missing.oecproj")) == Place::Known);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_backup_leaves_out_git_and_never_copies_into_itself() {
    let dir = temp_dir("backup-git");
    std::fs::create_dir_all(dir.join("plant/.git/objects")).unwrap();
    std::fs::write(dir.join("plant/project.json"), "{}").unwrap();
    // The target inside the source, as at the root of a drive.
    copy_dir(&fsys::Native, &dir.join("plant"), &dir.join("plant/inside.bak")).unwrap();
    assert!(dir.join("plant/inside.bak/project.json").is_file());
    assert!(!dir.join("plant/inside.bak/inside.bak").exists());
    assert!(!dir.join("plant/inside.bak/.git").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_at_the_root_of_a_drive_gets_no_backup() {
    let conv = Conversion { from: 0.into(), steps: Vec::new() };
    let root = std::env::temp_dir().ancestors().last().unwrap().join("plant.oecp");
    let e = backup_original(&root, &conv).unwrap_err();
    assert!(e.contains("root of a drive"), "{e}");
}

/// A folder of layout 7 (split layout 4) of `prj` in `dir`: a file per cable and harness, in
/// 16 folders. Returns its manifest and the files this layout writes of `prj`.
fn layout_4_folder(dir: &Path, prj: &Project) -> (PathBuf, BTreeMap<String, Vec<u8>>) {
    let manifest = ProjectFolder::create(dir, prj).unwrap().manifest_path;
    let new = disk(dir);
    for rel in new.keys().filter(|rel| storage::group_kind(rel).is_some()) {
        std::fs::remove_file(dir.join(rel)).unwrap();
    }
    let mut old = storage::layout_4_files(prj);
    library::extract(&mut old).unwrap();
    for (name, content) in old.iter().filter(|(name, _)| storage::group_kind(name).is_some() || *name == storage::INDEX) {
        let path = dir.join(disk_name(name));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    std::fs::write(&manifest, r#"{"layout": 7}"#).unwrap();
    (manifest, new)
}

/// The record files of the grouped kinds of a layout before 5 in the folder.
fn ungrouped(files: &BTreeMap<String, Vec<u8>>) -> Vec<&String> {
    files.keys().filter(|rel| storage::group_kind(rel).is_some() && rel.matches('/').count() == 3).collect()
}

#[test]
fn old_files_of_layout_4_are_converted_on_load_and_written_as_group_files() {
    use crate::store::ProjectStore;
    let prj = demo_project();
    assert!(!prj.cables.is_empty());
    // A save writes the group files and removes the files of the records.
    let dir = temp_dir("layout-4-save").join("plant");
    let (manifest, new) = layout_4_folder(&dir, &prj);
    assert!(!ungrouped(&disk(&dir)).is_empty());
    let folder = ProjectFolder::open(&manifest).unwrap();
    assert_eq!(folder.manifest.layout, 7);
    assert!(folder.load().unwrap().project == prj);
    folder.save(&prj).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    assert_eq!(json_files(&disk(&dir)), json_files(&new));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    // So does the first commit, as the editor and the command line make it.
    let dir = temp_dir("layout-4-commit").join("plant");
    let (manifest, new) = layout_4_folder(&dir, &prj);
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    assert!(base == prj);
    let stale = store.pages_stale(&base).unwrap();
    assert!(stale, "files of an older layout");
    let mut edited = base.clone();
    edited.cables[0].description = "Changed".into();
    let set = store.changes(Some(&base), &edited, stale).unwrap();
    store.commit(&set).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    let files = disk(&dir);
    assert!(ungrouped(&files).is_empty(), "{:?}", ungrouped(&files));
    let group = storage::group_path("data/cables", edited.cables[0].id);
    for (rel, content) in json_files(&files) {
        assert!(*rel == group || *rel == "data/cables/order.json" || new.get(rel) == Some(content), "{rel}");
    }
    assert!(store.load().unwrap().project == edited);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn two_programs_changing_different_cables_of_one_group_file_both_keep_their_edit() {
    use crate::store::ProjectStore;
    let dir = temp_dir("group-merge").join("plant");
    let mut prj = demo_project();
    prj.cables.truncate(1);
    // Two new ids of one range of 16.
    let (mut first, mut id) = (prj.new_id(), prj.new_id());
    while storage::group_path("data/cables", first) != storage::group_path("data/cables", id) {
        (first, id) = (id, prj.new_id());
    }
    prj.cables[0].id = first;
    prj.cables.push(crate::model::Cable { id, tag: "-W77".into(), ..Default::default() });
    let group = storage::group_path("data/cables", id);
    assert_eq!(group, storage::group_path("data/cables", prj.cables[0].id), "both cables in one group file");
    let manifest = ProjectFolderStore::create(&dir.join("plant.oecproj"), &prj).unwrap().folder.manifest_path;
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    // The command line renames the second cable in the folder ...
    let mut theirs = base.clone();
    theirs.cables[1].tag = "-W78".into();
    std::fs::write(dir.join(&group), &storage::split(&theirs).unwrap()[&group]).unwrap();
    // ... while the editor changes the first.
    let mut ours = base.clone();
    ours.cables[0].description = "Ours".into();
    let changes = store.changes(Some(&base), &ours, false).unwrap();
    let saved = store.commit_counted(&changes).unwrap();
    assert_eq!(saved.foreign, 0, "{saved:?}");
    // (Read from the file: loading the folder in this process would take their change over.)
    let file = std::fs::read_to_string(dir.join(&group)).unwrap();
    assert!(file.contains("\"Ours\"") && file.contains("\"-W78\"") && !file.contains("\"-W77\""), "{file}");
    // The next commit of the editor, which does not know their rename, keeps it.
    let mut next = ours.clone();
    next.cables[0].length = 4.0;
    let changes = store.changes(Some(&ours), &next, false).unwrap();
    store.commit(&changes).unwrap();
    let now = ProjectFolderStore::open(&manifest).unwrap().load().unwrap().project;
    assert_eq!((now.cables[0].length, now.cables[1].tag.as_str()), (4.0, "-W78"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn the_empty_group_files_go_with_the_last_cable() {
    use crate::store::ProjectStore;
    let dir = temp_dir("group-emptied").join("plant");
    let mut prj = demo_project();
    prj.cables.clear();
    // Two cables in two ranges of 16.
    let (first, mut id) = (prj.new_id(), prj.new_id());
    while storage::group_path("data/cables", first) == storage::group_path("data/cables", id) {
        id = prj.new_id();
    }
    for (n, id) in [first, id].into_iter().enumerate() {
        prj.cables.push(crate::model::Cable { id, tag: format!("-W{}", n + 1), ..Default::default() });
    }
    let (kept, emptied) = (storage::group_path("data/cables", first), storage::group_path("data/cables", id));
    let manifest = ProjectFolderStore::create(&dir.join("plant.oecproj"), &prj).unwrap().folder.manifest_path;
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    // The second cable goes: its group file stays, empty.
    let mut fewer = base.clone();
    fewer.cables.truncate(1);
    let changes = store.changes(Some(&base), &fewer, false).unwrap();
    store.commit(&changes).unwrap();
    assert_eq!(std::fs::read(dir.join(&emptied)).unwrap(), b"{}\n");
    // The last cable goes: every file of the kind goes.
    let mut none = fewer.clone();
    none.cables.clear();
    let changes = store.changes(Some(&fewer), &none, false).unwrap();
    store.commit(&changes).unwrap();
    for path in [kept.as_str(), emptied.as_str(), "data/cables/order.json"] {
        assert!(!dir.join(path).exists(), "{path}");
    }
    assert!(ProjectFolderStore::open(&manifest).unwrap().load().unwrap().project.cables.is_empty());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_record_file_of_layout_4_another_program_changed_holds_its_kind_back() {
    use crate::store::ProjectStore;
    let dir = temp_dir("layout-4-theirs").join("plant");
    let prj = demo_project();
    let (manifest, _) = layout_4_folder(&dir, &prj);
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    let stale = store.pages_stale(&base).unwrap();
    // An older version changes a cable in its file of its own meanwhile.
    let mut theirs = base.clone();
    theirs.cables[0].description = "Theirs".into();
    let file = storage::layout_4_files(&theirs).into_iter().find(|(name, content)| storage::ungrouped_file(name) && storage::layout_4_files(&base).get(name) != Some(content)).unwrap();
    std::fs::write(dir.join(&file.0), &file.1).unwrap();
    let mut edited = base.clone();
    edited.pages[1].description = "Changed".into();
    let changes = store.changes(Some(&base), &edited, stale).unwrap();
    let saved = store.commit_counted(&changes).unwrap();
    assert!(saved.foreign >= 1, "{saved:?}");
    // The cables stay in the files of layout 4: read once, with their change.
    let files = disk(&dir);
    assert!(files.keys().all(|rel| !rel.starts_with("data/cables/") || storage::ungrouped_file(rel) || rel.ends_with("order.json")), "{:?}", files.keys().filter(|rel| rel.starts_with("data/cables/")).collect::<Vec<_>>());
    let now = ProjectFolderStore::open(&manifest).unwrap().load().unwrap().project;
    assert_eq!(now.cables.len(), prj.cables.len());
    assert_eq!((now.cables[0].description.as_str(), now.pages[1].description.as_str()), ("Theirs", "Changed"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// A folder of layout 8 (split layout 5) of `prj` in `dir`: the library file of a part named as
/// the record file of split layout 5. Returns its manifest and the files this layout writes of `prj`.
fn layout_8_folder(dir: &Path, prj: &Project) -> (PathBuf, BTreeMap<String, Vec<u8>>) {
    let manifest = ProjectFolder::create(dir, prj).unwrap().manifest_path;
    let new = disk(dir);
    for rel in new.keys().filter(|rel| rel.starts_with(PART_FILES)) {
        std::fs::remove_file(dir.join(rel)).unwrap();
    }
    let old = library::layout_8_files(prj);
    for (name, content) in old.iter().filter(|(name, _)| name.starts_with(PART_FILES) || *name == "library/general/part.order.json" || *name == storage::INDEX) {
        let path = dir.join(disk_name(name));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    std::fs::write(&manifest, r#"{"layout": 8}"#).unwrap();
    (manifest, new)
}

/// The library files of the parts of a folder in the folders of their prefixes.
fn part_files(files: &BTreeMap<String, Vec<u8>>) -> Vec<&String> {
    files.keys().filter(|rel| rel.strip_prefix(PART_FILES).is_some_and(|rest| rest.contains('/'))).collect()
}

#[test]
fn old_part_files_of_layout_8_are_converted_on_load_and_written_by_number() {
    use crate::store::ProjectStore;
    let prj = storage::with_odd_parts(demo_project());
    // A save writes the part files by their numbers and removes those of the older names.
    let dir = temp_dir("layout-8-save").join("plant");
    let (manifest, new) = layout_8_folder(&dir, &prj);
    assert!(part_files(&disk(&dir)).is_empty());
    let folder = ProjectFolder::open(&manifest).unwrap();
    assert_eq!(folder.manifest.layout, 8);
    assert!(folder.load().unwrap().project == prj);
    folder.save(&prj).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    assert_eq!(json_files(&disk(&dir)), json_files(&new));
    assert!(dir.join("library/general/part/SIE/3RT2015-1BB41.json").is_file());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    // So does the first commit, as the editor and the command line make it.
    let dir = temp_dir("layout-8-commit").join("plant");
    let (manifest, new) = layout_8_folder(&dir, &prj);
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    assert!(base == prj);
    let stale = store.pages_stale(&base).unwrap();
    assert!(stale, "files of an older layout");
    let mut edited = base.clone();
    edited.pages[1].description = "Changed".into();
    let set = store.changes(Some(&base), &edited, stale).unwrap();
    store.commit(&set).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    let files = disk(&dir);
    assert_eq!(part_files(&files).len(), prj.parts.len());
    let page = format!("pages/{}.json", edited.pages[1].id);
    for (rel, content) in json_files(&files) {
        assert!(*rel == page || new.get(rel) == Some(content), "{rel}");
    }
    assert!(json_files(&new).iter().all(|(rel, _)| files.contains_key(*rel)));
    assert!(store.load().unwrap().project == edited);
    // A part removed takes its file along.
    let mut fewer = edited.clone();
    let gone = fewer.parts.remove(fewer.parts.len() - 7);
    let set = store.changes(Some(&edited), &fewer, false).unwrap();
    store.commit(&set).unwrap();
    assert!(!dir.join(format!("{PART_FILES}{}.json", storage::part_file::stem(&gone.number))).exists());
    assert!(store.load().unwrap().project == fewer);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// `prj` with the description of the part `number` changed.
fn with_part_description(prj: &Project, number: &str, description: &str) -> Project {
    let mut prj = prj.clone();
    prj.parts.iter_mut().find(|part| part.number == number).unwrap().description = description.into();
    prj
}

/// The library file of the part `number` of `prj` as a folder of layout 8 named it, with its content.
fn layout_8_part_file(prj: &Project, number: &str) -> (String, Vec<u8>) {
    let name = format!("{PART_FILES}{}.json", storage::file_stem(number));
    let content = library::layout_8_files(prj).remove(&name).unwrap();
    (name, content)
}

#[test]
fn an_old_part_file_another_program_changed_holds_the_parts_back() {
    use crate::store::ProjectStore;
    let prj = storage::with_odd_parts(demo_project());
    let number = "SIE.3RT2015-1BB41";
    // An older version changes a part in its file of layout 8 meanwhile (a git pull).
    let dir = temp_dir("layout-8-part-theirs").join("plant");
    let (manifest, _) = layout_8_folder(&dir, &prj);
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    let stale = store.pages_stale(&base).unwrap();
    let (name, content) = layout_8_part_file(&with_part_description(&base, number, "Theirs"), number);
    std::fs::write(dir.join(&name), &content).unwrap();
    let mut edited = base.clone();
    edited.pages[1].description = "Changed".into();
    let changes = store.changes(Some(&base), &edited, stale).unwrap();
    let saved = store.commit_counted(&changes).unwrap();
    assert!(saved.foreign >= 1, "{saved:?}");
    // The parts stay in the files of layout 8: each read once, theirs with their change.
    assert!(part_files(&disk(&dir)).is_empty());
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let now = store.load().unwrap().project;
    assert_eq!(now.parts.len(), prj.parts.len());
    assert_eq!(now.parts.iter().find(|part| part.number == number).unwrap().description, "Theirs");
    assert_eq!(now.pages[1].description, "Changed");
    // Read again, the change is ours: the next commit of the parts writes them by their numbers.
    let mut later = now.clone();
    later.parts[0].description = "Later".into();
    let changes = store.changes(Some(&now), &later, store.pages_stale(&now).unwrap()).unwrap();
    store.commit(&changes).unwrap();
    assert_eq!(part_files(&disk(&dir)).len(), prj.parts.len());
    assert!(!dir.join(&name).exists());
    assert!(store.load().unwrap().project == later);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());

    // So does a save.
    let dir = temp_dir("layout-8-part-theirs-save").join("plant");
    let (manifest, _) = layout_8_folder(&dir, &prj);
    let folder = ProjectFolder::open(&manifest).unwrap();
    let base = folder.load().unwrap().project;
    std::fs::write(dir.join(&name), &content).unwrap();
    assert!(folder.save(&edited).unwrap().foreign >= 1);
    assert!(part_files(&disk(&dir)).is_empty());
    let now = ProjectFolder::open(&manifest).unwrap().load().unwrap().project;
    assert_eq!(now.parts.len(), base.parts.len());
    assert_eq!(now.parts.iter().find(|part| part.number == number).unwrap().description, "Theirs");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());

    // Both made the same change: the old file goes as if it were known.
    let dir = temp_dir("layout-8-part-both").join("plant");
    let (manifest, _) = layout_8_folder(&dir, &prj);
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    let stale = store.pages_stale(&base).unwrap();
    let both = with_part_description(&base, number, "Both");
    let (name, content) = layout_8_part_file(&both, number);
    std::fs::write(dir.join(&name), &content).unwrap();
    let changes = store.changes(Some(&base), &both, stale).unwrap();
    assert_eq!(store.commit_counted(&changes).unwrap().foreign, 0);
    assert!(!dir.join(&name).exists());
    assert_eq!(part_files(&disk(&dir)).len(), prj.parts.len());
    assert!(ProjectFolderStore::open(&manifest).unwrap().load().unwrap().project == both);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn an_older_gitattributes_gets_the_lines_of_the_part_files() {
    use crate::store::ProjectStore;
    let prj = demo_project();
    let part_lines: String = LATER_ATTRIBUTES.iter().map(|(_, line)| format!("{line}\n")).collect();
    assert!(ATTRIBUTES.contains(&part_lines));
    // The `.gitattributes` of an earlier version, with a line of the user.
    let older = format!("{}*.pdf binary", ATTRIBUTES.replace(&part_lines, ""));
    let upgraded = format!("{older}\n{part_lines}");
    // A save adds the lines, the others stay.
    let dir = temp_dir("old-attributes").join("plant");
    let (manifest, _) = layout_8_folder(&dir, &prj);
    std::fs::write(dir.join(".gitattributes"), &older).unwrap();
    let folder = ProjectFolder::open(&manifest).unwrap();
    folder.save(&folder.load().unwrap().project).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join(".gitattributes")).unwrap(), upgraded);
    // Once: the `.gitattributes` of a folder of this layout stays as the user has it.
    std::fs::write(dir.join(".gitattributes"), &older).unwrap();
    let folder = ProjectFolder::open(&manifest).unwrap();
    folder.save(&folder.load().unwrap().project).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join(".gitattributes")).unwrap(), older);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    // So does the first commit.
    let dir = temp_dir("old-attributes-commit").join("plant");
    let (manifest, _) = layout_8_folder(&dir, &prj);
    std::fs::write(dir.join(".gitattributes"), &older).unwrap();
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    let mut edited = base.clone();
    edited.pages[1].description = "Changed".into();
    let changes = store.changes(Some(&base), &edited, store.pages_stale(&base).unwrap()).unwrap();
    store.commit(&changes).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join(".gitattributes")).unwrap(), upgraded);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// The files a build before BLAKE3 names as changed: its comparison of the SHA-256 hashes
/// of the record (all it reads of it) with those of the files.
fn changed_for_an_older_build(fs: &dyn FileSystem, dir: &Path) -> Vec<String> {
    #[derive(Deserialize)]
    struct Before {
        hashes: BTreeMap<String, String>,
    }
    let recorded: Before = serde_json::from_slice(&fs.read(&dir.join(integrity::HASHES)).unwrap()).unwrap();
    let mut read = BTreeMap::new();
    for path in std::iter::once(dir.join(INDEX_FILE)).chain(["pages", "data", LIBRARY].iter().flat_map(|top| walk(fs, &dir.join(top)))) {
        let rel = rel_path(dir, &path);
        if rel.starts_with(LIBRARY) && !library::is_file(&rel) {
            continue;
        }
        read.insert(rel, storage::sha256(&fs.read(&path).unwrap()));
    }
    integrity::changed(Some(&Folded { hashes: recorded.hashes, ..Folded::default() }), &Folded { hashes: read, ..Folded::default() })
}

/// Changes a JSON file of the folder as another program would: the same data, written
/// without its line breaks.
fn rewrite(fs: &dyn FileSystem, path: &Path) {
    let value: serde_json::Value = serde_json::from_slice(&fs.read(path).unwrap()).unwrap();
    fs.write(path, &serde_json::to_vec(&value).unwrap()).unwrap();
}

#[test]
fn a_build_before_blake3_reading_the_record_sees_only_the_files_really_changed() {
    let memory = fsys::MemoryFs::shared();
    let fs: Fs = memory.clone();
    let manifest = PathBuf::from("/mem/older-build/plant/Plant.oecproj");
    let dir = manifest.parent().unwrap().to_path_buf();
    let prj = demo_project();
    let mut store = ProjectFolderStore::create_in(&fs, &manifest, &prj).unwrap();
    let record: Folded = serde_json::from_slice(&fs.read(&dir.join(integrity::HASHES)).unwrap()).unwrap();
    assert!(!record.blake3.is_empty() && record.hashes.keys().eq(record.blake3.keys()), "both hashes of every file");
    assert!(changed_for_an_older_build(&*fs, &dir).is_empty());
    let page = |i: usize| format!("pages/{}.json", prj.pages[i].id);

    // Another program changes a page before the folder is read: both builds name it.
    rewrite(&*fs, &dir.join(page(0)));
    SEEN.lock().unwrap().remove(&(fs.id(), manifest.clone()));
    let loaded = store.load().unwrap();
    assert_eq!(loaded.changed, [page(0)]);
    assert_eq!(changed_for_an_older_build(&*fs, &dir), [page(0)]);

    // A commit of another page records the files as they are: the SHA-256 hash of the
    // page read changed, of the page written, and of the others kept from the record.
    let mut edited = loaded.project.clone();
    edited.pages[1].name.push_str(" (edited)");
    store.commit(&Changeset::between(Some(&loaded.project), &edited).unwrap()).unwrap();
    assert!(changed_for_an_older_build(&*fs, &dir).is_empty());
    assert!(store.load().unwrap().changed.is_empty());

    // A later change is the only one either build names.
    rewrite(&*fs, &dir.join(page(2)));
    assert_eq!(changed_for_an_older_build(&*fs, &dir), [page(2)]);
    assert_eq!(store.load().unwrap().changed, [page(2)]);

    // A record a build before wrote (SHA-256 only) is still compared.
    let mut old = record.clone();
    old.blake3.clear();
    fs.write(&dir.join(integrity::HASHES), serde_json::to_string(&old).unwrap().as_bytes()).unwrap();
    RECORDED.lock().unwrap().remove(&(fs.id(), dir.join(integrity::HASHES)));
    let changed = store.load().unwrap().changed;
    assert!(changed.contains(&page(0)) && changed.contains(&page(1)) && changed.contains(&page(2)), "{changed:?}");
}

#[test]
fn a_linked_library_file_whose_target_changes_is_found() {
    let memory = fsys::MemoryFs::shared();
    let fs: Fs = memory.clone();
    let manifest = PathBuf::from("/mem/linked/plant/Plant.oecproj");
    let dir = manifest.parent().unwrap().to_path_buf();
    let store = ProjectFolderStore::create_in(&fs, &manifest, &demo_project()).unwrap();
    let item = walk(&*fs, &dir.join(LIBRARY)).into_iter().find(|path| library::is_file(&rel_path(&dir, path))).unwrap();
    let rel = rel_path(&dir, &item);
    // The item is a link to a file of a shared library.
    let target = PathBuf::from("/mem/linked/shared/item.json");
    fs.create_dir_all(target.parent().unwrap()).unwrap();
    fs.write(&target, &fs.read(&item).unwrap()).unwrap();
    fs.remove_file(&item).unwrap();
    memory.link(&item, &target).unwrap();
    assert!(store.load().unwrap().changed.is_empty(), "the link holds what the folder held");
    let stamp = SEEN.lock().unwrap()[&(fs.id(), manifest.clone())].stamps[&rel].clone();
    assert_eq!(stamp.len, fs.stat(&target).unwrap().len, "stamped as its target");
    // The shared file changes; the link in the folder does not.
    rewrite(&*fs, &target);
    assert_eq!(store.load().unwrap().changed, std::slice::from_ref(&rel));
    assert_ne!(SEEN.lock().unwrap()[&(fs.id(), manifest.clone())].stamps[&rel].hash, stamp.hash);
}

#[test]
fn a_project_folder_keeps_the_stamps_of_the_shared_table() {
    let memory = std::sync::Arc::new(fsys::MemoryFs::coarse());
    let fs: Fs = memory.clone();
    let manifest = PathBuf::from("/mem/stamped/plant/Plant.oecproj");
    let dir = manifest.parent().unwrap().to_path_buf();
    let store = ProjectFolderStore::create_in(&fs, &manifest, &demo_project()).unwrap();
    memory.advance(std::time::Duration::from_secs(10));
    store.load().unwrap();
    let seen = SEEN.lock().unwrap()[&(fs.id(), manifest.clone())].stamps.clone();
    // The files as a check of the shared stamps lists them: an unchanged folder reads none.
    let mut listed = vec![stamps::Listed { name: INDEX_FILE.into(), path: dir.join(INDEX_FILE), stat: fs.stat(&dir.join(INDEX_FILE)).unwrap() }];
    for top in ["pages", "data", LIBRARY] {
        listed.extend(walk_listed(&*fs, &dir.join(top)).into_iter().map(|(path, stat)| stamps::Listed { name: rel_path(&dir, &path), path, stat }).filter(|f| !f.name.starts_with(LIBRARY) || library::is_file(&f.name)));
    }
    assert_eq!(listed.len(), seen.len() - seen.values().filter(|s| s.hash.is_empty()).count());
    // A read wrote nothing, so its stamps have no time: the first check hashes every file to
    // the same hashes, the next reads none.
    assert!(seen.values().all(|s| s.taken.is_none()));
    let checked = stamps::check(&*fs, &listed, &seen, stamps::now(&*fs, &dir), &|_| true).unwrap();
    assert!(checked.iter().all(|(rel, stamp)| seen[rel].hash == stamp.hash && seen[rel].modified == stamp.modified));
    let reads = memory.reads();
    assert!(stamps::check(&*fs, &listed, &checked, stamps::now(&*fs, &dir), &|_| true).unwrap() == checked);
    assert_eq!(memory.reads(), reads, "nothing is read");
}

#[test]
fn reading_a_project_folder_writes_nothing_into_it() {
    let memory = fsys::MemoryFs::shared();
    let fs: Fs = memory.clone();
    let manifest = PathBuf::from("/mem/read-only/plant/Plant.oecproj");
    let store = ProjectFolderStore::create_in(&fs, &manifest, &demo_project()).unwrap();
    let writes = memory.writes();
    store.peek().unwrap();
    store.load().unwrap();
    hash_disk(&*fs, manifest.parent().unwrap());
    assert_eq!(memory.writes(), writes);
}

#[test]
fn a_commit_writes_a_linked_page_into_its_target() {
    let memory = fsys::MemoryFs::shared();
    let fs: Fs = memory.clone();
    let manifest = PathBuf::from("/mem/linked-page/plant/Plant.oecproj");
    let dir = manifest.parent().unwrap().to_path_buf();
    let prj = demo_project();
    let mut store = ProjectFolderStore::create_in(&fs, &manifest, &prj).unwrap();
    let path = dir.join(format!("pages/{}.json", prj.pages[0].id));
    let target = PathBuf::from("/mem/linked-page/shared/page.json");
    fs.create_dir_all(target.parent().unwrap()).unwrap();
    fs.write(&target, &fs.read(&path).unwrap()).unwrap();
    fs.remove_file(&path).unwrap();
    memory.link(&path, &target).unwrap();
    let loaded = store.load().unwrap().project;
    let mut edited = loaded.clone();
    edited.pages[0].name.push_str(" (edited)");
    store.commit(&Changeset::between(Some(&loaded), &edited).unwrap()).unwrap();
    assert!(fs.list(path.parent().unwrap()).unwrap().into_iter().any(|e| e.path == path && e.stat.is_link), "the link stays");
    assert!(String::from_utf8(fs.read(&target).unwrap()).unwrap().contains("(edited)"));
    assert!(store.load().unwrap().project == edited);
}

#[test]
fn a_commit_leaves_a_linked_page_whose_target_is_gone_and_makes_no_target() {
    let memory = fsys::MemoryFs::shared();
    let fs: Fs = memory.clone();
    let manifest = PathBuf::from("/mem/gone-link/plant/Plant.oecproj");
    let dir = manifest.parent().unwrap().to_path_buf();
    let prj = demo_project();
    let mut store = ProjectFolderStore::create_in(&fs, &manifest, &prj).unwrap();
    let loaded = store.load().unwrap().project;
    // The target lies on a share that is not there now.
    let path = dir.join(format!("pages/{}.json", prj.pages[0].id));
    let target = PathBuf::from("/mem/gone-link/share/pages/page.json");
    fs.remove_file(&path).unwrap();
    memory.link(&path, &target).unwrap();
    let mut edited = loaded.clone();
    edited.pages[0].name.push_str(" (edited)");
    // The link is kept and counted as a file of another program, which refuses the commit as `ProjectStore` says.
    assert!(store.commit(&Changeset::between(Some(&loaded), &edited).unwrap()).is_err());
    assert_eq!(store.last.foreign, 1, "the linked page is kept");
    assert!(!fs.exists(Path::new("/mem/gone-link/share")), "no folder of the target is made");
    assert!(fs.list(path.parent().unwrap()).unwrap().into_iter().any(|e| e.path == path && e.stat.is_link), "the link stays");
}

#[test]
fn a_save_keeps_the_stamps_of_the_files_it_did_not_write() {
    let memory = fsys::MemoryFs::shared();
    let fs: Fs = memory.clone();
    let manifest = PathBuf::from("/mem/kept-stamps/plant/Plant.oecproj");
    let prj = demo_project();
    let store = ProjectFolderStore::create_in(&fs, &manifest, &prj).unwrap();
    let loaded = store.load().unwrap().project;
    let key = (fs.id(), manifest.clone());
    let before = SEEN.lock().unwrap()[&key].stamps.clone();
    let mut edited = loaded.clone();
    edited.pages[0].name.push_str(" (edited)");
    store.folder.save(&edited).unwrap();
    let after = SEEN.lock().unwrap()[&key].stamps.clone();
    let page = format!("pages/{}.json", prj.pages[0].id);
    assert!(after[&page].taken.is_some() && after[&page].hash != before[&page].hash, "the file written is stamped as written");
    assert!(after.iter().filter(|(rel, _)| **rel != page && before.contains_key(*rel)).all(|(rel, s)| before[rel] == *s), "the others keep theirs");
}

/// The demo with an item of each kind that a folder of layout 9 kept in its records.
fn with_further_kinds() -> Project {
    use crate::model::{forms::ReportForm, graphics, rules::RuleSet, ReportId};
    let mut prj = demo_project();
    prj.forms.reports.insert(ReportId::new("parts_list"), ReportForm { title: "Parts".into(), ..Default::default() });
    prj.electrical.rule_sets.push(RuleSet { name: "Plant rules".into(), ..Default::default() });
    prj.plot_table = Some(graphics::PlotTable { color_dependent: false, styles: vec![graphics::PlotStyle { name: "Thin".into(), color: None, weight: Some(0.18), screen: 100 }] });
    prj.languages.dictionary.insert("Motor".into(), BTreeMap::from([("de".to_string(), "Motor".to_string())]));
    prj
}

/// The library files of the kinds folder layout 10 added.
fn further_files(files: &BTreeMap<String, Vec<u8>>) -> Vec<&String> {
    files.keys().filter(|rel| ["report_form", "rule_set", "plot_style_table", "dictionary"].iter().any(|kind| rel.starts_with(&format!("library/general/{kind}")))).collect()
}

/// A folder of layout 9 of `prj` in `dir`: the forms of the report kinds, the rule sets, the plot
/// style table and the dictionary in their records. Returns its manifest and the files this layout
/// writes of `prj`.
fn layout_9_folder(dir: &Path, prj: &Project) -> (PathBuf, BTreeMap<String, Vec<u8>>) {
    let manifest = ProjectFolder::create(dir, prj).unwrap().manifest_path;
    let new = disk(dir);
    for rel in further_files(&new) {
        std::fs::remove_file(dir.join(rel)).unwrap();
    }
    let old = library::layout_9_files(prj);
    for name in ["data/forms.json", "data/electrical.json", "data/languages.json", storage::INDEX] {
        std::fs::write(dir.join(disk_name(name)), &old[name]).unwrap();
    }
    std::fs::write(&manifest, r#"{"layout": 9}"#).unwrap();
    (manifest, new)
}

#[test]
fn a_folder_of_layout_9_loads_and_its_first_save_or_commit_writes_the_library_files_of_layout_10() {
    use crate::store::ProjectStore;
    let prj = with_further_kinds();
    // A save moves the items into their library files.
    let dir = temp_dir("layout-9-save").join("plant");
    let (manifest, new) = layout_9_folder(&dir, &prj);
    assert_eq!(further_files(&new).len(), 5, "{:?}", further_files(&new));
    assert!(further_files(&disk(&dir)).is_empty());
    let folder = ProjectFolder::open(&manifest).unwrap();
    assert_eq!(folder.manifest.layout, 9);
    assert!(folder.load().unwrap().project == prj);
    folder.save(&prj).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    assert_eq!(json_files(&disk(&dir)), json_files(&new));
    assert!(ProjectFolder::open(&manifest).unwrap().load().unwrap().project == prj);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    // So does the first commit, as the editor and the command line make it.
    let dir = temp_dir("layout-9-commit").join("plant");
    let (manifest, new) = layout_9_folder(&dir, &prj);
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    assert!(base == prj);
    let stale = store.pages_stale(&base).unwrap();
    assert!(stale, "files of an older layout");
    let mut edited = base.clone();
    edited.pages[1].description = "Changed".into();
    let set = store.changes(Some(&base), &edited, stale).unwrap();
    store.commit(&set).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    let files = disk(&dir);
    let page = format!("pages/{}.json", edited.pages[1].id);
    for (rel, content) in json_files(&files) {
        assert!(*rel == page || new.get(rel) == Some(content), "{rel}");
    }
    assert!(json_files(&new).iter().all(|(rel, _)| files.contains_key(*rel)));
    assert!(store.load().unwrap().project == edited);
    // The last rule set removed takes its file and the order of the kind along.
    let mut fewer = edited.clone();
    fewer.electrical.rule_sets.clear();
    let set = store.changes(Some(&edited), &fewer, false).unwrap();
    store.commit(&set).unwrap();
    assert!(further_files(&disk(&dir)).iter().all(|rel| !rel.starts_with("library/general/rule_set")), "{:?}", further_files(&disk(&dir)));
    assert!(store.load().unwrap().project == fewer);
    // A commit of an edit elsewhere leaves the files of the items as they are.
    let before = disk(&dir);
    let mut later = fewer.clone();
    later.pages[1].description = "Later".into();
    let set = store.changes(Some(&fewer), &later, false).unwrap();
    store.commit(&set).unwrap();
    let after = disk(&dir);
    let page = format!("pages/{}.json", later.pages[1].id);
    assert!(json_files(&after).iter().filter(|(rel, _)| **rel != page).eq(json_files(&before).iter().filter(|(rel, _)| **rel != page)));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_folder_of_layout_9_whose_upgrade_stopped_reopens_after_a_commit_of_the_index_alone() {
    use crate::store::ProjectStore;
    let prj = with_further_kinds();
    let dir = temp_dir("layout-9-stopped").join("plant");
    let (manifest, _) = layout_9_folder(&dir, &prj);
    let old = library::layout_9_files(&prj);
    // The first commit after an edit of a rule set stops after the library files: the records and the index stay those of layout 9.
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    let mut edited = base.clone();
    edited.electrical.rule_sets[0].description = "Edited".into();
    let set = store.changes(Some(&base), &edited, true).unwrap();
    store.commit(&set).unwrap();
    for name in ["data/electrical.json", storage::INDEX] {
        std::fs::write(dir.join(disk_name(name)), &old[name]).unwrap();
    }
    // Reopened, the files win; the next commit writes every file.
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    assert_eq!(base.electrical.rule_sets, edited.electrical.rule_sets);
    assert!(store.pages_stale(&base).unwrap(), "an index without the version of the library files");
    // A commit of the index alone leaves the record of layout 9: the index does not claim it was written.
    let mut later = base.clone();
    later.marking.device_material = "OWN.MARK".into();
    let set = store.changes(Some(&base), &later, false).unwrap();
    assert!(!set.records.contains_key("data/electrical.json"));
    store.commit(&set).unwrap();
    assert_eq!(std::fs::read(dir.join("data/electrical.json")).unwrap(), old["data/electrical.json"]);
    let index = std::fs::read(dir.join(INDEX_FILE)).unwrap();
    assert_eq!(storage::index_library(&index).unwrap(), 0);
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let read = store.load().unwrap().project;
    assert!(read == later);
    // A commit of every file clears the record and marks the index.
    let set = store.changes(Some(&read), &read, store.pages_stale(&read).unwrap()).unwrap();
    store.commit(&set).unwrap();
    assert!(!std::str::from_utf8(&std::fs::read(dir.join("data/electrical.json")).unwrap()).unwrap().contains("rule_sets"));
    assert_eq!(storage::index_library(&std::fs::read(dir.join(INDEX_FILE)).unwrap()).unwrap(), library::INDEX_LIBRARY);
    let store = ProjectFolderStore::open(&manifest).unwrap();
    let read = store.load().unwrap().project;
    assert!(read == later);
    assert!(!store.pages_stale(&read).unwrap());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn the_gitattributes_of_a_folder_of_layout_9_gets_the_line_of_the_dictionary() {
    let prj = with_further_kinds();
    let dictionary = LATER_ATTRIBUTES.iter().find(|(layout, _)| *layout == 10).unwrap().1;
    let older = ATTRIBUTES.replace(&format!("{dictionary}\n"), "");
    assert_ne!(older, ATTRIBUTES);
    let dir = temp_dir("layout-9-attributes").join("plant");
    let (manifest, _) = layout_9_folder(&dir, &prj);
    std::fs::write(dir.join(".gitattributes"), &older).unwrap();
    let folder = ProjectFolder::open(&manifest).unwrap();
    folder.save(&folder.load().unwrap().project).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join(".gitattributes")).unwrap(), format!("{older}{dictionary}\n"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    // So does the first commit, as the editor and the command line make it.
    use crate::store::ProjectStore;
    let dir = temp_dir("layout-9-attributes-commit").join("plant");
    let (manifest, _) = layout_9_folder(&dir, &prj);
    std::fs::write(dir.join(".gitattributes"), &older).unwrap();
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    let mut edited = base.clone();
    edited.pages[1].description = "Changed".into();
    let changes = store.changes(Some(&base), &edited, store.pages_stale(&base).unwrap()).unwrap();
    store.commit(&changes).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join(".gitattributes")).unwrap(), format!("{older}{dictionary}\n"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn an_archive_of_a_folder_with_the_further_kinds_needs_archive_version_5() {
    // Builds of folder layout 9 read archives up to version 4, and would read this one without the items.
    const { assert!(archive::ARCHIVE_VERSION >= 5) };
    let base = temp_dir("layout-10-oecz");
    let prj = with_further_kinds();
    let folder = ProjectFolder::create(&base.join("plant"), &prj).unwrap();
    let bytes = folder.archive_with(&prj, &ArchiveOptions::default(), Vec::new()).unwrap();
    assert_eq!(archive::manifest(&bytes).unwrap().version, archive::ARCHIVE_VERSION);
    let names: Vec<String> = zip::read_zip(&bytes).unwrap().into_iter().map(|(n, _)| n).collect();
    for kind in ["report_form", "rule_set", "plot_style_table", "dictionary"] {
        assert!(names.iter().any(|n| n.starts_with(&format!("library/general/{kind}/"))), "{kind}");
    }
    assert!(archive::restore(&bytes).unwrap().0 == prj);
    let _ = std::fs::remove_dir_all(&base);
}

/// The demo with labeling schemes, which a folder of layout 10 kept in the marking settings of the index.
fn with_labeling_schemes() -> Project {
    use crate::model::marking::{Column, Scheme};
    let mut prj = demo_project();
    prj.marking.device_material = "OWN.MARK".into();
    prj.marking.schemes.push(Scheme { name: "Printer A".into(), columns: vec![Column::Text, Column::Count], ..Default::default() });
    prj.marking.schemes.push(Scheme { name: "Printer B".into(), separator: ",".into(), ..Default::default() });
    prj
}

/// The library files of the kind folder layout 11 added.
fn labeling_files(files: &BTreeMap<String, Vec<u8>>) -> Vec<&String> {
    files.keys().filter(|rel| rel.starts_with("library/general/labeling_scheme")).collect()
}

/// A folder of layout 10 of `prj` in `dir`: the labeling schemes in the marking settings of the
/// index. Returns its manifest and the files this layout writes of `prj`.
fn layout_10_folder(dir: &Path, prj: &Project) -> (PathBuf, BTreeMap<String, Vec<u8>>) {
    let manifest = ProjectFolder::create(dir, prj).unwrap().manifest_path;
    let new = disk(dir);
    for rel in labeling_files(&new) {
        std::fs::remove_file(dir.join(rel)).unwrap();
    }
    let old = library::layout_10_files(prj);
    std::fs::write(dir.join(disk_name(storage::INDEX)), &old[storage::INDEX]).unwrap();
    std::fs::write(&manifest, r#"{"layout": 10}"#).unwrap();
    (manifest, new)
}

#[test]
fn a_folder_of_layout_10_loads_and_its_first_save_or_commit_writes_the_library_files_of_layout_11() {
    use crate::store::ProjectStore;
    let prj = with_labeling_schemes();
    // A save moves the schemes into their library files.
    let dir = temp_dir("layout-10-save").join("plant");
    let (manifest, new) = layout_10_folder(&dir, &prj);
    assert_eq!(labeling_files(&new).len(), 3, "{:?}", labeling_files(&new));
    assert!(labeling_files(&disk(&dir)).is_empty());
    let folder = ProjectFolder::open(&manifest).unwrap();
    assert_eq!(folder.manifest.layout, 10);
    assert!(folder.load().unwrap().project == prj);
    folder.save(&prj).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    assert_eq!(json_files(&disk(&dir)), json_files(&new));
    assert!(ProjectFolder::open(&manifest).unwrap().load().unwrap().project == prj);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    // So does the first commit, as the editor and the command line make it.
    let dir = temp_dir("layout-10-commit").join("plant");
    let (manifest, new) = layout_10_folder(&dir, &prj);
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    assert!(base == prj);
    let stale = store.pages_stale(&base).unwrap();
    assert!(stale, "files of an older layout");
    let mut edited = base.clone();
    edited.pages[1].description = "Changed".into();
    let set = store.changes(Some(&base), &edited, stale).unwrap();
    store.commit(&set).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    let files = disk(&dir);
    let page = format!("pages/{}.json", edited.pages[1].id);
    for (rel, content) in json_files(&files) {
        assert!(*rel == page || new.get(rel) == Some(content), "{rel}");
    }
    assert!(json_files(&new).iter().all(|(rel, _)| files.contains_key(*rel)));
    assert!(store.load().unwrap().project == edited);
    // The last scheme removed takes its file and the order of the kind along.
    let mut fewer = edited.clone();
    fewer.marking.schemes.clear();
    let set = store.changes(Some(&edited), &fewer, false).unwrap();
    store.commit(&set).unwrap();
    assert!(labeling_files(&disk(&dir)).is_empty(), "{:?}", labeling_files(&disk(&dir)));
    assert!(store.load().unwrap().project == fewer);
    // A commit of an edit elsewhere leaves the files as they are.
    let before = disk(&dir);
    let mut later = fewer.clone();
    later.pages[1].description = "Later".into();
    let set = store.changes(Some(&fewer), &later, false).unwrap();
    store.commit(&set).unwrap();
    let after = disk(&dir);
    let page = format!("pages/{}.json", later.pages[1].id);
    assert!(json_files(&after).iter().filter(|(rel, _)| **rel != page).eq(json_files(&before).iter().filter(|(rel, _)| **rel != page)));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn the_gitattributes_of_a_folder_of_layout_10_gets_the_line_of_the_library_orders() {
    let prj = with_labeling_schemes();
    let orders = LATER_ATTRIBUTES.iter().find(|(layout, _)| *layout == 11).unwrap().1;
    assert_eq!(orders, "library/*/*.order.json merge=openecraft");
    let older = ATTRIBUTES.replace(&format!("{orders}\n"), "");
    assert_ne!(older, ATTRIBUTES);
    let dir = temp_dir("layout-10-attributes").join("plant");
    let (manifest, _) = layout_10_folder(&dir, &prj);
    std::fs::write(dir.join(".gitattributes"), &older).unwrap();
    let folder = ProjectFolder::open(&manifest).unwrap();
    folder.save(&folder.load().unwrap().project).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join(".gitattributes")).unwrap(), format!("{older}{orders}\n"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    // So does the first commit, as the editor and the command line make it.
    use crate::store::ProjectStore;
    let dir = temp_dir("layout-10-attributes-commit").join("plant");
    let (manifest, _) = layout_10_folder(&dir, &prj);
    std::fs::write(dir.join(".gitattributes"), &older).unwrap();
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    let mut edited = base.clone();
    edited.pages[1].description = "Changed".into();
    let changes = store.changes(Some(&base), &edited, store.pages_stale(&base).unwrap()).unwrap();
    store.commit(&changes).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join(".gitattributes")).unwrap(), format!("{older}{orders}\n"));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_saved_folder_with_labeling_schemes_gives_the_same_files_under_a_second_save() {
    let prj = with_labeling_schemes();
    let dir = temp_dir("labeling-resave").join("plant");
    let manifest = ProjectFolder::create(&dir, &prj).unwrap().manifest_path;
    let first = disk(&dir);
    assert_eq!(labeling_files(&first).len(), 3);
    let folder = ProjectFolder::open(&manifest).unwrap();
    let read = folder.load().unwrap().project;
    assert!(read == prj);
    folder.save(&read).unwrap();
    assert_eq!(json_files(&disk(&dir)), json_files(&first));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn an_archive_of_a_folder_with_labeling_schemes_needs_archive_version_6() {
    // Builds of folder layout 10 read archives up to version 5, and would read this one without the schemes.
    const { assert!(archive::ARCHIVE_VERSION >= 6) };
    let base = temp_dir("layout-11-oecz");
    let prj = with_labeling_schemes();
    let folder = ProjectFolder::create(&base.join("plant"), &prj).unwrap();
    let bytes = folder.archive_with(&prj, &ArchiveOptions::default(), Vec::new()).unwrap();
    assert_eq!(archive::manifest(&bytes).unwrap().version, archive::ARCHIVE_VERSION);
    let names: Vec<String> = zip::read_zip(&bytes).unwrap().into_iter().map(|(n, _)| n).collect();
    assert!(names.iter().any(|n| n.starts_with("library/general/labeling_scheme/")), "{names:?}");
    assert!(archive::restore(&bytes).unwrap().0 == prj);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn page_types_need_folder_layout_12_and_archive_version_7() {
    // Builds of folder layout 11 read archives up to version 6, and would read both without the page types.
    const { assert!(FOLDER_LAYOUT >= 12 && archive::ARCHIVE_VERSION >= 7) };
    let base = temp_dir("layout-12");
    let dir = base.join("plant");
    let mut prj = demo_project();
    let manifest = ProjectFolder::create(&dir, &prj).unwrap().manifest_path;
    // A folder of layout 11 opens, and its next save raises it.
    std::fs::write(&manifest, r#"{"layout": 11}"#).unwrap();
    let folder = ProjectFolder::open(&manifest).unwrap();
    assert!(folder.load().unwrap().project == prj);
    prj.page_types.push(crate::model::page_types::PageType { key: "draft".into(), name: "Draft".into(), base: "schematic".into(), ..Default::default() });
    prj.pages[1].type_key = "draft".into();
    folder.save(&prj).unwrap();
    let folder = ProjectFolder::open(&manifest).unwrap();
    assert_eq!(folder.manifest.layout, FOLDER_LAYOUT);
    assert!(disk(&dir).keys().any(|rel| rel.starts_with("library/general/page_type/")));
    let read = folder.load().unwrap().project;
    assert_eq!((&read.page_types, read.pages[1].type_key.as_str()), (&prj.page_types, "draft"));
    let bytes = folder.archive_with(&read, &ArchiveOptions::default(), Vec::new()).unwrap();
    assert_eq!(archive::manifest(&bytes).unwrap().version, archive::ARCHIVE_VERSION);
    assert_eq!(archive::restore(&bytes).unwrap().0.page_types, prj.page_types);
    let _ = std::fs::remove_dir_all(&base);
}

/// The demo with two report definitions, which a folder of layout 12 kept in `data/forms.json`.
fn with_report_definitions() -> Project {
    use crate::model::forms::{Aggregate, ReportColumn, ReportDef, ReportRoot};
    let mut prj = demo_project();
    let col = |header: &'static str, format: &str| ReportColumn { header: header.into(), format: format.into(), ..Default::default() };
    prj.forms.report_defs.push(ReportDef { name: "page_names".into(), title: "Page names".into(), columns: vec![col("Page", "page.name")], ..Default::default() });
    prj.forms.report_defs.push(ReportDef {
        name: "parts_by_number".into(),
        root: ReportRoot::Device,
        groups: vec!["device.parts".into()],
        columns: vec![col("Part", "device.parts"), ReportColumn { aggregate: Some(Aggregate::Count), ..col("Qty", "device.parts") }],
        total: true,
        ..Default::default()
    });
    prj
}

/// The library files of the kind folder layout 13 added.
fn report_definition_files(files: &BTreeMap<String, Vec<u8>>) -> Vec<&String> {
    files.keys().filter(|rel| rel.starts_with("library/general/report_definition")).collect()
}

#[test]
fn the_check_settings_of_a_folder_of_layout_13_become_a_check_scheme_in_its_files() {
    // Builds of folder layout 13 read archives up to version 8, and would read both without the check schemes.
    const { assert!(FOLDER_LAYOUT >= 14 && archive::ARCHIVE_VERSION >= 9) };
    let base = temp_dir("layout-13-check-schemes");
    let dir = base.join("plant");
    let mut prj = demo_project();
    // The check settings as builds of layout 13 wrote them: checks switched off and message levels.
    prj.check_settings.disabled = vec!["cables".into()];
    prj.check_settings.levels.insert("devices.3f9a1c".into(), crate::model::checks::Level::Info);
    let manifest = ProjectFolder::create(&dir, &prj).unwrap().manifest_path;
    std::fs::write(&manifest, r#"{"layout": 13}"#).unwrap();
    let index = std::fs::read_to_string(dir.join(disk_name(storage::INDEX))).unwrap();
    assert!(index.contains("\"disabled\"") && !index.contains("\"schemes\""), "{index}");
    let folder = ProjectFolder::open(&manifest).unwrap();
    let read = folder.load().unwrap().project;
    let cs = &read.check_settings;
    assert_eq!((cs.active().unwrap().name.as_str(), cs.disabled_checks(), cs.level("devices.3f9a1c")), (crate::model::checks::OWN, vec!["cables".to_string()], Some(crate::model::checks::Level::Info)));
    assert!(cs.disabled.is_empty() && cs.levels.is_empty());
    assert!(!cs.is_enabled("cables"));
    // Its next save writes the scheme as a library file and raises the layout.
    folder.save(&read).unwrap();
    let folder = ProjectFolder::open(&manifest).unwrap();
    assert_eq!(folder.manifest.layout, FOLDER_LAYOUT);
    assert!(disk(&dir).keys().any(|rel| rel.starts_with("library/general/check_scheme/")), "{:?}", disk(&dir).keys().collect::<Vec<_>>());
    let again = folder.load().unwrap().project;
    assert_eq!(again.check_settings, read.check_settings);
    let bytes = folder.archive_with(&again, &ArchiveOptions::default(), Vec::new()).unwrap();
    assert_eq!(archive::manifest(&bytes).unwrap().version, archive::ARCHIVE_VERSION);
    assert_eq!(archive::restore(&bytes).unwrap().0.check_settings, read.check_settings);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_folder_that_named_its_check_scheme_by_its_name_opens_with_the_ids() {
    use crate::model::checks::CheckScheme;
    let base = temp_dir("check-scheme-names");
    let dir = base.join("plant");
    let mut prj = demo_project();
    let id = prj.check_settings.add(CheckScheme { name: "strict".into(), ..Default::default() });
    prj.check_settings.scheme_id = id.clone();
    prj.check_settings.set_enabled("cables", false);
    let manifest = ProjectFolder::create(&dir, &prj).unwrap().manifest_path;
    // As builds before the IDs wrote it (layouts 14 and 15): the index names the scheme, the item has no ID.
    let index = dir.join(disk_name(storage::INDEX));
    let text = std::fs::read_to_string(&index).unwrap();
    assert!(text.contains(&format!("\"scheme_id\": \"{id}\"")), "{text}");
    std::fs::write(&index, text.replace("\"scheme_id\":", "\"scheme\":").replace(&format!("\"{id}\""), "\"strict\"")).unwrap();
    let file = disk(&dir).into_keys().find(|rel| rel.starts_with("library/general/check_scheme/") && !rel.ends_with(".order.json")).unwrap();
    let mut envelope: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join(&file)).unwrap()).unwrap();
    envelope["item"].as_object_mut().unwrap().remove("id");
    std::fs::write(dir.join(&file), serde_json::to_vec_pretty(&envelope).unwrap()).unwrap();
    let read = ProjectFolder::open(&manifest).unwrap().load().unwrap().project;
    let cs = &read.check_settings;
    let active = cs.active().unwrap();
    assert_eq!((active.name.as_str(), active.id.as_str(), cs.scheme_id.as_str()), ("strict", envelope["id"].as_str().unwrap(), envelope["id"].as_str().unwrap()));
    assert!(cs.scheme_name.is_empty() && !cs.is_enabled("cables"), "nothing is lost");
    let _ = std::fs::remove_dir_all(&base);
}

/// A folder of layout 12 of `prj` in `dir`: the report definitions in `data/forms.json`.
/// Returns its manifest and the files this layout writes of `prj`.
fn layout_12_folder(dir: &Path, prj: &Project) -> (PathBuf, BTreeMap<String, Vec<u8>>) {
    let manifest = ProjectFolder::create(dir, prj).unwrap().manifest_path;
    let new = disk(dir);
    for rel in report_definition_files(&new) {
        std::fs::remove_file(dir.join(rel)).unwrap();
    }
    let old = library::layout_12_files(prj);
    for rel in [storage::INDEX, "data/forms.json"] {
        std::fs::write(dir.join(disk_name(rel)), &old[rel]).unwrap();
    }
    std::fs::write(&manifest, r#"{"layout": 12}"#).unwrap();
    (manifest, new)
}

#[test]
fn a_folder_of_layout_12_loads_and_its_first_save_or_commit_writes_the_files_of_the_report_definitions() {
    use crate::store::ProjectStore;
    let prj = with_report_definitions();
    // A save moves the definitions into their library files.
    let dir = temp_dir("layout-12-save").join("plant");
    let (manifest, new) = layout_12_folder(&dir, &prj);
    assert_eq!(report_definition_files(&new).len(), 3, "{:?}", report_definition_files(&new));
    assert!(report_definition_files(&disk(&dir)).is_empty());
    let folder = ProjectFolder::open(&manifest).unwrap();
    assert_eq!(folder.manifest.layout, 12);
    assert!(folder.load().unwrap().project == prj);
    folder.save(&prj).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    assert_eq!(json_files(&disk(&dir)), json_files(&new));
    assert!(ProjectFolder::open(&manifest).unwrap().load().unwrap().project == prj);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    // So does the first commit, as the editor and the command line make it.
    let dir = temp_dir("layout-12-commit").join("plant");
    let (manifest, new) = layout_12_folder(&dir, &prj);
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    assert!(base == prj);
    let stale = store.pages_stale(&base).unwrap();
    assert!(stale, "files of an older layout");
    let mut edited = base.clone();
    edited.pages[1].description = "Changed".into();
    let set = store.changes(Some(&base), &edited, stale).unwrap();
    store.commit(&set).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    let files = disk(&dir);
    let page = format!("pages/{}.json", edited.pages[1].id);
    for (rel, content) in json_files(&files) {
        assert!(*rel == page || new.get(rel) == Some(content), "{rel}");
    }
    assert!(json_files(&new).iter().all(|(rel, _)| files.contains_key(*rel)));
    assert!(store.load().unwrap().project == edited);
    // A renamed definition keeps its ID; the last one removed takes its file and the order along.
    let mut renamed = edited.clone();
    renamed.forms.report_defs[0].name = "sheet_names".into();
    renamed.sync_library_ids(&edited);
    let id = edited.library_id("report_definition", "page_names").to_string();
    let set = store.changes(Some(&edited), &renamed, false).unwrap();
    store.commit(&set).unwrap();
    let read = store.load().unwrap().project;
    assert!(read == renamed);
    assert_eq!(read.library_id("report_definition", "sheet_names"), id);
    let mut fewer = renamed.clone();
    fewer.forms.report_defs.clear();
    fewer.sync_library_ids(&renamed);
    let set = store.changes(Some(&renamed), &fewer, false).unwrap();
    store.commit(&set).unwrap();
    assert!(report_definition_files(&disk(&dir)).is_empty(), "{:?}", report_definition_files(&disk(&dir)));
    assert!(store.load().unwrap().project == fewer);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn an_index_that_is_not_complete_keeps_the_version_of_the_library_files_it_had() {
    let index = serde_json::to_vec(&serde_json::json!({ "layout": 6, "library": library::INDEX_LIBRARY, "pages": [], "project": {} })).unwrap();
    for before in [0, 1] {
        let written = index_as_written(storage::INDEX, &index, before, false).unwrap().unwrap();
        assert_eq!(storage::index_library(&written).unwrap(), before);
        assert!(index_as_written(storage::INDEX, &index, before, true).unwrap().is_none());
    }
    assert!(index_as_written(storage::INDEX, &index, library::INDEX_LIBRARY, false).unwrap().is_none());
}

#[test]
fn a_saved_folder_with_report_definitions_gives_the_same_files_under_a_second_save() {
    let prj = with_report_definitions();
    let dir = temp_dir("report-definitions-resave").join("plant");
    let manifest = ProjectFolder::create(&dir, &prj).unwrap().manifest_path;
    let first = disk(&dir);
    assert_eq!(report_definition_files(&first).len(), 3);
    let forms = String::from_utf8(first[&disk_name("data/forms.json")].clone()).unwrap_or_default();
    assert!(!forms.contains("report_defs"), "the definitions leave data/forms.json: {forms}");
    let folder = ProjectFolder::open(&manifest).unwrap();
    let read = folder.load().unwrap().project;
    assert!(read == prj);
    folder.save(&read).unwrap();
    assert_eq!(json_files(&disk(&dir)), json_files(&first));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn an_archive_of_a_folder_with_report_definitions_needs_archive_version_8() {
    // Builds of folder layout 12 read archives up to version 7, and would read this one without the definitions.
    const { assert!(archive::ARCHIVE_VERSION >= 8) };
    let base = temp_dir("layout-13-oecz");
    let prj = with_report_definitions();
    let folder = ProjectFolder::create(&base.join("plant"), &prj).unwrap();
    let bytes = folder.archive_with(&prj, &ArchiveOptions::default(), Vec::new()).unwrap();
    assert_eq!(archive::manifest(&bytes).unwrap().version, archive::ARCHIVE_VERSION);
    let names: Vec<String> = zip::read_zip(&bytes).unwrap().into_iter().map(|(n, _)| n).collect();
    assert!(names.iter().any(|n| n.starts_with("library/general/report_definition/")), "{names:?}");
    assert!(archive::restore(&bytes).unwrap().0 == prj);
    let _ = std::fs::remove_dir_all(&base);
}

/// `prj` with two view definitions, the kind folder layout 15 added.
fn with_view_definitions(mut prj: Project) -> Project {
    use crate::model::forms::{LevelKey, ReportRoot, ViewDef, ViewLevel};
    let was = prj.clone();
    prj.forms.view_defs.push(ViewDef { name: "devices_by_place".into(), title: "By place".into(), root: ReportRoot::Device, levels: vec![ViewLevel { by: LevelKey::Structure }], ..Default::default() });
    prj.forms.view_defs.push(ViewDef { name: "all_devices".into(), root: ReportRoot::Device, ..Default::default() });
    prj.sync_library_ids(&was);
    prj
}

/// The library files of the kind folder layout 15 added.
fn view_definition_files(files: &BTreeMap<String, Vec<u8>>) -> Vec<&String> {
    files.keys().filter(|rel| rel.starts_with("library/general/view_definition")).collect()
}

/// A folder of layout 14 of `prj` in `dir`, which has no view definitions: its files are those of
/// layout 15. Returns its manifest.
fn layout_14_folder(dir: &Path, prj: &Project) -> PathBuf {
    assert!(prj.forms.view_defs.is_empty());
    let manifest = ProjectFolder::create(dir, prj).unwrap().manifest_path;
    std::fs::write(&manifest, r#"{"layout": 14}"#).unwrap();
    manifest
}

#[test]
fn a_folder_of_layout_14_opens_and_its_first_save_or_commit_raises_the_layout() {
    use crate::store::ProjectStore;
    let prj = with_report_definitions();
    let with_views = with_view_definitions(prj.clone());
    let dir = temp_dir("layout-14-save").join("plant");
    let manifest = layout_14_folder(&dir, &prj);
    let before = disk(&dir);
    let folder = ProjectFolder::open(&manifest).unwrap();
    assert_eq!(folder.manifest.layout, 14);
    assert!(folder.load().unwrap().project == prj);
    folder.save(&prj).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    assert_eq!(json_files(&disk(&dir)), json_files(&before));
    ProjectFolder::open(&manifest).unwrap().save(&with_views).unwrap();
    assert_eq!(view_definition_files(&disk(&dir)).len(), 3, "{:?}", view_definition_files(&disk(&dir)));
    assert!(ProjectFolder::open(&manifest).unwrap().load().unwrap().project == with_views);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    // So does the first commit, here of the views themselves.
    let dir = temp_dir("layout-14-commit").join("plant");
    let manifest = layout_14_folder(&dir, &prj);
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    assert!(base == prj);
    let stale = store.pages_stale(&base).unwrap();
    assert!(stale, "files of an older layout");
    let set = store.changes(Some(&base), &with_views, stale).unwrap();
    store.commit(&set).unwrap();
    assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    assert_eq!(view_definition_files(&disk(&dir)).len(), 3);
    assert!(store.load().unwrap().project == with_views);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn a_renamed_view_definition_keeps_its_id() {
    use crate::store::ProjectStore;
    let prj = with_view_definitions(demo_project());
    let dir = temp_dir("view-definition-rename").join("plant");
    let manifest = ProjectFolder::create(&dir, &prj).unwrap().manifest_path;
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    let mut renamed = base.clone();
    renamed.forms.view_defs[0].name = "devices_by_site".into();
    renamed.sync_library_ids(&base);
    let set = store.changes(Some(&base), &renamed, false).unwrap();
    store.commit(&set).unwrap();
    let read = store.load().unwrap().project;
    assert!(read == renamed);
    let id = base.library_id("view_definition", "devices_by_place");
    assert!(crate::uuid::is_v7(&id), "{id}");
    assert_eq!(read.library_id("view_definition", "devices_by_site"), id);
    // The last one removed takes its file and the order along.
    let mut fewer = renamed.clone();
    fewer.forms.view_defs.clear();
    fewer.sync_library_ids(&renamed);
    let set = store.changes(Some(&renamed), &fewer, false).unwrap();
    store.commit(&set).unwrap();
    assert!(view_definition_files(&disk(&dir)).is_empty(), "{:?}", view_definition_files(&disk(&dir)));
    assert!(store.load().unwrap().project == fewer);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn an_archive_of_a_folder_with_view_definitions_needs_archive_version_10() {
    // Builds of folder layout 14 read archives up to version 9, and would read this one without the views.
    const { assert!(FOLDER_LAYOUT >= 15 && archive::ARCHIVE_VERSION >= 10) };
    let base = temp_dir("layout-15-oecz");
    let prj = with_view_definitions(demo_project());
    let folder = ProjectFolder::create(&base.join("plant"), &prj).unwrap();
    let bytes = folder.archive_with(&prj, &ArchiveOptions::default(), Vec::new()).unwrap();
    assert_eq!(archive::manifest(&bytes).unwrap().version, archive::ARCHIVE_VERSION);
    let names: Vec<String> = zip::read_zip(&bytes).unwrap().into_iter().map(|(n, _)| n).collect();
    assert!(names.iter().any(|n| n.starts_with("library/general/view_definition/")), "{names:?}");
    assert!(archive::restore(&bytes).unwrap().0 == prj);
    let _ = std::fs::remove_dir_all(&base);
}

/// `prj` with two revision styles, the kind folder layout 17 added, using the first by its ID.
fn with_revision_styles(mut prj: Project) -> Project {
    use crate::model::revision_style::{Change, Mark, Object, RevisionStyle};
    let was = prj.clone();
    let mut red = RevisionStyle::builtin();
    red.name = "Red wires".into();
    red.rules.get_mut(&Change::Added).unwrap().objects.insert(Object::Wire, Mark { color: Some([255, 0, 0]), ..Mark::default() });
    prj.revision_marking.styles.push(red);
    prj.revision_marking.styles.push(RevisionStyle { name: "Plain".into(), ..RevisionStyle::default() });
    prj.sync_library_ids(&was);
    let id = prj.library_id("revision_style", "Red wires");
    prj.choose_revision_style(&id).unwrap();
    prj
}

/// The library files of the kind folder layout 17 added.
fn revision_style_files(files: &BTreeMap<String, Vec<u8>>) -> Vec<&String> {
    files.keys().filter(|rel| rel.starts_with("library/general/revision_style")).collect()
}

#[test]
fn a_folder_of_layout_16_opens_and_its_first_save_or_commit_raises_the_layout() {
    use crate::store::ProjectStore;
    let prj = with_view_definitions(demo_project());
    let with_styles = with_revision_styles(prj.clone());
    for commit in [false, true] {
        let dir = temp_dir(if commit { "layout-16-commit" } else { "layout-16-save" }).join("plant");
        let manifest = ProjectFolder::create(&dir, &prj).unwrap().manifest_path;
        std::fs::write(&manifest, r#"{"layout": 16}"#).unwrap();
        let before = disk(&dir);
        assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, 16);
        if commit {
            let mut store = ProjectFolderStore::open(&manifest).unwrap();
            let base = store.load().unwrap().project;
            assert!(base == prj);
            let stale = store.pages_stale(&base).unwrap();
            assert!(stale, "files of an older layout");
            let set = store.changes(Some(&base), &with_styles, stale).unwrap();
            store.commit(&set).unwrap();
        } else {
            let folder = ProjectFolder::open(&manifest).unwrap();
            assert!(folder.load().unwrap().project == prj);
            folder.save(&prj).unwrap();
            assert_eq!(json_files(&disk(&dir)), json_files(&before));
            ProjectFolder::open(&manifest).unwrap().save(&with_styles).unwrap();
        }
        assert_eq!(ProjectFolder::open(&manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
        assert_eq!(revision_style_files(&disk(&dir)).len(), 3, "{:?}", revision_style_files(&disk(&dir)));
        assert!(ProjectFolder::open(&manifest).unwrap().load().unwrap().project == with_styles);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

#[test]
fn a_revision_style_and_the_choice_of_it_survive_save_rename_and_reload() {
    use crate::store::ProjectStore;
    let prj = with_revision_styles(demo_project());
    let id = prj.library_id("revision_style", "Red wires");
    assert!(crate::uuid::is_v7(&id), "{id}");
    let dir = temp_dir("revision-style-rename").join("plant");
    let manifest = ProjectFolder::create(&dir, &prj).unwrap().manifest_path;
    let mut store = ProjectFolderStore::open(&manifest).unwrap();
    let base = store.load().unwrap().project;
    assert!(base == prj);
    assert_eq!(*base.revision_style(), prj.revision_marking.styles[0]);
    // A rename keeps the ID, and so the choice.
    let mut renamed = base.clone();
    renamed.revision_marking.styles[0].name = "Red".into();
    renamed.sync_library_ids(&base);
    let set = store.changes(Some(&base), &renamed, false).unwrap();
    store.commit(&set).unwrap();
    let read = ProjectFolderStore::open(&manifest).unwrap().load().unwrap().project;
    assert!(read == renamed);
    assert_eq!(read.library_id("revision_style", "Red"), id);
    assert_eq!(read.revision_marking.style, id);
    assert_eq!(read.revision_style().name, "Red");
    // The single project file holds them too.
    let single: Project = serde_json::from_slice(&serde_json::to_vec(&read).unwrap()).unwrap();
    assert_eq!(single.revision_marking, read.revision_marking);
    // The last one removed takes its file and the order along; the project falls back to the built-in style.
    let mut fewer = renamed.clone();
    fewer.revision_marking.styles.clear();
    fewer.sync_library_ids(&renamed);
    let set = store.changes(Some(&renamed), &fewer, false).unwrap();
    store.commit(&set).unwrap();
    assert!(revision_style_files(&disk(&dir)).is_empty(), "{:?}", revision_style_files(&disk(&dir)));
    let read = store.load().unwrap().project;
    assert!(read == fewer);
    assert_eq!(*read.revision_style(), crate::model::revision_style::RevisionStyle::builtin());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn an_archive_of_a_folder_with_revision_styles_needs_archive_version_12() {
    // Builds of folder layout 16 read archives up to version 11, and would read this one without the styles.
    const { assert!(FOLDER_LAYOUT >= 17 && archive::ARCHIVE_VERSION >= 12) };
    let base = temp_dir("layout-17-oecz");
    let prj = with_revision_styles(demo_project());
    let folder = ProjectFolder::create(&base.join("plant"), &prj).unwrap();
    let bytes = folder.archive_with(&prj, &ArchiveOptions::default(), Vec::new()).unwrap();
    assert_eq!(archive::manifest(&bytes).unwrap().version, archive::ARCHIVE_VERSION);
    let names: Vec<String> = zip::read_zip(&bytes).unwrap().into_iter().map(|(n, _)| n).collect();
    assert!(names.iter().any(|n| n.starts_with("library/general/revision_style/")), "{names:?}");
    assert!(archive::restore(&bytes).unwrap().0 == prj);
    let _ = std::fs::remove_dir_all(&base);
}

/// The hash of the `item` of every library file of the folder at `dir`, by kind and key.
fn item_hashes(fs: &Fs, files: &[PathBuf], dir: &Path) -> BTreeMap<(String, String), (String, String)> {
    let mut out = BTreeMap::new();
    for path in files {
        let rel = rel_path(dir, path);
        if !library::is_file(&rel) || rel.ends_with(".order.json") {
            continue;
        }
        let file: serde_json::Value = serde_json::from_slice(&fs.read(path).unwrap()).unwrap();
        let key = (file["kind"].as_str().unwrap().to_string(), file["key"].as_str().unwrap().to_string());
        out.insert(key, (file["id"].as_str().unwrap().to_string(), library::item_hash(&file["item"])));
    }
    out
}

#[test]
fn the_hash_of_every_item_of_every_example_is_that_of_the_item_of_its_file_and_a_repeated_save_keeps_it() {
    for example in crate::sample::EXAMPLES {
        let memory = fsys::MemoryFs::shared();
        let mem: Fs = memory.clone();
        let dir = PathBuf::from(format!("/mem/hashes/{}", example.key));
        let prj = (example.build)();
        let folder = ProjectFolder::create_in(&mem, &dir, &prj).unwrap();
        let loaded = folder.load().unwrap().project;
        let written = item_hashes(&mem, &memory.files(), &dir);
        let all = library::items(&loaded).unwrap();
        assert!(all.skipped.is_empty(), "{}: {:?}", example.key, all.skipped);
        let listed: BTreeMap<(String, String), (String, String)> = all.items.into_iter().map(|i| ((i.kind, i.key), (i.id, i.hash))).collect();
        assert!(!listed.is_empty(), "{}", example.key);
        assert_eq!(listed, written, "{}", example.key);
        // Saved again, no file and no hash changes.
        assert_eq!(folder.save(&loaded).unwrap().changed, 0, "{}", example.key);
        assert_eq!(item_hashes(&mem, &memory.files(), &dir), written, "{}", example.key);
        let again = folder.load().unwrap().project;
        assert_eq!(library::items(&again).unwrap(), library::items(&loaded).unwrap(), "{}", example.key);
    }
}

#[test]
fn a_folder_is_read_from_its_files_as_a_commit_holds_them() {
    let dir = temp_dir("read-files");
    let prj = with_document();
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    let mut files = BTreeMap::new();
    for path in walk(&*folder.fs, &dir) {
        files.insert(rel_path(&dir, &path), std::fs::read(&path).unwrap());
    }
    let manifest = files.keys().find(|rel| rel.ends_with(".oecproj")).unwrap().clone();
    let read = read_files(&manifest, &files).unwrap();
    assert_eq!(read.pages.len(), prj.pages.len());
    assert_eq!(read.pages.last().and_then(|p| p.graphics().document()).map(|d| d.name.as_str()), Some("sheet.pdf"));
    // The manifest named as the session has it, whatever its case.
    let upper = manifest.replace(".oecproj", ".OECPROJ");
    let content = files.remove(&manifest).unwrap();
    assert!(read_files(&manifest, &files).unwrap_err().contains(&manifest), "no manifest");
    files.insert(upper.clone(), content);
    assert_eq!(read_files(&upper, &files).unwrap().pages.len(), prj.pages.len());
    // A split project, by its index.
    let index = dir.join("split").join("plant.oecp");
    split_folder::save(&index, &prj).unwrap();
    let root = index.parent().unwrap();
    let files: BTreeMap<String, Vec<u8>> = walk(&*fsys::native(), root).into_iter().map(|path| (rel_path(root, &path), std::fs::read(&path).unwrap())).collect();
    let read = read_files("plant.oecp", &files).unwrap();
    assert_eq!(read.pages.len(), prj.pages.len());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of PR 9: an archive written beside the window takes the files beside the project as
/// they were when it started; a save that removes or adds one meanwhile changes nothing of it.
#[test]
fn an_archive_takes_the_files_beside_the_project_as_they_were_when_it_started() {
    let base = temp_dir("archive-beside");
    let prj = demo_project();
    let dir = base.join("plant");
    let folder = ProjectFolder::create(&dir, &prj).unwrap();
    std::fs::write(dir.join("models/part.stl"), b"solid").unwrap();
    let beside = folder.beside_project().unwrap();
    std::fs::remove_file(dir.join("models/part.stl")).unwrap();
    std::fs::write(dir.join("models/new.stl"), b"solid").unwrap();
    let bytes = folder.archive_beside(&prj, &ArchiveOptions::default(), Vec::new(), beside).unwrap();
    let files = archive::manifest(&bytes).unwrap().files;
    assert!(files.iter().any(|f| f == "models/part.stl"), "{files:?}");
    assert!(!files.iter().any(|f| f == "models/new.stl"), "{files:?}");
}

/// In the browser std has no clock and no process (both panic there): the day of the
/// backup comes from the file system, the page's clock on its mirror.
#[test]
fn a_folder_on_the_mirror_takes_the_day_of_its_backup_from_the_page() {
    let mirror = std::sync::Arc::new(fsys::mirror::MirrorFs::new(5).with_clock(|| december(5) * 1000));
    let fs: Fs = mirror.clone();
    let manifest = PathBuf::from("/opfs/clock/plant/Plant.oecproj");
    let prj = demo_project();
    let mut store = ProjectFolderStore::create_in(&fs, &manifest, &prj).unwrap();
    store.load().unwrap();
    let mut edited = prj.clone();
    edited.pages[0].name.push_str(" (edited)");
    store.commit(&Changeset::between(Some(&prj), &edited).unwrap()).unwrap();
    let backup = archive::manifest(&fs.read(&manifest.parent().unwrap().join(integrity::BACKUP)).unwrap()).unwrap();
    assert_eq!(backup.archived, "2026-12-05");
    // Two folders made at one time by one page still get IDs of their own.
    let other = ProjectFolderStore::create_in(&fs, Path::new("/opfs/clock/twin/Plant.oecproj"), &prj).unwrap();
    let id = |m: &Path| ProjectFolder::open_in(&fs, m).unwrap().manifest.id;
    assert_ne!(id(&manifest), id(Path::new("/opfs/clock/twin/Plant.oecproj")));
    drop(other);
}

/// The demo with revision A released (and its baseline).
fn released_demo() -> Project {
    let mut prj = demo_project();
    crate::revision::create(&mut prj, "A", "2026-12-18", "ann", "First release", false);
    prj
}

/// The files of the snapshots of the folder of `manifest`, below `revisions/files/`.
fn snapshot_files(fs: &Fs, manifest: &Path) -> BTreeSet<PathBuf> {
    walk(&**fs, &manifest.parent().unwrap().join("revisions/files")).into_iter().collect()
}

/// The revisions of two projects, with their projects, are the same.
fn same_revisions(a: &Project, b: &Project) {
    assert_eq!(a.revisions.len(), b.revisions.len());
    for (a, b) in a.revisions.iter().zip(&b.revisions) {
        assert!(a.pages == b.pages && a.project == b.project && (&a.name, &a.state, &a.description) == (&b.name, &b.state, &b.description), "revision {}", a.name);
    }
    assert!(a.baselines.is_empty() && b.baselines.is_empty());
}

#[test]
fn a_second_release_stores_only_the_files_that_changed() {
    let mem: Fs = fsys::MemoryFs::shared();
    let manifest = PathBuf::from("/mem/snapshots/second/Plant.oecproj");
    let mut store = ProjectFolderStore::create_in(&mem, &manifest, &released_demo()).unwrap();
    let first = snapshot_files(&mem, &manifest);
    assert!(!first.is_empty());
    let old = store.load().unwrap().project;
    let mut next = old.clone();
    next.pages[0].name.push_str(" (changed)");
    crate::revision::create(&mut next, "B", "2026-12-19", "ann", "Second release", false);
    let changes = store.changes(Some(&old), &next, false).unwrap();
    store.commit(&changes).unwrap();
    let second = snapshot_files(&mem, &manifest);
    let new: Vec<&PathBuf> = second.difference(&first).collect();
    assert!(!new.is_empty() && new.len() <= 6, "{new:?} of {}", first.len());
    // Saved again unchanged: no snapshot is taken again.
    let again = store.load().unwrap().project;
    store.save(&again).unwrap();
    assert_eq!(snapshot_files(&mem, &manifest), second);
    same_revisions(&ProjectFolderStore::open_in(&mem, &manifest).unwrap().load().unwrap().project, &next);
}

#[test]
fn a_snapshot_read_back_equals_the_project_at_release() {
    let mem: Fs = fsys::MemoryFs::shared();
    let manifest = PathBuf::from("/mem/snapshots/read/Plant.oecproj");
    let prj = released_demo();
    ProjectFolderStore::create_in(&mem, &manifest, &prj).unwrap();
    let dir = manifest.parent().unwrap();
    let records = String::from_utf8(mem.read(&dir.join("data/revisions.json")).unwrap()).unwrap();
    assert!(records.contains("\"project_snapshot\"") && !records.contains("\"pages\""), "{records}");
    let loaded = ProjectFolderStore::open_in(&mem, &manifest).unwrap().load().unwrap();
    assert!(loaded.changed.is_empty(), "{:?}", loaded.changed);
    same_revisions(&loaded.project, &prj);
    // The snapshot of the released revision gives the files of the project at release.
    let id = &loaded.project.revisions[0].project_snapshot;
    let files = snapshots::files(id, &|name| mem.read(&dir.join(name)).ok()).unwrap();
    let read = read_files(storage::INDEX, &files).unwrap();
    assert_eq!(storage::split(&read).unwrap(), storage::split(&prj.revisions[0].project.0).unwrap());
}

#[test]
fn an_old_folder_converts_and_opens_with_the_same_revisions() {
    let mem: Fs = fsys::MemoryFs::shared();
    let manifest = PathBuf::from("/mem/snapshots/old/Plant.oecproj");
    let dir = manifest.parent().unwrap();
    let prj = released_demo();
    ProjectFolder::create_at_in(&mem, &manifest, &prj).unwrap();
    // The folder as layout 15 wrote it: the records hold the pages and the projects, no
    // snapshots; the project of the release in its baseline.
    let mut old = prj.clone();
    let whole = std::mem::take(&mut old.revisions[0].project);
    let split = storage::split(&old).unwrap();
    mem.write(&dir.join("data/revisions.json"), &split["data/revisions.json"]).unwrap();
    let r = &prj.revisions[0];
    let baseline = crate::model::compare::Baseline { name: format!("Revision {}", r.name), date: r.date.clone(), author: r.author.clone(), description: r.description.clone(), project: whole, ..Default::default() };
    let path = dir.join(storage::list_path("data/baselines", &storage::file_stem(&baseline.name), true));
    mem.create_dir_all(path.parent().unwrap()).unwrap();
    mem.write(&path, &serde_json::to_vec(&baseline).unwrap()).unwrap();
    for path in walk(&*mem, &dir.join(snapshots::DIR)) {
        mem.remove_file(&path).unwrap();
    }
    let old = Manifest { layout: 15, ..ProjectFolder::open_in(&mem, &manifest).unwrap().manifest };
    mem.write(&manifest, serde_json::to_string_pretty(&old).unwrap().as_bytes()).unwrap();
    // It opens with its revisions, and the first commit converts it.
    let mut store = ProjectFolderStore::open_in(&mem, &manifest).unwrap();
    let read = store.load().unwrap().project;
    same_revisions(&read, &prj);
    let mut next = read.clone();
    next.pages[0].name.push_str(" (changed)");
    let stale = store.pages_stale(&read).unwrap();
    assert!(stale);
    store.commit(&store.changes(Some(&read), &next, stale).unwrap()).unwrap();
    let records = String::from_utf8(mem.read(&dir.join("data/revisions.json")).unwrap()).unwrap();
    assert!(records.contains("\"project_snapshot\"") && !records.contains("\"pages\""), "{records}");
    // The baseline of the release went into its revision (#1178).
    assert!(walk(&*mem, &dir.join("data/baselines")).is_empty());
    assert_eq!(ProjectFolder::open_in(&mem, &manifest).unwrap().manifest.layout, FOLDER_LAYOUT);
    let reopened = ProjectFolderStore::open_in(&mem, &manifest).unwrap().load().unwrap().project;
    same_revisions(&reopened, &prj);
    // The pages a revision takes later go into a new snapshot.
    let mut started = reopened.clone();
    let id = started.pages[1].id;
    crate::revision::start_next(&mut started, &[id], "2026-12-20", "ann").unwrap();
    let mut store = ProjectFolderStore::open_in(&mem, &manifest).unwrap();
    store.load().unwrap();
    store.commit(&store.changes(Some(&reopened), &started, false).unwrap()).unwrap();
    same_revisions(&ProjectFolderStore::open_in(&mem, &manifest).unwrap().load().unwrap().project, &started);
}

#[test]
fn the_file_check_knows_the_snapshots() {
    let dir = temp_dir("snapshot-check");
    let manifest = dir.join("plant").join("Plant.oecproj");
    ProjectFolder::create_at(&manifest, &released_demo()).unwrap();
    let files = files_of(&manifest).unwrap();
    assert!(files.keys().any(|name| snapshots::is_list(name)));
    let found = storage::file_check::check(&files, || Some(ProjectFolder::open(&manifest).and_then(|f| f.peek()).map(|l| l.project)));
    assert!(found.is_empty(), "{found:?}");
    let mut lacking = files.clone();
    lacking.retain(|name, _| !snapshots::is_list(name));
    let found = storage::file_check::check(&lacking, || None);
    assert!(found.iter().any(|f| f.problem == storage::file_check::Problem::MissingObject && f.file == "data/revisions.json"), "{found:?}");
    let attributes = std::fs::read_to_string(manifest.parent().unwrap().join(".gitattributes")).unwrap();
    assert!(attributes.lines().any(|l| l == "revisions/** -text"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_example_opens_with_the_revisions_it_was_saved_with() {
    for example in crate::sample::EXAMPLES {
        let mem: Fs = fsys::MemoryFs::shared();
        let manifest = PathBuf::from(format!("/mem/snapshots/examples/{}/Plant.oecproj", example.key));
        let mut prj = (example.build)();
        crate::revision::create(&mut prj, "Z", "2026-12-18", "ann", "Release", false);
        crate::revision::add_checkpoint(&mut prj, "Checkpoint", "2026-12-19", "ann", "").unwrap();
        ProjectFolderStore::create_in(&mem, &manifest, &prj).unwrap();
        let loaded = ProjectFolderStore::open_in(&mem, &manifest).unwrap().load().unwrap();
        assert!(loaded.changed.is_empty(), "{}: {:?}", example.key, loaded.changed);
        same_revisions(&loaded.project, &prj);
        // The pages of a revision read from the project of its release are the pages released.
        assert_eq!(crate::revision::pending(&loaded.project), crate::revision::pending(&prj), "{}", example.key);
    }
}

#[test]
fn a_record_whose_snapshot_is_missing_keeps_its_name_through_a_save() {
    let mem: Fs = fsys::MemoryFs::shared();
    let manifest = PathBuf::from("/mem/snapshots/missing/Plant.oecproj");
    let dir = manifest.parent().unwrap();
    let prj = released_demo();
    ProjectFolderStore::create_in(&mem, &manifest, &prj).unwrap();
    // The records of the revisions.
    let records = || -> Vec<Vec<u8>> {
        let data = walk(&*mem, &dir.join("data"));
        data.iter().filter(|p| p.ends_with("revisions.json") || p.to_string_lossy().contains("baselines")).map(|p| mem.read(p).unwrap()).collect()
    };
    let before = records();
    assert_eq!(before.len(), 1);
    let kept: Vec<(PathBuf, Vec<u8>)> = walk(&*mem, &dir.join(snapshots::DIR)).into_iter().map(|p| (p.clone(), mem.read(&p).unwrap())).collect();
    for (path, _) in &kept {
        mem.remove_file(path).unwrap();
    }
    // Opened without its snapshots and saved: the records keep naming them.
    let mut store = ProjectFolderStore::open_in(&mem, &manifest).unwrap();
    let read = store.load().unwrap().project;
    assert!(read.revisions[0].pages.is_empty());
    store.save(&read).unwrap();
    assert!(records() == before);
    // With them back it opens with its revisions.
    for (path, content) in &kept {
        mem.write(path, content).unwrap();
    }
    same_revisions(&ProjectFolderStore::open_in(&mem, &manifest).unwrap().load().unwrap().project, &prj);
}
