use super::*;
use crate::model::forms::{Form, FormItem, Picture};
use crate::model::{Cable, ImageItem, PageKind, Shape, TextItem};
use crate::sample::{demo_project, EXAMPLES};

fn text(files: &Files, path: &str) -> String {
    String::from_utf8(files[path].clone()).unwrap()
}

/// A JSON file as layouts 1 and 2 wrote it: one line.
fn line<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    Ok(format!("{}\n", serde_json::to_string(value).map_err(unwritable)?).into_bytes())
}

/// The demo with a document page, an image, pictures and a checkpoint of all of it.
fn project_with_files() -> Project {
    let mut prj = demo_project();
    let id = prj.new_id();
    let mut doc = Page::new(id, "8", "Data sheet", PageKind::Document);
    *doc.graphics_mut().document_mut() = Some(Document::new("sheet.pdf", b"%PDF-1.4 test"));
    prj.pages.push(doc);
    let id = prj.new_id();
    prj.pages[0].graphics_mut().images_mut().push(ImageItem { id, file: Document::new("photo.PNG", b"png bytes"), ..Default::default() });
    let picture = Picture { file: Document::new("logo.png", b"logo bytes"), px: [4, 2] };
    prj.info.logo = Some(picture.clone());
    let item = FormItem::Image { a: Default::default(), b: Default::default(), picture: Some(picture), show: Default::default() };
    prj.forms.title_blocks.push(Form { items: vec![item], ..Default::default() });
    crate::revision::add_checkpoint(&mut prj, "As built", "", "", "").unwrap();
    prj
}

#[test]
fn sample_projects_round_trip() {
    let projects = [demo_project(), project_with_files()].into_iter().chain(EXAMPLES.iter().map(|e| (e.build)()));
    for prj in projects {
        let files = split(&prj).unwrap();
        let (back, conv) = join(&files).unwrap();
        assert!(back == prj, "{}", prj.info.name);
        assert!(!conv.converted());
        // The same project as its project file.
        assert!(back == Project::from_json(&prj.to_json()).unwrap(), "{}", prj.info.name);
        // The files depend only on the content.
        assert!(split(&back).unwrap() == files, "{}", prj.info.name);
    }
}

#[test]
fn pages_and_records_are_canonical_files() {
    let prj = demo_project();
    let files = split(&prj).unwrap();
    for pg in &prj.pages {
        let page: Page = serde_json::from_slice(&files[&format!("pages/{}.json", pg.id)]).unwrap();
        assert!(graphics::engineering_eq(&page, pg) && !page.has_graphics(), "{}", pg.id);
        assert_eq!(files.contains_key(&graphics::path(pg.id)), pg.has_graphics());
    }
    let index: serde_json::Value = serde_json::from_slice(&files[INDEX]).unwrap();
    assert_eq!(index["layout"], LAYOUT);
    assert_eq!(index["pages"].as_array().unwrap().len(), prj.pages.len());
    assert_eq!(index["project"]["format"], prj.file_format());
    assert_eq!(index["project"]["info"]["name"], prj.info.name.as_str());
    for field in ["pages", "devices", "parts", "layout", "next_id", "clients"] {
        assert!(index["project"].get(field).is_none(), "{field}");
    }
    // The client table is a file per number. The id counter of client 0 is a file; a
    // working copy keeps that of its client outside the files (`crate::working_copy`).
    assert_eq!(text(&files, "data/next_id.json"), format!("{}\n", prj.next_id));
    assert_eq!(text(&files, "data/clients/0.json"), "{\n  \"name\": \"local\",\n  \"number\": 0\n}\n");
    let copy = Project { client: 5, ..prj.clone() };
    assert!(!split(&copy).unwrap().keys().any(|f| f.contains("next_id")));
    assert!(files.contains_key("data/layout.json"));

    // One file per device and part, a part in the folder of its prefix; the order of the parts is a file of its own.
    assert_eq!(records(&files, "data/devices").count(), prj.devices.len());
    let tag = prj.devices.keys().next().unwrap();
    let device = text(&files, &record_path("data/devices", &file_stem(tag), true));
    assert!(device.starts_with(&format!("{{\n  {}: {{\n    \"", serde_json::to_string(tag).unwrap())), "{device}");
    assert_eq!(records(&files, "data/parts").count(), prj.parts.len());
    let order: Vec<String> = serde_json::from_slice(&files["data/parts/order.json"]).unwrap();
    assert_eq!(order, prj.parts.iter().map(|p| part_file::stem(&p.number)).collect::<Vec<_>>());

    // Every file as the canonical writer writes it.
    for (path, content) in files.iter().filter(|(path, _)| !path.starts_with(EMBEDDED)) {
        let node: canonical::Node = serde_json::from_slice(content).unwrap();
        assert!(canonical::written(&node) == *content, "{path}");
    }
}

#[test]
fn records_are_spread_over_folders() {
    // By the first digit of the hash in the name, or the last hex digit of an id.
    let stem = file_stem("-K1");
    let digit = stem.rsplit_once('~').unwrap().1.chars().next().unwrap();
    assert_eq!(record_path("data/devices", &stem, true), format!("data/devices/{digit}/{stem}.json"));
    assert_eq!(record_path("data/cables", "31", true), "data/cables/f/31.json");
    assert_eq!(record_path("pages", "31", false), "pages/31.json");
    let mut prj = demo_project();
    for i in 0..400 {
        prj.devices.insert(format!("-K{i}"), Default::default());
    }
    prj.sync_device_ids();
    let files = split(&prj).unwrap();
    let folders: BTreeSet<&str> = files.keys().filter_map(|p| p.strip_prefix("data/devices/")).filter_map(|p| p.split_once('/')).map(|(folder, _)| folder).collect();
    assert_eq!(folders.len(), 16);
    assert_eq!(records(&files, "data/devices").count(), prj.devices.len());
    assert!(join(&files).unwrap().0 == prj);
    // The pages stay in one folder.
    assert!(files.keys().filter(|p| p.starts_with("pages/")).all(|p| p.matches('/').count() == 1));
}

#[test]
fn only_what_changed_since_the_last_project_is_split() {
    let last = project_with_files();
    assert_eq!(same_fields(&last, &last), RULES.iter().map(|(field, _)| *field).collect::<Vec<_>>());
    let whole = split(&last).unwrap();
    // Nothing changed: the index alone (it is small and always written), with the
    // logo it holds.
    let (files, kept) = split_since(&last, Some(&last)).unwrap();
    assert_eq!(files.keys().filter(|name| !name.starts_with("files/")).collect::<Vec<_>>(), [INDEX]);
    assert_eq!(files.len(), 2);
    assert_eq!(files[INDEX], whole[INDEX]);
    assert!(whole.keys().all(|name| name == INDEX || kept.covers(name)), "{:?}", whole.keys().filter(|n| !kept.covers(n)).collect::<Vec<_>>());
    assert!(!kept.covers("data/devices.txt") && !kept.covers("data/devicesx/a.json") && !kept.covers("pages/0.json"));

    // A page, a device and the logo changed: their files, as a whole split has them.
    let mut prj = last.clone();
    prj.pages[1].description = "Changed".into();
    let tag = prj.devices.keys().next().unwrap().clone();
    prj.devices.get_mut(&tag).unwrap().description = "Changed".into();
    prj.info.logo = Some(Picture { file: Document::new("new.png", b"new logo"), px: [1, 1] });
    let whole = split(&prj).unwrap();
    let (files, kept) = split_since(&prj, Some(&last)).unwrap();
    let page = format!("pages/{}.json", prj.pages[1].id);
    assert!(files.contains_key(&page) && !kept.covers(&page));
    assert!(kept.covers(&format!("pages/{}.json", prj.pages[0].id)) && kept.covers("data/parts/order.json") && kept.covers("data/layout.json"));
    assert_eq!(files.keys().filter(|name| name.starts_with("data/devices/")).count(), prj.devices.len());
    // The new embedded file is there; those of what was left out are not looked at.
    assert_eq!(files.keys().filter(|name| name.starts_with("files/")).count(), 1);
    assert!(kept.covers("files/any"));
    for (name, content) in &files {
        assert!(whole.get(name) == Some(content), "{name}");
    }
    assert!(whole.keys().all(|name| files.contains_key(name) || kept.covers(name)));
    // Without a project before, nothing is left out.
    assert_eq!(split_since(&prj, None).unwrap(), (whole, Kept::default()));
}

#[test]
fn embedded_files_are_stored_apart_wherever_the_project_holds_them() {
    // Also in a revision and in a page template, which no list of places names.
    let mut prj = demo_project();
    let mut page = Page::new(999, "T", "Template", PageKind::Document);
    *page.graphics_mut().document_mut() = Some(Document::new("template.pdf", b"template bytes"));
    prj.revisions.push(crate::model::revision::Revision { pages: crate::model::revision::Snapshot(vec![page].into()), ..Default::default() });
    let files = split(&prj).unwrap();
    let embedded: Vec<&String> = files.keys().filter(|p| p.starts_with("files/")).collect();
    assert_eq!(embedded.len(), 1);
    assert!(!text(&files, "data/revisions.json").contains(&base64_encode(b"template bytes")));
    let (back, _) = join(&files).unwrap();
    assert!(back == prj);
    assert_eq!(back.revisions[0].pages.0[0].graphics().document().unwrap().bytes().unwrap(), b"template bytes");
    // A project file holds the content, as before.
    assert!(prj.to_json().contains(&base64_encode(b"template bytes")));
    assert!(Project::from_json(&prj.to_json()).unwrap() == prj);
}

#[test]
fn file_names_are_safe_and_distinct() {
    let stem = file_stem("=A1+S1-K1:2/3");
    assert!(stem.starts_with("=A1+S1-K1_2_3~"), "{stem}");
    assert!(stem.chars().all(|c| c.is_ascii_alphanumeric() || "-_+=.~".contains(c)));
    // Names that differ only in case or in replaced characters stay apart.
    assert_ne!(file_stem("-K1").to_lowercase(), file_stem("-k1").to_lowercase());
    assert_ne!(file_stem("A/1"), file_stem("A:1"));
    assert_ne!(file_stem("CON"), "CON");
    assert!(file_stem(&"x".repeat(300)).len() < 64);
    assert_eq!(file_stem("Ä"), file_stem("Ä"));
}

#[test]
fn embedded_files_are_plain_files_stored_once() {
    let prj = project_with_files();
    let files = split(&prj).unwrap();
    let embedded: Vec<(&str, &[u8])> = files.iter().filter(|(p, _)| p.starts_with("files/")).map(|(p, b)| (p.as_str(), b.as_slice())).collect();
    // The logo of the project and of the title block and all files of the baseline
    // are the same files.
    assert_eq!(embedded.len(), 3, "{embedded:?}");
    let pdf = embedded.iter().find(|(p, _)| p.ends_with(".pdf")).unwrap();
    assert_eq!(pdf.1, b"%PDF-1.4 test");
    assert_eq!(pdf.0, format!("files/{}.pdf", sha256(b"%PDF-1.4 test")));
    assert!(embedded.iter().any(|(p, b)| p.ends_with(".png") && *b == b"png bytes"));
    for data in [base64_encode(b"%PDF-1.4 test"), base64_encode(b"png bytes"), base64_encode(b"logo bytes")] {
        assert!(files.iter().all(|(_, content)| !String::from_utf8_lossy(content).contains(&data)));
    }
    assert!(text(&files, &graphics::path(prj.pages.last().unwrap().id)).contains(&format!("\"data\": \"file:{}\"", pdf.0)));

    let (back, _) = join(&files).unwrap();
    assert_eq!(back.pages.last().unwrap().graphics().document().unwrap().bytes().unwrap(), b"%PDF-1.4 test");
    assert_eq!(back.revisions[0].project.0.info.logo.as_ref().unwrap().file.bytes().unwrap(), b"logo bytes");

    let mut broken = files.clone();
    broken.remove(pdf.0);
    assert!(join(&broken).unwrap_err().contains(pdf.0));
}

#[test]
fn damaged_documents_stay_in_the_page() {
    let mut prj = demo_project();
    *prj.pages[0].graphics_mut().document_mut() = Some(Document { name: "broken.pdf".into(), data: String::from("not base64 !").into() });
    let files = split(&prj).unwrap();
    assert!(!files.keys().any(|p| p.starts_with("files/")));
    assert!(join(&files).unwrap().0 == prj);
}

#[test]
fn records_without_unique_keys_stay_in_one_file() {
    let mut prj = demo_project();
    let part = prj.parts[0].clone();
    prj.parts.push(part);
    let id = prj.pages[0].id;
    prj.pages[1].id = id;
    let files = split(&prj).unwrap();
    assert!(files.contains_key("data/parts.json"));
    assert!(!files.keys().any(|p| p.starts_with("data/parts/") || p.starts_with("pages/")));
    assert!(join(&files).unwrap().0 == prj);
}

#[test]
fn empty_data_has_no_files() {
    let mut prj = demo_project();
    prj.devices.clear();
    prj.parts.clear();
    prj.cables.clear();
    let files = split(&prj).unwrap();
    assert!(!files.keys().any(|p| p.starts_with("data/devices") || p.starts_with("data/parts") || p.starts_with("data/cables")), "{:?}", files.keys());
    assert!(join(&files).unwrap().0 == prj);
}

/// The demo without its definition points: those placed for wire numbers need the newest format.
fn without_points() -> Project {
    let mut prj = demo_project();
    prj.pages.iter_mut().for_each(|pg| pg.conn_defs.clear());
    prj.format = prj.file_format();
    prj
}

/// The demo with a plot frame of its own copied into IEC, IEC in front of General and a pin.
fn with_standards() -> Project {
    let mut prj = without_points();
    let frame = crate::frame::PlotFrame { name: "Client".into(), ..Default::default() };
    prj.forms.frames.push(frame.clone());
    prj.standards.libraries.entry("iec".into()).or_default().plot_frame.push(frame);
    prj.standards.order = vec!["iec".into()];
    prj.standards.pins.entry("plot_frame".into()).or_default().insert("Client".into(), "general".into());
    prj.format = prj.file_format();
    prj
}

#[test]
fn the_standards_of_a_project_are_kept_in_the_index() {
    // Nothing while General is alone (an older project: the same files as before, in the
    // format older builds read).
    let plain = split(&without_points()).unwrap();
    assert!(!plain.values().any(|f| String::from_utf8_lossy(f).contains("\"standards\"")));
    assert!(text(&plain, INDEX).contains(&format!("\"format\": {},", crate::model::FORMAT)));
    let prj = with_standards();
    let files = split(&prj).unwrap();
    // In the index (no new layout), in the format older builds refuse: they would draw
    // General's items instead.
    assert!(text(&files, INDEX).contains("\"standards\"") && text(&files, INDEX).contains("\"iec\""));
    assert!(text(&files, INDEX).contains(&format!("\"format\": {},", crate::model::STANDARDS_FORMAT)));
    let (back, _) = join(&files).unwrap();
    assert!(back == prj);
    assert_eq!(back.resolve("plot_frame", "Client").unwrap().standard, "general");
}

#[test]
fn records_missing_in_the_order_are_appended() {
    let prj = demo_project();
    let mut files = split(&prj).unwrap();
    // As after a merge of two branches that each added a page and a part.
    let mut index: serde_json::Value = serde_json::from_slice(&files[INDEX]).unwrap();
    let last = index["pages"].as_array_mut().unwrap().pop().unwrap();
    files.insert(INDEX.into(), line(&index).unwrap());
    let mut order: Vec<String> = serde_json::from_slice(&files["data/parts/order.json"]).unwrap();
    let first = order.remove(0);
    files.insert("data/parts/order.json".into(), line(&order).unwrap());
    let (back, _) = join(&files).unwrap();
    assert_eq!(back.pages.len(), prj.pages.len());
    assert_eq!(back.pages.last().unwrap().id.to_string(), last.as_str().unwrap());
    assert_eq!(back.parts.len(), prj.parts.len());
    assert_eq!(part_file::stem(&back.parts.last().unwrap().number), first);
}

#[test]
fn broken_folders_are_refused() {
    let files = split(&demo_project()).unwrap();
    assert!(join(&Files::new()).unwrap_err().contains(INDEX));

    let mut missing = files.clone();
    let page = missing.keys().find(|p| p.starts_with("pages/")).unwrap().clone();
    missing.remove(&page);
    assert!(join(&missing).unwrap_err().contains(&page));

    let mut invalid = files.clone();
    invalid.insert(page.clone(), b"{".to_vec());
    assert!(join(&invalid).unwrap_err().contains(&page));

    let mut newer = files.clone();
    newer.insert(INDEX.into(), line(&serde_json::json!({ "layout": LAYOUT + 1 })).unwrap());
    assert!(join(&newer).unwrap_err().contains(&(LAYOUT + 1).to_string()));
}

#[test]
fn files_merged_as_text_are_named() {
    let mut files = split(&demo_project()).unwrap();
    let page = files.keys().find(|p| p.starts_with("pages/")).unwrap().clone();
    let content = String::from_utf8(files[&page].clone()).unwrap();
    files.insert(page.clone(), format!("<<<<<<< HEAD\n{content}=======\n{content}>>>>>>> theirs\n").into_bytes());
    let err = join(&files).unwrap_err();
    assert!(err.contains(&page) && err.contains("merge conflict"), "{err}");
    // Other broken files are reported as before.
    files.insert(page.clone(), b"{ <<<<<<< nope".to_vec());
    assert!(join(&files).unwrap_err().starts_with("Not a valid project file"));
}

#[test]
fn the_rules_belong_to_the_layout() {
    // Changing the rules changes which files a field has: a version without the
    // rule would read the project without the field and remove its files. Raise
    // LAYOUT with every change of RULES, and add the rules of the new layout here.
    let rules: Vec<String> = RULES.iter().map(|(field, rule)| format!("{field}:{rule:?}")).collect();
    let layouts = [
        (
            1,
            "baselines:List(\"name\") cables:List(\"id\") configuration:Whole devices:Map electrical:Whole field:Whole forms:Whole harnesses:List(\"id\") import_sources:Map languages:Whole layout:Whole \
             mounting_marks:Whole next_id:Whole page_templates:Whole parts:List(\"number\") pct_loops:Whole plc:Whole plc_cards:Map plugs:Map preplanning:Whole property_db:Whole report_blocks:Whole review:Whole \
             revisions:Whole strips:Map structures:Whole symbols:List(\"key\") wiring_marks:Whole",
        ),
        (
            2,
            "baselines:List(\"name\") cables:List(\"id\") clients:Numbered(\"number\") configuration:Whole devices:Map electrical:Whole field:Whole forms:Whole harnesses:List(\"id\") import_sources:Map \
             languages:Whole layout:Whole mounting_marks:Whole next_id:Whole page_templates:Whole parts:List(\"number\") pct_loops:Whole plc:Whole plc_cards:Map plugs:Map preplanning:Whole property_db:Whole \
             report_blocks:Whole review:Whole revisions:Whole strips:Map structures:Whole symbols:List(\"key\") wiring_marks:Whole",
        ),
        // The rules of 2; the files written by `canonical`.
        (
            3,
            "baselines:List(\"name\") cables:List(\"id\") clients:Numbered(\"number\") configuration:Whole devices:Map electrical:Whole field:Whole forms:Whole harnesses:List(\"id\") import_sources:Map \
             languages:Whole layout:Whole mounting_marks:Whole next_id:Whole page_templates:Whole parts:List(\"number\") pct_loops:Whole plc:Whole plc_cards:Map plugs:Map preplanning:Whole property_db:Whole \
             report_blocks:Whole review:Whole revisions:Whole strips:Map structures:Whole symbols:List(\"key\") wiring_marks:Whole",
        ),
        // The rules of 3; the graphics of a page in a file of its own.
        (
            4,
            "baselines:List(\"name\") cables:List(\"id\") clients:Numbered(\"number\") configuration:Whole devices:Map electrical:Whole field:Whole forms:Whole harnesses:List(\"id\") import_sources:Map \
             languages:Whole layout:Whole mounting_marks:Whole next_id:Whole page_templates:Whole parts:List(\"number\") pct_loops:Whole plc:Whole plc_cards:Map plugs:Map preplanning:Whole property_db:Whole \
             report_blocks:Whole review:Whole revisions:Whole strips:Map structures:Whole symbols:List(\"key\") wiring_marks:Whole",
        ),
        // Cables and harnesses in group files by id.
        (
            5,
            "baselines:List(\"name\") cables:Group clients:Numbered(\"number\") configuration:Whole devices:Map electrical:Whole field:Whole forms:Whole harnesses:Group import_sources:Map \
             languages:Whole layout:Whole mounting_marks:Whole next_id:Whole page_templates:Whole parts:List(\"number\") pct_loops:Whole plc:Whole plc_cards:Map plugs:Map preplanning:Whole property_db:Whole \
             report_blocks:Whole review:Whole revisions:Whole strips:Map structures:Whole symbols:List(\"key\") wiring_marks:Whole",
        ),
        // One file per part, named by its number.
        (
            6,
            "baselines:List(\"name\") cables:Group clients:Numbered(\"number\") configuration:Whole devices:Map electrical:Whole field:Whole forms:Whole harnesses:Group import_sources:Map \
             languages:Whole layout:Whole mounting_marks:Whole next_id:Whole page_templates:Whole parts:Part pct_loops:Whole plc:Whole plc_cards:Map plugs:Map preplanning:Whole property_db:Whole \
             report_blocks:Whole review:Whole revisions:Whole strips:Map structures:Whole symbols:List(\"key\") wiring_marks:Whole",
        ),
    ];
    let (layout, expected) = layouts.last().unwrap();
    assert_eq!(*layout, LAYOUT, "the rules of layout {LAYOUT} are not listed");
    assert_eq!(rules.join(" "), expected.split_whitespace().collect::<Vec<_>>().join(" "), "RULES changed: raise LAYOUT");
    // The names sort as the files do.
    assert!(RULES.windows(2).all(|w| w[0].0 < w[1].0));
}

#[test]
fn an_index_names_its_layout() {
    let mut files = split(&demo_project()).unwrap();
    let mut index: serde_json::Value = serde_json::from_slice(&files[INDEX]).unwrap();
    index.as_object_mut().unwrap().remove("layout");
    files.insert(INDEX.into(), line(&index).unwrap());
    let err = join(&files).unwrap_err();
    assert!(err.contains("no file layout"), "{err}");
    index["layout"] = 0.into();
    files.insert(INDEX.into(), line(&index).unwrap());
    assert!(join(&files).is_err());
}

#[test]
fn only_a_project_is_split() {
    // Anything the capture does not take is an error, never an empty project.
    assert!("text".serialize(Capture { skip: &|_| false }).is_err());
    assert!(vec![1].serialize(Capture { skip: &|_| false }).is_err());
    // A map is the project with fields it does not know (`flatten`): its keys must be text.
    assert!(BTreeMap::from([(1, 1)]).serialize(Capture { skip: &|_| false }).is_err());
    assert_eq!(BTreeMap::from([("a", 1), ("b", 2)]).serialize(Capture { skip: &|k| k == "b" }).unwrap().keys().collect::<Vec<_>>(), ["a"]);
    assert!(demo_project().serialize(Capture { skip: &|_| false }).is_ok());
}

#[test]
fn changes_of_files_are_taken_over_into_a_project() {
    let base = project_with_files();
    // They: a page changed, a page added, a page removed, a device changed, the name.
    let mut theirs = base.clone();
    theirs.pages[2].description = "Theirs".into();
    let new = theirs.new_id();
    theirs.pages.insert(1, Page::new(new, "T", "Theirs new", PageKind::Schematic));
    let removed = theirs.pages.remove(5);
    let tag = theirs.devices.keys().next().unwrap().clone();
    theirs.devices.get_mut(&tag).unwrap().description = "Theirs".into();
    theirs.info.name = "Theirs".into();
    // We: another page and the parts.
    let mut ours = base.clone();
    ours.pages[0].description = "Ours".into();
    ours.parts.pop();
    let (b, t) = (split(&base).unwrap(), split(&theirs).unwrap());
    let names: BTreeSet<String> = b.keys().chain(t.keys()).filter(|name| b.get(*name) != t.get(*name)).cloned().collect();
    assert!(names.contains(INDEX) && names.contains(&format!("pages/{new}.json")) && names.contains(&format!("pages/{}.json", removed.id)));

    let merged = take_over(&ours, &theirs, &names);
    assert_eq!(merged.info.name, "Theirs");
    assert_eq!(merged.pages.iter().map(|p| p.id).collect::<Vec<_>>(), theirs.pages.iter().map(|p| p.id).collect::<Vec<_>>());
    assert_eq!((merged.pages[0].description.as_str(), merged.pages[3].description.as_str()), ("Ours", "Theirs"));
    assert_eq!(merged.devices[&tag].description, "Theirs");
    assert_eq!(merged.parts, ours.parts);
    // It is the project of the files of both.
    let mut files = split(&ours).unwrap();
    for name in &names {
        match t.get(name) {
            Some(content) => files.insert(name.clone(), content.clone()),
            None => files.remove(name),
        };
    }
    assert!(join(&files).unwrap().0 == merged);
    // Nothing of theirs: the project as it is; all of theirs: their project.
    assert!(take_over(&ours, &theirs, &BTreeSet::new()) == ours);
    let all: BTreeSet<String> = b.keys().chain(t.keys()).cloned().collect();
    assert!(take_over(&ours, &theirs, &all) == theirs);
    // Without their index (merged by hand): their new page comes last, the removed one goes.
    let mut partly = names.clone();
    partly.remove(INDEX);
    let merged = take_over(&ours, &theirs, &partly);
    assert_eq!(merged.info.name, base.info.name);
    assert_eq!(merged.pages.last().unwrap().id, new);
    assert!(!merged.pages.iter().any(|p| p.id == removed.id));
}

#[test]
fn older_project_formats_are_converted() {
    let mut files = split(&demo_project()).unwrap();
    let mut index: serde_json::Value = serde_json::from_slice(&files[INDEX]).unwrap();
    index["project"]["format"] = 1.into();
    files.insert(INDEX.into(), line(&index).unwrap());
    let (prj, conv) = join(&files).unwrap();
    assert_eq!((conv.from, prj.format), (1.into(), demo_project().file_format()));
    assert!(conv.converted());
}

#[test]
fn a_folder_of_layout_1_is_read_with_its_counter_and_client_table() {
    let mut prj = demo_project();
    prj.clients.add(crate::objectid::Client { number: 7, name: "laptop".into(), computer: String::new() });
    prj.clients.add(crate::objectid::Client { number: 12, name: String::new(), computer: "c0ffee".into() });
    let mut files = split(&prj).unwrap();
    // Layout 1: the client table in the index, the counter in a file of its own.
    let mut index: serde_json::Value = serde_json::from_slice(&files[INDEX]).unwrap();
    index["layout"] = 1.into();
    index["project"]["clients"] = serde_json::to_value(&prj.clients).unwrap();
    files.insert(INDEX.into(), line(&index).unwrap());
    files.retain(|name, _| !name.starts_with("data/clients/"));
    files.insert("data/next_id.json".into(), b"500\n".to_vec());
    let (read, _) = join(&files).unwrap();
    assert_eq!(read.clients, prj.clients);
    assert_eq!(read.next_id, 500, "client 0 goes on from the counter it had");
    // Written again: a file per client, sorted by number when read; client 0 keeps its counter.
    let again = split(&read).unwrap();
    assert!(again.contains_key("data/clients/7.json") && again.contains_key("data/next_id.json"));
    assert_eq!(join(&again).unwrap().0.clients, prj.clients);
}

#[test]
fn files_taken_over_without_the_client_file_keep_the_number_of_the_working_copy() {
    let mut prj = demo_project();
    prj.work_as(&crate::working_copy::Computer::new(|| 1), "p", 4);
    let own = format!("data/clients/{}.json", prj.client);
    // Another program removed the client file (a checkout of a branch without it).
    let disk = demo_project();
    let out = take_over(&prj, &disk, &[own.clone()].into());
    assert_eq!(out.client, prj.client);
    assert_eq!(out.clients.get(prj.client), prj.clients.get(prj.client));
    assert!(split(&out).unwrap().contains_key(&own), "the next save writes it again");
}

#[test]
fn a_counter_of_client_0_raised_by_another_program_is_taken_over() {
    let ours = demo_project();
    let mut theirs = ours.clone();
    theirs.next_id += 1000;
    let names: BTreeSet<String> = ["data/next_id.json".to_string()].into();
    assert_eq!(take_over(&ours, &theirs, &names).next_id, theirs.next_id);
    // Not changed by them: ours stays.
    assert_eq!(take_over(&ours, &theirs, &BTreeSet::new()).next_id, ours.next_id);
}

/// A project with one default object of each kind written to the split files: a page
/// with one of every list of a page, a device, a strip, a plug, a PLC card, a cable, a
/// harness and a baseline of all of it.
fn default_objects() -> Project {
    use crate::model::*;
    let mut prj = Project::default();
    let mut pg = Page::default();
    pg.id = prj.new_id();
    pg.symbols.push(SymbolInst { id: prj.new_id(), ..Default::default() });
    pg.wires.push(Wire { id: prj.new_id(), ..Default::default() });
    pg.texts.push(TextItem { id: prj.new_id(), ..Default::default() });
    pg.graphics_mut().shapes_mut().push(Shape { id: prj.new_id(), ..Default::default() });
    pg.graphics_mut().dimensions_mut().push(Dimension { id: prj.new_id(), ..Default::default() });
    pg.graphics_mut().images_mut().push(ImageItem { id: prj.new_id(), ..Default::default() });
    pg.conn_defs.push(ConnDef { id: prj.new_id(), ..Default::default() });
    pg.cable_defs.push(CableDef { id: prj.new_id(), ..Default::default() });
    pg.junctions.push(Junction { id: prj.new_id(), ..Default::default() });
    pg.macro_boxes.push(macro_box::MacroBox { id: prj.new_id(), ..Default::default() });
    pg.structure_boxes.push(structure::StructureBox { id: prj.new_id(), ..Default::default() });
    pg.moved_lines.push(MovedLine { wire: pg.wires[0].id, ..Default::default() });
    prj.pages.push(pg);
    prj.devices.insert("-K1".into(), Default::default());
    prj.strips.insert("-X1".into(), Default::default());
    prj.plugs.insert("-XS1".into(), Default::default());
    prj.plc_cards.insert("-A1".into(), Default::default());
    let id = prj.new_id();
    prj.cables.push(Cable { id, tag: "-W1".into(), ..Default::default() });
    let id = prj.new_id();
    prj.harnesses.push(harness::Harness { id, tag: "-WH1".into(), ..Default::default() });
    prj.sync_device_ids();
    crate::revision::add_checkpoint(&mut prj, "Default", "", "", "").unwrap();
    // A checkpoint is written in the newest format.
    prj.format = prj.file_format();
    prj
}

#[test]
fn default_objects_write_only_their_keys() {
    let prj = default_objects();
    let files = split(&prj).unwrap();
    let page = prj.pages.last().unwrap();
    let mut file: serde_json::Value = serde_json::from_slice(&files[&format!("pages/{}.json", page.id)]).unwrap();
    let drawn: serde_json::Value = serde_json::from_slice(&files[&graphics::path(page.id)]).unwrap();
    file.as_object_mut().unwrap().extend(drawn.as_object().unwrap().clone());
    let lists = ["symbols", "wires", "texts", "shapes", "dimensions", "images", "conn_defs", "cable_defs", "junctions", "macro_boxes", "structure_boxes", "moved_lines"];
    let keys: Vec<&String> = file.as_object().unwrap().keys().collect();
    let mut expected: Vec<&str> = ["id", "name"].into_iter().chain(lists).collect();
    expected.sort();
    assert_eq!(keys, expected);
    for list in lists {
        let objects = file[list].as_array().unwrap();
        let key = if list == "moved_lines" { "wire" } else { "id" };
        assert_eq!(objects.len(), 1, "{list}");
        assert_eq!(objects[0].as_object().unwrap().keys().collect::<Vec<_>>(), [key], "{list}: {}", objects[0]);
    }
    let symbol = page.symbols[0].id;
    assert!(text(&files, &format!("pages/{}.json", page.id)).contains(&format!("  \"symbols\": [\n    {{\n      \"id\": {symbol}\n    }}\n  ],\n")));
    for (folder, tag) in [("devices", "-K1"), ("strips", "-X1"), ("plugs", "-XS1"), ("plc_cards", "-A1")] {
        assert_eq!(text(&files, &record_path(&format!("data/{folder}"), &file_stem(tag), true)), format!("{{\n  \"{tag}\": {{}}\n}}\n"));
    }
    for (folder, id, tag) in [("cables", prj.cables[0].id, "-W1"), ("harnesses", prj.harnesses[0].id, "-WH1")] {
        let key = id_key(id);
        assert_eq!(text(&files, &group_path(&format!("data/{folder}"), id)), format!("{{\n  \"{key}\": {{\n    \"id\": {id},\n    \"tag\": \"{tag}\"\n  }}\n}}\n"));
    }
    // A checkpoint leaves them out too.
    let baseline = text(&files, "data/revisions.json");
    for default in ["\"mirror\"", "\"rot\"", "\"color\"", "\"cross_section\"", "\"variant\""] {
        assert!(!baseline.contains(default), "{default}: {baseline}");
    }
    // Every value left out is read back as it was.
    assert!(join(&files).unwrap().0 == prj);
    // The project file and the exchange form keep them.
    let page = &serde_json::from_str::<serde_json::Value>(&prj.to_json()).unwrap()["pages"][1];
    assert!(page["symbols"][0].get("rot").is_some() && page.get("description").is_some(), "{page}");
    assert!(serde_json::to_value(&prj.pages[1]).unwrap()["wires"][0].get("color").is_some());
}

#[test]
fn moving_one_symbol_is_a_one_line_diff() {
    let prj = demo_project();
    let before = split(&prj).unwrap();
    let mut moved = prj.clone();
    let pg = moved.pages.iter_mut().find(|pg| pg.symbols.len() > 1).unwrap();
    let name = format!("pages/{}.json", pg.id);
    pg.symbols[1].pos.x += 8.0;
    let after = split(&moved).unwrap();
    let changed: Vec<&String> = after.keys().filter(|path| before.get(*path) != after.get(*path)).collect();
    assert_eq!(changed, [&name]);
    let (old, new) = (text(&before, &name), text(&after, &name));
    assert_eq!(old.lines().count(), new.lines().count());
    let diff: Vec<(&str, &str)> = old.lines().zip(new.lines()).filter(|(a, b)| a != b).collect();
    assert_eq!(diff.len(), 1, "{diff:?}");
    assert!(diff[0].1.trim_start().starts_with("\"pos\": {\"x\": "), "{diff:?}");
}

#[test]
fn a_second_save_writes_the_same_bytes() {
    for prj in [demo_project(), project_with_files(), default_objects()] {
        let files = split(&prj).unwrap();
        let (read, _) = join(&files).unwrap();
        assert!(split(&read).unwrap() == files, "{}", prj.info.name);
        // The files as written by the merge driver of an unchanged file.
        for (path, content) in files.iter().filter(|(path, _)| !path.starts_with(EMBEDDED)) {
            assert_eq!(merge::merge_file(path, content, content, content).unwrap().content, *content, "{path}");
        }
    }
}

#[test]
fn one_line_files_of_layout_2_are_read_and_written_again_canonically() {
    // Layout 2 wrote every file on one line, the whole numbers of floats with `.0`.
    let prj = project_with_files();
    let files = split(&prj).unwrap();
    let old = layout_2_files(&prj);
    // The values at their default spelled out, as layout 2 wrote them.
    let page = text(&old, &format!("pages/{}.json", prj.pages[1].id));
    assert!(!page.trim_end().contains('\n') && page.contains(".0,"), "{page}");
    assert!(page.contains("\"rot\":0") && page.contains("\"mirror\":false") && page.contains("\"label\":\"\""), "{page}");
    let (read, conv) = join(&old).unwrap();
    assert!(read == prj && !conv.converted());
    // Written again: the files of this layout.
    assert!(split(&read).unwrap() == files);
}

#[test]
fn an_index_of_an_older_version_is_not_current_one_of_a_newer_is_refused() {
    let files = split(&demo_project()).unwrap();
    let with = |layout: u32, format: crate::model::FileFormat| {
        let mut index: serde_json::Value = serde_json::from_slice(&files[INDEX]).unwrap();
        index["layout"] = layout.into();
        index["project"]["format"] = format.into();
        serde_json::to_vec(&index).unwrap()
    };
    let format = crate::model::FORMAT;
    assert_eq!(is_current(&files[INDEX]), Ok(true));
    assert_eq!(is_current(&with(LAYOUT - 1, format)), Ok(false));
    assert_eq!(is_current(&with(LAYOUT, format - 1)), Ok(false));
    assert!(is_current(&with(LAYOUT + 1, format)).unwrap_err().contains("newer version"));
    assert_eq!(is_current(&with(LAYOUT, crate::model::NEWEST_FORMAT)), Ok(true));
    assert!(is_current(&with(LAYOUT, crate::model::NEWEST_FORMAT + 1)).unwrap_err().contains("newer version"));
    assert!(is_current(b"[]").is_err());
}

/// The demo with a line drawn on its first page.
fn with_line() -> Project {
    let mut prj = demo_project();
    let id = prj.new_id();
    prj.pages[0].graphics_mut().shapes_mut().push(Shape { id, b: crate::geom::p(40.0, 0.0), ..Default::default() });
    prj
}

#[test]
fn an_edit_of_a_drawn_line_changes_only_the_graphics_file() {
    let prj = with_line();
    let before = split(&prj).unwrap();
    let mut edited = prj.clone();
    let id = edited.pages[0].id;
    edited.pages[0].graphics_mut().shapes_mut().last_mut().unwrap().b.x = 60.0;
    let after = split(&edited).unwrap();
    let changed: Vec<&String> = after.keys().filter(|path| before.get(*path) != after.get(*path)).collect();
    assert_eq!(changed, [&graphics::path(id)]);
    // Saved after the last save: the graphics file alone, the page file is left as it is.
    let (files, kept) = split_since(&edited, Some(&prj)).unwrap();
    assert_eq!(files.keys().filter(|path| path.starts_with("pages/")).collect::<Vec<_>>(), [&graphics::path(id)]);
    assert!(kept.covers(&format!("pages/{id}.json")));
    assert!(join(&after).unwrap().0 == edited);
    // A free text is read by the check of the translations: it is in the page file.
    let mut texts = prj.clone();
    texts.pages[0].texts.push(TextItem { id: 1 << 40, text: "Note".into(), ..Default::default() });
    let after = split(&texts).unwrap();
    let changed: Vec<&String> = after.keys().filter(|path| before.get(*path) != after.get(*path)).collect();
    assert_eq!(changed, [&format!("pages/{id}.json")]);
}

#[test]
fn a_page_without_drawn_content_has_no_graphics_file() {
    let mut prj = demo_project();
    let id = prj.new_id();
    prj.pages.push(Page::new(id, "9", "Nothing drawn", PageKind::Schematic));
    // A free text is engineering.
    prj.pages.last_mut().unwrap().texts.push(TextItem { id: 1 << 40, text: "Note".into(), ..Default::default() });
    let files = split(&prj).unwrap();
    assert!(files.contains_key(&format!("pages/{id}.json")) && !files.contains_key(&graphics::path(id)));
    // The demo's pages without anything drawn have none either.
    for pg in &prj.pages {
        assert_eq!(files.contains_key(&graphics::path(pg.id)), pg.has_graphics());
    }
}

#[test]
fn old_files_of_layout_3_are_converted_on_load() {
    // Layout 3 wrote each page whole in its page file.
    let prj = project_with_files();
    let old = layout_3_files(&prj);
    assert!(!old.keys().any(|path| path.ends_with(graphics::EXT)));
    let page = text(&old, &format!("pages/{}.json", prj.pages.last().unwrap().id));
    assert!(page.contains("\"document\": {"), "{page}");
    assert!(pages_stale(old.get(INDEX).map(Vec::as_slice), old.get("data/structures.json").map(Vec::as_slice), &prj));
    let (read, conv) = join(&old).unwrap();
    assert!(read == prj && !conv.converted());
    // Written again: the page files and graphics files of this layout.
    let files = split(&read).unwrap();
    assert!(files == split(&prj).unwrap());
    assert!(files.keys().any(|path| path.ends_with(graphics::EXT)));
    assert!(!pages_stale(files.get(INDEX).map(Vec::as_slice), files.get("data/structures.json").map(Vec::as_slice), &read));
}

#[test]
fn their_drawing_is_taken_over_with_our_engineering_of_the_page() {
    let base = with_line();
    let id = base.pages[0].id;
    let mut theirs = base.clone();
    theirs.pages[0].graphics_mut().shapes_mut().last_mut().unwrap().dashed = true;
    let mut ours = base.clone();
    ours.pages[0].description = "Ours".into();
    let (b, t) = (split(&base).unwrap(), split(&theirs).unwrap());
    let names: BTreeSet<String> = t.keys().filter(|name| b.get(*name) != t.get(*name)).cloned().collect();
    assert_eq!(names, BTreeSet::from([graphics::path(id)]));
    let merged = take_over(&ours, &theirs, &names);
    assert_eq!((merged.pages[0].description.as_str(), merged.pages[0].graphics().shapes().last().unwrap().dashed), ("Ours", true));
    // And the other way round.
    let names = BTreeSet::from([format!("pages/{id}.json")]);
    let merged = take_over(&theirs, &ours, &names);
    assert_eq!((merged.pages[0].description.as_str(), merged.pages[0].graphics().shapes().last().unwrap().dashed), ("Ours", true));
}

#[test]
fn a_graphics_file_stays_until_its_page_goes() {
    use crate::store::Changeset;
    let mut prj = demo_project();
    let id = prj.new_id();
    prj.pages.push(Page::new(id, "9", "Drawn", PageKind::Schematic));
    let mut drawn = prj.clone();
    let line = drawn.new_id();
    drawn.pages.last_mut().unwrap().graphics_mut().shapes_mut().push(Shape { id: line, ..Default::default() });
    let (page, path) = (format!("pages/{id}.json"), graphics::path(id));
    assert!(split(&drawn).unwrap().contains_key(&path));
    // The line erased: the file stays, empty; the page file is the same.
    for upgrade in [false, true] {
        let set = Changeset::between_as(Some(&drawn), &prj, upgrade).unwrap();
        assert_eq!(set.pages.get(&path), Some(&graphics::empty_file()), "{upgrade}");
        assert!(!set.removed.contains(&path) && (upgrade || !set.pages.contains_key(&page)), "{upgrade}");
    }
    let (files, _) = split_since(&prj, Some(&drawn)).unwrap();
    assert_eq!(files.get(&path), Some(&graphics::empty_file()));
    let mut on_disk = split(&drawn).unwrap();
    on_disk.extend(files);
    assert!(join(&on_disk).unwrap().0 == prj);
    // An empty file stays empty, also in a whole save over the files of before.
    assert_eq!(graphics::stay(on_disk.keys(), &split(&prj).unwrap()), Files::from([(path.clone(), graphics::empty_file())]));
    assert!(Changeset::between(Some(&prj), &prj).unwrap().pages.is_empty());
    // The page removed: both its files go.
    let mut gone = prj.clone();
    gone.pages.pop();
    let set = Changeset::between(Some(&prj), &gone).unwrap();
    assert!(set.removed.contains(&page) && set.removed.contains(&path), "{:?}", set.removed);
    assert!(graphics::stay(on_disk.keys(), &split(&gone).unwrap()).is_empty());
}

/// The demo with the cables `ids` (client 0 counters), each named `-W<counter>`.
fn with_cables(ids: &[u64]) -> Project {
    let mut prj = demo_project();
    prj.cables.clear();
    for &counter in ids {
        prj.cables.push(Cable { id: crate::objectid::make(0, counter), tag: format!("-W{counter}"), ..Default::default() });
    }
    prj
}

/// The file of `files` that holds the record `id` of the folder (none: in no file).
fn file_of(files: &Files, folder: &str, id: u64) -> Option<String> {
    let key = id_key(id);
    let records = |content: &Vec<u8>| serde_json::from_slice::<Group<Raw>>(content).map(|group| group.0.into_iter().map(|(key, _)| key).collect::<Vec<_>>()).unwrap_or_default();
    files.iter().filter(|(path, _)| path.starts_with(&format!("{folder}/")) && !path.ends_with("/order.json")).find(|(_, content)| records(content).contains(&key)).map(|(path, _)| path.clone())
}

#[test]
fn the_file_of_a_record_follows_from_its_id() {
    use crate::objectid::make;
    assert_eq!(id_key(make(3, 17)), "3.17");
    assert_eq!(parse_id_key("3.17"), Some(make(3, 17)));
    for wrong in ["17", "3.017", "3.", ".17", "a.b", "3.17.1", "70000.1"] {
        assert_eq!(parse_id_key(wrong), None, "{wrong}");
    }
    // Aligned ranges of 16 counters of the client of the id.
    assert_eq!(group_path("data/cables", make(0, 0)), "data/cables/0.0-15.json");
    assert_eq!(group_path("data/cables", make(0, 15)), "data/cables/0.0-15.json");
    assert_eq!(group_path("data/cables", make(0, 17)), "data/cables/0.16-31.json");
    assert_eq!(group_path("data/harnesses", make(3, 300)), "data/harnesses/3.288-303.json");
    assert_eq!(alone_path("data/cables", make(0, 52)), "data/cables/0.52.json");
    // The files of a project: a JSON object keyed by id, in the order of the ids, and the order of the list.
    let prj = with_cables(&[17, 2, 16, 10]);
    let files = split(&prj).unwrap();
    let cables: Vec<&String> = files.keys().filter(|path| path.starts_with("data/cables")).collect();
    assert_eq!(cables, ["data/cables/0.0-15.json", "data/cables/0.16-31.json", "data/cables/order.json"]);
    let group = text(&files, "data/cables/0.0-15.json");
    assert!(group.starts_with("{\n  \"0.2\": {\n    \"id\": 2,\n    \"tag\": \"-W2\"\n  },\n  \"0.10\": {"), "{group}");
    let order: Vec<String> = serde_json::from_slice(&files["data/cables/order.json"]).unwrap();
    assert_eq!(order, ["0.17", "0.2", "0.16", "0.10"]);
    let (back, _) = join(&files).unwrap();
    assert!(back == prj);
    // Two records with one id stay in one file.
    let mut twice = prj.clone();
    twice.cables.push(twice.cables[0].clone());
    let files = split(&twice).unwrap();
    assert!(files.contains_key("data/cables.json") && !files.keys().any(|path| path.starts_with("data/cables/")));
    assert!(join(&files).unwrap().0 == twice);
}

#[test]
fn a_record_never_changes_its_file_when_others_are_added_or_removed() {
    let prj = with_cables(&[1, 5, 17, 18, 40]);
    let before = split(&prj).unwrap();
    let mut changed = prj.clone();
    changed.cables.retain(|c| c.tag != "-W5" && c.tag != "-W18");
    for counter in [2, 19, 33, 64, 200] {
        changed.cables.push(Cable { id: crate::objectid::make(0, counter), tag: format!("-W{counter}"), ..Default::default() });
    }
    let after = split(&changed).unwrap();
    for cable in prj.cables.iter().filter(|c| changed.cables.contains(c)) {
        let file = file_of(&before, "data/cables", cable.id);
        assert!(file.is_some() && file == file_of(&after, "data/cables", cable.id), "{}", cable.tag);
    }
    // A range nothing was added to or removed from is the same file.
    let mut third = prj.clone();
    third.cables.push(Cable { id: crate::objectid::make(0, 70), tag: "-W70".into(), ..Default::default() });
    let third = split(&third).unwrap();
    for path in ["data/cables/0.0-15.json", "data/cables/0.16-31.json", "data/cables/0.32-47.json"] {
        assert_eq!(before[path], third[path], "{path}");
    }
}

#[test]
fn a_large_record_moves_out_and_back_with_hysteresis() {
    use crate::store::{MemoryStore, ProjectStore};
    let sized = |kb: usize| {
        let mut prj = with_cables(&[1, 2]);
        prj.cables[0].description = "x".repeat(kb * 1024);
        prj
    };
    let (id, group, alone) = (crate::objectid::make(0, 1), "data/cables/0.0-15.json", "data/cables/0.1.json");
    // Above 64 KB: a file of its own; the other record stays in the group.
    let large = split(&sized(70)).unwrap();
    assert_eq!(file_of(&large, "data/cables", id).as_deref(), Some(alone));
    assert_eq!(file_of(&large, "data/cables", crate::objectid::make(0, 2)).as_deref(), Some(group));
    assert!(join(&large).unwrap().0 == sized(70));
    // Between 48 and 64 KB the record stays where the store has it.
    let had = |files: &Files| {
        let files = files.clone();
        move |path: &str| files.contains_key(path)
    };
    let small = split(&sized(10)).unwrap();
    assert_eq!(file_of(&split_in(&sized(56), &had(&large)).unwrap(), "data/cables", id).as_deref(), Some(alone));
    assert_eq!(file_of(&split_in(&sized(56), &had(&small)).unwrap(), "data/cables", id).as_deref(), Some(group));
    // Below 48 KB it goes back.
    assert_eq!(file_of(&split_in(&sized(40), &had(&large)).unwrap(), "data/cables", id).as_deref(), Some(group));
    // Through a store: out, stays, back; the file of its own goes when it goes back.
    let mut store = MemoryStore::new(&sized(10)).unwrap();
    for (kb, file) in [(70, alone), (56, alone), (60, alone), (40, group), (56, group)] {
        store.save(&sized(kb)).unwrap();
        let present = |path: &str| store.read_file(path).unwrap().is_some();
        assert_eq!(present(alone), file == alone, "{kb} KB");
        assert!(store.load().unwrap().project == sized(kb), "{kb} KB");
    }
}

#[test]
fn old_files_of_layout_4_are_converted_on_load() {
    // Layout 4 wrote a file per cable and harness, in 16 folders, the order naming them by the number of the id.
    let prj = default_objects();
    let old = layout_4_files(&prj);
    let (cable, harness) = (prj.cables[0].id, prj.harnesses[0].id);
    assert!(old.contains_key(&record_path("data/cables", &cable.to_string(), true)));
    assert!(old.contains_key(&record_path("data/harnesses", &harness.to_string(), true)));
    assert!(!old.contains_key(&group_path("data/cables", cable)));
    assert!(pages_stale(old.get(INDEX).map(Vec::as_slice), old.get("data/structures.json").map(Vec::as_slice), &prj));
    let (read, conv) = join(&old).unwrap();
    assert!(read == prj && !conv.converted());
    // Written again: the group files of this layout.
    let files = split(&read).unwrap();
    assert!(files == split(&prj).unwrap());
    assert!(files.contains_key(&group_path("data/cables", cable)) && files.contains_key(&group_path("data/harnesses", harness)));
    // The first commit of a store of layout 4 removes the files of the records.
    let set = crate::store::Changeset::between_in(Some(&read), &read, true, &|path| old.contains_key(path)).unwrap();
    assert!(set.removed.contains(&record_path("data/cables", &cable.to_string(), true)), "{:?}", set.removed);
    assert!(set.removed.contains(&record_path("data/harnesses", &harness.to_string(), true)));
    assert!(set.records.contains_key(&group_path("data/cables", cable)));
}

#[test]
fn ids_whose_text_would_name_another_id_keep_the_list_in_one_file() {
    // Bit 63 is not in `client.counter`: 17 and 2^63 + 17 would share the key "0.17".
    let mut prj = with_cables(&[17]);
    prj.cables.insert(0, Cable { id: (1 << 63) + 17, tag: "-W99".into(), ..Default::default() });
    let files = split(&prj).unwrap();
    assert!(files.contains_key("data/cables.json") && !files.keys().any(|path| path.starts_with("data/cables/")), "{:?}", files.keys());
    // Read back in the order it was saved.
    assert!(join(&files).unwrap().0 == prj);
}

#[test]
fn a_group_file_is_what_the_canonical_writer_writes_of_its_records() {
    // Each record is written once and indented into its group file.
    let mut prj = default_objects();
    prj.cables[0].description = "Pump\nline two".into();
    prj.cables.push(Cable { id: crate::objectid::make(0, prj.cables[0].id + 1), tag: "-W2".into(), length: 1.5, ..Default::default() });
    let files = split(&prj).unwrap();
    let path = group_path("data/cables", prj.cables[0].id);
    let records: Group<Raw> = serde_json::from_slice(&files[&path]).unwrap();
    assert_eq!(records.0.len(), 2);
    assert_eq!(String::from_utf8(files[&path].clone()).unwrap(), String::from_utf8(canonical(&records).unwrap()).unwrap());
    assert_eq!(group_file(&[]), canonical(&Group::<Raw>(Vec::new())).unwrap());
}

/// A memory store of `prj` with the files `extra` written beside its own (as a git merge leaves them).
fn store_with(prj: &Project, extra: Files) -> crate::store::MemoryStore {
    use crate::store::{Changeset, MemoryStore, ProjectStore};
    let mut store = MemoryStore::new(prj).unwrap();
    store.commit(&Changeset { records: extra, ..Default::default() }).unwrap();
    store
}

#[test]
fn a_second_copy_a_merge_left_goes_when_the_duplicate_is_removed() {
    use crate::store::ProjectStore;
    // One branch added cable 0.17 small, the other above 64 KB: two files hold it.
    let prj = with_cables(&[17]);
    let id = prj.cables[0].id;
    let mut large = prj.clone();
    large.cables[0].description = "x".repeat(70 * 1024);
    let alone = alone_path("data/cables", id);
    let mut store = store_with(&prj, Files::from([(alone.clone(), split(&large).unwrap()[&alone].clone())]));
    let read = store.load().unwrap().project;
    assert_eq!(read.cables.len(), 2, "the id read twice");
    // The user removes one of the two.
    let mut fixed = read.clone();
    fixed.cables.pop();
    let set = store.changes(Some(&read), &fixed, false).unwrap();
    store.commit(&set).unwrap();
    assert!(store.read_file(&alone).unwrap().is_none());
    assert!(store.load().unwrap().project == fixed);
}

#[test]
fn a_record_file_of_layout_4_a_merge_brought_in_goes_with_the_next_commit() {
    use crate::store::ProjectStore;
    // A branch of an older version added cable 0.40 as a file of its own.
    let prj = with_cables(&[17]);
    let theirs = with_cables(&[17, 40]);
    let old_file = record_path("data/cables", "40", true);
    let mut store = store_with(&prj, Files::from([(old_file.clone(), layout_4_files(&theirs)[&old_file].clone())]));
    let read = store.load().unwrap().project;
    assert_eq!(read.cables.len(), 2);
    // An edit of the cable writes it into its group file and the old file goes: no commit is an upgrade here.
    let mut edited = read.clone();
    edited.cables[1].description = "Edited".into();
    let set = store.changes(Some(&read), &edited, false).unwrap();
    assert!(set.removed.contains(&old_file), "{:?}", set.removed);
    store.commit(&set).unwrap();
    assert!(store.read_file(&old_file).unwrap().is_none());
    assert!(store.load().unwrap().project == edited);
}

#[test]
fn removing_the_last_cable_of_a_range_keeps_its_group_file_empty() {
    use crate::store::ProjectStore;
    let prj = with_cables(&[3, 17]);
    let mut store = crate::store::MemoryStore::new(&prj).unwrap();
    let mut fewer = prj.clone();
    fewer.cables.retain(|c| c.tag != "-W17");
    let set = store.changes(Some(&prj), &fewer, false).unwrap();
    assert_eq!(set.records.get("data/cables/0.16-31.json").map(Vec::as_slice), Some(&b"{}\n"[..]));
    assert!(!set.removed.contains("data/cables/0.16-31.json"));
    store.commit(&set).unwrap();
    assert!(store.load().unwrap().project == fewer);
    // With the last cable of the kind, the empty group file goes too.
    let none = with_cables(&[]);
    let set = store.changes(Some(&fewer), &none, false).unwrap();
    store.commit(&set).unwrap();
    for path in ["data/cables/0.0-15.json", "data/cables/0.16-31.json", "data/cables/order.json"] {
        assert!(store.read_file(path).unwrap().is_none(), "{path}");
    }
    assert!(store.load().unwrap().project == none);
}

#[test]
fn a_part_file_is_named_by_its_number_and_holds_it_exactly() {
    let prj = with_odd_parts(demo_project());
    let files = split(&prj).unwrap();
    for part in &prj.parts {
        let path = format!("data/parts/{}.json", part_file::stem(&part.number));
        // The number exactly, as the second line of its file.
        let content = text(&files, &path);
        assert_eq!(content.lines().nth(1).unwrap(), format!("  \"number\": {},", serde_json::to_string(&part.number).unwrap()), "{path}");
    }
    assert!(files.contains_key("data/parts/SIE/3RT2015-1BB41.json"));
    assert!(files.contains_key("data/parts/PXC/A%2FB%3AC.json") && files.contains_key("data/parts/_/%CON.json"));
    assert!(files.contains_key("data/parts/%NUL/%AUX.1.json") && files.contains_key("data/parts/_/NODOT.json"));
    assert!(files.contains_key("data/parts/SIE/%2EA1.json") && files.contains_key("data/parts/%41/123.json"));
    // Every name is ASCII, without a dot or space first or last.
    for path in files.keys().filter(|path| path.starts_with("data/parts/")) {
        assert!(path.is_ascii(), "{path}");
        for name in path.split('/') {
            assert!(!name.starts_with(['.', ' ']) && !name.ends_with(['.', ' ']), "{path}");
        }
    }
    // Two numbers that differ only in case: two files, also where case is ignored.
    let parts: Vec<String> = records(&files, "data/parts").map(|path| path.to_lowercase()).collect();
    assert_eq!(parts.iter().collect::<BTreeSet<_>>().len(), prj.parts.len());
    assert!(join(&files).unwrap().0 == prj);
}

#[test]
fn the_number_of_a_part_is_read_from_its_file_not_its_name() {
    let prj = with_odd_parts(demo_project());
    let mut files = split(&prj).unwrap();
    // A file renamed by hand and left out of the order is read with the number it holds.
    let content = files.remove("data/parts/SIE/3RT2015-1BB41.json").unwrap();
    files.insert("data/parts/OTHER/renamed.json".into(), content);
    let mut order: Vec<String> = serde_json::from_slice(&files["data/parts/order.json"]).unwrap();
    order.retain(|stem| stem != "SIE/3RT2015-1BB41");
    files.insert("data/parts/order.json".into(), canonical(&order).unwrap());
    let read = join(&files).unwrap().0;
    assert_eq!(read.parts.len(), prj.parts.len());
    assert!(read.parts.iter().any(|p| p.number == "SIE.3RT2015-1BB41" && p.description == "Part SIE.3RT2015-1BB41"));
    // No part file is named like the graphics file of a page, which the records leave out.
    let mut graphics = demo_project();
    graphics.parts.push(openecraft_parts::Part { number: "X.Y.graphics".into(), ..Default::default() });
    let mut files = split(&graphics).unwrap();
    assert!(!files.keys().any(|path| path.starts_with("data/parts/") && path.ends_with(graphics::EXT)));
    files.remove("data/parts/order.json");
    assert_eq!(join(&files).unwrap().0.parts.len(), graphics.parts.len());
}

#[test]
fn a_part_in_its_file_of_layout_5_and_of_layout_6_is_read_once_from_the_newer() {
    // A merge of a branch of layout 5 and one of layout 6 that both added the part: two
    // paths, so git merged no file; the order names both.
    let number = "SIE.Y";
    let mut prj = demo_project();
    prj.parts.push(openecraft_parts::Part { number: number.into(), description: "Ours".into(), ..Default::default() });
    let mut theirs = prj.clone();
    theirs.parts.last_mut().unwrap().description = "Theirs".into();
    let old = old_part_path(number);
    let mut files = split(&prj).unwrap();
    files.insert(old.clone(), layout_5_files(&theirs)[&old].clone());
    let mut order: Vec<String> = serde_json::from_slice(&files["data/parts/order.json"]).unwrap();
    order.push(file_stem(number));
    files.insert("data/parts/order.json".into(), canonical(&order).unwrap());
    let (read, _) = join(&files).unwrap();
    assert_eq!(read.parts.iter().filter(|part| part.number == number).count(), 1);
    assert!(read == prj);
    // Also a file of layout 5 the order does not name.
    files.insert("data/parts/order.json".into(), canonical(&order[..order.len() - 1]).unwrap());
    assert!(join(&files).unwrap().0 == prj);
    // The next save writes one file per part and removes the old one.
    let written = split(&read).unwrap();
    assert!(written.contains_key("data/parts/SIE/Y.json") && !written.contains_key("data/parts.json"));
    let mut edited = read.clone();
    edited.parts[0].description.push_str(" (edited)");
    let set = crate::store::Changeset::between_in(Some(&read), &edited, false, &|path| files.contains_key(path)).unwrap();
    assert!(set.removed.contains(&old), "{:?}", set.removed);
    // A file of layout 5 alone is read.
    files.remove("data/parts/SIE/Y.json");
    order.retain(|stem| stem != "SIE/Y");
    files.insert("data/parts/order.json".into(), canonical(&order).unwrap());
    let alone = join(&files).unwrap().0;
    assert_eq!(alone.parts.last().unwrap().description, "Theirs");
}

#[test]
fn old_part_files_of_layout_5_are_converted_on_load() {
    // Layout 5 named a part file by its number cut to safe characters and a hash, in 16 folders.
    let prj = with_odd_parts(demo_project());
    let old = layout_5_files(&prj);
    let part = &prj.parts.last().unwrap().number;
    assert!(old.contains_key(&old_part_path(part)) && !old.keys().any(|path| path.starts_with("data/parts/_/")));
    assert!(pages_stale(old.get(INDEX).map(Vec::as_slice), old.get("data/structures.json").map(Vec::as_slice), &prj));
    let (read, conv) = join(&old).unwrap();
    assert!(read == prj && !conv.converted());
    // Written again: the part files of this layout.
    let files = split(&read).unwrap();
    assert!(files == split(&prj).unwrap());
    // The first commit of a store of layout 5 removes the files of the older names.
    let set = crate::store::Changeset::between_in(Some(&read), &read, true, &|path| old.contains_key(path)).unwrap();
    for part in &prj.parts {
        assert!(set.removed.contains(&old_part_path(&part.number)), "{}", part.number);
        assert!(set.records.contains_key(&format!("data/parts/{}.json", part_file::stem(&part.number))));
    }
    // Also through a store, which then reads only the new files.
    use crate::store::ProjectStore;
    let mut store = crate::store::MemoryStore::new(&prj).unwrap();
    let new: BTreeSet<String> = files.keys().filter(|path| path.starts_with("data/parts/") && !path.ends_with("/order.json")).cloned().collect();
    let records: Files = old.iter().filter(|(path, _)| path.starts_with("data/") || *path == INDEX).map(|(path, content)| (path.clone(), content.clone())).collect();
    store.commit(&crate::store::Changeset { records, removed: new, ..Default::default() }).unwrap();
    let loaded = store.load().unwrap().project;
    assert!(loaded == prj);
    let set = store.changes(Some(&loaded), &loaded, store.pages_stale(&loaded).unwrap()).unwrap();
    store.commit(&set).unwrap();
    assert!(store.read_file(&old_part_path(part)).unwrap().is_none());
    assert!(store.read_file(&format!("data/parts/{}.json", part_file::stem(part))).unwrap().is_some());
    assert!(store.load().unwrap().project == prj);
}

#[test]
fn a_client_file_with_conflict_markers_names_the_clash_command() {
    let mut files = split(&crate::sample::demo_project()).unwrap();
    let client = files.keys().find(|f| f.starts_with("data/clients/")).unwrap().clone();
    files.insert(client.clone(), b"<<<<<<< HEAD\n{}\n=======\n{}\n>>>>>>> theirs\n".to_vec());
    let err = join(&files).unwrap_err();
    assert!(err.contains(&client) && err.contains("resolve_client_clash") && !err.contains("--ours"), "{err}");
}

#[test]
fn foreign_keys_are_kept_in_the_index() {
    assert!(!text(&split(&demo_project()).unwrap(), INDEX).contains("foreign_keys"), "nothing is written without keys");
    let mut prj = demo_project();
    let page = prj.pages[0].id;
    prj.foreign_keys.put("eplan", "P1", Some(page));
    prj.foreign_keys.put("erp", "4711", Some(page));
    let files = split(&prj).unwrap();
    assert!(text(&files, INDEX).contains("\"foreign_keys\""));
    let (back, _) = join(&files).unwrap();
    assert_eq!(back.foreign_keys, prj.foreign_keys);
}

