use super::*;
use crate::sample::demo_project;

#[test]
fn equal_projects_have_no_differences() {
    let prj = demo_project();
    assert!(diff(&prj, &prj.clone()).is_empty());
    // Revisions, checkpoints and the review are not compared.
    let mut other = prj.clone();
    crate::revision::add_checkpoint(&mut other, "B1", "", "", "").unwrap();
    crate::review::add_comment(&mut other, 0, crate::geom::p(0.0, 0.0), "anna", "", "x");
    assert!(diff(&prj, &other).is_empty());
}

#[test]
fn differences_and_take_over() {
    let base = demo_project();
    let mut cur = base.clone();
    // Current: changed symbol on page 1, a new device, removed part, other project name.
    cur.pages[1].symbols[0].function_text = "changed".into();
    cur.devices.insert("-NEW1".into(), Default::default());
    let removed_part = cur.parts.remove(0).number;
    cur.info.name = "renamed".into();
    let removed_page = cur.pages.remove(2);
    let new_id = cur.new_id();
    cur.pages.push(Page::new(new_id, "99", "extra", crate::model::PageKind::Schematic));

    let d = diff(&cur, &base);
    let find = |item: &Item| d.iter().find(|x| x.item == *item).map(|x| x.kind);
    assert_eq!(find(&Item::Page(cur.pages[1].id)), Some(ChangeKind::Modified));
    assert!(d.iter().find(|x| x.item == Item::Page(cur.pages[1].id)).unwrap().details.iter().any(|t| t.contains("changed")));
    assert_eq!(find(&Item::Page(new_id)), Some(ChangeKind::Added));
    assert_eq!(find(&Item::Page(removed_page.id)), Some(ChangeKind::Removed));
    assert_eq!(find(&Item::Device("-NEW1".into())), Some(ChangeKind::Added));
    assert_eq!(find(&Item::Part(removed_part.clone())), Some(ChangeKind::Removed));
    assert_eq!(find(&Item::Section(Section::Info)), Some(ChangeKind::Modified));
    // Pages come first.
    assert!(matches!(d[0].item, Item::Page(_)));

    // Taking everything over gives the other project again.
    let items: Vec<Item> = d.iter().map(|x| x.item.clone()).collect();
    take_all(&mut cur, &base, &items);
    assert!(diff(&cur, &base).is_empty(), "{:?}", diff(&cur, &base));
    assert_eq!(cur.pages.iter().map(|p| p.id).collect::<Vec<_>>(), base.pages.iter().map(|p| p.id).collect::<Vec<_>>());
}

#[test]
fn pages_from_another_project_get_free_ids() {
    let mut cur = Project::default();
    let used = cur.pages[0].id;
    let mut other = Project::default();
    // A page whose id is used by the current project for something else.
    let mut page = Page::new(used + 500, "2", "", crate::model::PageKind::Schematic);
    page.texts.push(crate::model::TextItem { id: used, text: "t".into(), ..Default::default() });
    other.pages.push(page);
    take(&mut cur, &other, &Item::Page(used + 500));
    assert_eq!(cur.pages.len(), 2);
    let taken = &cur.pages[1];
    assert_ne!(taken.texts[0].id, used);
    assert!(taken.id < cur.next_id && taken.texts[0].id < cur.next_id);
}

#[test]
fn the_items_of_a_page_from_another_project_repeat_no_id() {
    use crate::model::{ConnDef, Dimension, ImageItem, Junction, RefDrawing, Shape};
    let mut cur = Project::default();
    let [dim, img, conn, tee, device] = std::array::from_fn(|_| cur.new_id());
    let pg = &mut cur.pages[0];
    pg.graphics_mut().dimensions_mut().push(Dimension { id: dim, ..Default::default() });
    pg.graphics_mut().images_mut().push(ImageItem { id: img, ..Default::default() });
    pg.conn_defs.push(ConnDef { id: conn, ..Default::default() });
    pg.junctions.push(Junction { id: tee, ..Default::default() });
    cur.names.insert("-K1".into(), device);
    let mut other = Project::default();
    // A page of a fork whose items take the ids of objects of the current project.
    let page_id = cur.pages[0].id + 500;
    let mut page = Page::new(page_id, "2", "", crate::model::PageKind::Schematic);
    page.graphics_mut().shapes_mut().push(Shape { id: dim, ..Default::default() });
    page.graphics_mut().dimensions_mut().push(Dimension { id: img, ..Default::default() });
    page.graphics_mut().images_mut().push(ImageItem { id: conn, ..Default::default() });
    page.graphics_mut().ref_drawings_mut().push(RefDrawing { id: device, ..Default::default() });
    page.conn_defs.push(ConnDef { id: tee, ..Default::default() });
    page.junctions.push(Junction { id: dim, ..Default::default() });
    other.pages.push(page);
    take(&mut cur, &other, &Item::Page(page_id));
    let ids = cur.object_ids();
    let unique: BTreeSet<u64> = ids.iter().copied().collect();
    assert_eq!(ids.len(), unique.len(), "{ids:?}");
}

#[test]
fn items_taken_back_from_a_baseline_keep_their_ids() {
    use crate::model::{Dimension, ImageItem, RefDrawing, Shape, TextItem};
    let mut cur = demo_project();
    let [text, shape, xref, dim, img] = std::array::from_fn(|_| cur.new_id());
    let pg = &mut cur.pages[1];
    pg.texts.push(TextItem { id: text, text: "t".into(), ..Default::default() });
    pg.graphics_mut().shapes_mut().push(Shape { id: shape, ..Default::default() });
    pg.graphics_mut().ref_drawings_mut().push(RefDrawing { id: xref, ..Default::default() });
    pg.graphics_mut().dimensions_mut().push(Dimension { id: dim, ..Default::default() });
    pg.graphics_mut().images_mut().push(ImageItem { id: img, ..Default::default() });
    let base = cur.clone();
    let pg = &mut cur.pages[1];
    pg.texts.retain(|t| t.id != text);
    pg.graphics_mut().shapes_mut().retain(|s| s.id != shape);
    pg.graphics_mut().ref_drawings_mut().retain(|r| r.id != xref);
    pg.graphics_mut().dimensions_mut().retain(|d| d.id != dim);
    pg.graphics_mut().images_mut().retain(|i| i.id != img);
    assert!(!diff(&cur, &base).is_empty());
    let page = cur.pages[1].id;
    take(&mut cur, &base, &Item::Page(page));
    assert!(diff(&cur, &base).is_empty(), "{:?}", diff(&cur, &base));
    let ids = crate::options::item_ids(&cur.pages[1]);
    assert!([text, shape, xref, dim, img].iter().all(|id| ids.contains(id)), "{ids:?}");
}

#[test]
fn a_free_id_the_taken_page_repeats_is_kept_once() {
    use crate::model::{Shape, TextItem};
    let repeated = |cur: &mut Project| {
        let free = cur.new_id();
        let mut page = Page::new(cur.pages[0].id, "1", "", crate::model::PageKind::Schematic);
        page.texts.push(TextItem { id: free, text: "t".into(), ..Default::default() });
        page.graphics_mut().shapes_mut().push(Shape { id: free, ..Default::default() });
        (free, page)
    };
    // The page replaces one of the same id, or comes new.
    for replace in [true, false] {
        let mut cur = Project::default();
        let (free, mut page) = repeated(&mut cur);
        if !replace {
            page.id = cur.pages[0].id + 500;
        }
        let id = page.id;
        let other = Project { pages: vec![page], ..Default::default() };
        take(&mut cur, &other, &Item::Page(id));
        let ids = cur.object_ids();
        let unique: BTreeSet<u64> = ids.iter().copied().collect();
        assert_eq!(ids.len(), unique.len(), "replace {replace}: {ids:?}");
        assert_eq!(ids.iter().filter(|i| **i == free).count(), 1, "replace {replace}");
    }
}

#[test]
fn page_order() {
    let base = demo_project();
    let mut cur = base.clone();
    cur.pages.swap(0, 1);
    let d = diff(&cur, &base);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].item, Item::PageOrder);
    take(&mut cur, &base, &Item::PageOrder);
    assert!(diff(&cur, &base).is_empty());
}

#[test]
fn checkpoints_are_shared_and_serialized() {
    let mut prj = demo_project();
    crate::revision::add_checkpoint(&mut prj, "B1", "2026-10-23", "anna", "before changes").unwrap();
    let copy = prj.clone();
    assert!(Arc::ptr_eq(&copy.revisions[0].project.0, &prj.revisions[0].project.0));
    let json = serde_json::to_string(&prj).unwrap();
    let back: Project = serde_json::from_str(&json).unwrap();
    assert_eq!(back, prj);
    assert!(back.revisions[0].project.0.revisions.is_empty());
    prj.revisions.clear();
    // Comparing with a revision compares its pages.
    crate::revision::create(&mut prj, "A", "", "", "", false);
    prj.pages[0].description = "x".into();
    let rev = with_revision_pages(&prj, &prj.revisions[0].pages);
    let d = diff(&prj, &rev);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].item, Item::Page(prj.pages[0].id));
}

#[test]
fn a_page_restored_in_a_working_copy_keeps_the_ids_its_client_gave() {
    use crate::model::{Page, PageKind, TextItem};
    let mut cur = demo_project();
    cur.work_as(&crate::working_copy::Computer::new(|| 1), "p", 4);
    let (id, text) = (cur.new_id(), cur.new_id());
    let mut page = Page::new(id, "9", "Mine", PageKind::Schematic);
    page.texts.push(TextItem { id: text, text: "t".into(), ..Default::default() });
    cur.pages.push(page);
    let before = cur.clone();
    cur.pages.pop();
    take(&mut cur, &before, &Item::Page(id));
    let back = cur.pages.iter().find(|p| p.name == "9").unwrap();
    assert_eq!((back.id, back.texts[0].id), (id, text));
    // An id of its client it has not given yet is not taken: the counter will give it.
    let mut other = before.clone();
    let ahead = crate::objectid::make(cur.client, cur.next_id + 50);
    other.pages.push(Page::new(ahead, "10", "Ahead", PageKind::Schematic));
    take(&mut cur, &other, &Item::Page(ahead));
    assert!(cur.pages.iter().all(|p| p.id != ahead));
}

#[test]
fn taking_the_structures_drops_the_keys_of_the_rows_only_this_project_has() {
    use crate::structure::Aspect::Function as F;
    let mut from = demo_project();
    for id in ["M1", "M2"] {
        from.structures.define(F, id, "");
    }
    from.normalize();
    let mut to = from.clone();
    to.pages[0].function = "X".into();
    to.normalize();
    to.structures.move_segment(F, "X", Some("M1")).unwrap();
    take(&mut to, &from, &Item::Section(Section::Structures));
    assert_eq!(to.structures.segment(F, "X").map(|s| s.sort_key.as_str()), Some(""), "a key of the old order");
    assert!(!diff(&to, &from).iter().any(|d| d.item == Item::Section(Section::Structures)), "{:?}", diff(&to, &from));
}

#[test]
fn the_settings_belong_to_the_wires_section_alone() {
    use crate::settings::{project_values, set, WARN_MOVED};
    let b = Project::default();
    let mut a = b.clone();
    set(&mut a, WARN_MOVED, "true").unwrap();
    assert!(Section::Info.same(&a, &b), "a setting is no project property to compare");
    assert!(!Section::Wires.same(&a, &b));
    // Taking the project properties keeps the setting of the project they go to.
    let mut to = b.clone();
    Section::Info.take(&mut to, &a);
    assert!(project_values(&to).is_empty());
    let mut to = a.clone();
    to.info.name = "other".into();
    Section::Info.take(&mut to, &b);
    assert_eq!(project_values(&to).get(WARN_MOVED).map(String::as_str), Some("true"));
}

#[test]
fn the_wires_of_an_older_file_are_the_same_once_taken() {
    let mut old = Project::default();
    old.wire_settings.warn_moved = true;
    let mut new = Project::default();
    crate::settings::set(&mut new, crate::settings::WARN_MOVED, "true").unwrap();
    assert!(Section::Wires.same(&old, &new), "the same setting, kept in the field or as a property");
    let mut to = Project::default();
    Section::Wires.take(&mut to, &old);
    assert!(Section::Wires.same(&to, &old));
}

#[test]
fn the_standards_are_compared_and_taken_over_as_a_whole() {
    let a = Project::default();
    let mut b = Project::default();
    b.standards.libraries.entry("iec".into()).or_default().plot_frame.push(Default::default());
    b.standards.order = vec!["iec".into()];
    assert!(diff(&a, &b).iter().any(|d| d.item == Item::Section(Section::Standards)));
    let mut to = a.clone();
    take(&mut to, &b, &Item::Section(Section::Standards));
    assert_eq!(to.standards, b.standards);
    assert!(!diff(&to, &b).iter().any(|d| d.item == Item::Section(Section::Standards)));
}

#[test]
fn a_connection_class_taken_away_leaves_no_wire_referring_to_it() {
    use crate::potentials::ConnectionClass;
    let base = demo_project();
    let mut cur = base.clone();
    cur.connection_classes.push(ConnectionClass { name: "Safety".into(), color: "RD".into(), ..Default::default() });
    let i = cur.pages.iter().position(|pg| !pg.wires.is_empty()).unwrap();
    cur.pages[i].wires[0].class = "Safety".into();
    let d = diff(&cur, &base);
    assert!(d.iter().any(|x| x.item == Item::ConnectionClass("Safety".into()) && x.kind == ChangeKind::Added));
    take(&mut cur, &base, &Item::ConnectionClass("Safety".into()));
    assert!(cur.connection_classes.is_empty());
    assert!(cur.pages[i].wires[0].class.is_empty());
}

#[test]
fn page_types_are_compared_and_taken_over_as_a_whole() {
    let a = Project::default();
    let mut b = a.clone();
    b.page_types.push(crate::model::page_types::PageType { key: "draft".into(), base: "schematic".into(), ..Default::default() });
    assert_eq!(diff(&a, &b).into_iter().map(|d| d.item).collect::<Vec<_>>(), [Item::Section(Section::PageTypes)]);
    let mut to = a.clone();
    take(&mut to, &b, &Item::Section(Section::PageTypes));
    assert_eq!(to.page_types, b.page_types);
    assert!(diff(&to, &b).is_empty());
}

#[test]
fn a_data_only_change_of_a_device_is_listed_since_a_revision() {
    let mut prj = demo_project();
    crate::revision::create(&mut prj, "A", "2026-12-18", "ann", "first", false);
    assert!(since_revision(&prj, 0).is_empty());
    let tag = prj.devices.keys().next().unwrap().clone();
    prj.devices.get_mut(&tag).unwrap().description = "changed since A".into();
    assert!(crate::revision::pending_since(&prj, 0).is_empty(), "no page changed");
    let found = since_revision(&prj, 0);
    assert!(found.iter().any(|c| c.object == "Device" && c.name == tag), "{found:?}");
    // A revision released before #1178 keeps no project: its pages in the project of now, nothing else.
    prj.revisions[0].project = Stored::default();
    assert!(kept_project(&prj, 0).is_none() && since_revision(&prj, 0).is_empty());
    assert_eq!(at_revision(&prj, 0).unwrap().pages, *prj.revisions[0].pages.0);
}

/// #1178: a project file before it keeps the project of a release and a state saved by hand as
/// baselines; read, they are the project of the revision and a checkpoint, and no baseline is
/// written again.
#[test]
fn the_baselines_of_an_older_file_become_revisions() {
    use crate::revision::State;
    let mut prj = demo_project();
    crate::revision::create(&mut prj, "A", "2026-10-23", "anna", "first", false);
    let whole = prj.revisions[0].project.clone();
    let mut v: serde_json::Value = serde_json::from_str(&prj.to_json()).unwrap();
    let project = v["revisions"][0].as_object_mut().unwrap().remove("project").unwrap();
    let baseline = |name: &str, date: &str, description: &str| serde_json::json!({ "name": name, "date": date, "author": "anna", "description": description, "project": project });
    v["baselines"] = serde_json::json!([baseline("Before", "2026-10-01", ""), baseline("Revision A", "2026-10-23", "first")]);
    let back = Project::from_json(&v.to_string()).unwrap();
    assert!(back.baselines.is_empty());
    let kinds: Vec<(&str, State)> = back.revisions.iter().map(|r| (r.name.as_str(), r.state)).collect();
    assert_eq!(kinds, [("Before", State::Checkpoint), ("A", State::Released)]);
    assert!(back.revisions.iter().all(|r| r.project == whole));
    assert_eq!(back.revisions[0].pages.0.as_slice(), &*crate::properties::pages_with_rows(&whole.0));
    assert_eq!(crate::revision::next_name(&back), "B");
    assert!(!back.to_json().contains("\"baselines\""));
}
