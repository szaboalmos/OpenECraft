use super::*;
use crate::sample::demo_project;
use serde_json::{json, Map, Value};

fn args(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

#[test]
fn every_built_in_export_runs_on_the_demo_project() {
    let prj = demo_project();
    let an = Analysis::build(&prj);
    let mut names = std::collections::HashSet::new();
    for e in builtin() {
        assert!(names.insert(e.name.clone()), "duplicate export {}", e.name);
        assert!(!e.extension.is_empty() && !e.title.is_empty());
        let mut a = if e.params.iter().any(|p| p.name == "page") { args(json!({ "page": "1" })) } else { Map::new() };
        if e.params.iter().any(|p| p.name == "harness") {
            a.insert("harness".into(), json!("-WH1"));
        }
        crate::params::check(&e.params, &a).unwrap();
        let out = (e.run)(&prj, &an, &Args(&a)).unwrap_or_else(|err| panic!("{}: {err}", e.name));
        match out.content {
            Export::Binary(b) => assert!(e.binary && !b.is_empty(), "{}", e.name),
            Export::Text(t) => assert!(!e.binary && !t.is_empty(), "{}", e.name),
        }
    }
    assert!(names.contains("svg") && !names.contains("kbl") && !names.contains("pdf"));
}

#[test]
fn exports_check_their_parameters() {
    let prj = demo_project();
    let an = Analysis::build(&prj);
    let svg = builtin().into_iter().find(|e| e.name == "svg").unwrap();
    assert!((svg.run)(&prj, &an, &Args(&Map::new())).is_err(), "svg needs a page");
    assert!((svg.run)(&prj, &an, &Args(&args(json!({ "page": "99" })))).unwrap_err().contains("99"));
}

#[test]
fn the_pinouts_of_one_or_all_plugs_are_exported() {
    let prj = crate::sample::example("connector_handling").unwrap();
    let an = Analysis::build(&prj);
    let all = builtin();
    let e = all.iter().find(|e| e.name == "pinouts").unwrap();
    let run = |args: serde_json::Value| (e.run)(&prj, &an, &Args(args.as_object().unwrap()));
    let every = run(serde_json::json!({})).unwrap().text().unwrap();
    assert!(every.contains("-X11") && every.contains("-X21"));
    let one = run(serde_json::json!({ "plug": "-X15" })).unwrap().text().unwrap();
    assert!(one.contains("dsub 9") && !one.contains("-X11"));
    assert_eq!(run(serde_json::json!({ "plug": "-X99" })).err().as_deref(), Some("No plug -X99"));
}

/// A project with two rooms that have a ceiling light each; +R1 is an office.
fn lit_rooms() -> Project {
    let mut prj = Project::default();
    prj.info.name = "Lit rooms".into();
    for (name, x) in [("+R1", 0.0), ("+R2", 6000.0)] {
        let mut room = crate::panel::new_room(&mut prj, name, 4000.0, 3000.0, 2800.0);
        room.site = Some(crate::model::panel::SitePlace { x, z: 0.0, angle: 0.0 });
        prj.layout.enclosures.push(room);
        let ri = prj.layout.enclosures.len() - 1;
        let q = crate::panel::site_poses(&prj)[ri].apply([2000.0, 0.0, 1500.0]);
        crate::installation::place(&mut prj, ri, "GEN.LAMP-CEILING-LED", [q[0], q[2]]).unwrap();
    }
    prj.layout.enclosures[0].lighting.usage = "office".into();
    prj
}

#[test]
fn the_lighting_report_is_a_sheet_per_room() {
    let prj = lit_rooms();
    let an = Analysis::build(&prj);
    let e = builtin().into_iter().find(|e| e.name == "lighting_report").unwrap();
    let svg = |a: Value| openecraft_i18n::with_lang(openecraft_i18n::Lang::En, || (e.run)(&prj, &an, &Args(&args(a))).map(|x| x.content.into_bytes()).map(|b| String::from_utf8(b).unwrap()));
    // All rooms with luminaires below each other, one alone when it is named.
    let all = svg(json!({})).unwrap();
    assert!(all.starts_with("<svg") && all.contains("height=\"594mm\"") && all.contains("Lighting of +R1") && all.contains("Lighting of +R2"));
    let one = svg(json!({ "room": "+R2" })).unwrap();
    assert!(one.contains("height=\"297mm\"") && one.contains("Lighting of +R2") && !one.contains("Lighting of +R1"));
    // What the sheet says: the numbers, the luminaire, the note that it is a planning aid.
    assert!(all.contains("Average illuminance") && all.contains("GEN.LAMP-CEILING-LED") && all.contains("A planning aid, not a verification"));
    assert!(svg(json!({ "room": "+R9" })).unwrap_err().contains("+R9"));
    // A project without lighting: one sheet that says so.
    let bare = (e.run)(&demo_project(), &Analysis::build(&demo_project()), &Args(&Map::new())).unwrap();
    assert!(String::from_utf8(bare.content.into_bytes()).unwrap().contains("height=\"297mm\""));
}

#[test]
fn rooms_and_luminaires_are_handed_over_as_stf() {
    let mut prj = lit_rooms();
    prj.structures.define(crate::structure::Aspect::Location, "R1", "Office");
    let an = Analysis::build(&prj);
    let e = builtin().into_iter().find(|e| e.name == "lighting_stf").unwrap();
    assert_eq!(e.extension, "stf");
    let stf = |a: Value| (e.run)(&prj, &an, &Args(&args(a))).map(|x| String::from_utf8(x.content.into_bytes()).unwrap());
    let all = stf(json!({})).unwrap();
    assert!(all.starts_with("[VERSION]\nSTFF=1.0.5\n") && all.contains("Name=Lit rooms\n") && all.contains("NrRooms=2\nRoom1=ROOM.R1\nRoom2=ROOM.R2\n"));
    // The rooms with their descriptions from the structure, the second 6 m to the right.
    assert!(all.contains("[ROOM.R1]\nName=+R1\nDescription=Office\nHeight=2.8\n") && all.contains("[ROOM.R2]\nName=+R2\nDescription=\n"));
    assert!(all.contains("Lum1.Pos=2 -1.5 ") && all.contains("Lum1.Pos=8 -1.5 "));
    assert_eq!(all.matches("[GEN.LAMP-CEILING-LED]").count(), 1);
    // One room alone; a room that is not there is an error.
    let one = stf(json!({ "room": "+R2" })).unwrap();
    assert!(one.contains("NrRooms=1\n") && one.contains("Name=+R2\n") && !one.contains("Name=+R1\n"));
    assert!(stf(json!({ "room": "+R9" })).unwrap_err().contains("+R9"));
    // A project without rooms is a file without rooms.
    let bare = Project::default();
    let none = (e.run)(&bare, &Analysis::build(&bare), &Args(&Map::new())).unwrap();
    assert!(String::from_utf8(none.content.into_bytes()).unwrap().contains("NrRooms=0\n"));
}

#[test]
fn an_export_marks_the_changes_as_its_arguments_say_and_leaves_the_project() {
    let mut prj = demo_project();
    crate::revision::create(&mut prj, "A", "2026-12-18", "ann", "first", false);
    let page = prj.pages.iter().position(|p| !p.symbols.is_empty()).unwrap();
    prj.pages[page].symbols[0].pos.x += 10.0;
    crate::revision::create(&mut prj, "B", "2026-12-19", "ann", "second", false);
    let before = prj.clone();
    let an = Analysis::build(&prj);
    let svg = builtin().into_iter().find(|e| e.name == "svg").unwrap();
    let name = prj.pages[page].name.clone();
    let run = |extra: Value| {
        let mut a = args(json!({ "page": name }));
        a.extend(args(extra));
        crate::params::check(&svg.params, &a).unwrap();
        (svg.run)(&prj, &an, &Args(&a)).map(|out| match out.content {
            Export::Text(t) => t,
            Export::Binary(_) => unreachable!(),
        })
    };
    let plain = run(json!({})).unwrap();
    assert_eq!(run(json!({ "since": "B" })).unwrap(), plain, "the project's choice");
    assert_eq!(run(json!({ "since": "" })).unwrap(), plain, "the last released one");
    assert_ne!(run(json!({ "since": "A" })).unwrap(), plain, "the move since A is marked");
    assert!(run(json!({ "style": "Q" })).unwrap_err().contains("Q"));
    assert!(run(json!({ "since": "Q" })).unwrap_err().contains("Q"));
    assert_eq!(prj, before);
    assert!(an.changes.is_empty(), "the analysis keeps its changes");
}
