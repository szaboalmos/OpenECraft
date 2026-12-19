use super::*;
use crate::sample::demo_project;

/// `prj` with revision A released (with the whole project).
fn released(mut prj: Project) -> Project {
    crate::revision::create(&mut prj, "A", "2026-12-18", "ann", "First release", false);
    prj
}

/// The files a folder holds after `fold`: those of `files` and those `taken`.
fn reader(files: &Files) -> impl Fn(&str) -> Option<Vec<u8>> + '_ {
    |name| files.get(name).cloned()
}

fn join(files: &Files) -> Result<Project, String> {
    super::super::join(files).map(|(prj, _)| prj)
}

#[test]
fn a_snapshot_is_named_by_its_list_and_reads_back() {
    let files = super::super::split(&demo_project()).unwrap();
    let (id, kept) = take(&files).unwrap();
    assert_eq!(take(&files).unwrap(), (id.clone(), kept.clone()), "the same files give the same snapshot");
    assert!(kept.contains_key(&list_path(&id)) && is_list(&list_path(&id)));
    assert!(kept.keys().filter(|name| !is_list(name)).all(|name| name.starts_with("revisions/files/")));
    assert_eq!(super::files(&id, &reader(&kept)).unwrap(), files);
    // A file that is not what the list names is missing.
    let mut damaged = kept.clone();
    let (name, _) = kept.iter().find(|(name, _)| !is_list(name)).unwrap();
    damaged.insert(name.clone(), b"{}".to_vec());
    assert!(super::files(&id, &reader(&damaged)).is_err());
}

#[test]
fn a_second_snapshot_stores_only_the_files_that_changed() {
    let prj = demo_project();
    let (_, first) = take(&super::super::split(&prj).unwrap()).unwrap();
    let mut changed = prj.clone();
    changed.pages[0].name.push_str(" (changed)");
    let (_, second) = take(&super::super::split(&changed).unwrap()).unwrap();
    let new: Vec<&String> = second.keys().filter(|name| !first.contains_key(*name)).collect();
    // The list and the file of the changed page.
    assert_eq!(new.len(), 2, "{new:?}");
}

#[test]
fn the_records_of_a_folder_name_their_snapshots_and_fill_again() {
    let prj = released(demo_project());
    let mut files = super::super::split(&prj).unwrap();
    let mut on_disk = files.clone();
    let taken = fold(&prj, &mut files, &Files::new, &|name| on_disk.contains_key(name)).unwrap();
    on_disk.extend(files.clone());
    on_disk.extend(taken.clone());
    let records = String::from_utf8(files[REVISIONS].clone()).unwrap();
    // The release keeps one snapshot, of the whole project: its pages are those of the project.
    assert!(records.contains("\"project_snapshot\"") && !records.contains("\"snapshot\"") && !records.contains("\"pages\"") && !records.contains("\"project\""), "{records}");
    // Folded again: the snapshots are known, nothing is taken.
    let mut again = super::super::split(&prj).unwrap();
    assert!(fold(&prj, &mut again, &Files::new, &|name| on_disk.contains_key(name)).unwrap().is_empty());
    assert_eq!(again, files);
    let mut read = join(&files).unwrap();
    assert!(read.revisions[0].pages.0.is_empty() && read.revisions[0].project.is_default());
    fill(&mut read, &reader(&on_disk), &join);
    assert_eq!(read.revisions[0].pages, prj.revisions[0].pages);
    assert!(*read.revisions[0].project.0 == *prj.revisions[0].project.0);
    assert!(!read.revisions[0].project_snapshot.is_empty() && read.revisions[0].snapshot.is_empty());
}

#[test]
fn a_revision_names_a_snapshot_of_its_pages_beside_the_project_when_they_differ() {
    let mut prj = released(demo_project());
    let page = Page::new(prj.new_id(), "99", "added later", crate::model::PageKind::Schematic);
    prj.pages.push(page.clone());
    crate::revision::start_next(&mut prj, &[page.id], "2026-12-19", "ann").unwrap();
    assert_eq!(prj.revisions[0].pages.0.len(), prj.revisions[0].project.0.pages.len() + 1);
    let mut files = super::super::split(&prj).unwrap();
    let taken = fold(&prj, &mut files, &Files::new, &|_| false).unwrap();
    let records: Vec<serde_json::Value> = serde_json::from_slice(&files[REVISIONS]).unwrap();
    assert!(records[0].get("snapshot").is_some() && records[0].get("project_snapshot").is_some(), "{records:?}");
    let mut on_disk = files.clone();
    on_disk.extend(taken);
    let mut read = join(&files).unwrap();
    fill(&mut read, &reader(&on_disk), &join);
    assert_eq!(read.revisions[0].pages, prj.revisions[0].pages);
    assert!(*read.revisions[0].project.0 == *prj.revisions[0].project.0);
}

/// #1178: the baselines of a folder of layout 17 (a record naming the snapshot of its project) and
/// of layout 18 (the records of a release and its baseline naming one snapshot of the whole
/// project, or in its first form the baseline without project nor snapshot) become the projects
/// of their revisions and checkpoints; a save writes no baseline.
#[test]
fn the_baselines_of_older_folders_become_revisions() {
    let prj = released(demo_project());
    let whole = prj.revisions[0].project.clone();
    let mut old = prj.clone();
    old.revisions[0].project = Stored::default();
    let (id, kept) = take(&super::super::split(&whole.0).unwrap()).unwrap();
    let record = |name: &str, description: &str, revision: &str, snapshot: &str| serde_json::to_vec(&serde_json::json!({ "name": name, "date": "2026-12-18", "author": "ann", "description": description, "revision": revision, "snapshot": snapshot })).unwrap();
    let baseline = |name: &str| super::super::list_path("data/baselines", &super::super::file_stem(name), true);
    for layout in ["17", "18 first form", "18"] {
        let mut files = super::super::split(&old).unwrap();
        let mut on_disk = fold(&old, &mut files, &Files::new, &|_| false).unwrap();
        on_disk.extend(kept.clone());
        if layout == "17" {
            // Linked to its revision by the date, author and description it shares with it.
            files.insert(baseline("Revision A"), record("Revision A", "First release", "", &id));
        } else {
            let mut records: Vec<serde_json::Value> = serde_json::from_slice(&files[REVISIONS]).unwrap();
            records[0]["snapshot"] = id.clone().into();
            files.insert(REVISIONS.into(), serde_json::to_vec(&records).unwrap());
            let named = if layout == "18" { id.as_str() } else { "" };
            files.insert(baseline("Revision A"), record("Revision A", "First release", "A", named));
        }
        files.insert(baseline("A"), record("A", "By hand", "", &id));
        on_disk.extend(files.clone());
        let mut read = join(&files).unwrap();
        fill(&mut read, &reader(&on_disk), &join);
        assert!(read.baselines.is_empty(), "{layout}");
        let names: Vec<(&str, crate::model::revision::State)> = read.revisions.iter().map(|r| (r.name.as_str(), r.state)).collect();
        assert_eq!(names, [("A", crate::model::revision::State::Released), ("A (2)", crate::model::revision::State::Checkpoint)], "{layout}");
        for r in &read.revisions {
            assert!(*r.project.0 == *whole.0 && r.pages == prj.revisions[0].pages, "{layout}: {}", r.name);
        }
        // The pages of the release are those of its project, read with their rows: no snapshot of their own.
        assert!(layout == "17" || read.revisions[0].snapshot.is_empty(), "{layout}");
        let mut saved = super::super::split(&read).unwrap();
        fold(&read, &mut saved, &Files::new, &|name| on_disk.contains_key(name)).unwrap();
        assert!(!saved.keys().any(|name| name.starts_with("data/baselines")), "{layout}");
    }
}

#[test]
fn the_files_beside_the_project_go_into_a_snapshot_taken() {
    let prj = released(demo_project());
    let mut files = super::super::split(&prj).unwrap();
    let model = Files::from([("models/motor.step".to_string(), b"ISO-10303-21;".to_vec())]);
    // Another project: none of its snapshots is known.
    let mut other = prj.clone();
    other.revisions[0].pages = Snapshot(Arc::new(other.revisions[0].pages.0.as_ref().clone()));
    other.revisions[0].project = Stored(Arc::new((*other.revisions[0].project.0).clone()));
    let taken = fold(&other, &mut files, &|| model.clone(), &|_| false).unwrap();
    assert!(taken.keys().any(|name| name.starts_with("revisions/files/") && name.ends_with(".step")));
    let id = String::from_utf8(files[REVISIONS].clone()).unwrap().split("\"project_snapshot\": \"").nth(1).unwrap().split('"').next().unwrap().to_string();
    assert!(super::files(&id, &reader(&taken)).unwrap().contains_key("models/motor.step"));
}

#[test]
fn the_merge_driver_keeps_the_records_that_name_snapshots() {
    let prj = released(demo_project());
    let mut base = super::super::split(&prj).unwrap();
    fold(&prj, &mut base, &Files::new, &|_| false).unwrap();
    // Ours changed another file; theirs released B.
    let mut theirs_prj = prj.clone();
    theirs_prj.pages[0].name.push_str(" (theirs)");
    crate::revision::create(&mut theirs_prj, "B", "2026-12-19", "bob", "Second release", false);
    let mut theirs = super::super::split(&theirs_prj).unwrap();
    fold(&theirs_prj, &mut theirs, &Files::new, &|_| false).unwrap();
    let merged = super::super::merge::merge_file(REVISIONS, &base[REVISIONS], &base[REVISIONS], &theirs[REVISIONS]).unwrap();
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    let records: Vec<crate::model::revision::Revision> = serde_json::from_slice(&merged.content).unwrap();
    assert_eq!(records.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["A", "B"]);
    assert!(records.iter().all(|r| !r.project_snapshot.is_empty() && r.pages.0.is_empty() && r.project.is_default()));
    // Written in the form of a folder: the records hold no pages and no project.
    assert_eq!(merged.content, theirs[REVISIONS]);
    for (name, content) in theirs.iter().filter(|(name, _)| *name == REVISIONS) {
        assert_eq!(&super::super::merge::canonical_file(name, content).unwrap().content, content, "{name}");
    }
}
