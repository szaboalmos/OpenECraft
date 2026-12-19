use super::*;
use openecraft_api::Plugins;
use openecraft_core::geom::p;
use openecraft_core::symbols::Func;

/// A page with two coils of -K1 wired at their upper connection points, a potential and a device box.
fn project() -> Project {
    let mut prj = Project::new_default();
    let mut page = Page::new(prj.new_id(), "1", "", PageKind::Schematic);
    for (x, sym, tag, label) in [(60.0, "coil", "-K1", ""), (120.0, "coil", "-K1", ""), (180.0, "pot_24", "", "+24V")] {
        page.symbols.push(SymbolInst { id: prj.new_id(), sym: sym.into(), pos: p(x, 100.0), tag: tag.into(), label: label.into(), pins: vec!["A1".into(), "A2".into()], ..Default::default() });
    }
    page.symbols.push(SymbolInst { id: prj.new_id(), sym: openecraft_core::symbols::DEVICE_BOX.into(), pos: p(240.0, 100.0), tag: "-K2".into(), ..Default::default() });
    let a1 = prj.symbol("coil").unwrap().pin_world(0, p(60.0, 100.0), 0, false);
    page.wires.push(Wire { id: prj.new_id(), a: a1 - p(0.0, 20.0), b: a1, ..Default::default() });
    prj.pages = vec![page];
    prj
}

fn ids(prj: &Project) -> Vec<u64> {
    prj.pages[0].symbols.iter().map(|s| s.id).collect()
}

#[test]
fn the_picker_offers_the_symbols_that_fit_those_of_the_category_first() {
    let prj = project();
    let all = ids(&prj);
    let picker = Picker::new(&prj, 0, &[all[0]].into()).unwrap();
    assert_eq!((picker.current.as_deref(), picker.pins, picker.tag.as_str()), (Some("coil"), Some(2), "-K1"));
    assert!(picker.choices.iter().all(|c| c.key != "coil"), "the symbol drawn is no choice");
    assert!(picker.choices.iter().any(|c| c.key == "coil_on"));
    // Symbols that name nets or have no tag are not offered for a device.
    assert!(picker.choices.iter().all(|c| prj.symbol(&c.key).is_some_and(|d| d.func.has_tag()) && c.key != openecraft_core::symbols::DEVICE_BOX));
    let first_other = picker.choices.iter().position(|c| c.category != picker.choices[0].category).unwrap();
    assert!(picker.choices[first_other..].iter().all(|c| c.category != prj.symbol("coil").unwrap().category), "the coils come first");
    assert_eq!(picker.title(), "Replace the symbol of -K1");
}

#[test]
fn the_search_and_the_connection_points_filter_the_choices() {
    let prj = project();
    let all = ids(&prj);
    let mut picker = Picker::new(&prj, 0, &[all[0], all[1]].into()).unwrap();
    assert!(picker.same_pins);
    assert!(picker.shown().iter().all(|c| c.pins == 2));
    picker.same_pins = false;
    assert!(picker.shown().iter().any(|c| c.pins != 2), "all numbers of connection points when the filter is off");
    picker.query = "coil_o?".into();
    let keys: Vec<&str> = picker.shown().iter().map(|c| c.key.as_str()).collect();
    assert!(keys.contains(&"coil_on") && keys.contains(&"coil_off"), "{keys:?}");
    picker.query = "nothing like it".into();
    assert!(picker.shown().is_empty());
    assert_eq!(picker.title(), "Replace the symbol of 2 symbols of -K1");
}

#[test]
fn the_note_says_what_happens_at_the_connection_points() {
    let prj = project();
    let picker = Picker::new(&prj, 0, &[ids(&prj)[0]].into()).unwrap();
    let choice = |pins| Choice { key: "x".into(), name: "x", category: Category::Coils, letter: String::new(), pins };
    assert_eq!(picker.pins_note(&choice(2)), None);
    assert!(picker.pins_note(&choice(1)).unwrap().contains("stay open"));
    assert!(picker.pins_note(&choice(4)).unwrap().contains("in addition: 2"));
}

#[test]
fn nothing_to_replace_is_refused() {
    let prj = project();
    let all = ids(&prj);
    assert!(Picker::new(&prj, 0, &Default::default()).is_err());
    // A device box is not exchanged.
    assert!(targets(&prj, 0, &[all[3]].into()).is_empty());
    assert!(Picker::new(&prj, 0, &[all[3]].into()).is_err());
    // A potential only for another potential.
    let picker = Picker::new(&prj, 0, &[all[2]].into()).unwrap();
    assert!(picker.choices.iter().all(|c| prj.symbol(&c.key).unwrap().func == Func::Potential));
}

#[test]
fn the_selected_symbols_are_replaced_in_one_undo_step() {
    let prj = project();
    let all = ids(&prj);
    let plugins = Plugins::new(Vec::<String>::new());
    let mut session = Session::new(prj, None);
    let picker = Picker::new(&session.prj, 0, &[all[0], all[1]].into()).unwrap();
    let (before, steps) = (Project::clone(&session.prj), session.history.undo_steps());
    assert_eq!(replace_step(&mut session, &plugins, &picker, "coil_on").unwrap(), 2);
    let after = Project::clone(&session.prj);
    assert!(after.pages[0].symbols[..2].iter().all(|s| s.sym == "coil_on" && s.tag == "-K1"));
    assert_eq!(session.history.undo_steps(), steps + 1, "one undo step");
    session.undo();
    assert_eq!(Project::clone(&session.prj), before);
    session.redo();
    assert_eq!(Project::clone(&session.prj), after);
    // A symbol gone meanwhile refuses the picker that still names it, and nothing changes.
    let gone = Picker { ids: vec![all[0], 999_999], ..picker };
    assert!(replace_step(&mut session, &plugins, &gone, "coil").is_err());
    assert_eq!(Project::clone(&session.prj), after);
}
