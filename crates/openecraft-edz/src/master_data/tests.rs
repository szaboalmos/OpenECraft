use super::*;

/// A symbol library export as EPLAN writes it: one library, named by the root.
fn export(library: &str, y: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8" ?>
<EplanPxfRoot Name="{library}" Type="SymbolLibrary" Version="2022.0.17561">
<O46 A1="46/1">
<O20 A1="20/1" A241="LMP" A242="5"><O45 A1="45/1"><S48x823 A861="0" A862="0/{y}" A863="1"/></O45><O45 A1="45/2"><S48x823 A861="0" A862="{y}/0" A863="2"/></O45></O20>
<O20 A1="20/2" A241="EMPTY" A242="6"/>
<O20 A1="20/3" A241="TOUR" A242="66"><O45 A1="45/3"><S48x823 A861="0" A863="1"/><S48x823 A861="1" A863="4"/><S48x823 A861="2" A863="2"/></O45></O20>
</O46>
</EplanPxfRoot>"#
    )
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openecraft-master-data-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn wanted(list: &str) -> Vec<Wanted> {
    definitions::wanted(list).unwrap()
}

#[test]
fn the_wanted_symbols_are_read_from_the_export_of_their_library() {
    let dir = folder("read");
    // The library is named by the root of its export, not by the file.
    std::fs::write(dir.join("lamps export.esl"), export("LAMPS", "4")).unwrap();
    std::fs::write(dir.join("notes.txt"), "not an export").unwrap();
    let mut data = MasterData::new(&dir);
    assert_eq!(data.libraries().unwrap().keys().collect::<Vec<_>>(), ["LAMPS"]);
    let found = data.definitions(&wanted("LAMPS/5/1, LAMPS/66/0, LAMPS/9/0, SPECIAL/70/0")).unwrap();
    let keys: Vec<_> = found.definitions.iter().map(|d| d.key.as_str()).collect();
    assert_eq!(keys, ["user:eplan-lib:LAMPS:5:1", "user:eplan-lib:LAMPS:66:0"]);
    assert_eq!(found.definitions[0].pins[0].pos, openecraft_core::geom::p(4., 0.));
    assert_eq!(found.definitions[1].pin_directions.values().copied().collect::<Vec<_>>(), [1, 4, 2]);
    assert_eq!(found.missing, ["LAMPS/9/0", "SPECIAL/70/0"], "by library");
}

#[test]
fn a_changed_export_is_indexed_again() {
    let dir = folder("changed");
    let file = dir.join("LAMPS.esl");
    std::fs::write(&file, export("LAMPS", "4")).unwrap();
    let mut data = MasterData::new(&dir);
    let pos = |data: &mut MasterData| data.definitions(&wanted("LAMPS/5/0")).unwrap().definitions[0].pins[0].pos;
    assert_eq!(pos(&mut data), openecraft_core::geom::p(0., -4.));
    // Longer, so that the records moved in the file.
    std::fs::write(&file, export("LAMPS", "-12")).unwrap();
    assert_eq!(pos(&mut data), openecraft_core::geom::p(0., 12.));
}

#[test]
fn records_are_found_by_their_number_and_place() {
    let text = export("LAMPS", "4");
    let records = records(format!("\u{feff}{text}").as_bytes());
    assert_eq!(records.keys().collect::<Vec<_>>(), ["5", "66"], "a record without variants is left out");
    let r = &records["66"];
    let bom = "\u{feff}".len() as u64;
    assert!(text[(r.start - bom) as usize..(r.end - bom) as usize].starts_with("<O20 A1=\"20/3\"") && text[..(r.end - bom) as usize].ends_with("</O20>"));
    assert!(MasterData::new(std::env::temp_dir().join("openecraft-no-such-folder")).libraries().is_err());
}

#[test]
fn a_file_is_read_again_with_the_definitions_its_macros_lack() {
    let dir = folder("again");
    std::fs::write(dir.join("LAMPS.esl"), export("LAMPS", "4")).unwrap();
    // A reader whose part lacks the definitions it is not given.
    let read = |mappings: &[UserSymbol]| {
        let unresolved: Vec<_> = ["LAMPS/5/0", "LAMPS/66/0", "LAMPS/9/0"]
            .into_iter()
            .filter(|m| !mappings.iter().any(|s| s.key == format!("user:eplan-lib:{}", m.replace('/', ":"))))
            .map(|m| serde_json::json!({ "master": m }))
            .collect();
        let part = openecraft_parts::Part { number: "P1".into(), eplan_variants: vec![serde_json::json!({ "unresolved": unresolved }).into()], ..Default::default() };
        Ok(crate::Edz { parts: vec![part], ..Default::default() })
    };
    let given = definitions::read(&export("LAMPS", "4"), &wanted("LAMPS/5/0")).unwrap().0;
    let mut data = MasterData::new(&dir);
    let (edz, found) = read_with(&given, Some(&mut data), read).unwrap();
    assert_eq!(found.definitions.iter().map(|d| d.key.as_str()).collect::<Vec<_>>(), ["user:eplan-lib:LAMPS:66:0"], "only what it was not given");
    assert_eq!((found.missing.clone(), found.error.clone()), (vec!["LAMPS/9/0".to_string()], None));
    assert_eq!(definitions::unresolved(edz.parts[0].eplan_variants.iter().map(|v| &**v)).len(), 1);
    // Without a folder, or with one that is gone, the first reading stays.
    let (edz, found) = read_with(&[], None, read).unwrap();
    assert_eq!((edz.parts[0].eplan_variants[0]["unresolved"].as_array().unwrap().len(), found), (3, Found::default()));
    let mut gone = MasterData::new(dir.join("gone"));
    let (edz, found) = read_with(&[], Some(&mut gone), read).unwrap();
    assert_eq!(edz.parts[0].eplan_variants[0]["unresolved"].as_array().unwrap().len(), 3);
    assert!(found.error.is_some() && found.missing.len() == 3);
}

#[test]
fn a_list_of_folders_and_single_exports_is_master_data_with_the_first_winning() {
    let dir = folder("list");
    let (a, b) = (dir.join("a"), dir.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(a.join("lamps.esl"), export("LAMPS", "4")).unwrap();
    std::fs::write(b.join("lamps.esl"), export("LAMPS", "8")).unwrap();
    let single = b.join("SPECIAL.esl");
    std::fs::write(&single, export("SPECIAL", "4")).unwrap();
    let list = format!("{} ; {};", a.display(), single.display());
    let master = MasterData::from_list(&list);
    assert_eq!(master.dir(), a);
    let libraries = master.libraries().unwrap();
    assert_eq!(libraries.keys().collect::<Vec<_>>(), ["LAMPS", "SPECIAL"]);
    assert_eq!(libraries["LAMPS"], a.join("lamps.esl"), "the first source holds it");
    assert_eq!(libraries["SPECIAL"], single, "an export named alone, not the rest of its folder");
    assert!(MasterData::from_list(&format!("{};{}", a.display(), dir.join("gone").display())).libraries().is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
