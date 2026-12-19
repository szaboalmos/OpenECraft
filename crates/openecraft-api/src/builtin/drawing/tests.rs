use super::*;
use crate::builtin::step_testing::{changes, setup, step};
use crate::builtin::TYPED;

#[test]
fn the_typed_drawing_commands_have_a_context_body() {
    let (p, _) = setup();
    for c in CTX_COMMANDS {
        assert!(p.command(c.name).unwrap().ctx.is_some(), "{}", c.name);
        assert!(TYPED.contains(&c.name), "{} is not typed", c.name);
    }
}

/// Every typed drawing command, run in a chain on the demo project: only typed ops,
/// undo and redo exact with the ids kept, the key of the page in the change set.
#[test]
fn drawing_commands_make_only_typed_ops() {
    let (p, mut prj) = setup();
    prj.pages.retain(|x| x.is_editable() && !x.locked);
    let page = prj.pages[0].id;
    let pg = prj.pages[0].name.clone();
    let go = |prj: &mut Project, name: &str, args: Value| {
        *prj = step(&p, prj, name, args, true, &[page]);
    };
    go(&mut prj, "place_symbol", json!({"page": pg, "symbol": "coil", "x": 300, "y": 200, "tag": "-K9"}));
    let sym = prj.pages[0].symbols.last().unwrap().id;
    go(&mut prj, "update_symbol", json!({"page": pg, "id": sym, "x": 310, "y": 210, "function_text": "Test"}));
    go(&mut prj, "move_items", json!({"page": pg, "ids": [sym], "dx": 20, "dy": 0}));
    go(&mut prj, "copy_items", json!({"page": pg, "ids": [sym], "dx": 0, "dy": 40}));
    go(&mut prj, "add_wire", json!({"page": pg, "points": [[20, 10], [60, 10]]}));
    let wire = prj.pages[0].wires.last().unwrap().id;
    go(&mut prj, "update_wire", json!({"page": pg, "id": wire, "number": "W77"}));
    go(&mut prj, "move_wire_end", json!({"page": pg, "id": wire, "end": "to", "x": 80, "y": 10}));
    go(&mut prj, "add_text", json!({"page": pg, "x": 30, "y": 30, "text": "Hello"}));
    let text = prj.pages[0].texts.last().unwrap().id;
    go(&mut prj, "update_text", json!({"page": pg, "id": text, "text": "Bye", "bold": true}));
    go(&mut prj, "align_items", json!({"page": pg, "ids": [sym, text], "align": "left"}));
    go(&mut prj, "bring_to_front", json!({"page": pg, "ids": [sym]}));
    go(&mut prj, "send_to_back", json!({"page": pg, "ids": [sym]}));
    go(&mut prj, "add_cable_definition", json!({"page": pg, "points": [[50, 0], [50, 20]]}));
    go(&mut prj, "add_connection_definition", json!({"page": pg, "x": 70, "y": 10}));
    go(&mut prj, "place_definition_point", json!({"page": pg, "line": wire, "t": 0.25}));
    go(&mut prj, "add_t_junction", json!({"page": pg, "x": 40, "y": 10, "direction": "down"}));
    go(&mut prj, "add_corner", json!({"page": pg, "x": 220, "y": 30}));
    go(&mut prj, "add_crossing", json!({"page": pg, "x": 240, "y": 40}));
    go(&mut prj, "add_bridge", json!({"page": pg, "x": 260, "y": 50}));
    go(&mut prj, "set_point_property", json!({"page": pg, "id": sym, "point": "A1", "attribute": "direction", "value": "in"}));
    go(&mut prj, "reset_point_property", json!({"page": pg, "id": sym, "point": "A1", "attribute": "direction"}));
    go(&mut prj, "delete_items", json!({"page": pg, "ids": [text]}));
}

/// Cases outside the page objects: property values of a deleted symbol, a terminal level
/// in a placed strip and a macro that brings property definitions.
#[test]
fn drawing_commands_with_side_tables_are_typed() {
    use openecraft_core::model::prop_value::PropValue;
    use openecraft_core::properties::{all_defs, define, ObjectClass, PropDef};
    let (p, mut prj) = setup();
    let pi = prj.pages.iter().position(|x| x.is_editable() && !x.locked && !x.symbols.is_empty()).unwrap();
    let page = prj.pages[pi].id;
    let pg = prj.pages[pi].name.clone();
    let def = PropDef { key: "user.t".into(), name: "T".into(), class: ObjectClass::Function, ..Default::default() };
    define(&mut prj, def).unwrap();
    let prop = all_defs(&prj).find(|d| d.key == "user.t").unwrap().id;
    let sym = prj.pages[pi].symbols[0].id;
    prj.property_rows.set(sym, prop, 0, Some(PropValue::Text("x".into())));
    let after = step(&p, &prj, "delete_items", json!({"page": pg, "ids": [sym]}), true, &[page]);
    assert!(!after.property_rows.has_object(sym));

    let list = openecraft_core::strips::terminals(&prj, "-X1");
    let three = list.iter().find(|t| t.label == "3").unwrap().clone();
    let tpg = prj.pages[three.page].name.clone();
    step(&p, &prj, "update_symbol", json!({"page": tpg, "id": three.id, "label": "3@2"}), true, &[]);

    let ids = [sym].into_iter().collect();
    let m = serde_json::to_value(openecraft_core::macros::capture(&prj, pi, Some(&ids), "M").unwrap()).unwrap();
    let mut bare = openecraft_core::sample::demo_project();
    bare.property_db.properties.clear();
    let bare_page = bare.pages[pi].id;
    step(&p, &bare, "insert_macro", json!({"page": pg, "macro": m.to_string(), "x": 40, "y": 40}), true, &[bare_page]);
}

fn page_svg(prj: &Project, page: usize) -> String {
    openecraft_core::svg::page_svg_with(prj, &openecraft_analysis::builtin_analysis(prj), page)
}

#[test]
fn core_label_preview_and_alignment_are_registered_and_guarded() {
    let mut session = new_session();
    let prj = session.project_mut().unwrap();
    for i in 0..5 { prj.pages[0].wires.push(Wire { id: 100+i, a:p(80.+i as f32*12.,60.), b:p(80.+i as f32*12.,140.), ..Default::default() }); }
    prj.fix_next_id();
    let id = cabledef::add(prj,0,p(70.,100.),p(140.,100.),"");
    let original = prj.clone();
    let args = json!({"page":"1","id":id,"before":false,"gap":2.0});
    let preview = run(&mut session,"preview_core_labels",args.clone()).unwrap();
    assert_eq!(preview["labels"].as_array().unwrap().len(),5);
    assert_eq!(preview["can_apply"],true);
    assert_eq!(session.project().unwrap(),&original);
    session.project_mut().unwrap().pages[0].locked=true;
    assert!(run(&mut session,"preview_core_labels",args.clone()).is_ok());
    assert!(run(&mut session,"align_core_labels",args.clone()).is_err());
    session.project_mut().unwrap().pages[0].locked=false;
    assert!(run(&mut session,"align_core_labels",json!({"page":"1","id":id,"gap":-1})).is_err());
    assert!(run(&mut session,"preview_core_labels",json!({"page":"1","id":0})).is_err());
    let result=run(&mut session,"align_core_labels",args).unwrap();
    assert_eq!(result["applied"],5);
    for (w,old) in session.project().unwrap().pages[0].wires.iter().zip(&original.pages[0].wires) {
        assert_eq!((w.a,w.b,&w.cable,&w.core),(old.a,old.b,&old.cable,&old.core));
        assert!(w.core_offset.is_some());
    }
}

#[test]
fn conflicting_new_cable_definition_reports_no_created_cable_or_assigned_cores() {
    let mut session = new_session();
    let prj = session.project_mut().unwrap();
    prj.pages[0].wires.push(Wire { id: 100, a: p(40., 40.), b: p(40., 100.), core: "Imported".into(), ..Default::default() });
    prj.fix_next_id();
    let before = prj.clone();
    let result = run(&mut session, "add_cable_definition", json!({"page":"1", "points":[[36,60],[44,60]]})).unwrap();
    assert_eq!(result["cable"], "");
    assert_eq!(result["cores"], json!([]));
    assert_eq!(result["assignment"]["conflicts"], 1);
    assert_eq!(result["assignment"]["can_apply"], false);
    let prj = session.project().unwrap();
    assert_eq!(prj.cables, before.cables);
    assert_eq!(prj.pages[0].wires, before.pages[0].wires);
    assert_eq!(prj.pages[0].cable_defs.len(), 1);
}

#[test]
fn cable_definition_preview_and_apply_report_shortage_without_partial_changes() {
    let mut session = new_session();
    let prj = session.project_mut().unwrap();
    for i in 0..5 {
        prj.pages[0].wires.push(Wire { id: 100 + i, a: p(40. + i as f32 * 8., 40.), b: p(40. + i as f32 * 8., 100.), ..Default::default() });
    }
    prj.cables.push(Cable { id: 90, tag: "-W1".into(), cores: "BN BK GY GNYE".into(), ..Default::default() });
    prj.fix_next_id();
    let before = prj.clone();
    let args = json!({"page":"1", "points":[[36,60],[76,60]], "cable":"-W1"});
    let preview = run(&mut session, "preview_cable_definition", args.clone()).unwrap();
    assert_eq!(preview["crossed"], 5);
    assert_eq!(preview["free_cores"], 4);
    assert_eq!(preview["additional_cores"], 1);
    assert_eq!(preview["can_apply"], false);
    assert_eq!(session.project().unwrap(), &before);
    let result = run(&mut session, "add_cable_definition", args.clone()).unwrap();
    assert_eq!(result["assignment"]["unassigned"], 5);
    assert_eq!(session.project().unwrap().pages[0].wires, before.pages[0].wires);
    let apply = json!({"page":"1", "id":result["id"]});
    assert_eq!(run(&mut session, "apply_cable_definition", apply.clone()).unwrap()["changed"], false);
    session.project_mut().unwrap().pages[0].locked = true;
    assert!(run(&mut session, "preview_cable_definition", args).is_ok(), "preview can inspect released pages");
    assert!(run(&mut session, "apply_cable_definition", apply.clone()).is_err());
    session.project_mut().unwrap().pages[0].locked = false;
    session.project_mut().unwrap().cables[0].cores = "BN BK GY BU GNYE".into();
    let applied = run(&mut session, "apply_cable_definition", apply).unwrap();
    assert_eq!(applied["changed"], true);
    assert_eq!(applied["assignment"]["unassigned"], 0);
    assert_eq!(applied["assignment"]["assigned"], 5);
    let prj = session.project().unwrap();
    assert_eq!(Project::from_json(&prj.to_json()).unwrap(), *prj);
}

#[test]
fn macro_accessory_intent_resolves_parameters_and_preserves_existing_material() {
    let mut s=new_session();
    s.project_mut().unwrap().devices.insert("-X7".into(),openecraft_core::model::DeviceData {parts:vec![openecraft_core::model::PartRef {number:"LOCAL".into(),count:3,total:false}],..Default::default()});
    let m=json!({"name":"Accessories","clip":{
        "symbols":[{"id":1,"sym":"term","tag":"-X{UNIT}","label":"1"}],
        "devices":{"-X{UNIT}":{"parts":[{"number":"INCOMING","count":1},{"number":"EXTRA-{SIZE}","count":2,"total":true}]}},
        "device_part_additions":{"-X{UNIT}":["EXTRA-{SIZE}"]}
    }});
    let request=json!({"page":"1","macro":m.to_string(),"x":40,"y":40,"values":{"UNIT":"7","SIZE":"B"}});
    run(&mut s,"insert_macro",request.clone()).unwrap();run(&mut s,"insert_macro",request).unwrap();
    let parts=&s.project().unwrap().devices["-X7"].parts;
    assert_eq!(parts.len(),2);assert_eq!(parts[0].number,"LOCAL");assert_eq!(parts[0].count,3);
    assert_eq!(parts[1].number,"EXTRA-B");assert_eq!(parts[1].count,2);assert!(parts[1].total);
    let parsed:openecraft_core::macros::Macro=serde_json::from_value(m).unwrap();
    assert_eq!(parsed.placeholders(),["SIZE","UNIT"]);
}

#[test]
fn merging_definitions_preserves_local_symbols_and_reuses_typed_revisions() {
    use crate::builtin::testing::*;
    let mut session=demo_session();
    let original:openecraft_core::symlib::UserSymbol=serde_json::from_value(json!({"key":"user:reconcile","name":"Local edit","pins":[{"pos":{"x":0.1,"y":0},"label":"1"}]})).unwrap();
    session.project_mut().unwrap().symbols.push(original.clone());
    session.project_mut().unwrap().pages[0].symbols.push(SymbolInst {id:999999,sym:original.key.clone(),..Default::default()});
    let pages=session.project().unwrap().pages.clone();
    let source=json!({"key":"user:reconcile","name":"Source revision","pins":[{"pos":{"x":0.1000000001,"y":0},"label":"2"}]});
    let second=json!({"key":"user:reconcile","name":"Another revision","pins":[{"label":"3"}]});
    let args=json!({"definitions":{"items":[source,second]}});
    let first=run(&mut session,"merge_symbol_definitions",args.clone()).unwrap();
    assert_eq!(first["keys"],json!(["user:reconcile_import_1","user:reconcile_import_2"]));assert_eq!(first["added"],2);
    assert_eq!(session.project().unwrap().symbols.iter().find(|d|d.key==original.key).unwrap(),&original);
    assert_eq!(session.project().unwrap().pages,pages);
    let repeated=run(&mut session,"merge_symbol_definitions",args).unwrap();
    assert_eq!(repeated["keys"],first["keys"]);assert_eq!(repeated["added"],0);
    let exact=serde_json::to_value(&original).unwrap();
    let equivalent=json!({"key":"user:reconcile","name":"Local edit","pins":[{"pos":{"x":0.10000000149011612,"y":0},"label":"1"}]});
    let same=run(&mut session,"merge_symbol_definitions",json!({"definitions":{"items":[exact,equivalent]}})).unwrap();
    assert_eq!(same["keys"],json!(["user:reconcile","user:reconcile"]));assert_eq!(same["added"],0);
}

#[test]
fn definition_merge_validates_the_whole_batch_before_mutating_the_project() {
    use crate::builtin::testing::*;
    let mut session=demo_session();let baseline=session.project().unwrap().clone();
    for definitions in [json!({}),json!({"items":{}}),json!({"items":[{"key":"user:ok"},{"key":""}]}),
        json!({"items":[{"key":"user:ok"},{"key":"user:broken","pins":"invalid"}]})] {
        assert!(run(&mut session,"merge_symbol_definitions",json!({"definitions":definitions})).is_err());
        assert_eq!(session.project().unwrap(),&baseline);
    }
}

#[test]
fn placed_wire_labels_are_editable_through_the_registry_and_reject_invalid_layouts_atomically() {
    let mut s=crate::builtin::testing::new_session();
    let added=run(&mut s,"add_wire",json!({"page":"1","points":[[40,40],[80,40]]})).unwrap();
    let id=added["ids"][0].as_u64().unwrap();
    let labels=json!({"items":[{"kind":"Core","along":0.25,"offset":{"x":-0.5,"y":-0.25},"angle":-90}]});
    let changed=run(&mut s,"update_wire",json!({"page":"1","id":id,"core":"BN","hide_labels":true,"labels":labels})).unwrap();
    assert_eq!(changed["labels"][0]["kind"],"Core");
    let reopened=Project::from_json(&s.project().unwrap().to_json()).unwrap();
    let wire=&reopened.pages[0].wires[0];
    assert_eq!(wire.labels[0].text(wire),"BN");
    let before=s.project().unwrap().to_json();
    for invalid in [json!({"items":[{"along":1.1}]}),json!({"items":[{"size":0.1}]}),json!({"items":{}})] {
        assert!(run(&mut s,"update_wire",json!({"page":"1","id":id,"core":"Bad","labels":invalid})).is_err());
        assert_eq!(s.project().unwrap().to_json(),before);
    }
    let edited=run(&mut s,"update_wire",json!({"page":"1","id":id,"core":"BU"})).unwrap();
    assert_eq!(edited["labels"],changed["labels"]);
    assert_eq!(s.project().unwrap().pages[0].wires[0].labels[0].text(&s.project().unwrap().pages[0].wires[0]),"BU");
}

#[test]
fn per_wire_junction_policy_is_created_edited_and_reset_through_the_registry() {
    let mut s=crate::builtin::testing::new_session();
    let wire=run(&mut s,"add_wire",json!({"page":"1","points":[[40,40],[80,40]],"junction_policy":"explicit"})).unwrap();
    let id=wire["ids"][0].as_u64().unwrap();
    assert_eq!(s.project().unwrap().pages[0].wires[0].explicit_junctions,Some(true));
    assert!(!s.project().unwrap().pages[0].values.contains_key("page.explicit_wire_junctions"));
    let changed=run(&mut s,"update_wire",json!({"page":"1","id":id,"junction_policy":"implicit"})).unwrap();
    assert_eq!(changed["junction_policy"],"implicit");
    assert_eq!(Project::from_json(&s.project().unwrap().to_json()).unwrap().pages[0].wires[0].explicit_junctions,Some(false));
    let before=s.project().unwrap().to_json();
    assert!(run(&mut s,"update_wire",json!({"page":"1","id":id,"number":"Bad edit","junction_policy":"unknown"})).is_err());
    assert_eq!(s.project().unwrap().to_json(),before);
    run(&mut s,"update_wire",json!({"page":"1","id":id,"junction_policy":"inherit"})).unwrap();
    let reopened=Project::from_json(&s.project().unwrap().to_json()).unwrap();
    assert_eq!(reopened.pages[0].wires[0].explicit_junctions,None);
}

#[test]
fn queried_local_routes_return_native_wire_properties_and_reject_invalid_queries() {
    use openecraft_core::symlib::{UserPin,UserSymbol};
    let mut s=new_session();
    let prj=s.project_mut().unwrap();
    prj.symbols.push(UserSymbol {key:"user:route_point".into(),pins:vec![UserPin::default()],..Default::default()});
    for (id,x) in [(100,20.),(101,40.)] {
        prj.pages[0].symbols.push(SymbolInst {id,sym:"user:route_point".into(),pos:p(x,20.),..Default::default()});
    }
    prj.pages[0].wires.push(Wire {id:102,a:p(20.,20.),b:p(40.,20.),wire_type:"MKEM".into(),color:"GNYE".into(),cross_section:"10".into(),..Default::default()});
    let page=prj.pages[0].id;
    let result=run(&mut s,"trace_wire_routes",json!({"routes":{"pairs":[{"from":{"symbol":100,"pin":0},"to":{"symbol":101,"pin":0}},{"from":{"symbol":100,"pin":99},"to":{"symbol":101,"pin":0}}]}})).unwrap();
    assert_eq!(result[0]["route_traced"],true);
    assert_eq!(result[0]["wires"],json!([{"page":page,"id":102,"wire_type":"MKEM","color":"GNYE","cross_section":"10","number":""}]));
    assert_eq!(result[1]["route_traced"],false);
    assert!(run(&mut s,"trace_wire_routes",json!({"routes":{"pairs":[{}]}})).is_err());
    assert!(run(&mut s,"trace_wire_routes",json!({"routes":{}})).is_err());
}

#[test]
fn part_pictures_of_symbols_are_listed() {
    use openecraft_core::symbols::{PictureSource, Prim};
    let mut s = new_session();
    let corners = [p(0., 0.), p(20., 0.), p(20., 10.), p(0., 10.)];
    s.project_mut().unwrap().symbols.push(openecraft_core::symlib::UserSymbol {
        key: "user:picture".into(),
        prims: vec![
            Prim::PartPicture { source: PictureSource::Part(1), corners, name: String::new(), data: Default::default() },
            Prim::PartPicture { source: PictureSource::Function, corners, name: "none.png".into(), data: "AA==".to_string().into() },
        ],
        ..Default::default()
    });
    let defs = run(&mut s, "list_symbols", json!({"query":"user:picture"})).unwrap();
    let pictures = defs[0]["part_pictures"].as_array().unwrap();
    assert_eq!(pictures[0]["source"], json!({"part": 1}));
    assert_eq!(pictures[0]["fallback"], Value::Null);
    assert_eq!(pictures[1]["source"], "function");
    assert_eq!(pictures[1]["fallback"], "none.png");
    assert_eq!(pictures[1]["corners"][2], json!({"x": 20.0, "y": 10.0}));
}

#[test]
fn attribute_block_defaults_are_exposed_placed_and_editable_after_reopen() {
    use openecraft_core::symbols::{Anchor, BlockAlign, BlockRow, Prim, PropertyBlock};
    use openecraft_core::symlib::UserSymbol;
    let mut s = new_session();
    s.project_mut().unwrap().symbols.push(UserSymbol {
        key: "user:block_defaults".into(), show_tag: false,
        default_values: [("function.supplementary[2]".into(), "Library detail".into())].into_iter().collect(),
        prims: vec![Prim::PropertyBlock(PropertyBlock {
            rows: vec![BlockRow::Property("function.supplementary[2]".into())], pos: p(0., 0.), step: p(0., 3.), size: 2.5,
            anchor: Anchor::Left, angle: 0., align: BlockAlign::Start, color: None,
        })], ..Default::default()
    });
    let defs = run(&mut s, "list_symbols", json!({"query":"user:block_defaults"})).unwrap();
    assert_eq!(defs[0]["default_values"]["function.supplementary[2]"], "Library detail");
    assert_eq!(defs[0]["property_blocks"].as_array().unwrap().len(), 1);
    let placed = run(&mut s, "place_symbol", json!({"page":"1","symbol":"user:block_defaults","x":40,"y":40})).unwrap();
    assert!(page_svg(s.project().unwrap(), 0).contains("Library detail"));
    run(&mut s, "set_properties", json!({"object":format!("function:{}", placed["id"]),"values":{"function.supplementary[2]":"Edited detail"}})).unwrap();
    let prj = Project::from_json(&s.project().unwrap().to_json()).unwrap();
    let svg = page_svg(&prj, 0);
    assert!(svg.contains("Edited detail") && !svg.contains("Library detail"));
    let copy = openecraft_core::symlib::from_def(&prj.symbol("user:block_defaults").unwrap(), &prj.symbols);
    assert_eq!(copy.default_values, prj.symbols[0].default_values);
    assert_eq!(copy.prims, prj.symbols[0].prims);
}

#[test]
fn user_symbol_function_text_defaults_are_live_after_shared_placement_and_reopen() {
    use openecraft_core::symbols::{Anchor, FieldKind, Prim};
    use openecraft_core::symlib::UserSymbol;
    let mut s = new_session();
    s.project_mut().unwrap().symbols.push(UserSymbol {
        key: "user:function_default".into(), default_function_text: "Library default".into(), show_tag: false,
        prims: vec![Prim::Field { kind: FieldKind::FunctionText, pos: p(0., 0.), size: 2., anchor: Anchor::Left, angle: Some(0.) }],
        ..Default::default()
    });
    let defs = run(&mut s, "list_symbols", json!({"query":"user:function_default"})).unwrap();
    assert_eq!(defs[0]["default_function_text"], "Library default");
    let placed = run(&mut s, "place_symbol", json!({"page":"1","symbol":"user:function_default","x":40,"y":40})).unwrap();
    let prj = s.project().unwrap();
    assert_eq!(prj.pages[0].symbols[0].function_text, "Library default");
    assert!(page_svg(prj, 0).contains("Library default"));
    run(&mut s, "update_symbol", json!({"page":"1","id":placed["id"],"function_text":"Edited in project"})).unwrap();
    let reopened = Project::from_json(&s.project().unwrap().to_json()).unwrap();
    let svg = page_svg(&reopened, 0);
    assert!(svg.contains("Edited in project") && !svg.contains("Library default"));
    assert_eq!(reopened.symbols[0].default_function_text, "Library default");
    let copied = openecraft_core::symlib::from_def(&reopened.symbol("user:function_default").unwrap(), &reopened.symbols);
    assert_eq!(copied.default_function_text, "Library default");
}
use crate::builtin::testing::*;
use openecraft_core::analysis::Analysis;

#[test]
fn wire_annotation_visibility_is_editable_through_the_shared_command() {
    let mut s = new_session();
    let added = run(&mut s,"add_wire",json!({"page":"1","points":[[20,20],[80,20]]})).unwrap();
    let id = &added["ids"][0];
    let hidden = run(&mut s,"update_wire",json!({"page":"1","id":id,"number":"101","hide_labels":true})).unwrap();
    assert_eq!(hidden["hide_labels"],true);
    assert_eq!(run(&mut s,"update_wire",json!({"page":"1","id":id,"color":"BU"})).unwrap()["hide_labels"],true);
    let shown = run(&mut s,"update_wire",json!({"page":"1","id":id,"hide_labels":false})).unwrap();
    assert_eq!(shown["hide_labels"],false);
    assert_eq!(shown["number"],"101");
}

#[test]
fn native_wiring_connections_expose_stable_pin_identities() {
    let mut s = new_session();
    let a = run(&mut s,"place_symbol",json!({"page":"1","symbol":"coil","x":40,"y":40,"tag":"-K1"})).unwrap();
    let b = run(&mut s,"place_symbol",json!({"page":"1","symbol":"coil","x":40,"y":80,"tag":"-K2"})).unwrap();
    run(&mut s,"connect",json!({"page":"1","from":"-K1:A2","to":"-K2:A1"})).unwrap();
    let connections = run(&mut s,"list_connections",json!({})).unwrap();
    assert!(connections.as_array().unwrap().iter().any(|c| c["from"]["symbol"] == a["id"] && c["from"]["pin"] == 1 && c["to"]["symbol"] == b["id"] && c["to"]["pin"] == 0));
    s.project_mut().unwrap().pages[0].values.insert("page.use_drawn_wire_targets".into(),"true".into());
    let connections = run(&mut s,"list_connections",json!({})).unwrap();
    let connection=&connections[0];
    assert_eq!(connection["route_traced"],true);
    let (lo,hi)=if a["id"].as_u64()<b["id"].as_u64() {((&a,1),(&b,0))} else {((&b,0),(&a,1))};
    assert_eq!(connection["key"],format!("{}:{}-{}:{}",lo.0["id"],lo.1,hi.0["id"],hi.1),"the sorted pair of the connection points");
    let project=s.project().unwrap();
    let wires:Vec<_>=project.pages[0].wires.iter().map(|w|json!({"page":project.pages[0].id,"id":w.id})).collect();
    assert_eq!(connection["wires"],json!(wires));
}

#[test]
fn user_junction_paths_are_editable_and_invalid_changes_are_atomic() {
    use openecraft_core::symlib::{UserSymbol,UserPin};
    let mut s=new_session();
    s.project_mut().unwrap().symbols.push(UserSymbol {key:"user:paths".into(),func:Func::Junction,pins:vec![UserPin::default();3],..Default::default()});
    run(&mut s,"set_symbol_junction_paths",json!({"symbol":"user:paths","paths":{"links":[[0,1],[0,2]]}})).unwrap();
    let definitions=run(&mut s,"list_symbols",json!({"query":"user:paths"})).unwrap();
    assert_eq!(definitions[0]["directed_junction"],true);
    assert_eq!(definitions[0]["bridges"],json!([[0,1],[0,2]]));
    let before=s.project().unwrap().symbols[0].clone();
    for links in [json!([[0,3]]),json!([[1,1]]),json!([[-1,0]])] {
        assert!(run(&mut s,"set_symbol_junction_paths",json!({"symbol":"user:paths","paths":{"links":links}})).is_err());
        assert_eq!(s.project().unwrap().symbols[0],before);
    }
}

#[test]
fn user_pin_directions_are_editable_and_invalid_changes_are_atomic() {
    use openecraft_core::symlib::{UserSymbol,UserPin};
    let mut s=new_session();
    s.project_mut().unwrap().symbols.push(UserSymbol {key:"user:port".into(),pins:vec![UserPin::default()],..Default::default()});
    run(&mut s,"set_pin_connection_directions",json!({"symbol":"user:port","pin":0,"directions":"up,right"})).unwrap();
    let definitions=run(&mut s,"list_symbols",json!({"query":"user:port"})).unwrap();
    assert_eq!(definitions[0]["pin_directions"]["0"],3);
    let before=s.project().unwrap().symbols[0].clone();
    for (pin,directions) in [(1,"down"),(0,"unknown"),(-1,"up")] {
        assert!(run(&mut s,"set_pin_connection_directions",json!({"symbol":"user:port","pin":pin,"directions":directions})).is_err());
        assert_eq!(s.project().unwrap().symbols[0],before);
    }
    run(&mut s,"set_pin_connection_directions",json!({"symbol":"user:port","pin":0,"directions":"all"})).unwrap();
    assert!(s.project().unwrap().symbols[0].pin_directions.is_empty());
}

#[test]
fn reciprocal_ground_transfers_form_one_net_after_project_reopen() {
    let mut s=new_session();
    let contact=|number:&str,pos:&str,rule:&str|format!(r#"<O17 A1="17/{number}" A1261="0" A1262="13" A1263="0" A185="{number}"><P150 P20013="Q"/><P11 P20406="X1"/><S40x1201 A762="{pos}"/><S61x183 A1061="0" A1063="0"><S16x1062 A161="1" A163="{rule}"/></S61x183></O17>"#);
    let xml=format!(r#"<EplanPxfRoot Name="drive" Type="WindowMacro"><MacroVariant MacroFuncType="1" VariantId="0" ReferencePoint="0/0/0"><ESymLib ID="0" Name="SPECIAL"/>{}{}{}</MacroVariant></EplanPxfRoot>"#,contact("1","0/0","&quot;X1:2&quot;"),contact("2","8/0","&quot;X1:1&quot;"),contact("3","16/0",""));
    let imported=run(&mut s,"import_ema",json!({"xml":xml})).unwrap();
    run(&mut s,"place_symbol",json!({"page":"1","symbol":imported["variants"][0]["symbol"]["key"],"x":80,"y":80,"rotation":90,"tag":"-Q1"})).unwrap();
    run(&mut s,"place_symbol",json!({"page":"1","symbol":"coil","x":144,"y":80,"tag":"-K1"})).unwrap();
    run(&mut s,"connect",json!({"page":"1","from":"-Q1:X1.1","to":"-K1:A1"})).unwrap();
    let prj=Project::from_json(&s.project().unwrap().to_json()).unwrap();
    let net=openecraft_core::netlist::Netlist::build(&prj,false);
    let drive=prj.pages[0].symbols[0].id;let coil=prj.pages[0].symbols[1].id;
    assert_eq!(net.pin_net[&(drive,1)],net.pin_net[&(coil,0)]);
    assert_ne!(net.pin_net[&(drive,2)],net.pin_net[&(coil,0)]);
}

#[test]
fn imported_contact_can_be_placed_and_wired() {
    let mut s = new_session();
    let xml = r#"<EplanPxfRoot Type="WindowMacro" Name="input"><MacroVariant MacroFuncType="1" VariantId="0" ReferencePoint="0/0/0"><ESymLib ID="0" Name="SPECIAL"/><O17 A185="1" A1261="0" A1262="13" A1263="0"><S61x183 A1061="1"/><S40x1201 A762="8/-8"/></O17></MacroVariant></EplanPxfRoot>"#;
    let report = run(&mut s, "import_ema", json!({"xml":xml})).unwrap();
    assert_eq!(report["added"], 1);
    let key = &report["variants"][0]["symbol"]["key"];
    run(&mut s, "place_symbol", json!({"page":"1","x":80,"y":80,"tag":"-A1","symbol":key,"rotation":90})).unwrap();
    run(&mut s, "place_symbol", json!({"page":"1","x":140,"y":80,"tag":"-K1","symbol":"coil"})).unwrap();
    assert!(run(&mut s, "connect", json!({"page":"1","from":"-A1:1","to":"-K1:A1"})).is_ok());
    let project = Project::from_json(&s.project().unwrap().to_json()).unwrap();
    let net = openecraft_core::netlist::Netlist::build(&project, false);
    let symbols = &project.pages[0].symbols;
    assert_eq!(net.pin_net[&(symbols[0].id, 0)], net.pin_net[&(symbols[1].id, 0)]);
    assert_eq!(symbols[0].pins, ["1"]);
    assert!(page_svg(&project, 0).contains("<circle"));
}

/// Messages of the project checks (like the `check` tool of the command line).
fn issues(s: &mut Session) -> Vec<String> {
    let prj = s.project().unwrap();
    s.plugins.check(prj, &Analysis::build(prj)).into_iter().map(|i| i.message()).collect()
}

#[test]
fn symbols_take_the_device_of_a_given_tag() {
    let mut s = new_session();
    let coil = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 101, "y": 99 })).unwrap();
    assert_eq!(coil["tag"], "-K1");
    assert_eq!((coil["x"].as_f64(), coil["y"].as_f64()), (Some(100.0), Some(100.0)), "snapped to the grid");
    let first = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "no", "x": 60, "y": 60, "tag": "-K1" })).unwrap();
    let second = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "no", "x": 80, "y": 60, "tag": "-K1" })).unwrap();
    let pins = |v: &Value| v["pins"].as_array().unwrap().iter().map(|p| p["pin"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(pins(&first), ["13", "14"]);
    assert_eq!(pins(&second), ["23", "24"]);
    let next = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 140, "y": 100, "rotation": 90 })).unwrap();
    assert_eq!(next["tag"], "-K2");
    assert_eq!(next["rotation"], 90);

    assert!(run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 0, "y": 0, "rotation": 45 })).is_err());
    assert!(run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "nonsense", "x": 0, "y": 0 })).is_err());
    let listed = run(&mut s, "list_symbols", json!({ "category": "coils" })).unwrap();
    assert!(listed.as_array().unwrap().iter().any(|d| d["key"] == "coil"));
}

/// Issue 823: a short tag given on a page with a location takes the page's structure, like
/// an automatic tag and like the tag of a device box.
#[test]
fn a_given_short_tag_takes_the_structure_of_the_page() {
    let mut s = new_session();
    run(&mut s, "set_page", json!({ "page": "1", "location": "MP" })).unwrap();
    let given = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "cb1", "x": 80, "y": 80, "tag": "-F2" })).unwrap();
    assert_eq!(given["tag"], "+MP-F2");
    let automatic = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "cb1", "x": 240, "y": 80 })).unwrap();
    assert_eq!(automatic["tag"], "+MP-F3", "counted on from +MP-F2");
    let other = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 80, "y": 160, "tag": "+P1-K1" })).unwrap();
    assert_eq!(other["tag"], "+P1-K1", "a given location stays");
    let aux = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "no", "x": 120, "y": 160, "tag": "-K1" })).unwrap();
    assert_eq!(aux["tag"], "+MP-K1", "not the device of +P1-K1");
    let lamp = run(&mut s, "place_part", json!({ "page": "1", "part": "GEN.LMP-GN-24", "x": 160, "y": 160, "tag": "-P5" })).unwrap();
    assert_eq!(lamp["tag"], "+MP-P5");
    let id = other["id"].as_u64().unwrap();
    let moved = run(&mut s, "update_symbol", json!({ "page": "1", "id": id, "tag": "-K3" })).unwrap();
    assert_eq!(moved["tag"], "+MP-K3");
    let prj = s.project().unwrap();
    let tags: BTreeSet<&str> = prj.pages[0].symbols.iter().map(|s| s.tag.as_str()).filter(|t| !t.is_empty()).collect();
    assert!(tags.iter().all(|t| t.starts_with("+MP-")), "{tags:?}");
}

#[test]
fn connect_wires_connection_points() {
    let mut s = new_session();
    run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 100, "y": 100 })).unwrap();
    run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "no", "x": 60, "y": 60, "tag": "-K1" })).unwrap();
    assert!(issues(&mut s).iter().any(|m| m.contains("-K1:A1")));
    let wire = run(&mut s, "connect", json!({ "page": "1", "from": "-K1:A1", "to": "-K1:13" })).unwrap();
    assert_eq!(wire["ids"].as_array().unwrap().len(), 2, "one corner");
    assert!(!issues(&mut s).iter().any(|m| m.contains("-K1:A1") || m.contains("-K1:13")));

    assert!(run(&mut s, "connect", json!({ "page": "1", "from": "-K1:X9", "to": "-K1:14" })).unwrap_err().contains("No connection point"));
    assert!(run(&mut s, "connect", json!({ "page": "1", "from": "K1", "to": "-K1:14" })).is_err());
}

#[test]
fn ambiguous_connection_points_need_an_id() {
    let mut s = new_session();
    let a = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "term", "x": 40, "y": 40, "tag": "-X1" })).unwrap();
    let b = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "term", "x": 80, "y": 40, "tag": "-X1" })).unwrap();
    assert_eq!((a["label"].as_str(), b["label"].as_str()), (Some("1"), Some("2")), "terminal numbers");
    assert_eq!(a["pins"][1]["pin"], "2", "points without designation are numbered");
    let pin = "1";
    let err = run(&mut s, "connect", json!({ "page": "1", "from": format!("-X1:{pin}"), "to": format!("-X1:{pin}") })).unwrap_err();
    assert!(err.contains("ambiguous"), "{err}");
    let by_id = format!("#{}:{pin}", a["id"]);
    let prj = s.project().unwrap();
    assert!(pin_position(prj, &prj.symbol_table(), &prj.pages[0], &by_id).is_ok());
}

#[test]
fn a_connection_point_of_a_terminal_is_found_as_the_reports_name_it() {
    let mut s = new_session();
    for x in [40, 80] {
        run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "term", "x": x, "y": 40, "tag": "-X1" })).unwrap();
    }
    // Both terminals have a point 2: the strip alone does not say which.
    assert!(run(&mut s, "connect", json!({ "page": "1", "from": "-X1:2", "to": "-X1:2:2" })).is_err());
    run(&mut s, "connect", json!({ "page": "1", "from": "-X1:1:2", "to": "-X1:2:2" })).unwrap();
    let w = &s.project().unwrap().pages[0].wires[0];
    assert_eq!((w.a.x.min(w.b.x), w.a.x.max(w.b.x)), (40.0, 80.0));
}

#[test]
fn a_terminal_on_a_block_is_found_by_its_key_alone() {
    // 1 and 1@2 on its block: -X1:1 is the bottom terminal, -X1:1@2 the one on level 2.
    let mut s = new_session();
    for x in [40, 80] {
        run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "term", "x": x, "y": 40, "tag": "-X1" })).unwrap();
    }
    let prj = s.project_mut().unwrap();
    let base = prj.pages[0].symbols[0].id;
    let up = &mut prj.pages[0].symbols[1];
    (up.label, up.level, up.block) = ("1".into(), Some(2), base);
    let prj = s.project().unwrap();
    let at = |spec: &str| pin_position(prj, &prj.symbol_table(), &prj.pages[0], spec).map(|p| p.pos.x);
    assert_eq!((at("-X1:1:2"), at("-X1:1@2:2")), (Ok(40.0), Ok(80.0)));
}

#[test]
fn items_move_with_their_wires_and_can_be_deleted() {
    let mut s = new_session();
    let coil = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 100, "y": 100 })).unwrap();
    let a1 = (coil["pins"][0]["x"].as_f64().unwrap(), coil["pins"][0]["y"].as_f64().unwrap());
    let wire = run(&mut s, "add_wire", json!({ "page": "1", "points": [[a1.0, a1.1], [a1.0, 40]] })).unwrap();
    let id = coil["id"].as_u64().unwrap();
    run(&mut s, "move_items", json!({ "page": "1", "ids": [id], "dx": 0, "dy": 8 })).unwrap();
    let page = run(&mut s, "get_page", json!({ "page": "1" })).unwrap();
    assert_eq!(page["symbols"][0]["y"], 108.0);
    assert_eq!(page["wires"][0]["from"], json!([a1.0, a1.1 + 8.0]), "wire end follows");

    run(&mut s, "update_wire", json!({ "page": "1", "id": wire["ids"][0], "number": "W1", "color": "BU" })).unwrap();
    assert_eq!(run(&mut s, "get_page", json!({ "page": "1" })).unwrap()["wires"][0]["number"], "W1");
    run(&mut s, "add_text", json!({ "page": "1", "x": 20, "y": 20, "text": "Hello" })).unwrap();

    assert!(run(&mut s, "delete_items", json!({ "page": "1", "ids": [999] })).is_err());
    assert_eq!(run(&mut s, "delete_items", json!({ "page": "1", "ids": [id] })).unwrap()["deleted"], 1);
    assert_eq!(run(&mut s, "list_pages", json!({})).unwrap()[0]["symbols"], 0);
}

#[test]
fn locked_pages_are_not_changed() {
    let mut s = new_session();
    s.project_mut().unwrap().pages[0].locked = true;
    let err = run(&mut s, "add_text", json!({ "page": "1", "x": 0, "y": 0, "text": "x" })).unwrap_err();
    assert!(err.contains("released pages 1") && err.contains("start_revision"), "{err}");
}

/// Regression: a number typed for a wire goes to the definition points of its connection,
/// so a point on a released page refuses it.
#[test]
fn a_number_typed_is_refused_for_a_point_on_a_released_page() {
    let mut prj = Project::new_default();
    let mut second = prj.pages[0].clone();
    (second.id, second.name) = (prj.new_id(), "2".into());
    prj.pages.push(second);
    let def = prj.symbol("intr").unwrap();
    let pin = def.pin_world(0, p(100.0, 100.0), 0, false);
    let mut wires = Vec::new();
    for pi in 0..2 {
        let (sid, wid) = (prj.new_id(), prj.new_id());
        prj.pages[pi].symbols.push(SymbolInst { id: sid, sym: "intr".into(), label: "X1".into(), pos: p(100.0, 100.0), ..Default::default() });
        prj.pages[pi].wires.push(Wire { id: wid, a: pin, b: p(pin.x, pin.y - 40.0), ..Default::default() });
        wires.push(wid);
    }
    let mut cd = ConnDef { id: prj.new_id(), pos: p(pin.x, pin.y - 20.0), number: "W7".into(), ..Default::default() };
    cd.bind(&prj.pages[1].wires);
    prj.pages[1].conn_defs.push(cd);
    prj.pages[1].locked = true;
    let open = openecraft_core::netlist::Netlist::build(&prj, false);
    assert_eq!(openecraft_core::wirenum::unit_of_wire(&prj, &open, wires[0]).unwrap().wires.len(), 2, "one connection over both pages");
    let mut s = crate::builtin::testing::with_project(prj);
    let err = run(&mut s, "update_wire", json!({ "page": "1", "id": wires[0], "number": "W8" })).unwrap_err();
    assert!(err.contains("released pages 2"), "{err}");
    let prj = s.project().unwrap();
    assert_eq!(prj.pages[1].conn_defs[0].number, "W7");
    assert!(prj.pages[0].conn_defs.is_empty(), "no point placed for the number");
    // Other values are still taken.
    run(&mut s, "update_wire", json!({ "page": "1", "id": wires[0], "color": "BU" })).unwrap();
}

/// Regression: a connection without a point gets one on its label wire; on a released page
/// that wire refuses the number typed on another page.
#[test]
fn a_number_typed_is_refused_where_its_point_would_go_on_a_released_page() {
    let mut prj = Project::new_default();
    let mut second = prj.pages[0].clone();
    (second.id, second.name) = (prj.new_id(), "2".into());
    prj.pages.push(second);
    let def = prj.symbol("intr").unwrap();
    let pin = def.pin_world(0, p(100.0, 100.0), 0, false);
    let mut wires = Vec::new();
    for pi in 0..2 {
        let (sid, wid) = (prj.new_id(), prj.new_id());
        prj.pages[pi].symbols.push(SymbolInst { id: sid, sym: "intr".into(), label: "X1".into(), pos: p(100.0, 100.0), ..Default::default() });
        prj.pages[pi].wires.push(Wire { id: wid, a: pin, b: p(pin.x, pin.y - 40.0), ..Default::default() });
        wires.push(wid);
    }
    prj.pages[0].locked = true;
    let name = prj.pages[0].name.clone();
    let mut s = crate::builtin::testing::with_project(prj);
    let err = run(&mut s, "update_wire", json!({ "page": "2", "id": wires[1], "number": "W8" })).unwrap_err();
    assert!(err.contains(&format!("released pages {name}")), "{err}");
    assert!(s.project().unwrap().pages.iter().all(|pg| pg.conn_defs.is_empty()), "no point placed");
    // Unlocked, the point goes there.
    s.project_mut().unwrap().pages[0].locked = false;
    let done = run(&mut s, "update_wire", json!({ "page": "2", "id": wires[1], "number": "W8" })).unwrap();
    assert_eq!(done["number"], "W8");
    assert_eq!(s.project().unwrap().pages[0].conn_defs[0].number, "W8");
    let colored = run(&mut s, "update_wire", json!({ "page": "2", "id": wires[1], "color": "BU" })).unwrap();
    assert_eq!(colored["number"], "W8", "read from the connection, the point is on another page");
}

#[test]
fn routing_autoconnect_and_definitions() {
    let mut s = new_session();
    run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "no", "x": 40, "y": 40 })).unwrap();
    let coil = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 40, "y": 80 })).unwrap();
    let auto = run(&mut s, "autoconnect", json!({ "page": "1" })).unwrap();
    assert_eq!(auto["ids"].as_array().unwrap().len(), 1);
    // A route around the coil to another coil beside it.
    run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 120, "y": 80, "tag": "-K9" })).unwrap();
    let from = format!("#{}:A2", coil["id"]);
    let routed = run(&mut s, "route", json!({ "page": "1", "from": from, "to": "-K9:A2" })).unwrap();
    assert!(!routed["ids"].as_array().unwrap().is_empty());
    let wire = routed["ids"][0].as_u64().unwrap();
    let pts = routed["points"].as_array().unwrap();
    let (x, y) = (pts[0][0].as_f64().unwrap() as f32, pts[0][1].as_f64().unwrap() as f32);
    let (x1, y1) = (pts[1][0].as_f64().unwrap() as f32, pts[1][1].as_f64().unwrap() as f32);
    let cd = run(&mut s, "add_connection_definition", json!({ "page": "1", "x": (x + x1) / 2.0, "y": (y + y1) / 2.0, "number": "W5", "color": "BU" })).unwrap();
    assert!(cd["wires_changed"].as_u64().unwrap() >= 1);
    let prj = s.project().unwrap();
    let w = prj.pages[0].wires.iter().find(|w| w.id == wire).unwrap();
    assert_eq!(w.color, "BU");
    let open = openecraft_core::netlist::Netlist::build(prj, false);
    assert_eq!(openecraft_core::wirenum::number_of(prj, &open.nets[open.wire_net[&wire]]), "W5");
    // The answers give the number of the point.
    assert_eq!(run(&mut s, "update_wire", json!({ "page": "1", "id": wire })).unwrap()["number"], "W5");
    let page = run(&mut s, "get_page", json!({ "page": "1" })).unwrap();
    assert!(page["wires"].as_array().unwrap().iter().any(|w| w["id"] == wire && w["number"] == "W5"), "{page}");
    // A number typed for the wire is the point's too.
    assert_eq!(run(&mut s, "update_wire", json!({ "page": "1", "id": wire, "number": "W6" })).unwrap()["number"], "W6");
    let prj = s.project().unwrap();
    assert_eq!(openecraft_core::wirenum::number_of(prj, &open.nets[open.wire_net[&wire]]), "W6");
    assert!(run(&mut s, "add_connection_definition", json!({ "page": "1", "x": 300, "y": 10 })).is_err());
    // Placed by its line: bound to it at the share given.
    let placed = run(&mut s, "place_definition_point", json!({ "page": "1", "line": wire, "t": 0.5, "color": "RD" })).unwrap();
    let prj = s.project().unwrap();
    let c = prj.pages[0].conn_defs.iter().find(|c| Some(c.id) == placed["id"].as_u64()).unwrap();
    let w = prj.pages[0].wires.iter().find(|w| w.id == wire).unwrap();
    assert_eq!((c.line, c.t, c.pos), (wire, 0.5, w.a + (w.b - w.a) * 0.5));
    assert_eq!(w.color, "BU", "the point placed there first wins: as near the source, lower ID");
    for t in [-0.1, 1.5] {
        assert!(run(&mut s, "place_definition_point", json!({ "page": "1", "line": wire, "t": t })).unwrap_err().contains("0 to 1"));
    }
    assert_eq!(run(&mut s, "place_definition_point", json!({ "page": "1", "line": 999_999, "t": 0.5 })).unwrap_err(), "No wire with id 999999");
    // On no line: a connection not drawn yet, from one coil to the other (F06.8).
    let k9 = s.project().unwrap().pages[0].symbols.iter().find(|x| x.tag == "-K9").unwrap().id;
    let (from, to) = (format!("{}:0", coil["id"]), format!("{k9}:0"));
    let planned = run(&mut s, "place_definition_point", json!({ "page": "1", "line": 0, "from": from, "to": to, "number": "W42" })).unwrap();
    assert_eq!(planned["wires_changed"], 0);
    let listed = run(&mut s, "list_connections", json!({})).unwrap();
    let key = openecraft_core::model::connection::ConnectionKey::new((coil["id"].as_u64().unwrap(), 0), (k9, 0)).to_string();
    let c = listed.as_array().unwrap().iter().find(|c| c["key"] == key.as_str()).unwrap();
    assert_eq!((c["number"].as_str(), c["wires"].as_array().map(Vec::len)), (Some("W42"), Some(0)));
    assert_eq!(c["from"]["symbol"], coil["id"]);
    // Planned again, ends swapped: the same point takes the new number.
    let again = run(&mut s, "place_definition_point", json!({ "page": "1", "line": 0, "from": to, "to": from, "number": "W43" })).unwrap();
    assert_eq!(again["id"], planned["id"]);
    let points: Vec<&ConnDef> = s.project().unwrap().pages.iter().flat_map(|pg| &pg.conn_defs).filter(|c| c.planned().is_some()).collect();
    assert_eq!(points.iter().map(|c| c.number.as_str()).collect::<Vec<_>>(), ["W43"]);
    assert!(run(&mut s, "place_definition_point", json!({ "page": "1", "line": 0, "from": from, "to": from })).unwrap_err().contains("two different"));
    assert_eq!(run(&mut s, "place_definition_point", json!({ "page": "1", "line": 0, "from": from, "to": "999999:0" })).unwrap_err(), "No connection point 999999:0");

    let cable = run(&mut s, "add_cable_definition", json!({ "page": "1", "points": [[30, 60], [50, 60]] })).unwrap();
    assert_eq!(cable["cores"].as_array().unwrap().len(), 1);
    assert!(run(&mut s, "add_cable_definition", json!({ "page": "1", "points": [[30, 60], [50, 60]], "cable": "W 99" })).is_err());
}

#[test]
fn texts_with_style_placeholders_and_links() {
    let mut s = new_session();
    let t = run(
        &mut s,
        "add_text",
        json!({ "page": "1", "x": 100, "y": 100, "text": "Pump {page.name}", "angle": 90, "align": "center", "valign": "middle", "bold": true, "width": 40, "link": "https://example.org", "path_function": true }),
    )
    .unwrap();
    assert_eq!((t["angle"].as_f64(), t["align"].as_str(), t["valign"].as_str(), t["bold"].as_bool()), (Some(90.0), Some("center"), Some("middle"), Some(true)));
    let id = t["id"].as_u64().unwrap();
    assert!(run(&mut s, "update_text", json!({ "page": "1", "id": id, "align": "sideways" })).is_err());
    let t = run(&mut s, "update_text", json!({ "page": "1", "id": id, "italic": true, "angle": -90, "text": "Motor" })).unwrap();
    assert_eq!((t["italic"].as_bool(), t["angle"].as_f64(), t["text"].as_str(), t["bold"].as_bool()), (Some(true), Some(270.0), Some("Motor"), Some(true)));
    let item = s.project().unwrap().pages[0].texts.iter().find(|t| t.id == id).cloned().unwrap();
    assert!(item.path_function && item.link == "https://example.org" && item.width == 40.0);
    assert_eq!(run(&mut s, "update_text", json!({ "page": "1", "id": 999 })).unwrap_err(), "No text with id 999");
}

#[test]
fn arrow_heads_are_set_at_the_ends_of_open_shapes() {
    let mut s = new_session();
    let page = &mut s.project_mut().unwrap().pages[0];
    let line = Shape { id: 9001, b: p(40.0, 0.0), ..Default::default() };
    let rect = Shape { id: 9002, kind: ShapeKind::Rect, b: p(40.0, 20.0), ..Default::default() };
    page.graphics_mut().shapes_mut().extend([line, rect]);
    let r = run(&mut s, "set_shape_arrows", json!({ "page": "1", "id": 9001, "end": "Filled" })).unwrap();
    assert_eq!((r["start"].as_str(), r["end"].as_str()), (Some("none"), Some("filled")));
    let r = run(&mut s, "set_shape_arrows", json!({ "page": "1", "id": 9001, "start": "open" })).unwrap();
    assert_eq!((r["start"].as_str(), r["end"].as_str()), (Some("open"), Some("filled")));
    let shape = |s: &crate::builtin::testing::Session| s.project().unwrap().pages[0].graphics().shapes().iter().find(|x| x.id == 9001).cloned().unwrap();
    assert_eq!((shape(&s).start_arrow, shape(&s).end_arrow), (LineEnd::Open, LineEnd::Filled));
    assert!(run(&mut s, "set_shape_arrows", json!({ "page": "1", "id": 9001, "start": "none", "end": "barbed" })).unwrap_err().contains("barbed"));
    assert_eq!(shape(&s).start_arrow, LineEnd::Open, "a refused call changes nothing");
    assert!(run(&mut s, "set_shape_arrows", json!({ "page": "1", "id": 9002, "end": "open" })).is_err());
    assert_eq!(run(&mut s, "set_shape_arrows", json!({ "page": "1", "id": 999, "end": "open" })).unwrap_err(), "No shape with id 999");
    run(&mut s, "set_shape_arrows", json!({ "page": "1", "id": 9001, "start": "none", "end": "none" })).unwrap();
    assert_eq!((shape(&s).start_arrow, shape(&s).end_arrow), (LineEnd::None, LineEnd::None));
}
#[test]
fn the_segment_table_of_a_shape_is_read_and_typed() {
    let mut s = new_session();
    let page = &mut s.project_mut().unwrap().pages[0];
    let poly = Shape { id: 9001, kind: ShapeKind::Polyline, pts: vec![p(10.0, 10.0), p(40.0, 10.0), p(40.0, 30.0)], ..Default::default() };
    let arc = Shape { id: 9002, kind: ShapeKind::Arc, a: p(100.0, 100.0), b: p(110.0, 100.0), sweep: 90.0, ..Default::default() };
    let rect = Shape { id: 9003, kind: ShapeKind::Rect, a: p(200.0, 100.0), b: p(240.0, 120.0), ..Default::default() };
    page.graphics_mut().shapes_mut().extend([poly, arc, rect]);
    let t = run(&mut s, "get_shape_segments", json!({ "page": "1", "id": 9001 })).unwrap();
    assert_eq!(t["points"].as_array().unwrap().len(), 3);
    assert_eq!((t["segments"][1]["length"].as_f64(), t["segments"][1]["angle"].as_f64()), (Some(20.0), Some(270.0)));
    let t = run(&mut s, "set_shape_segment", json!({ "page": "1", "id": 9001, "segment": 1, "length": 20, "angle": 90 })).unwrap();
    assert_eq!((t["points"][1]["x"].as_f64(), t["points"][1]["y"].as_f64()), (Some(10.0), Some(-10.0)));
    let t = run(&mut s, "set_shape_point", json!({ "page": "1", "id": 9001, "point": 3, "x": 50, "y": 50 })).unwrap();
    assert_eq!(t["points"][2]["x"].as_f64(), Some(50.0));
    let t = run(&mut s, "insert_shape_point", json!({ "page": "1", "id": 9001, "segment": 1 })).unwrap();
    assert_eq!(t["points"].as_array().unwrap().len(), 4);
    let t = run(&mut s, "remove_shape_point", json!({ "page": "1", "id": 9001, "point": 2 })).unwrap();
    assert_eq!(t["points"].as_array().unwrap().len(), 3);
    assert_eq!(run(&mut s, "set_shape_point", json!({ "page": "1", "id": 9001, "point": 4, "x": 0, "y": 0 })).unwrap_err(), "No point 4 (1 to 3)");
    assert_eq!(run(&mut s, "insert_shape_point", json!({ "page": "1", "id": 9001, "segment": 0 })).unwrap_err(), "No segment 0 (1 to 2)");
    run(&mut s, "remove_shape_point", json!({ "page": "1", "id": 9001, "point": 1 })).unwrap();
    assert!(run(&mut s, "remove_shape_point", json!({ "page": "1", "id": 9001, "point": 1 })).is_err(), "two points stay");
    // Arcs take their angles.
    let t = run(&mut s, "set_arc_angles", json!({ "page": "1", "id": 9002, "start": 90, "end": 180 })).unwrap();
    assert_eq!((t["start_angle"].as_f64(), t["end_angle"].as_f64(), t["sweep"].as_f64()), (Some(90.0), Some(180.0), Some(90.0)));
    assert!(run(&mut s, "set_arc_angles", json!({ "page": "1", "id": 9001, "start": 0 })).is_err());
    // The sides of a rectangle follow its corners.
    assert!(run(&mut s, "set_shape_segment", json!({ "page": "1", "id": 9003, "segment": 1, "length": 10 })).is_err());
    let t = run(&mut s, "set_shape_point", json!({ "page": "1", "id": 9003, "point": 1, "x": 0, "y": 0 })).unwrap();
    assert_eq!((t["points"][1]["x"].as_f64(), t["points"][1]["y"].as_f64()), (Some(-20.0), Some(-10.0)));
    assert_eq!(run(&mut s, "get_shape_segments", json!({ "page": "1", "id": 999 })).unwrap_err(), "No shape with id 999");
}


#[test]
fn align_distribute_and_copy() {
    let mut s = new_session();
    let ids: Vec<u64> = [(40, 40), (100, 60), (160, 48)]
        .iter()
        .map(|(x, y)| run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": x, "y": y })).unwrap()["id"].as_u64().unwrap())
        .collect();
    assert_eq!(run(&mut s, "align_items", json!({ "page": "1", "ids": ids, "align": "top" })).unwrap()["moved"], 2);
    assert!(run(&mut s, "align_items", json!({ "page": "1", "ids": ids, "align": "diagonal" })).is_err());
    let ys: Vec<f32> = s.project().unwrap().pages[0].symbols.iter().map(|s| s.pos.y).collect();
    assert_eq!(ys, [40.0, 40.0, 40.0]);
    assert_eq!(run(&mut s, "distribute_items", json!({ "page": "1", "ids": ids })).unwrap()["moved"], 0, "already even");
    let copied = run(&mut s, "copy_items", json!({ "page": "1", "ids": [ids[0]], "count": 2, "dx": 0, "dy": 40 })).unwrap();
    assert_eq!(copied["ids"].as_array().unwrap().len(), 2);
    assert_eq!(s.project().unwrap().pages[0].symbols.len(), 5);
}

#[test]
fn positions_tags_and_wires_are_checked() {
    let mut s = new_session();
    let err = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": -5000, "y": -5000 })).unwrap_err();
    assert!(err.contains("outside the page"), "{err}");
    assert!(run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 1e12, "y": 100 })).is_err());
    assert!(run(&mut s, "add_text", json!({ "page": "1", "x": 500, "y": 10, "text": "x" })).is_err());
    assert!(run(&mut s, "add_wire", json!({ "page": "1", "points": [[10, 10], [900, 10]] })).is_err());
    // An empty tag is the next free one; tags need their prefix and no separators.
    let coil = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 100, "y": 100, "tag": "" })).unwrap();
    assert_eq!(coil["tag"], "-K1");
    for tag in ["K 1;<x>", "S7", "-K;5"] {
        assert!(run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 120, "y": 100, "tag": tag })).is_err(), "{tag}");
        assert!(run(&mut s, "rename_device", json!({ "old": "-K1", "new": tag })).is_err(), "{tag}");
    }
    let err = run(&mut s, "rename_device", json!({ "old": "-K1", "new": "" })).unwrap_err();
    assert!(err.contains("must not be empty"), "{err}");
    assert!(run(&mut s, "update_symbol", json!({ "page": "1", "id": coil["id"], "x": -40 })).is_err());
    // Wires without length and a point connected to itself are refused.
    assert!(run(&mut s, "add_wire", json!({ "page": "1", "points": [[10, 10], [10, 10]] })).unwrap_err().contains("no length"));
    assert!(run(&mut s, "connect", json!({ "page": "1", "from": "-K1:A1", "to": "-K1:A1" })).is_err());
    assert!(run(&mut s, "set_page", json!({ "page": "1", "name": " " })).is_err());
}

#[test]
fn symbols_outside_the_page_are_reported() {
    let mut s = new_session();
    run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 100, "y": 100 })).unwrap();
    s.project_mut().unwrap().pages[0].symbols[0].pos = p(-500.0, 40.0);
    assert!(issues(&mut s).iter().any(|m| m == "-K1 lies outside page 1"), "{:?}", issues(&mut s));
}

#[test]
fn positions_are_named_as_given_and_items_stay_on_the_page() {
    let mut s = new_session();
    let err = run(&mut s, "add_wire", json!({ "page": "1", "points": [[10, 10], [900, 10]] })).unwrap_err();
    assert!(err.contains("900 / 10 mm"), "{err}");
    let err = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 1e308, "y": 100 })).unwrap_err();
    assert!(err.contains("1e308") && !err.contains("inf"), "{err}");
    let coil = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 100, "y": 100 })).unwrap();
    let ids = json!([coil["id"]]);
    let before = s.project().unwrap().clone();
    assert!(run(&mut s, "move_items", json!({ "page": "1", "ids": ids, "dx": 1000, "dy": 0 })).unwrap_err().contains("leave the page"));
    assert!(run(&mut s, "copy_items", json!({ "page": "1", "ids": ids, "count": 1000, "dx": 40, "dy": 0 })).is_err());
    assert!(run(&mut s, "copy_items", json!({ "page": "1", "ids": ids, "count": 0, "dx": 40, "dy": 0 })).is_err());
    assert!(run(&mut s, "copy_items", json!({ "page": "1", "ids": ids, "count": 20, "dx": 40, "dy": 0 })).unwrap_err().contains("leave the page"));
    assert_eq!(s.project().unwrap(), &before, "refused commands change nothing");
    // Text heights and wire lengths are refused out of range, not corrected.
    assert!(run(&mut s, "add_text", json!({ "page": "1", "x": 20, "y": 20, "text": "x", "size": -5 })).is_err());
    assert!(run(&mut s, "add_text", json!({ "page": "1", "x": 20, "y": 20, "text": "x", "size": 0 })).is_err());
    assert_eq!(run(&mut s, "add_text", json!({ "page": "1", "x": 20, "y": 20, "text": "x", "size": 2.5 })).unwrap()["size"], 2.5);
}

#[test]
fn wires_do_not_short_circuit_a_function() {
    let mut s = new_session();
    run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 100, "y": 100 })).unwrap();
    for tool in ["connect", "route"] {
        let err = run(&mut s, tool, json!({ "page": "1", "from": "-K1:A1", "to": "-K1:A2" })).unwrap_err();
        assert!(err.contains("short-circuit"), "{tool}: {err}");
    }
    // Poles of a multi-pole symbol may be bridged (star point of a star contactor).
    run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "main3", "x": 200, "y": 100, "tag": "-Q1" })).unwrap();
    assert!(run(&mut s, "connect", json!({ "page": "1", "from": "-Q1:2", "to": "-Q1:4" })).is_ok());
}

#[test]
fn definitions_need_wires_and_known_values() {
    let mut s = new_session();
    let w = run(&mut s, "add_wire", json!({ "page": "1", "points": [[40, 40], [40, 120]] })).unwrap();
    assert!(run(&mut s, "add_cable_definition", json!({ "page": "1", "points": [[100, 100], [100, 100]] })).unwrap_err().contains("no length"));
    assert!(run(&mut s, "add_cable_definition", json!({ "page": "1", "points": [[100, 80], [200, 80]] })).unwrap_err().contains("crosses no wire"));
    assert!(run(&mut s, "add_cable_definition", json!({ "page": "1", "points": [[20, 80], [60, 80]] })).is_ok());
    assert_eq!(run(&mut s, "add_connection_definition", json!({ "page": "1", "x": 200, "y": 200 })).unwrap_err(), "No wire at 200 / 200 mm");
    let id = w["ids"][0].clone();
    assert!(run(&mut s, "update_wire", json!({ "page": "1", "id": id, "color": "notacolor" })).unwrap_err().starts_with("Unknown wire colour notacolor"));
    assert!(run(&mut s, "update_wire", json!({ "page": "1", "id": id, "cross_section": "abc" })).unwrap_err().starts_with("Not a cross-section"));
    assert_eq!(run(&mut s, "update_wire", json!({ "page": "1", "id": id, "color": "gn/ye", "cross_section": "1,5 mm²" })).unwrap()["color"], "gn/ye");
    assert!(run(&mut s, "update_wire", json!({ "page": "1", "id": id, "length": -1 })).is_err());
    let changed = run(&mut s, "update_wire", json!({ "page": "1", "id": id, "wire_type": "MKEM" })).unwrap();
    assert_eq!(changed["wire_type"], "MKEM");
    assert_eq!(s.project().unwrap().pages[0].wires[0].wire_type, "MKEM");
    assert_eq!(run(&mut s, "update_wire", json!({ "page": "1", "id": id, "wire_type": "" })).unwrap()["wire_type"], "");
}

#[test]
fn parts_are_placed_as_new_devices() {
    let mut s = new_session();
    let lamp = run(&mut s, "place_part", json!({ "page": "1", "part": "GEN.LMP-GN-24", "x": 100, "y": 100 })).unwrap();
    assert_eq!(lamp["part"], "GEN.LMP-GN-24");
    let tag = lamp["tag"].as_str().unwrap().to_string();
    assert!(tag.starts_with("-P"), "{tag}");
    let pins: Vec<&str> = lamp["pins"].as_array().unwrap().iter().map(|p| p["pin"].as_str().unwrap()).collect();
    assert_eq!(pins, ["X1", "X2"]);
    let prj = s.project().unwrap();
    assert!(prj.parts.iter().any(|p| p.number == "GEN.LMP-GN-24"), "copied into the project parts");
    assert_eq!(prj.devices[&tag].parts[0].number, "GEN.LMP-GN-24");
    assert!(run(&mut s, "place_part", json!({ "page": "1", "part": "NO.SUCH-PART", "x": 0, "y": 0 })).is_err());
}

/// Issue 834: a symbol of the project (here an imported KiCad one) with the connection
/// points of the part's function is placed with the part; other ones name the cause.
#[test]
fn parts_are_placed_with_a_project_symbol_of_their_connection_points() {
    const LIBRARY: &str = r#"(kicad_symbol_lib (version 20211014) (generator issue_test)
  (symbol "TEST_CB1" (in_bom yes) (on_board yes)
    (property "Reference" "Q" (id 0) (at 2.54 0 0) (effects (font (size 1.27 1.27))))
    (symbol "TEST_CB1_0_1" (rectangle (start -0.635 0.635) (end 0.635 -0.635) (stroke (width 0.1) (type default)) (fill (type none))))
    (symbol "TEST_CB1_1_1"
      (pin passive line (at 0 1.27 270) (length 0.635) (name "~" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
      (pin passive line (at 0 -1.27 90) (length 0.635) (name "~" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))))
  (symbol "TEST_3" (in_bom yes) (on_board yes)
    (symbol "TEST_3_1_1"
      (pin passive line (at 0 2.54 270) (length 0.635) (name "~" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
      (pin passive line (at 0 0 270) (length 0.635) (name "~" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))
      (pin passive line (at 0 -2.54 90) (length 0.635) (name "~" (effects (font (size 1.27 1.27)))) (number "3" (effects (font (size 1.27 1.27))))))))"#;
    let mut s = new_session();
    let keys = run(&mut s, "import_kicad_symbols", json!({ "symbols": LIBRARY, "library": "Test" })).unwrap()["keys"].clone();
    let key = |name: &str| keys.as_array().unwrap().iter().filter_map(Value::as_str).find(|k| k.ends_with(name)).unwrap().to_string();
    let (cb, three) = (key("test_cb1"), key("test_3"));
    let placed = run(&mut s, "place_part", json!({ "page": "1", "part": "GEN.MCB-1P-C6", "variant": cb, "x": 160, "y": 80 })).unwrap();
    assert_eq!(placed["symbol"], cb.as_str());
    assert_eq!(placed["part"], "GEN.MCB-1P-C6");
    let pins: Vec<&str> = placed["pins"].as_array().unwrap().iter().map(|p| p["pin"].as_str().unwrap()).collect();
    assert_eq!(pins, ["1", "2"]);
    let tag = placed["tag"].as_str().unwrap();
    assert_eq!(s.project().unwrap().devices[tag].parts[0].number, "GEN.MCB-1P-C6");
    let wrong = run(&mut s, "place_part", json!({ "page": "1", "part": "GEN.MCB-1P-C6", "variant": three, "x": 200, "y": 80 })).unwrap_err();
    assert!(wrong.contains("(1 2 3)") && wrong.contains("(1 2)"), "{wrong}");
    let unknown = run(&mut s, "place_part", json!({ "page": "1", "part": "GEN.MCB-1P-C6", "variant": "user:nothing", "x": 240, "y": 80 })).unwrap_err();
    assert!(unknown.contains("user:nothing") && !unknown.contains("no function with a symbol"), "{unknown}");
}
#[test]
fn insert_macro_installs_portable_custom_symbols() {
    let mut session = new_session();
    let m = json!({"name":"Portable", "clip":{
        "symbol_defs":[{"key":"user:portable", "name":"Portable drawing"}],
        "symbols":[{"id":1,"sym":"user:portable","pos":{"x":0,"y":0}}]
    }});
    let result = run(&mut session,"insert_macro",json!({"page":"1","macro":m.to_string(),"x":40,"y":40})).unwrap();
    assert_eq!(result["symbol_definitions"],1);
    let project = session.project().unwrap();
    assert_eq!(project.symbols[0].key,"user:portable");
    assert_eq!(project.pages[0].symbols[0].pos,p(40.,40.));
}

#[test]
fn insert_macro_resolves_portable_graphics_and_assignments_through_the_registry() {
    let mut session=new_session();
    let m=json!({"name":"Parameterized","clip":{
        "symbol_defs":[{"key":"user:param","default_function_text":"{LOAD}","pins":[{"label":"{PIN}"}],
            "prims":[{"Text":{"pos":{"x":0,"y":0},"text":"{LOAD}","size":2,"anchor":"Left"}}]}],
        "symbols":[{"id":1,"sym":"user:param","tag":"-X{UNIT}","pins":["{PIN}"],"values":{"function.part_number":"{ARTICLE}"}}],
        "devices":{"-X{UNIT}":{"parts":[{"number":"{ARTICLE}","count":1}]}},"parts":[{"number":"{ARTICLE}"}]
    }});
    let request=json!({"page":"1","macro":m.to_string(),"x":40,"y":40,
        "values":{"LOAD":"Pump","PIN":"13","UNIT":"7","ARTICLE":"A1"}});
    run(&mut session,"insert_macro",request).unwrap();
    let project=session.project().unwrap();let symbol=&project.pages[0].symbols[0];
    assert_eq!(symbol.pins,["13"]);assert_eq!(symbol.values["function.part_number"],"A1");
    let definition=project.symbols.iter().find(|d|d.key==symbol.sym).unwrap();
    assert_eq!(definition.default_function_text,"Pump");assert_eq!(definition.pins[0].label,"13");
    let symbols::Prim::Text {text,..}=&definition.prims[0] else {panic!()};assert_eq!(text,"Pump");
    assert_eq!(project.devices[&symbol.tag].parts[0].number,"A1");
    let before=project.clone();
    assert!(run(&mut session,"insert_macro",json!({"page":"1","macro":m.to_string(),"x":40,"y":40,"values":{"LOAD":1}})).is_err());
    assert_eq!(*session.project().unwrap(),before);
}

#[test]
fn native_net_membership_is_available_through_plugins() {
    let mut session = new_session();
    let first = run(&mut session,"place_symbol",json!({"page":"1","symbol":"coil","x":40,"y":40,"tag":"-K1"})).unwrap();
    let second = run(&mut session,"place_symbol",json!({"page":"1","symbol":"coil","x":80,"y":40,"tag":"-K2"})).unwrap();
    run(&mut session,"connect",json!({"page":"1","from":"-K1:A1","to":"-K2:A1"})).unwrap();
    let nets = run(&mut session,"list_nets",json!({"bridge_terminals":false})).unwrap();
    let pins = nets["pins"].as_array().unwrap();
    let net = |id: &Value| pins.iter().find(|p| p["symbol"]==*id && p["pin"]==0).unwrap()["net"].clone();
    assert_eq!(net(&first["id"]),net(&second["id"]));
    let points=nets["connection_points"].as_array().unwrap();
    assert!(points.iter().any(|point|point["symbol"]==first["id"] && point["pin"]==0 && point["net"]==net(&first["id"])));
}

#[test]
fn t_junctions_route_the_wires_of_a_connection() {
    let mut s = new_session();
    for (tag, x, y) in [("-K1", 60, 70), ("-K2", 140, 70), ("-K3", 100, 90)] {
        run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": x, "y": y, "tag": tag })).unwrap();
    }
    run(&mut s, "add_wire", json!({ "page": "1", "points": [[60, 66], [60, 60], [140, 60], [140, 66]] })).unwrap();
    run(&mut s, "add_wire", json!({ "page": "1", "points": [[100, 60], [100, 86]] })).unwrap();
    let err = run(&mut s, "add_t_junction", json!({ "page": "1", "x": 80, "y": 60 })).unwrap_err();
    assert!(err.contains("No three wires"), "{err}");
    assert!(run(&mut s, "add_t_junction", json!({ "page": "1", "x": 100, "y": 60, "direction": "sideways" })).is_err());
    assert!(run(&mut s, "add_t_junction", json!({ "page": "1", "x": 100, "y": 60, "variant": 5 })).is_err());
    let j = run(&mut s, "add_t_junction", json!({ "page": "1", "x": 100, "y": 60 })).unwrap();
    assert_eq!((j["direction"].as_str(), j["variant"].as_i64(), j["fits"].as_bool()), (Some("down"), Some(3), Some(true)), "{j}");
    let wires = |v: &Value| v["wires"].as_array().unwrap().iter().map(|w| format!("{}>{}", w["from"].as_str().unwrap(), w["to"].as_str().unwrap())).collect::<Vec<_>>();
    assert_eq!(wires(&j), ["-K3:A1>-K1:A1", "-K3:A1>-K2:A1"]);
    let id = j["id"].clone();
    let j = run(&mut s, "update_connection_symbol", json!({ "page": "1", "id": id, "variant": 1, "dot": true })).unwrap();
    assert_eq!(wires(&j), ["-K1:A1>-K2:A1", "-K1:A1>-K3:A1"]);
    assert_eq!(j["dot"], true);
    let list = run(&mut s, "list_connection_symbols", json!({})).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["routing"], "Source on the left, first target on the right, second target below");
    assert!(run(&mut s, "update_connection_symbol", json!({ "page": "1", "id": 999_999, "variant": 2 })).unwrap_err().contains("No connection symbol"));
    assert!(run(&mut s, "update_connection_symbol", json!({ "page": "1", "id": id, "arms": "down left" })).is_err(), "a T-junction has no arms parameter");
    let wrong = run(&mut s, "update_connection_symbol", json!({ "page": "1", "id": id, "direction": "up" })).unwrap();
    assert_eq!(wrong["fits"], false);
    assert!(issues(&mut s).iter().any(|m| m.contains("does not fit")));
    run(&mut s, "delete_items", json!({ "page": "1", "ids": [id] })).unwrap();
    assert!(run(&mut s, "list_connection_symbols", json!({ "page": "1" })).unwrap().as_array().unwrap().is_empty());
}

#[test]
fn corners_are_wired_in_by_the_automatic_connections() {
    let mut s = new_session();
    // A contact above the corner, a coil to its right: their pins face the corner's arms.
    run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "no", "x": 60, "y": 40, "tag": "-S1" })).unwrap();
    run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 120, "y": 80, "rotation": 90, "tag": "-K1" })).unwrap();
    assert!(run(&mut s, "add_corner", json!({ "page": "1", "x": 60, "y": 80, "arms": "down sideways" })).is_err());
    assert!(run(&mut s, "add_corner", json!({ "page": "1", "x": 60, "y": 80, "arms": "left right" })).unwrap_err().contains("vertical and one horizontal"));
    let c = run(&mut s, "add_corner", json!({ "page": "1", "x": 60, "y": 80, "arms": "up right", "autoconnect": true })).unwrap();
    assert_eq!(c["kind"], "corner");
    assert_eq!(c["arms"], json!(["up", "right"]));
    assert_eq!(c["wires_drawn"], 2, "{c}");
    assert_eq!(c["fits"], true);
    let wires = c["wires"].as_array().unwrap();
    assert_eq!(wires.len(), 1, "one connection -S1 – -K1 through the corner: {wires:?}");
    let id = c["id"].clone();
    assert!(run(&mut s, "update_connection_symbol", json!({ "page": "1", "id": id, "variant": 2 })).unwrap_err().contains("has no variant"));
    let turned = run(&mut s, "update_connection_symbol", json!({ "page": "1", "id": id, "arms": "down left" })).unwrap();
    assert_eq!((turned["arms"].clone(), turned["fits"].as_bool()), (json!(["down", "left"]), Some(false)));
    assert!(run(&mut s, "add_corner", json!({ "page": "1", "x": 60, "y": 80 })).unwrap_err().contains("already"));
    assert!(issues(&mut s).iter().any(|m| m.contains("Corner on page 1 does not fit")));
    // Without arms given the corner takes the two wires at its point.
    let again = run(&mut s, "add_corner", json!({ "page": "1", "x": 100, "y": 120 })).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again["fits"], false, "no wires at that point, the default arms are used: {again}");
    assert_eq!(again["arms"], json!(["down", "right"]));
}

#[test]
fn crossings_and_bridges_connect_four_wires() {
    let mut s = new_session();
    for (tag, x, y, rot) in [("-K1", 100, 36, 0), ("-K2", 100, 84, 0), ("-K3", 76, 60, 90), ("-K4", 124, 60, 90)] {
        run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": x, "y": y, "tag": tag, "rotation": rot })).unwrap();
    }
    run(&mut s, "add_wire", json!({ "page": "1", "points": [[100, 40], [100, 80]] })).unwrap();
    run(&mut s, "add_wire", json!({ "page": "1", "points": [[80, 60], [120, 60]] })).unwrap();
    let wires = |v: &Value| v["wires"].as_array().unwrap().iter().map(|w| format!("{}>{}", w["from"].as_str().unwrap(), w["to"].as_str().unwrap())).collect::<Vec<_>>();
    assert!(run(&mut s, "add_crossing", json!({ "page": "1", "x": 100, "y": 60, "line": "diagonal" })).is_err());
    assert!(run(&mut s, "add_crossing", json!({ "page": "1", "x": 100, "y": 60, "variant": 3 })).is_err());
    let c = run(&mut s, "add_crossing", json!({ "page": "1", "x": 100, "y": 60 })).unwrap();
    assert_eq!((c["kind"].as_str(), c["line"].as_str(), c["variant"].as_i64(), c["fits"].as_bool()), (Some("crossing"), Some("vertical"), Some(2), Some(true)), "{c}");
    assert_eq!(wires(&c), ["-K1:A2>-K2:A1", "-K1:A2>-K3:A1", "-K2:A1>-K4:A2"]);
    assert_eq!(c["links"], json!([["up", "down"], ["up", "left"], ["down", "right"]]));
    let id = c["id"].clone();
    let c = run(&mut s, "update_connection_symbol", json!({ "page": "1", "id": id, "line": "horizontal", "variant": 1, "dot": true })).unwrap();
    assert_eq!(wires(&c), ["-K3:A1>-K4:A2", "-K3:A1>-K2:A1", "-K4:A2>-K1:A2"]);
    assert!(run(&mut s, "update_connection_symbol", json!({ "page": "1", "id": id, "direction": "up" })).unwrap_err().contains("has no direction"));
    run(&mut s, "delete_items", json!({ "page": "1", "ids": [id] })).unwrap();
    assert!(run(&mut s, "add_bridge", json!({ "page": "1", "x": 100, "y": 60, "direction": "sideways" })).is_err());
    let b = run(&mut s, "add_bridge", json!({ "page": "1", "x": 100, "y": 60, "direction": "left" })).unwrap();
    assert_eq!((b["kind"].as_str(), b["direction"].as_str(), b["fits"].as_bool()), (Some("bridge"), Some("left"), Some(true)), "{b}");
    assert_eq!(wires(&b), ["-K3:A1>-K4:A2", "-K3:A1>-K1:A2", "-K3:A1>-K2:A1"]);
    assert!(run(&mut s, "update_connection_symbol", json!({ "page": "1", "id": b["id"], "variant": 1 })).unwrap_err().contains("has no variant"));
    let b = run(&mut s, "update_connection_symbol", json!({ "page": "1", "id": b["id"], "direction": "down", "dot": true })).unwrap();
    assert_eq!(wires(&b)[0], "-K2:A1>-K1:A2");
    assert_eq!(run(&mut s, "list_connection_symbols", json!({})).unwrap().as_array().unwrap().len(), 1);
}

#[test]
fn connection_point_designations_are_placed_and_reset() {
    let mut s = new_session();
    let coil = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 100, "y": 100, "rotation": 90 })).unwrap();
    let id = coil["id"].clone();
    let auto = run(&mut s, "place_pin_label", json!({ "page": "1", "id": id, "pin": "A2" })).unwrap();
    assert_eq!(auto["auto"], true);
    let placed = run(&mut s, "place_pin_label", json!({ "page": "1", "id": id, "pin": "A2", "side": "below", "dx": 1, "dy": 2 })).unwrap();
    assert_eq!((placed["auto"].clone(), placed["side"].clone()), (json!(false), json!("below")), "{placed}");
    let sym = s.project().unwrap().pages[0].symbols[0].clone();
    assert_eq!(sym.pin_placement(1).side, Some(LabelSide::Right), "stored in the orientation of the symbol");
    assert!((auto["x"].as_f64().unwrap() - placed["x"].as_f64().unwrap()).abs() > 0.5);
    // Kept in the saved project, the designations themselves stay.
    let prj = Project::from_json(&s.project().unwrap().to_json()).unwrap();
    assert_eq!(prj.pages[0].symbols[0].pin_placements, sym.pin_placements);
    assert_eq!(prj.pages[0].symbols[0].pins, ["A1", "A2"]);
    let reset = run(&mut s, "place_pin_label", json!({ "page": "1", "id": id, "pin": "A2", "side": "auto" })).unwrap();
    assert_eq!(reset, auto);
    assert!(s.project().unwrap().pages[0].symbols[0].pin_placements.is_empty());
    assert!(run(&mut s, "place_pin_label", json!({ "page": "1", "id": id, "pin": "A3" })).unwrap_err().contains("A3"));
    assert!(run(&mut s, "place_pin_label", json!({ "page": "1", "id": id, "pin": "A1", "side": "up" })).unwrap_err().contains("up"));
}

#[test]
fn designations_of_poles_on_one_point_are_placed_together() {
    use openecraft_core::symlib::{UserPin, UserSymbol};
    let mut s = new_session();
    let prj = s.project_mut().unwrap();
    let (top, bottom) = (p(0.0, -4.0), p(0.0, 4.0));
    prj.symbols.push(UserSymbol {
        key: "user:poles".into(),
        pins: [top, bottom, top, bottom].iter().enumerate().map(|(i, q)| UserPin { pos: *q, label: (i + 1).to_string(), internal: false }).collect(),
        ..Default::default()
    });
    prj.pages[0].symbols.push(SymbolInst { id: 999999, sym: "user:poles".into(), pos: p(100.0, 100.0), pins: ["1", "2", "3", "4"].map(String::from).to_vec(), ..Default::default() });
    let placed = run(&mut s, "place_pin_label", json!({ "page": "1", "id": 999999, "pin": "3", "side": "right" })).unwrap();
    assert_eq!((placed["auto"].clone(), placed["side"].clone()), (json!(false), json!("right")), "{placed}");
    let sym = s.project().unwrap().pages[0].symbols.iter().find(|x| x.id == 999999).unwrap().clone();
    assert_eq!(sym.pin_placement(0).side, Some(LabelSide::Right), "stored on the first pin of the point");
    assert!(sym.pin_placement(2).is_auto());
}

#[test]
fn contact_images_are_placed_at_the_bottom_or_by_hand_and_reset() {
    let mut s = new_session();
    let relay = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "ol3", "x": 100, "y": 100, "tag": "-F1" })).unwrap();
    let id = relay["id"].clone();
    assert!(run(&mut s, "place_contact_image", json!({ "page": "1", "id": id })).unwrap_err().contains("no contact image"));
    run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "nc", "x": 300, "y": 60, "tag": "-F1" })).unwrap();
    let auto = run(&mut s, "place_contact_image", json!({ "page": "1", "id": id })).unwrap();
    assert_eq!((auto["place"].as_str(), auto["by_hand"].as_bool(), auto["rows"].as_u64()), (Some("auto"), Some(false), Some(1)), "{auto}");
    let bottom = run(&mut s, "place_contact_image", json!({ "page": "1", "id": id, "place": "bottom" })).unwrap();
    assert_eq!(bottom["place"].as_str(), Some("bottom"));
    assert!(bottom["y"].as_f64().unwrap() > auto["y"].as_f64().unwrap() + 100.0, "{bottom}");
    let placed = run(&mut s, "place_contact_image", json!({ "page": "1", "id": id, "x": -20, "y": 30 })).unwrap();
    assert_eq!((placed["by_hand"].as_bool(), placed["x"].as_f64(), placed["y"].as_f64()), (Some(true), Some(80.0), Some(130.0)), "{placed}");
    // Kept in the saved project.
    let prj = Project::from_json(&s.project().unwrap().to_json()).unwrap();
    assert_eq!(prj.pages[0].symbols[0].contact_image_offset, Some(p(-20.0, 30.0)));
    let reset = run(&mut s, "place_contact_image", json!({ "page": "1", "id": id, "place": "auto" })).unwrap();
    assert_eq!(reset, auto);
    assert!(run(&mut s, "place_contact_image", json!({ "page": "1", "id": id, "place": "top" })).is_err());
}

#[test]
fn interruption_texts_are_placed_on_a_side_or_by_hand() {
    let mut s = new_session();
    let a = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "intr", "x": 200, "y": 80, "rotation": 270, "label": "L1_OUT" })).unwrap()["id"].as_u64().unwrap();
    let b = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "intr", "x": 200, "y": 88, "rotation": 270, "label": "L2_OUT" })).unwrap()["id"].as_u64().unwrap();
    let coil = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 80, "y": 80 })).unwrap()["id"].as_u64().unwrap();

    let r = run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [a, b, coil], "side": "above" })).unwrap();
    let points = r["points"].as_array().unwrap();
    assert_eq!(points.len(), 2, "only the interruption points");
    assert!(points.iter().all(|p| p["side"] == "above" && p["label"]["align"] == "right" && p["xref"]["align"] == "left" && p["label"]["y"].as_f64().unwrap() < 0.0));

    let r = run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [a], "xref_x": 12, "xref_y": -2 })).unwrap();
    assert_eq!((r["points"][0]["xref"]["x"].as_f64(), r["points"][0]["xref"]["y"].as_f64()), (Some(12.0), Some(-2.0)));
    let prj = Project::from_json(&s.project().unwrap().to_json()).unwrap();
    let placed = prj.pages[0].symbols.iter().find(|x| x.id == a).unwrap();
    assert_eq!(placed.xref_place.map(|t| t.offset), Some(openecraft_core::geom::p(12.0, -2.0)), "kept on saving");
    assert!(placed.label_place.is_none());

    let r = run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [a], "side": "auto" })).unwrap();
    assert_eq!(r["points"][0]["xref"]["align"], "right", "below the conductor, ending at the connection point");
    assert!(s.project().unwrap().pages[0].symbols.iter().all(|x| !x.texts_placed() || x.id == b));
    assert!(run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [a], "side": "diagonal" })).is_err());
    assert!(run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [coil], "side": "left" })).is_err());
}

#[test]
fn cable_core_texts_are_placed_and_reset() {
    let mut s = new_session();
    let wire = run(&mut s, "add_wire", json!({ "page": "1", "points": [[30, 60], [90, 60]] })).unwrap();
    let id = wire["ids"][0].clone();
    run(&mut s, "add_cable_definition", json!({ "page": "1", "points": [[50, 55], [50, 65]] })).unwrap();
    let w = run(&mut s, "update_wire", json!({ "page": "1", "id": id, "core_offset": [[2, -1.5]], "cable_offset": [[0, -3]] })).unwrap();
    assert_eq!((w["core_offset"].clone(), w["cable_offset"].clone()), (json!([2.0, -1.5]), json!([0.0, -3.0])));
    let w = run(&mut s, "update_wire", json!({ "page": "1", "id": id, "core_offset": [] })).unwrap();
    assert_eq!((w["core_offset"].clone(), w["cable_offset"].clone()), (Value::Null, json!([0.0, -3.0])));
    assert_eq!(run(&mut s, "get_page", json!({ "page": "1" })).unwrap()["wires"][0]["cable_offset"], json!([0.0, -3.0]));
}

#[test]
fn wire_settings_are_shown_and_changed() {
    let mut s = new_session();
    let shown = run(&mut s, "wire_settings", json!({})).unwrap();
    assert_eq!(shown, json!({ "jump": "none", "jump_wire": "vertical", "tee": "dot", "reroute": false, "warn_moved": false, "source_by": "placement" }));
    let changed = run(&mut s, "wire_settings", json!({ "jump": "Arc", "jump_wire": "horizontal", "tee": "large_dot", "reroute": true, "warn_moved": true })).unwrap();
    assert_eq!(changed, json!({ "jump": "arc", "jump_wire": "horizontal", "tee": "large_dot", "reroute": true, "warn_moved": true, "source_by": "placement" }));
    let w = &s.project().unwrap().wire_settings;
    assert_eq!((w.jump, w.jump_wire, w.tee, w.reroute), (JumpStyle::Arc, JumpWire::Horizontal, TeeStyle::LargeDot, true));
    assert!(run(&mut s, "wire_settings", json!({ "jump": "loop" })).is_err());
    assert!(run(&mut s, "wire_settings", json!({ "tee": "ring" })).is_err());
    assert_eq!(s.project().unwrap().wire_settings.jump, JumpStyle::Arc);
}

#[test]
fn a_moved_wire_keeps_its_connection_unless_told_and_a_wire_end_leaves_it() {
    let mut s = new_session();
    let coil = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 100, "y": 100 })).unwrap();
    let pin = (coil["pins"][0]["x"].as_f64().unwrap(), coil["pins"][0]["y"].as_f64().unwrap());
    let wire = run(&mut s, "add_wire", json!({ "page": "1", "points": [[pin.0, pin.1], [pin.0 + 40.0, pin.1]] })).unwrap();
    let id = wire["ids"][0].clone();
    run(&mut s, "move_items", json!({ "page": "1", "ids": [id], "dx": 0, "dy": -8 })).unwrap();
    let page = run(&mut s, "get_page", json!({ "page": "1" })).unwrap();
    let wires = page["wires"].as_array().unwrap();
    assert_eq!(wires.len(), 2, "a leg from the connection point: {wires:?}");
    assert!(wires.iter().any(|w| w["from"] == json!([pin.0, pin.1]) || w["to"] == json!([pin.0, pin.1])));

    run(&mut s, "move_items", json!({ "page": "1", "ids": [id], "dx": 0, "dy": -8, "keep_connections": false })).unwrap();
    let page = run(&mut s, "get_page", json!({ "page": "1" })).unwrap();
    assert_eq!(page["wires"].as_array().unwrap().len(), 2, "no further leg");

    let out = run(&mut s, "move_wire_end", json!({ "page": "1", "id": id, "end": "to", "x": pin.0 + 60.0, "y": pin.1 - 16.0 })).unwrap();
    assert_eq!(out["wires"][0]["to"], json!([pin.0 + 60.0, pin.1 - 16.0]));
    assert!(run(&mut s, "move_wire_end", json!({ "page": "1", "id": id, "end": "middle", "x": 0, "y": 0 })).unwrap_err().contains("middle"));
    assert!(run(&mut s, "move_wire_end", json!({ "page": "1", "id": 9999, "end": "from", "x": 20, "y": 20 })).is_err());
}

#[test]
fn turned_and_mirrored_symbols_keep_their_wires() {
    let mut s = new_session();
    let placed = run(&mut s, "place_symbol", json!({"page":"1","symbol":"main3","x":100,"y":100,"tag":"-Q1"})).unwrap();
    run(&mut s, "place_symbol", json!({"page":"1","symbol":"main3","x":100,"y":160,"tag":"-Q2"})).unwrap();
    for (a, b) in [("2", "1"), ("4", "3"), ("6", "5")] {
        run(&mut s, "connect", json!({"page":"1","from":format!("-Q1:{a}"),"to":format!("-Q2:{b}")})).unwrap();
    }
    let nets = |s: &Session| {
        let prj = s.project().unwrap();
        let net = openecraft_core::netlist::Netlist::build(prj, false);
        let (q1, q2) = (prj.pages[0].symbols[0].id, prj.pages[0].symbols[1].id);
        // Connection points 2, 4, 6 of -Q1 to 1, 3, 5 of -Q2.
        [(3, 0), (4, 1), (5, 2)].map(|(a, b)| net.pin_net.get(&(q1, a)).is_some_and(|n| net.pin_net.get(&(q2, b)) == Some(n)))
    };
    assert_eq!(nets(&s), [true; 3]);
    for (rotation, mirror) in [(0, true), (90, true), (0, false)] {
        let out = run(&mut s, "update_symbol", json!({"page":"1","id":placed["id"],"rotation":rotation,"mirror":mirror})).unwrap();
        assert_eq!((out["rotation"].as_u64(), out["mirror"].as_bool()), (Some(rotation), Some(mirror)));
        assert_eq!(nets(&s), [true; 3], "{rotation} {mirror}");
    }
    assert!(run(&mut s, "update_symbol", json!({"page":"1","id":placed["id"],"rotation":45})).is_err());
}

#[test]
fn imported_symbols_are_scaled_with_their_wires_and_keep_their_texts() {
    use openecraft_core::symbols::{Anchor, Prim};
    use openecraft_core::symlib::{UserPin, UserSymbol};
    let mut s = new_session();
    s.project_mut().unwrap().symbols.push(UserSymbol {
        key: "user:big".into(),
        prims: vec![Prim::Line { a: p(0., -16.), b: p(0., 16.), dashed: false }, Prim::Text { pos: p(4., 0.), text: "BIG".into(), size: 2.5, anchor: Anchor::Left, angle: None, color: None }],
        pins: vec![UserPin { pos: p(0., -16.), label: "1".into(), internal: false }, UserPin { pos: p(0., 16.), label: "2".into(), internal: false }],
        ..Default::default()
    });
    let placed = run(&mut s, "place_symbol", json!({"page":"1","symbol":"user:big","x":80,"y":80,"tag":"-A1"})).unwrap();
    run(&mut s, "place_symbol", json!({"page":"1","x":140,"y":80,"tag":"-K1","symbol":"coil"})).unwrap();
    run(&mut s, "connect", json!({"page":"1","from":"-A1:1","to":"-K1:A1"})).unwrap();
    let out = run(&mut s, "update_symbol", json!({"page":"1","id":placed["id"],"scale":0.5})).unwrap();
    assert_eq!(out["scale"], 0.5);
    assert_eq!((out["pins"][0]["y"].as_f64(), out["pins"][1]["y"].as_f64()), (Some(72.0), Some(88.0)));
    let project = Project::from_json(&s.project().unwrap().to_json()).unwrap();
    let net = openecraft_core::netlist::Netlist::build(&project, false);
    let symbols = &project.pages[0].symbols;
    assert_eq!(net.pin_net[&(symbols[0].id, 0)], net.pin_net[&(symbols[1].id, 0)], "the wire still ends at the connection point");
    assert!(page_svg(&project, 0).contains("BIG"));
    assert!(run(&mut s, "update_symbol", json!({"page":"1","id":placed["id"],"scale":50})).is_err(), "out of range");
}

#[test]
fn built_in_symbols_take_their_own_scale_and_refuse_others_unchanged() {
    let mut s = new_session();
    let placed = run(&mut s, "place_symbol", json!({"page":"1","x":140,"y":80,"tag":"-K1","symbol":"coil"})).unwrap();
    // The scale it reports, sent back with a move: it moves.
    let moved = run(&mut s, "update_symbol", json!({"page":"1","id":placed["id"],"x":160,"scale":placed["scale"]})).unwrap();
    assert_eq!((moved["x"].as_f64(), moved["scale"].as_f64()), (Some(160.0), Some(1.0)));
    // Another scale is refused before anything changes.
    assert!(run(&mut s, "update_symbol", json!({"page":"1","id":placed["id"],"x":200,"scale":2})).is_err());
    assert_eq!(s.project().unwrap().pages[0].symbols[0].pos.x, 160.0);
}

#[test]
fn a_cable_definition_names_the_new_cable() {
    let mut s = new_session();
    run(&mut s, "add_wire", json!({ "page": "1", "points": [[40, 40], [40, 120]] })).unwrap();
    run(&mut s, "add_wire", json!({ "page": "1", "points": [[48, 40], [48, 120]] })).unwrap();
    let cable = run(&mut s, "add_cable_definition", json!({ "page": "1", "points": [[32, 80], [56, 80]], "cable": "-W7" })).unwrap();
    assert_eq!(cable["cable"], "-W7");
    assert_eq!(cable["cores"].as_array().unwrap().len(), 2);
    let prj = s.project().unwrap();
    assert_eq!(prj.cable("-W7").unwrap().cores, "1 2");
    assert_eq!(prj.cables.len(), 1);
}

#[test]
fn update_sheet_wire_bend_and_straighten() {
    let mut s = new_session();
    let added = run(&mut s,"add_wire",json!({"page":"1","points":[[40,40],[80,40]]})).unwrap();
    let id = added["ids"][0].clone();
    for offsets in [json!([[4,12],[-4,12]]), json!([])] {
        let result = run(&mut s,"update_wire",json!({"page":"1","id":id,"bezier_offsets":offsets})).unwrap();
        if offsets == json!([]) { assert!(result["bezier_offsets"].is_null()); }
        else { assert_eq!(result["bezier_offsets"],json!([[4.0,12.0],[-4.0,12.0]])); }
    }
}

/// On a bent wire the share given is the one stored: that of the drawn length from end `a`.
#[test]
fn a_point_placed_on_a_bent_wire_stores_the_share_of_its_place() {
    let mut s = new_session();
    let id = run(&mut s, "add_wire", json!({"page": "1", "points": [[40, 40], [80, 40]]})).unwrap()["ids"][0].as_u64().unwrap();
    run(&mut s, "update_wire", json!({"page": "1", "id": id, "bezier_offsets": [[0, 20], [0, 20]]})).unwrap();
    let placed = run(&mut s, "place_definition_point", json!({"page": "1", "line": id, "t": 0.5})).unwrap();
    let pg = &s.project().unwrap().pages[0];
    let c = pg.conn_defs.iter().find(|c| Some(c.id) == placed["id"].as_u64()).unwrap();
    let w = pg.wires.iter().find(|w| w.id == id).unwrap();
    assert!(c.pos.dist(w.point_at(0.5)) < 1e-3, "{c:?}");
    assert_eq!(c.line, id);
    assert!((c.t - 0.5).abs() < 1e-4, "{c:?}");
}

/// Where wires cross, the values go to the connection of the wire asked for.
#[test]
fn a_point_placed_on_a_crossing_defines_the_wire_asked_for() {
    let mut s = new_session();
    let mut add = |points: Value| run(&mut s, "add_wire", json!({"page": "1", "points": points})).unwrap()["ids"][0].as_u64().unwrap();
    let (over, id) = (add(json!([[60, 20], [60, 60]])), add(json!([[40, 40], [80, 40]])));
    let placed = run(&mut s, "place_definition_point", json!({"page": "1", "line": id, "t": 0.5, "color": "RD"})).unwrap();
    assert_eq!(placed["wires_changed"], 1);
    let pg = &s.project().unwrap().pages[0];
    let color = |id: u64| pg.wires.iter().find(|w| w.id == id).unwrap().color.as_str();
    assert_eq!((color(id), color(over)), ("RD", ""));
    assert_eq!(pg.conn_defs[0].line, id);
}

#[test]
fn a_wire_added_in_line_with_another_joins_it() {
    let mut s = new_session();
    let first = run(&mut s,"add_wire",json!({"page":"1","points":[[20,20],[60,20]]})).unwrap();
    let second = run(&mut s,"add_wire",json!({"page":"1","points":[[60,20],[100,20]]})).unwrap();
    assert_eq!(second["ids"], first["ids"]);
    let wires = &s.project().unwrap().pages[0].wires;
    assert_eq!(wires.len(), 1);
    assert_eq!((wires[0].a.x, wires[0].b.x), (20.0, 100.0));
}

#[test]
fn interruption_texts_can_be_turned() {
    let mut s = new_session();
    let a = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "intr", "x": 200, "y": 80, "rotation": 0, "label": "L1_OUT" })).unwrap()["id"].as_u64().unwrap();

    let r = run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [a], "along": true })).unwrap();
    assert_eq!(r["points"][0]["along"], true);
    assert_eq!((&r["points"][0]["label"]["angle"], &r["points"][0]["xref"]["angle"]), (&json!(90.0), &json!(90.0)));

    let r = run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [a], "label_angle": 270 })).unwrap();
    assert_eq!(r["points"][0]["label"]["angle"], 270.0);
    assert_eq!(r["points"][0]["xref"]["angle"], 90.0, "the other text is left alone");
    let prj = Project::from_json(&s.project().unwrap().to_json()).unwrap();
    let placed = prj.pages[0].symbols.iter().find(|x| x.id == a).unwrap();
    assert!(placed.text_along);
    assert_eq!(placed.label_place.map(|t| t.angle), Some(270.0), "kept on saving");
    assert!(placed.xref_place.is_none());

    let r = run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [a], "side": "auto", "along": false })).unwrap();
    assert_eq!((&r["points"][0]["label"]["angle"], &r["points"][0]["xref"]["angle"]), (&json!(0.0), &json!(0.0)));
    assert!(run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [a], "xref_angle": 400 })).is_err());
}

#[test]
fn the_turn_of_interruption_texts_needs_an_automatic_side_and_a_vertical_point() {
    let mut s = new_session();
    let vertical = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "intr", "x": 200, "y": 80, "rotation": 0, "label": "L1_OUT" })).unwrap()["id"].as_u64().unwrap();
    let horizontal = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "intr", "x": 200, "y": 96, "rotation": 270, "label": "L2_OUT" })).unwrap()["id"].as_u64().unwrap();

    // Not with another side, and not on a horizontal point: nothing is stored then.
    assert!(run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [vertical], "side": "left", "along": true })).is_err());
    assert!(run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [horizontal], "along": true })).is_err());
    assert!(run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [vertical, horizontal], "along": true })).is_err());
    assert!(s.project().unwrap().pages[0].symbols.iter().all(|x| !x.text_along));

    // A text placed by hand and a side other than automatic give way to the turn.
    run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [vertical], "side": "right", "xref_x": 9, "xref_y": 3 })).unwrap();
    let r = run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [vertical], "along": true })).unwrap();
    assert_eq!((&r["points"][0]["side"], &r["points"][0]["along"], &r["points"][0]["label"]["angle"]), (&json!("auto"), &json!(true), &json!(90.0)));
    assert!(s.project().unwrap().pages[0].symbols.iter().find(|x| x.id == vertical).unwrap().xref_place.is_none());
}

#[test]
fn an_angle_without_offsets_lays_the_texts_along_the_conductor() {
    let mut s = new_session();
    let a = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "intr", "x": 200, "y": 80, "rotation": 0, "label": "L1_OUT" })).unwrap()["id"].as_u64().unwrap();
    let r = run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [a], "label_angle": 90, "xref_angle": 90 })).unwrap();
    let (label, xref) = (&r["points"][0]["label"], &r["points"][0]["xref"]);
    assert_eq!((&label["angle"], &xref["angle"]), (&json!(90.0), &json!(90.0)));
    assert_eq!(label["x"], xref["x"], "one line");
    assert!((xref["y"].as_f64().unwrap() - label["y"].as_f64().unwrap()).abs() > 10.0, "the cross reference after the name, not on it");
    // Top to bottom, another angle, or offsets given: the text turns about its anchor.
    let r = run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [a], "label_angle": 270 })).unwrap();
    assert_eq!(r["points"][0]["label"]["angle"], 270.0);
    let r = run(&mut s, "place_interruption_texts", json!({ "page": "1", "ids": [a], "xref_angle": 45, "xref_x": 5, "xref_y": 5 })).unwrap();
    assert_eq!((r["points"][0]["xref"]["x"].as_f64(), r["points"][0]["xref"]["angle"].as_f64()), (Some(5.0), Some(45.0)));
}

#[test]
fn the_label_of_a_terminal_with_a_level_is_its_key() {
    let mut s = demo_session();
    let prj = s.project().unwrap();
    let list = openecraft_core::strips::terminals(prj, "-X1");
    let (two, three) = (list.iter().find(|t| t.label == "2").unwrap().clone(), list.iter().find(|t| t.label == "3").unwrap().clone());
    let page = prj.pages[three.page].name.clone();
    // 3@2: designation 3 on level 2, shown in the answer.
    let out = run(&mut s, "update_symbol", json!({ "page": page, "id": three.id, "label": "3@2" })).unwrap();
    assert_eq!((out["label"].clone(), out["level"].clone()), (json!("3"), json!(2)));
    // A key with a level that another terminal has is refused and changes nothing.
    let before = s.project().unwrap().clone();
    assert!(run(&mut s, "update_symbol", json!({ "page": page, "id": two.id, "label": "3@2", "x": 30.0 })).is_err());
    assert_eq!(s.project().unwrap(), &before);
    // A bare label is the label, as it always was, also one another terminal has.
    let out = run(&mut s, "update_symbol", json!({ "page": page, "id": two.id, "label": "1" })).unwrap();
    assert_eq!((out["label"].clone(), out["level"].clone()), (json!("1"), json!(null)));
    // A new terminal placed with a key.
    let out = run(&mut s, "place_symbol", json!({ "page": page, "symbol": "term", "tag": "-X1", "label": "7@3", "x": 300.0, "y": 100.0 })).unwrap();
    assert_eq!((out["label"].clone(), out["level"].clone()), (json!("7"), json!(3)));
}

#[test]
fn terminals_on_an_overview_page_take_a_label_as_before() {
    let mut prj = openecraft_core::sample::demo_project();
    let mut pg = prj.pages[0].clone();
    pg.id = prj.new_id();
    pg.kind = PageKind::Overview;
    pg.name = "99".into();
    pg.symbols.clear();
    pg.wires.clear();
    prj.pages.push(pg);
    let mut s = with_project(prj);
    let out = run(&mut s, "place_symbol", json!({ "page": "99", "symbol": "term", "tag": "-X1", "label": "3", "x": 100.0, "y": 100.0 })).unwrap();
    assert_eq!(out["label"], "3");
    assert!(run(&mut s, "place_symbol", json!({ "page": "99", "symbol": "term", "tag": "-X1", "x": 120.0, "y": 100.0 })).is_ok());
    // A level is only for terminals of the schematic.
    let err = run(&mut s, "place_symbol", json!({ "page": "99", "symbol": "term", "tag": "-X1", "label": "4@2", "x": 140.0, "y": 100.0 })).unwrap_err();
    assert!(err.contains("only terminals on schematic pages have levels"), "{err}");
}

#[test]
fn a_bare_label_keeps_the_level_of_a_terminal_and_is_checked() {
    let mut s = demo_session();
    let prj = s.project().unwrap();
    let list = openecraft_core::strips::terminals(prj, "-X1");
    let (two, three) = (list.iter().find(|t| t.label == "2").unwrap().clone(), list.iter().find(|t| t.label == "3").unwrap().clone());
    let page = prj.pages[three.page].name.clone();
    run(&mut s, "update_symbol", json!({ "page": page, "id": three.id, "label": "3@2" })).unwrap();
    // A bare label is its designation: 5@2.
    let out = run(&mut s, "update_symbol", json!({ "page": page, "id": three.id, "label": "5" })).unwrap();
    assert_eq!((out["label"].clone(), out["level"].clone()), (json!("5"), json!(2)));
    // Onto a designation with a level of the strip: refused, nothing changes.
    run(&mut s, "set_terminal", json!({ "strip": "-X1", "terminal": "2", "level": 2 })).unwrap();
    let before = s.project().unwrap().clone();
    assert!(run(&mut s, "update_symbol", json!({ "page": page, "id": three.id, "label": "2" })).is_err());
    assert_eq!(s.project().unwrap(), &before);
    let _ = two;
}

#[test]
fn macros_are_made_and_inserted_with_variants_pages_and_macro_boxes() {
    let mut s = demo_session();
    let page = s.project().unwrap().pages[1].clone();
    let motor = page.symbols.iter().find(|x| x.tag == "-M1").unwrap();
    let before = s.project().unwrap().clone();
    let made = run(&mut s, "make_macro", json!({"page": page.name, "ids": [motor.id], "name": "Motor", "category": "Motors"})).unwrap();
    assert_eq!(*s.project().unwrap(), before);
    assert_eq!((made["kind"].as_str(), made["macro"]["category"].as_str()), (Some("window"), Some("Motors")));
    assert!(run(&mut s, "make_macro", json!({"page": page.name, "ids": [999_999], "name": "Motor"})).is_err());
    assert!(run(&mut s, "make_macro", json!({"page": page.name, "name": " "})).is_err());
    let mut lib = openecraft_core::macros::MacroLibrary::default();
    lib.upsert_variant(serde_json::from_value(made["macro"].clone()).unwrap(), "");
    let mut b: openecraft_core::macros::Macro = serde_json::from_value(made["macro"].clone()).unwrap();
    b.clip.texts.push(TextItem { id: 1, text: "Variant B".into(), size: 3.0, ..Default::default() });
    lib.upsert_variant(b, "B");
    let paged = run(&mut s, "make_macro", json!({"page": page.name, "name": "Feeder", "description": "Motor feeder"})).unwrap();
    assert_eq!((paged["kind"].as_str(), paged["macro"]["description"].as_str()), (Some("page"), Some("Motor feeder")));
    lib.upsert(serde_json::from_value(paged["macro"].clone()).unwrap());
    let lib = lib.to_json();

    let placed = run(&mut s, "insert_macro", json!({"page": page.name, "macro": lib, "name": "Motor", "variant": "B", "x": 300, "y": 200})).unwrap();
    assert_eq!(placed["variant"], "B");
    let prj = s.project().unwrap();
    let i = prj.pages.iter().position(|p| p.id == page.id).unwrap();
    let mb = prj.pages[i].macro_boxes.iter().find(|b| json!(b.id) == placed["macro_box"]).unwrap();
    assert_eq!((mb.name.as_str(), mb.variant.as_str(), mb.items.len()), ("Motor", "B", 2));
    assert!(prj.pages[i].texts.iter().any(|t| t.text == "Variant B"));
    assert!(run(&mut s, "insert_macro", json!({"page": page.name, "macro": lib, "x": 0, "y": 0})).unwrap_err().contains('2'));
    assert!(run(&mut s, "insert_macro", json!({"page": page.name, "macro": lib, "name": "Motor", "variant": "C"})).is_err());

    let pages = s.project().unwrap().pages.len();
    let inserted = run(&mut s, "insert_macro", json!({"page": page.name, "macro": lib, "name": "Feeder"})).unwrap();
    let prj = s.project().unwrap();
    assert_eq!(prj.pages.len(), pages + 1);
    let new = prj.pages.iter().find(|p| json!(p.name) == inserted["page"]).unwrap();
    assert_eq!((&new.description, new.symbols.len()), (&page.description, page.symbols.len()));
}

#[test]
fn update_symbol_draws_another_symbol_with_the_data_and_wires_of_the_placed_one() {
    let mut s = new_session();
    run(&mut s, "place_symbol", json!({"page":"1","symbol":"pb_no","x":60,"y":120})).unwrap();
    let placed = run(&mut s, "place_symbol", json!({"page":"1","symbol":"plc_in","x":60,"y":180,"tag":"-A1","label":"I0.0","function_text":"Start button"})).unwrap();
    run(&mut s, "connect", json!({"page":"1","from":"-S1:14","to":format!("#{}:1", placed["id"])})).unwrap();
    let out = run(&mut s, "update_symbol", json!({"page":"1","id":placed["id"],"symbol":"plc_ai"})).unwrap();
    assert_eq!((out["symbol"].as_str(), out["tag"].as_str(), out["label"].as_str(), out["function_text"].as_str()),
        (Some("plc_ai"), Some("-A1"), Some("I0.0"), Some("Start button")));
    let project = s.project().unwrap();
    let net = openecraft_core::netlist::Netlist::build(project, false);
    let symbols = &project.pages[0].symbols;
    assert_eq!(net.pin_net[&(symbols[0].id, 1)], net.pin_net[&(symbols[1].id, 0)], "still wired to the push button");
    // An unknown symbol changes nothing.
    let before = s.project().unwrap().clone();
    assert!(run(&mut s, "update_symbol", json!({"page":"1","id":placed["id"],"symbol":"nothing","x":100})).is_err());
    assert_eq!(s.project().unwrap(), &before);
}

/// The remaining writing drawing commands, each one step on the empty project: only typed
/// ops that never set the pages whole, undo and redo exact with the ids kept, the key of the
/// page in the change set.
#[test]
fn the_other_drawing_commands_make_only_typed_ops() {
    let p = crate::Plugins::new(Vec::<String>::new());
    let mut prj = Project::new_default();
    let page = prj.pages[0].id;
    let pg = prj.pages[0].name.clone();
    let go = |prj: &mut Project, name: &str, args: Value| {
        *prj = step(&p, prj, name, args, true, &[page]);
    };
    let last = |prj: &Project| prj.pages[0].symbols.last().unwrap().id;
    go(&mut prj, "place_part", json!({"page": pg, "part": "GEN.LMP-GN-24", "x": 100, "y": 20}));
    go(&mut prj, "place_symbol", json!({"page": pg, "symbol": "coil", "x": 40, "y": 80, "tag": "-K1"}));
    let k1 = last(&prj);
    go(&mut prj, "place_symbol", json!({"page": pg, "symbol": "coil", "x": 120, "y": 80, "tag": "-K2"}));
    go(&mut prj, "place_pin_label", json!({"page": pg, "id": k1, "pin": "A2", "side": "below", "dx": 1, "dy": 2}));
    go(&mut prj, "connect", json!({"page": pg, "from": "-K1:A2", "to": "-K2:A1"}));
    go(&mut prj, "place_symbol", json!({"page": pg, "symbol": "coil", "x": 40, "y": 160, "tag": "-K3"}));
    go(&mut prj, "place_symbol", json!({"page": pg, "symbol": "coil", "x": 120, "y": 160, "tag": "-K4"}));
    go(&mut prj, "route", json!({"page": pg, "from": "-K3:A2", "to": "-K4:A2"}));
    go(&mut prj, "place_symbol", json!({"page": pg, "symbol": "no", "x": 200, "y": 40}));
    go(&mut prj, "place_symbol", json!({"page": pg, "symbol": "coil", "x": 200, "y": 80, "tag": "-K5"}));
    go(&mut prj, "autoconnect", json!({"page": pg}));
    let ids: Vec<u64> = [(250, 200), (300, 220), (380, 210)]
        .iter()
        .map(|(x, y)| {
            go(&mut prj, "place_symbol", json!({"page": pg, "symbol": "coil", "x": x, "y": y}));
            last(&prj)
        })
        .collect();
    go(&mut prj, "distribute_items", json!({"page": pg, "ids": ids}));
    go(&mut prj, "place_symbol", json!({"page": pg, "symbol": "intr", "x": 380, "y": 80, "rotation": 270, "label": "L1_OUT"}));
    let a = last(&prj);
    go(&mut prj, "place_interruption_texts", json!({"page": pg, "ids": [a], "side": "above"}));
    go(&mut prj, "add_corner", json!({"page": pg, "x": 400, "y": 120, "arms": "up right"}));
    let corner = prj.pages[0].junctions.last().unwrap().id;
    go(&mut prj, "update_connection_symbol", json!({"page": pg, "id": corner, "arms": "down left"}));
}

/// The commands on the symbol table and the wire settings, and the cable definition lines.
#[test]
fn the_symbol_table_and_cable_commands_make_only_typed_ops() {
    use openecraft_core::symlib::{UserPin, UserSymbol};
    let p = crate::Plugins::new(Vec::<String>::new());
    let mut prj = Project::new_default();
    let page = prj.pages[0].id;
    let pg = prj.pages[0].name.clone();
    prj.symbols.push(UserSymbol { key: "user:paths".into(), func: Func::Junction, pins: vec![UserPin::default(); 3], ..Default::default() });
    prj.symbols.push(UserSymbol { key: "user:port".into(), pins: vec![UserPin::default()], ..Default::default() });
    for (name, area) in [("merge_symbol_definitions", "symbols"), ("set_pin_connection_directions", "symbols"), ("set_pin_designation_side", "symbols"), ("set_symbol_junction_paths", "symbols"), ("wire_settings", "wire_settings")] {
        let args = match name {
            "merge_symbol_definitions" => json!({"definitions": {"items": [{"key": "user:new", "name": "New", "pins": [{"label": "1"}]}]}}),
            "set_pin_connection_directions" => json!({"symbol": "user:port", "pin": 0, "directions": "up,right"}),
            "set_pin_designation_side" => json!({"symbol": "user:port", "pin": 0, "side": "above"}),
            "set_symbol_junction_paths" => json!({"symbol": "user:paths", "paths": {"links": [[0, 1], [0, 2]]}}),
            _ => json!({"jump": "bridge", "tee": "large_dot"}),
        };
        assert!(changes(&p, &prj, name, args).contains(openecraft_core::changes::Input::Area(area)), "{name}: no key {area}");
    }
    let def = json!({"key": "user:new", "name": "New", "pins": [{"label": "1"}]});
    let prj = step(&p, &prj, "merge_symbol_definitions", json!({"definitions": {"items": [def]}}), true, &[]);
    let prj = step(&p, &prj, "set_pin_connection_directions", json!({"symbol": "user:port", "pin": 0, "directions": "up,right"}), true, &[]);
    let prj = step(&p, &prj, "set_pin_designation_side", json!({"symbol": "user:port", "pin": 0, "side": "above"}), true, &[]);
    let prj = step(&p, &prj, "set_symbol_junction_paths", json!({"symbol": "user:paths", "paths": {"links": [[0, 1], [0, 2]]}}), true, &[]);
    let prj = step(&p, &prj, "wire_settings", json!({"jump": "bridge", "tee": "large_dot"}), true, &[]);
    let contact = r#"<O17 A1="17/1" A1261="0" A1262="13" A1263="0" A185="1"><P150 P20013="Q"/><P11 P20406="X1"/><S40x1201 A762="0/0"/><S61x183 A1061="0" A1063="0"><S16x1062 A161="1" A163=""/></S61x183></O17>"#;
    let xml = format!(r#"<EplanPxfRoot Name="drive" Type="WindowMacro"><MacroVariant MacroFuncType="1" VariantId="0" ReferencePoint="0/0/0"><ESymLib ID="0" Name="SPECIAL"/>{contact}</MacroVariant></EplanPxfRoot>"#);
    let _ = step(&p, &prj, "import_ema", json!({"xml": xml}), true, &[]);

    // Five wires under a cable definition line: the cores are applied and their labels aligned.
    let mut prj = Project::new_default();
    for i in 0..5 {
        prj.pages[0].wires.push(Wire { id: 100 + i, a: openecraft_core::geom::p(80. + i as f32 * 12., 60.), b: openecraft_core::geom::p(80. + i as f32 * 12., 140.), ..Default::default() });
    }
    prj.fix_next_id();
    let mut prj = step(&p, &prj, "add_cable_definition", json!({"page": pg, "points": [[70, 100], [140, 100]]}), true, &[page]);
    let id = prj.pages[0].cable_defs.last().unwrap().id;
    prj.cables[0].cores = "BN BK GY BU GNYE".into();
    prj.pages[0].wires.iter_mut().for_each(|w| { w.set_cable(""); w.core.clear(); });
    let prj = step(&p, &prj, "apply_cable_definition", json!({"page": pg, "id": id}), true, &[page]);
    let _ = step(&p, &prj, "align_core_labels", json!({"page": pg, "id": id, "gap": 2.0}), true, &[page]);
}

#[test]
fn symbol_definitions_of_a_project_export_fill_the_missing_masters_and_keep_the_others() {
    let mut s = new_session();
    let export = |y: &str| {
        format!(
            r#"<EplanPxfRoot Name="Plant" Type="Project"><ESymLib Name="LAMPS" ID="0"/>
<O46 A1="46/1"><O20 A1="20/1" A241="LMP" A242="5"><O45 A1="45/1"><S48x823 A861="0" A862="0/{y}" A863="1"/><S48x823 A861="1" A862="0/-4" A863="4"/></O45></O20>
<O20 A1="20/2" A241="SW" A242="6"><O45 A1="45/2"><S48x823 A861="0" A862="0/{y}"/></O45></O20></O46></EplanPxfRoot>"#
        )
    };
    // Without symbols and without unresolved placements there is nothing to read.
    assert!(run(&mut s, "import_eplan_symbol_definitions", json!({ "xml": export("4") })).is_err());
    let unresolved = json!({"unresolved": [{"master": "LAMPS/5/0"}, {"master": "LAMPS/6/0"}]});
    s.project_mut().unwrap().parts.push(Part { number: "L.1".into(), eplan_variants: vec![unresolved.into()], ..Default::default() });
    let lamp = "user:eplan-lib:LAMPS:5:0";
    let r = run(&mut s, "import_eplan_symbol_definitions", json!({ "xml": export("4"), "symbols": "LAMPS/5,LAMPS/9" })).unwrap();
    assert_eq!((&r["added"], &r["replaced"], &r["keys"], &r["not_found"]), (&json!(1), &json!([]), &json!([lamp]), &json!(["LAMPS/9"])));
    // A definition corrected by hand stays: only the master without a definition is read.
    s.project_mut().unwrap().symbols.iter_mut().find(|d| d.key == lamp).unwrap().name = "Lamp, checked".into();
    let r = run(&mut s, "import_eplan_symbol_definitions", json!({ "xml": export("6") })).unwrap();
    assert_eq!((&r["added"], &r["keys"]), (&json!(1), &json!(["user:eplan-lib:LAMPS:6:0"])));
    let name = |s: &Session| s.project().unwrap().symbols.iter().find(|d| d.key == lamp).unwrap().name.clone();
    assert_eq!(name(&s), "Lamp, checked");
    assert!(run(&mut s, "import_eplan_symbol_definitions", json!({ "xml": export("6") })).is_err());
    // Read again on request, and the replaced definitions are named.
    let r = run(&mut s, "import_eplan_symbol_definitions", json!({ "xml": export("6"), "refresh": true })).unwrap();
    assert_eq!((&r["added"], &r["replaced"]), (&json!(0), &json!([lamp, "user:eplan-lib:LAMPS:6:0"])));
    assert_eq!(name(&s), "LMP (A)");
    assert_eq!(s.project().unwrap().symbols.iter().find(|d| d.key == lamp).unwrap().pins[0].pos, p(0., -6.));
    // A window macro is no project export.
    let before = s.project().unwrap().clone();
    let window = r#"<EplanPxfRoot Name="Lamp" Type="WindowMacro"><MacroVariant VariantId="0"/></EplanPxfRoot>"#;
    assert!(run(&mut s, "import_eplan_symbol_definitions", json!({ "xml": window, "symbols": "LAMPS/5" })).is_err());
    assert_eq!(s.project().unwrap(), &before);
}

/// A session with the definitions of a coil, a T-node and an interruption point, and the
/// EPLAN window macro of a coil (tagged -K1 or untagged) with the T-node above it and the
/// interruption point left of the T-node, imported (`import_ema`).
fn connection_window(tagged: bool) -> (Session, Value) {
    let mut s = new_session();
    let at = |x: f32, y: f32| json!({"x": x, "y": y});
    let definitions = json!({"items": [
        {"key": "user:eplan-lib:LIB:5:0", "name": "Coil", "pins": [{"pos": at(0., -4.), "label": "1"}, {"pos": at(0., 4.), "label": "2"}]},
        {"key": "user:eplan-lib:SPECIAL:64:0", "name": "T-node", "pins": [{"pos": at(0., 0.)}, {"pos": at(0., 0.)}, {"pos": at(0., 2.)}], "pin_directions": {"0": 8, "1": 2, "2": 4}},
        {"key": "user:eplan-lib:SPECIAL:8:0", "name": "Interruption point", "pins": [{"pos": at(0., 0.)}, {"pos": at(0., 0.)}], "pin_directions": {"0": 2, "1": 8}}
    ]});
    run(&mut s, "merge_symbol_definitions", json!({"definitions": definitions})).unwrap();
    let tag = if tagged { r#"<P11 P20006="-K1"/>"# } else { "" };
    let xml = format!(r#"<EplanPxfRoot Name="Feeder" Type="WindowMacro"><MacroVariant MacroFuncType="1" VariantId="0" ReferencePoint="0/100/0"><ESymLib ID="0" Name="SPECIAL"/><ESymLib ID="1" Name="LIB"/>
<O17 A185="1;2" A1261="1" A1262="5" A1263="0">{tag}<S40x1201 A762="20/80"/></O17>
<O42 A1261="0" A1262="64" A1263="0"><S40x1201 A762="20/90"/></O42>
<O70 A1261="0" A1262="8" A1263="0"><S40x1201 A762="0/90"/><P144 P20013="L" P20014="1"/></O70>
</MacroVariant></EplanPxfRoot>"#);
    let imported = run(&mut s, "import_ema", json!({"xml": xml})).unwrap();
    (s, imported)
}

/// The part `FEEDER` with the imported variant of [`connection_window`].
fn connection_window_part(s: &mut Session, imported: &Value) {
    let part = openecraft_core::parts::Part { number: "FEEDER".into(), eplan_variants: vec![imported["variants"][0].clone().into()], ..Default::default() };
    s.project_mut().unwrap().parts.push(part);
}

#[test]
fn eplan_connection_symbols_are_wired_when_their_window_macro_is_inserted() {
    let (mut s, imported) = connection_window(true);
    let m = &imported["macros"][0];
    assert_eq!(m["autoconnect"], true);
    let inserted = run(&mut s, "insert_macro", json!({"page": "1", "macro": m.to_string(), "x": 100, "y": 100})).unwrap();
    // From the interruption point into the T-node and from its stem to the coil.
    assert_eq!(inserted["wires"], 2);
    let prj = Project::from_json(&s.project().unwrap().to_json()).unwrap();
    let page = &prj.pages[0];
    assert_eq!((page.wires.len(), page.junctions.len()), (2, 1));
    let net = openecraft_core::netlist::Netlist::build(&prj, false);
    let id = |sym: &str| page.symbols.iter().find(|x| x.sym == sym).unwrap().id;
    let coil = page.symbols.iter().find(|x| x.tag == "-K1").unwrap().id;
    assert_eq!(net.pin_net[&(id("intr"), 0)], net.pin_net[&(coil, 0)]);
}

#[test]
fn eplan_connection_symbols_turn_with_their_window_macro_placed_as_a_part() {
    for (rotation, mirror) in [(0, false), (90, false), (180, false), (270, true)] {
        let (mut s, imported) = connection_window(true);
        connection_window_part(&mut s, &imported);
        let placed = run(&mut s, "place_part", json!({"page": "1", "part": "FEEDER", "x": 200, "y": 200, "rotation": rotation, "mirror": mirror})).unwrap();
        assert_eq!(placed["wires"], 2, "{rotation} {mirror}");
        let prj = Project::from_json(&s.project().unwrap().to_json()).unwrap();
        let page = &prj.pages[0];
        let turn = (rotation / 90) as u8;
        // The T-node stays above the coil and right of the interruption point, all turned.
        let coil = page.symbols.iter().find(|x| x.tag == "-K1").unwrap();
        let intr = page.symbols.iter().find(|x| x.sym == "intr").unwrap();
        assert!(page.junctions[0].pos.same(coil.pos + p(0., -10.).transform(turn, mirror)), "{rotation} {mirror}");
        assert!(intr.pos.same(coil.pos + p(-20., -10.).transform(turn, mirror)), "{rotation} {mirror}");
        let net = openecraft_core::netlist::Netlist::build(&prj, false);
        assert_eq!(net.pin_net[&(intr.id, 0)], net.pin_net[&(coil.id, 0)], "{rotation} {mirror}");
        // The wires belong to the macro box.
        assert!(page.wires.iter().all(|w| page.macro_boxes[0].items.contains(&w.id)));
    }
}

#[test]
fn untagged_eplan_devices_keep_their_connection_symbols_when_placed_as_a_part() {
    let (mut s, imported) = connection_window(false);
    assert_eq!(imported["variants"][0]["devices"], Value::Null);
    connection_window_part(&mut s, &imported);
    let placed = run(&mut s, "place_part", json!({"page": "1", "part": "FEEDER", "x": 200, "y": 200})).unwrap();
    // Named like its variant (function type 1, variant 0), as import_ema names it.
    assert_eq!(placed["macro"], "Feeder (1/0)");
    assert_eq!(placed["macro"], imported["macros"][0]["name"]);
    let page = &s.project().unwrap().pages[0];
    assert_eq!(page.junctions.len(), 1);
    assert_eq!(page.symbols.iter().filter(|x| x.sym == "intr").count(), 1);
    assert_eq!(placed["wires"], 2);
}

#[test]
fn window_macros_connect_only_their_own_items() {
    let (mut s, imported) = connection_window(true);
    let m = imported["macros"][0].to_string();
    // The free right arm of the first T-node faces the second interruption point.
    run(&mut s, "insert_macro", json!({"page": "1", "macro": m, "x": 100, "y": 100})).unwrap();
    let inserted = run(&mut s, "insert_macro", json!({"page": "1", "macro": m, "x": 300, "y": 100})).unwrap();
    assert_eq!(inserted["wires"], 2);
    assert_eq!(s.project().unwrap().pages[0].wires.len(), 4);
}

#[test]
fn a_symbol_made_from_a_picture_can_be_placed_and_wired() {
    let mut s = new_session();
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend(400u32.to_be_bytes().into_iter().chain(200u32.to_be_bytes()).chain([8, 6, 0, 0, 0]));
    let data = openecraft_core::document::Document::new("board.png", &png).data.to_string();
    let args = json!({"name": "Controller board", "file": "board.png", "data": data, "width": 40, "pins": "VIN:0,8;GND:40,8", "library": "Boards"});
    let made = run(&mut s, "create_symbol_from_image", args).unwrap();
    assert_eq!((made["key"].as_str(), made["pins"].clone(), made["graphics"].clone()), (Some("user:controller_board"), json!(["VIN", "GND"]), json!(1)));
    assert_eq!(made["problems"], json!([]));
    assert_eq!(s.project().unwrap().symbols[0].library, "Boards");
    // Connection points wires cannot reach or a connection cannot tell apart are refused.
    for pins in ["VIN:0,7.5", "A:0,8;B:0,8", ":0,8", "A:0,8;A:40,8"] {
        let args = json!({"name": "Bad", "file": "board.png", "data": data, "width": 40, "pins": pins});
        assert!(run(&mut s, "create_symbol_from_image", args).is_err(), "{pins}");
    }
    assert_eq!(s.project().unwrap().symbols.len(), 1);
    run(&mut s, "place_symbol", json!({"page": "1", "symbol": "user:controller_board", "x": 80, "y": 80, "tag": "-A1"})).unwrap();
    run(&mut s, "place_symbol", json!({"page": "1", "symbol": "coil", "x": 160, "y": 88, "tag": "-K1"})).unwrap();
    assert!(run(&mut s, "connect", json!({"page": "1", "from": "-A1:GND", "to": "-K1:A1"})).is_ok());
    // An SVG drawing as its text; a file that is no picture is refused.
    let svg = r#"<svg viewBox="0 0 10 10"><rect x="0" y="0" width="10" height="10" fill="none" stroke="black"/></svg>"#;
    let boxed = run(&mut s, "create_symbol_from_image", json!({"name": "Box", "file": "box.svg", "data": svg, "width": 20})).unwrap();
    // Without connection points it is made, but says what is missing.
    assert_eq!(boxed["problems"].as_array().map(Vec::len), Some(1), "{boxed}");
    let marked = format!("\u{feff}{svg}");
    assert!(run(&mut s, "create_symbol_from_image", json!({"name": "Box", "file": "box.svg", "data": marked, "width": 20})).is_ok());
    assert!(run(&mut s, "create_symbol_from_image", json!({"name": "Notes", "file": "notes.txt", "data": "bm90ZXM=", "width": 20})).is_err());
}

#[test]
fn a_symbol_placed_onto_a_wire_is_inserted_into_it() {
    let mut s = new_session();
    run(&mut s, "add_wire", json!({"page":"1","points":[[40,20],[40,100]]})).unwrap();
    let placed = run(&mut s, "place_symbol", json!({"page":"1","symbol":"prox","x":40,"y":60})).unwrap();
    assert_eq!(placed["wires_cut"], 1);
    let mut ends: Vec<(P, P)> = s.project().unwrap().pages[0].wires.iter().map(|w| (w.a, w.b)).collect();
    ends.sort_by(|x, y| x.0.y.total_cmp(&y.0.y));
    assert_eq!(ends, vec![(p(40., 20.), p(40., 56.)), (p(40., 64.), p(40., 100.))]);
}

/// Layers A, B and C, a text on B and B as the default layer of texts.
fn three_layers() -> Project {
    let (_, mut prj) = setup();
    for name in ["A", "B", "C"] {
        prj.layers.push(graphics::Layer::new(name));
    }
    let page = prj.pages.iter().position(|pg| pg.is_editable() && !pg.locked).unwrap();
    let id = prj.new_id();
    prj.pages[page].texts.push(TextItem { id, layer: "B".into(), ..Default::default() });
    prj.default_layers.text = "B".into();
    prj
}

#[test]
fn layers_are_moved_renamed_and_removed_by_typed_steps() {
    let (p, _) = setup();
    let prj = three_layers();
    let names = |prj: &Project| prj.layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
    let moved = step(&p, &prj, "move_layer", json!({ "layer": "C", "before": "A" }), true, &[]);
    assert_eq!(names(&moved), ["C", "A", "B"]);
    let moved = step(&p, &moved, "move_layer", json!({ "layer": "C" }), true, &[]);
    assert_eq!(names(&moved), ["A", "B", "C"]);
    let renamed = step(&p, &moved, "rename_layer", json!({ "layer": "B", "name": "Notes" }), true, &[]);
    assert_eq!(names(&renamed), ["A", "Notes", "C"]);
    assert_eq!(renamed.default_layers.text, "Notes");
    assert!(renamed.pages.iter().flat_map(|pg| &pg.texts).any(|t| t.layer == "Notes"));
    let removed = step(&p, &renamed, "remove_layer", json!({ "layer": "Notes" }), true, &[]);
    assert_eq!(names(&removed), ["A", "C"]);
    assert!(removed.pages.iter().flat_map(|pg| &pg.texts).all(|t| t.layer != "Notes"));
}

#[test]
fn layer_commands_refuse_the_default_layer_unknown_and_taken_names() {
    let mut s = crate::builtin::testing::with_project(three_layers());
    let out = crate::builtin::testing::run(&mut s, "move_layer", json!({ "layer": "A", "before": "C" })).unwrap();
    assert_eq!(out["layers"], json!(["B", "A", "C"]));
    let refused = [
        ("move_layer", json!({ "layer": "X" }), "No layer X"),
        ("move_layer", json!({ "layer": "" }), "No layer "),
        ("rename_layer", json!({ "layer": "", "name": "All" }), "No layer "),
        ("rename_layer", json!({ "layer": "X", "name": "Y" }), "No layer X"),
        ("rename_layer", json!({ "layer": "A", "name": "C" }), "Name already used"),
        ("rename_layer", json!({ "layer": "A", "name": " " }), "A layer needs a name"),
        ("remove_layer", json!({ "layer": "" }), "No layer "),
        ("remove_layer", json!({ "layer": "X" }), "No layer X"),
    ];
    for (name, args, error) in refused {
        assert_eq!(crate::builtin::testing::run(&mut s, name, args.clone()).unwrap_err(), error, "{name} {args}");
    }
    assert_eq!(s.project().unwrap().layers.len(), 3);
}

/// #577 review: the answer listed only defined layers, so a renamed layer that only items
/// use was missing from it.
#[test]
fn the_layer_commands_answer_with_the_layers_only_items_use() {
    let mut prj = three_layers();
    prj.layers.retain(|l| l.name != "B");
    let mut s = crate::builtin::testing::with_project(prj);
    let out = crate::builtin::testing::run(&mut s, "rename_layer", json!({ "layer": "B", "name": "Notes" })).unwrap();
    assert_eq!(out["layers"], json!(["A", "C", "Notes"]));
    let out = crate::builtin::testing::run(&mut s, "move_layer", json!({ "layer": "Notes", "before": "A" })).unwrap();
    assert_eq!(out["layers"], json!(["Notes", "A", "C"]));
}

#[test]
fn line_types_are_defined_and_set_on_shapes_and_layers() {
    let mut s = new_session();
    let r = run(&mut s, "list_line_types", json!({})).unwrap();
    let names: Vec<&str> = r["line_types"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
    assert_eq!(names, ["solid", "dashed", "dash_dot", "dotted", "dash_dot_dot"]);
    let r = run(&mut s, "set_line_type", json!({ "name": "Phantom", "pattern": "10 -2 2 -2", "color_index": 5, "projection": "Continuous" })).unwrap();
    assert_eq!((r["pattern"].as_str(), r["length"].as_f64(), r["color_index"].as_u64(), r["projection"].as_str()), (Some("10 -2 2 -2"), Some(16.0), Some(5), Some("continuous")));
    run(&mut s, "set_line_type", json!({ "name": "Phantom", "length": 8 })).unwrap();
    let t = s.project().unwrap().line_types[0].clone();
    assert_eq!((t.length, t.pattern.len(), t.color_index), (8.0, 4, 5), "only the given values change");
    assert!(run(&mut s, "set_line_type", json!({ "name": "dashed" })).unwrap_err().contains("built in"));
    assert!(run(&mut s, "set_line_type", json!({ "name": "X", "pattern": "1 y" })).is_err());
    assert!(run(&mut s, "set_line_type", json!({ "name": "X", "color_index": 300 })).is_err());
    assert!(run(&mut s, "set_line_type", json!({ "name": "X", "projection": "sideways" })).is_err());

    s.project_mut().unwrap().pages[0].graphics_mut().shapes_mut().push(Shape { id: 9001, b: p(40.0, 0.0), ..Default::default() });
    let r = run(&mut s, "set_shape_line_type", json!({ "page": "1", "id": 9001, "line_type": "Phantom", "pattern_length": 20 })).unwrap();
    assert_eq!((r["line_type"].as_str(), r["pattern_length"].as_f64()), (Some("Phantom"), Some(20.0)));
    let shape = |s: &crate::builtin::testing::Session| s.project().unwrap().pages[0].graphics().shapes().iter().find(|x| x.id == 9001).cloned().unwrap();
    assert!(shape(&s).dashed, "dashed for older versions");
    assert!(run(&mut s, "set_shape_line_type", json!({ "page": "1", "id": 9001, "line_type": "Nope" })).unwrap_err().contains("Nope"));
    assert!(run(&mut s, "set_shape_line_type", json!({ "page": "1", "id": 9001, "pattern_length": -1 })).is_err());
    assert_eq!(shape(&s).line_type, "Phantom", "a refused call changes nothing");

    s.project_mut().unwrap().layers.push(graphics::Layer::new("Hidden"));
    let r = run(&mut s, "set_layer_line_type", json!({ "layer": "Hidden", "line_type": "Phantom" })).unwrap();
    assert_eq!(r["line_type"].as_str(), Some("Phantom"));
    assert!(run(&mut s, "set_layer_line_type", json!({ "layer": "Nowhere", "line_type": "dashed" })).is_err());

    let r = run(&mut s, "remove_line_type", json!({ "name": "Phantom" })).unwrap();
    assert_eq!(r["users"].as_u64(), Some(2));
    assert!(shape(&s).line_type.is_empty() && shape(&s).dashed);
    assert!(s.project().unwrap().layers[0].line_type_name.is_empty());
}

#[test]
fn project_symbols_keep_the_order_they_are_moved_to_in_their_library() {
    let (p, _) = setup();
    let mut prj = openecraft_core::sample::demo_project();
    for (key, name, library) in [("user:k1", "K1", "Mine"), ("user:k2", "K2", "Mine"), ("user:k3", "K3", "Mine"), ("user:o", "O", "Other")] {
        prj.symbols.push(openecraft_core::symlib::UserSymbol { key: key.into(), name: name.into(), library: library.into(), ..Default::default() });
    }
    let order = |prj: &Project| prj.symbols.library_order("Mine").into_iter().map(|i| prj.symbols[i].key.clone()).collect::<Vec<_>>();
    let moved = step(&p, &prj, "move_symbol", json!({ "symbol": "user:k3", "before": "user:k1" }), true, &[]);
    assert_eq!(order(&moved), ["user:k3", "user:k1", "user:k2"]);
    let moved = step(&p, &moved, "move_symbol", json!({ "symbol": "user:k1" }), true, &[]);
    assert_eq!(order(&moved), ["user:k3", "user:k2", "user:k1"]);
    // Save and reload keep the place.
    let back = openecraft_core::archive::unpack(&openecraft_core::archive::pack(&moved)).unwrap();
    assert_eq!(order(&back), ["user:k3", "user:k2", "user:k1"]);
    let folder = openecraft_core::storage::join(&openecraft_core::storage::split(&moved).unwrap()).unwrap().0;
    assert_eq!(order(&folder), ["user:k3", "user:k2", "user:k1"]);
    let mut s = crate::builtin::testing::with_project(prj);
    let out = crate::builtin::testing::run(&mut s, "move_symbol", json!({ "symbol": "user:k2", "before": "user:k1" })).unwrap();
    assert_eq!(out["symbols"], json!(["user:k2", "user:k1", "user:k3"]));
    for (args, error) in [(json!({ "symbol": "user:none" }), "No symbol user:none"), (json!({ "symbol": "user:k1", "before": "user:o" }), "is not in the library")] {
        let e = crate::builtin::testing::run(&mut s, "move_symbol", args).unwrap_err();
        assert!(e.contains(error), "{e}");
    }
}

fn wires_of(prj: &Project) -> Vec<(i64, i64, i64, i64)> {
    let mut w: Vec<_> = prj.pages[0].wires.iter().map(|w| {
        let (a, b) = if (w.a.x, w.a.y) <= (w.b.x, w.b.y) { (w.a, w.b) } else { (w.b, w.a) };
        (a.x.round() as i64, a.y.round() as i64, b.x.round() as i64, b.y.round() as i64)
    }).collect();
    w.sort();
    w
}

/// The potential arrow of #826 above `-F3`, connected with one straight wire; returns its id.
fn arrow_on_breaker(s: &mut Session) -> Value {
    let arrow = run(s, "place_symbol", json!({"page":"1","symbol":"pot_l1","x":40,"y":40})).unwrap();
    run(s, "place_symbol", json!({"page":"1","symbol":"cb1","x":40,"y":80,"tag":"-F3"})).unwrap();
    run(s, "connect", json!({"page":"1","from":format!("#{}:1", arrow["id"]),"to":"-F3:1"})).unwrap();
    assert_eq!(wires_of(s.project().unwrap()), [(40, 44, 40, 76)]);
    arrow["id"].clone()
}

/// #826: a symbol turned to 90 and back to 0 gets its straight wire back, with its id.
#[test]
fn a_symbol_turned_and_turned_back_keeps_its_straight_wire() {
    let mut s = new_session();
    let arrow = arrow_on_breaker(&mut s);
    let wire = s.project().unwrap().pages[0].wires[0].id;
    run(&mut s, "update_symbol", json!({"page":"1","id":arrow,"rotation":90})).unwrap();
    assert_eq!(wires_of(s.project().unwrap()), [(36, 40, 36, 60), (36, 60, 40, 60), (40, 60, 40, 76)]);
    run(&mut s, "update_symbol", json!({"page":"1","id":arrow,"rotation":0})).unwrap();
    assert_eq!(wires_of(s.project().unwrap()), [(40, 44, 40, 76)]);
    assert_eq!(s.project().unwrap().pages[0].wires[0].id, wire);
}

/// Four quarter turns, by rotation and by the editor's rotate, with and without rerouting.
#[test]
fn four_quarter_turns_give_the_wire_back() {
    for reroute in [false, true] {
        let mut s = new_session();
        let arrow = arrow_on_breaker(&mut s);
        s.project_mut().unwrap().wire_settings.reroute = reroute;
        for rotation in [90, 180, 270, 0] {
            run(&mut s, "update_symbol", json!({"page":"1","id":arrow,"rotation":rotation})).unwrap();
        }
        assert_eq!(wires_of(s.project().unwrap()), [(40, 44, 40, 76)], "rotation, reroute {reroute}");
        let id = arrow.as_u64().unwrap();
        let prj = s.project_mut().unwrap();
        let sel = BTreeSet::from([id]);
        for _ in 0..4 {
            routing::rotate(prj, 0, &sel);
        }
        assert_eq!(wires_of(prj), [(40, 44, 40, 76)], "rotate, reroute {reroute}");
    }
}

/// Turning back is one step that undo takes back whole.
#[test]
fn turning_back_is_one_undo_step() {
    let mut s = new_session();
    let arrow = arrow_on_breaker(&mut s);
    run(&mut s, "update_symbol", json!({"page":"1","id":arrow,"rotation":90})).unwrap();
    let (p, _) = setup();
    let bent = s.project().unwrap().clone();
    let page = bent.pages[0].id;
    let back = step(&p, &bent, "update_symbol", json!({"page":"1","id":arrow,"rotation":0}), true, &[page]);
    assert_eq!(wires_of(&back), [(40, 44, 40, 76)]);
}

/// The nets of the arrow, `-F3` and `-F4`: the arrow with `-F3:1`, `-F3:2` with `-F4:1`,
/// and `-F3:1` apart from `-F3:2`.
fn breaker_nets(prj: &Project) -> [bool; 3] {
    let net = openecraft_core::netlist::Netlist::build(prj, false);
    let syms = &prj.pages[0].symbols;
    let (arrow, f3, f4) = (syms[0].id, syms[1].id, syms[2].id);
    let same = |a: (u64, usize), b: (u64, usize)| net.pin_net.get(&a).is_some_and(|n| net.pin_net.get(&b) == Some(n));
    [same((arrow, 0), (f3, 0)), same((f3, 1), (f4, 0)), !same((f3, 0), (f3, 1))]
}

/// A symbol with wires on two connection points gets both back; a bent wire elsewhere
/// keeps its corner.
#[test]
fn a_symbol_with_several_wires_turned_back_keeps_them_and_others_keep_their_routes() {
    let mut s = new_session();
    let arrow = run(&mut s, "place_symbol", json!({"page":"1","symbol":"pot_l1","x":40,"y":40})).unwrap();
    let breaker = run(&mut s, "place_symbol", json!({"page":"1","symbol":"cb1","x":40,"y":80,"tag":"-F3"})).unwrap();
    run(&mut s, "place_symbol", json!({"page":"1","symbol":"cb1","x":40,"y":120,"tag":"-F4"})).unwrap();
    run(&mut s, "connect", json!({"page":"1","from":format!("#{}:1", arrow["id"]),"to":"-F3:1"})).unwrap();
    run(&mut s, "connect", json!({"page":"1","from":"-F3:2","to":"-F4:1"})).unwrap();
    run(&mut s, "add_wire", json!({"page":"1","points":[[100, 20], [100, 60], [140, 60]]})).unwrap();
    let before = wires_of(s.project().unwrap());
    assert_eq!(before.len(), 4, "{before:?}");
    assert_eq!(breaker_nets(s.project().unwrap()), [true; 3]);
    for rotation in [90, 0, 270, 0] {
        run(&mut s, "update_symbol", json!({"page":"1","id":breaker["id"],"rotation":rotation})).unwrap();
        assert_eq!(breaker_nets(s.project().unwrap()), [true; 3], "{rotation}");
        if rotation == 0 {
            assert_eq!(wires_of(s.project().unwrap()), before, "back from the turn before");
        }
    }
}

/// The arrow of #826 turned to 90: returns its id and the id of the corner wire across.
fn arrow_turned(s: &mut Session) -> (Value, u64) {
    let arrow = arrow_on_breaker(s);
    run(s, "update_symbol", json!({"page":"1","id":arrow,"rotation":90})).unwrap();
    let across = s.project().unwrap().pages[0].wires.iter().find(|w| w.a.y == w.b.y).unwrap().id;
    (arrow, across)
}

/// A label on the corner leg moves to the straight wire, where it was.
#[test]
fn turning_back_keeps_the_labels_of_the_corner() {
    let mut s = new_session();
    let (arrow, across) = arrow_turned(&mut s);
    let labels = json!({"items":[{"kind":"Core","along":0.5,"offset":{"x":0,"y":-1}}]});
    run(&mut s, "update_wire", json!({"page":"1","id":across,"labels":labels})).unwrap();
    let page = &s.project().unwrap().pages[0];
    let leg = page.wires.iter().find(|w| w.id == across).unwrap();
    let place = leg.labels[0].position(leg);
    run(&mut s, "update_symbol", json!({"page":"1","id":arrow,"rotation":0})).unwrap();
    let page = &s.project().unwrap().pages[0];
    assert_eq!(wires_of(s.project().unwrap()), [(40, 44, 40, 76)]);
    let w = &page.wires[0];
    assert_eq!(w.labels.len(), 1);
    assert!(w.labels[0].position(w).dist(place) < 0.01, "{:?} {place:?}", w.labels[0].position(w));
}

/// A corner leg with other properties than the wire keeps them: it does not fold.
#[test]
fn turning_back_keeps_a_corner_with_its_own_properties() {
    for change in [json!({"color":"BU"}), json!({"cross_section":"2.5 mm²"})] {
        let mut s = new_session();
        let (arrow, across) = arrow_turned(&mut s);
        let mut args = json!({"page":"1","id":across});
        args.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        run(&mut s, "update_wire", args).unwrap();
        let leg = s.project().unwrap().pages[0].wires.iter().find(|w| w.id == across).unwrap().clone();
        run(&mut s, "update_symbol", json!({"page":"1","id":arrow,"rotation":0})).unwrap();
        let page = &s.project().unwrap().pages[0];
        let kept = page.wires.iter().find(|w| w.id == across).unwrap_or_else(|| panic!("{change}: the corner is gone"));
        assert!(kept.same_properties(&leg), "{change}");
        assert!(breaker_turned_nets(s.project().unwrap()), "{change}");
    }
}

/// A number is on a definition point, no property of the wire: the corner folds, the
/// connection keeps its number.
#[test]
fn turning_back_folds_a_numbered_corner_and_keeps_the_number() {
    let mut s = new_session();
    let (arrow, across) = arrow_turned(&mut s);
    let answer = run(&mut s, "update_wire", json!({"page":"1","id":across,"number":"7"})).unwrap();
    assert_eq!(answer["number"], "7");
    run(&mut s, "update_symbol", json!({"page":"1","id":arrow,"rotation":0})).unwrap();
    let prj = s.project().unwrap();
    assert!(prj.pages[0].wires.iter().all(|w| w.id != across), "the corner folds");
    let open = openecraft_core::netlist::Netlist::build(prj, false);
    let numbers = openecraft_core::wirenum::wire_numbers(prj, &open, None);
    assert!(prj.pages[0].wires.iter().all(|w| numbers.get(&w.id).is_some_and(|n| n == "7")), "{numbers:?}");
}

/// A cable definition line across the corner leg keeps the corner: a straight wire
/// would leave it nothing to cross.
#[test]
fn turning_back_keeps_a_corner_with_a_cable_definition_line() {
    let mut s = new_session();
    let (arrow, across) = arrow_turned(&mut s);
    let prj = s.project_mut().unwrap();
    let id = prj.new_id();
    prj.pages[0].cable_defs.push(CableDef { id, a: p(38., 56.), b: p(38., 64.), ..Default::default() });
    assert_eq!(openecraft_core::cabledef::crossed_wires(&prj.pages[0], p(38., 56.), p(38., 64.)), [across]);
    run(&mut s, "update_symbol", json!({"page":"1","id":arrow,"rotation":0})).unwrap();
    let prj = s.project().unwrap();
    let c = &prj.pages[0].cable_defs[0];
    assert_eq!(openecraft_core::cabledef::crossed_wires(&prj.pages[0], c.a, c.b), [across], "{c:?}");
    assert!(breaker_turned_nets(prj));
}

/// A connection definition point on the corner leg stays on the wire it folds into.
#[test]
fn turning_back_keeps_a_point_on_the_corner() {
    let mut s = new_session();
    let (arrow, _) = arrow_turned(&mut s);
    let prj = s.project_mut().unwrap();
    let id = prj.new_id();
    prj.pages[0].conn_defs.push(ConnDef { id, pos: p(38., 60.), ..Default::default() });
    run(&mut s, "update_symbol", json!({"page":"1","id":arrow,"rotation":0})).unwrap();
    let page = &s.project().unwrap().pages[0];
    assert_eq!(wires_of(s.project().unwrap()), [(40, 44, 40, 76)]);
    assert!(openecraft_core::conndef::wire_at(page, page.conn_defs[0].pos).is_some(), "{:?}", page.conn_defs[0].pos);
}

/// The arrow and `-F3:1` are still connected.
fn breaker_turned_nets(prj: &Project) -> bool {
    let net = openecraft_core::netlist::Netlist::build(prj, false);
    let syms = &prj.pages[0].symbols;
    net.pin_net.get(&(syms[0].id, 0)).is_some_and(|n| net.pin_net.get(&(syms[1].id, 0)) == Some(n))
}

/// Turning back while dragging squares the wires once, as `update_symbol` does.
#[test]
fn rotate_back_gives_the_straight_wire_back() {
    let mut s = new_session();
    let arrow = arrow_on_breaker(&mut s);
    let sel = BTreeSet::from([arrow.as_u64().unwrap()]);
    let prj = s.project_mut().unwrap();
    routing::rotate(prj, 0, &sel);
    routing::rotate_back(prj, 0, &sel);
    assert_eq!(wires_of(prj), [(40, 44, 40, 76)]);
    routing::rotate_back(prj, 0, &sel);
    routing::rotate(prj, 0, &sel);
    assert_eq!(wires_of(prj), [(40, 44, 40, 76)]);
}

/// The shape of id `id` on the first page.
fn shape_of(prj: &Project, id: &Value) -> Shape {
    prj.pages[0].graphics().shapes().iter().find(|s| Some(s.id) == id.as_u64()).cloned().unwrap()
}

/// #860: every kind of shape is drawn by one typed step (exact undo and redo) with its
/// points snapped to the grid, answers with its id and is listed by `get_page`.
#[test]
fn shapes_of_every_kind_are_drawn_by_typed_steps() {
    let pl = crate::Plugins::new(Vec::<String>::new());
    let mut prj = Project::new_default();
    let (page, pg) = (prj.pages[0].id, prj.pages[0].name.clone());
    let kinds = [
        ("line", json!([[20, 20], [61, 20]])),
        ("rectangle", json!([[20, 40], [60, 80]])),
        ("circle", json!([[100, 100]])),
        ("ellipse", json!([[120, 40], [160, 60]])),
        ("arc", json!([[200, 100], [220, 100]])),
        ("sector", json!([[200, 160], [220, 160]])),
        ("polyline", json!([[20, 200], [40, 200], [40, 200], [40, 220]])),
        ("polygon", json!([[100, 200], [140, 200], [120, 240]])),
    ];
    let mut ids = Vec::new();
    for (kind, points) in kinds {
        let mut args = json!({ "page": pg, "kind": kind, "points": points });
        match kind {
            "circle" => args["radius"] = json!(10),
            "arc" | "sector" => args["sweep"] = json!(90),
            _ => {}
        }
        prj = step(&pl, &prj, "add_shape", args.clone(), true, &[page]);
        let out = pl.run(pl.command("get_page").unwrap(), &mut prj.clone(), json!({ "page": pg }).as_object().unwrap()).unwrap();
        let s = prj.pages[0].graphics().shapes().last().unwrap().clone();
        assert!(out["shapes"].as_array().unwrap().iter().any(|x| x["id"] == s.id), "{kind}: get_page lists it");
        let mut again = prj.clone();
        let answer = pl.run(pl.command("add_shape").unwrap(), &mut again, args.as_object().unwrap()).unwrap();
        assert_eq!(answer["id"], again.pages[0].graphics().shapes().last().unwrap().id, "{kind}: the answer has the id");
        ids.push((kind, s));
    }
    let [line, rect, circle, ellipse, arc, sector, polyline, polygon] = ids.try_into().map(|v: [(&str, Shape); 8]| v.map(|x| x.1)).unwrap();
    assert_eq!((line.kind, line.a, line.b), (ShapeKind::Line, p(20.0, 20.0), p(60.0, 20.0)), "snapped to the grid");
    assert_eq!((rect.kind, rect.b), (ShapeKind::Rect, p(60.0, 80.0)));
    assert_eq!((circle.kind, circle.a, circle.b), (ShapeKind::Circle, p(100.0, 100.0), p(110.0, 100.0)), "the radius is kept as given");
    assert_eq!(ellipse.kind, ShapeKind::Ellipse);
    assert_eq!((arc.kind, arc.sweep, arc.pie), (ShapeKind::Arc, 90.0, false));
    assert_eq!((sector.kind, sector.pie), (ShapeKind::Arc, true));
    assert_eq!((polyline.kind, polyline.pts.len()), (ShapeKind::Polyline, 3), "repeated points dropped");
    assert_eq!((polygon.kind, polygon.pts.len()), (ShapeKind::Polygon, 3));
    assert!([&line, &rect, &circle, &polygon].iter().all(|s| !s.dashed && s.width == 0.0 && s.color.is_none() && s.layer.is_empty()), "the pen of the editor's tools");
}

/// #860: the pen of a new shape: line type, width, colour, fill and layer; without them the
/// default layer of shapes, as the editor's tools.
#[test]
fn shapes_take_a_pen_and_land_on_the_default_layer() {
    let mut prj = Project::new_default();
    prj.layers.push(graphics::Layer::new("Frames"));
    prj.layers.push(graphics::Layer::new("Links"));
    prj.default_layers.shape = "Frames".into();
    let mut s = crate::builtin::testing::with_project(prj);
    let pg = s.project().unwrap().pages[0].name.clone();
    let run = crate::builtin::testing::run;
    let plain = run(&mut s, "add_shape", json!({ "page": pg, "kind": "line", "points": [[20, 20], [40, 20]] })).unwrap();
    let link = run(&mut s, "add_shape", json!({ "page": pg, "kind": "rectangle", "points": [[20, 40], [60, 80]], "line_type": "dashed", "width": 0.5, "color": "#FF8000", "fill": true, "layer": "Links", "angle": 30 })).unwrap();
    let prj = s.project().unwrap();
    assert_eq!(shape_of(prj, &plain["id"]).layer, "Frames");
    let r = shape_of(prj, &link["id"]);
    assert_eq!((r.dashed, r.width, r.color, r.fill, r.layer.as_str(), r.angle), (true, 0.5, Some([255, 128, 0]), true, "Links", 30.0));
    assert_eq!(link["dashed"], true, "the answer is the shape as get_page lists it");
}

/// #860: `update_shape` changes points and pen by a typed step and keeps what is not given.
#[test]
fn shapes_are_updated_by_typed_steps() {
    let pl = crate::Plugins::new(Vec::<String>::new());
    let mut prj = Project::new_default();
    prj.layers.push(graphics::Layer::new("Links"));
    let (page, pg) = (prj.pages[0].id, prj.pages[0].name.clone());
    prj = step(&pl, &prj, "add_shape", json!({ "page": pg, "kind": "line", "points": [[20, 20], [40, 20]], "color": "#00FF00" }), true, &[page]);
    let line = prj.pages[0].graphics().shapes()[0].id;
    prj = step(&pl, &prj, "update_shape", json!({ "page": pg, "id": line, "points": [[20, 40], [80, 40]], "line_type": "dashed", "width": 1, "layer": "Links" }), true, &[page]);
    let s = &prj.pages[0].graphics().shapes()[0];
    assert_eq!((s.a, s.b, s.dashed, s.width, s.color, s.layer.as_str()), (p(20.0, 40.0), p(80.0, 40.0), true, 1.0, Some([0, 255, 0]), "Links"));
    prj = step(&pl, &prj, "update_shape", json!({ "page": pg, "id": line, "line_type": "solid", "color": "", "layer": "" }), true, &[page]);
    let s = &prj.pages[0].graphics().shapes()[0];
    assert_eq!((s.dashed, s.color, s.layer.as_str(), s.a), (false, None, "", p(20.0, 40.0)));
    prj = step(&pl, &prj, "add_shape", json!({ "page": pg, "kind": "arc", "points": [[100, 100], [120, 100]], "sweep": 90 }), true, &[page]);
    let arc = prj.pages[0].graphics().shapes()[1].id;
    prj = step(&pl, &prj, "update_shape", json!({ "page": pg, "id": arc, "points": [[200, 100]], "radius": 8, "sweep": -45 }), true, &[page]);
    let s = &prj.pages[0].graphics().shapes()[1];
    assert_eq!((s.a, s.b, s.sweep), (p(200.0, 100.0), p(208.0, 100.0), -45.0), "the centre moves, the start keeps its direction");
    prj = step(&pl, &prj, "add_shape", json!({ "page": pg, "kind": "polygon", "points": [[20, 200], [60, 200], [40, 240]] }), true, &[page]);
    let poly = prj.pages[0].graphics().shapes()[2].id;
    prj = step(&pl, &prj, "update_shape", json!({ "page": pg, "id": poly, "points": [[20, 200], [60, 200], [60, 240], [20, 240]], "fill": true }), true, &[page]);
    let s = &prj.pages[0].graphics().shapes()[2];
    assert_eq!((s.pts.len(), s.fill), (4, true));
    // A shape of no size (read from an old or imported file) still takes a new pen.
    let id = prj.new_id();
    prj.pages[0].graphics_mut().shapes_mut().push(Shape { id, kind: ShapeKind::Arc, ..Default::default() });
    prj = step(&pl, &prj, "update_shape", json!({ "page": pg, "id": id, "width": 0.7 }), true, &[page]);
    assert_eq!(prj.pages[0].graphics().shapes()[3].width, 0.7);
}

/// #860: what a shape cannot take is refused with no change and no step.
#[test]
fn shape_commands_refuse_invalid_input_without_a_change() {
    use crate::builtin::step_testing::refused;
    let pl = crate::Plugins::new(Vec::<String>::new());
    let mut prj = Project::new_default();
    let pg = prj.pages[0].name.clone();
    prj = step(&pl, &prj, "add_shape", json!({ "page": pg, "kind": "line", "points": [[20, 20], [40, 20]] }), true, &[]);
    let line = prj.pages[0].graphics().shapes()[0].id;
    let add = |extra: Value| {
        let mut a = json!({ "page": pg, "kind": "rectangle", "points": [[20, 40], [60, 80]] });
        a.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        a
    };
    let cases = [
        ("add_shape", add(json!({ "kind": "spline" })), "Unknown shape kind: spline"),
        ("add_shape", add(json!({ "page": "99" })), "No page named 99"),
        ("add_shape", add(json!({ "points": [] })), "Two points needed"),
        ("add_shape", add(json!({ "points": [[20, 40]] })), "Two points needed"),
        ("add_shape", add(json!({ "points": [[20, 40], [21, 41]] })), "no size"),
        ("add_shape", add(json!({ "points": [[20, 40], [1e39, 80]] })), "outside the page"),
        ("add_shape", add(json!({ "points": [[20, 40], [500, 80]] })), "outside the page"),
        ("add_shape", add(json!({ "kind": "polyline", "points": [[20, 40], [20, 40]] })), "at least two points"),
        ("add_shape", add(json!({ "kind": "polygon", "points": [[20, 40], [40, 40]] })), "at least three points"),
        ("add_shape", add(json!({ "kind": "circle", "points": [[100, 100]] })), "centre and a radius"),
        ("add_shape", add(json!({ "kind": "circle", "points": [[100, 100]], "radius": 0 })), "no size"),
        ("add_shape", add(json!({ "kind": "circle", "points": [[100, 100]], "radius": 1e39 })), "too large"),
        ("add_shape", add(json!({ "kind": "circle", "points": [[400, 100]], "radius": 40 })), "would leave the page"),
        ("add_shape", add(json!({ "kind": "circle", "points": [[12, 100], [12, 120]] })), "would leave the page"),
        ("add_shape", add(json!({ "points": [[4, 4], [100, 40]], "angle": 45 })), "would leave the page"),
        ("add_shape", add(json!({ "points": [[20, 40], [60, 41]] })), "no size"),
        ("add_shape", add(json!({ "kind": "ellipse", "points": [[20, 40], [20, 80]] })), "no size"),
        ("add_shape", add(json!({ "kind": "polygon", "points": [[20, 40], [60, 40], [20, 40]] })), "at least three points"),
        ("add_shape", add(json!({ "layer": " Links" })), "No layer  Links"),
        ("add_shape", add(json!({ "kind": "arc", "points": [[100, 100], [120, 100]] })), "sweep other than 0"),
        ("add_shape", add(json!({ "kind": "arc", "points": [[100, 100], [120, 100]], "sweep": 400 })), "sweep"),
        ("add_shape", add(json!({ "radius": 5 })), "radius does not apply"),
        ("add_shape", add(json!({ "sweep": 5 })), "sweep does not apply"),
        ("add_shape", add(json!({ "kind": "line", "angle": 5 })), "angle does not apply"),
        ("add_shape", add(json!({ "line_type": "dash_dot" })), "layer with the line type dash-dot"),
        ("add_shape", add(json!({ "line_type": "wavy" })), "Unknown line style: wavy"),
        ("add_shape", add(json!({ "width": 6 })), "width"),
        ("add_shape", add(json!({ "width": -1 })), "width"),
        ("add_shape", add(json!({ "color": "orange" })), "Not a colour"),
        ("add_shape", add(json!({ "layer": "Nowhere" })), "No layer Nowhere"),
        ("add_shape", add(json!({ "kind": "line", "fill": true })), "Only closed shapes can be filled"),
        ("update_shape", json!({ "page": pg, "id": 4242, "width": 1 }), "No shape with id 4242"),
        ("update_shape", json!({ "page": "99", "id": line, "width": 1 }), "No page named 99"),
        ("update_shape", json!({ "page": pg, "id": line, "points": [[20, 20], [40, 20], [60, 20]] }), "Two points needed"),
        ("update_shape", json!({ "page": pg, "id": line, "radius": 3 }), "radius does not apply"),
        ("update_shape", json!({ "page": pg, "id": line, "points": [[20, 20], [500, 20]] }), "outside the page"),
        ("update_shape", json!({ "page": pg, "id": line, "width": 1, "color": "#12" }), "Not a colour"),
    ];
    for (name, args, error) in cases {
        let err = refused(&pl, &prj, name, args.clone());
        assert!(err.contains(error), "{name} {args}: {err}");
    }
}

/// #860: an old project whose pages repeat an id gets no refusal of `add_shape` and
/// `update_shape` that `add_text` and `update_text` do not have.
#[test]
fn shape_commands_treat_repeated_page_ids_as_the_text_commands_do() {
    use crate::builtin::step_testing::attempt;
    let pl = crate::Plugins::new(Vec::<String>::new());
    let mut prj = Project::new_default();
    let pg = prj.pages[0].name.clone();
    prj = step(&pl, &prj, "add_shape", json!({ "page": pg, "kind": "line", "points": [[20, 20], [40, 20]] }), true, &[]);
    prj = step(&pl, &prj, "add_text", json!({ "page": pg, "x": 20, "y": 60, "text": "x" }), true, &[]);
    let (shape, text) = (prj.pages[0].graphics().shapes()[0].id, prj.pages[0].texts[0].id);
    let mut second = prj.pages[0].clone();
    second.name = "2".into();
    prj.pages.push(second);
    let ok = |name: &str, args: Value| attempt(&pl, &prj, name, args).0.is_ok();
    assert_eq!(
        ok("add_shape", json!({ "page": pg, "kind": "line", "points": [[20, 100], [40, 100]] })),
        ok("add_text", json!({ "page": pg, "x": 20, "y": 100, "text": "y" }))
    );
    assert_eq!(ok("update_shape", json!({ "page": pg, "id": shape, "width": 1 })), ok("update_text", json!({ "page": pg, "id": text, "bold": true })));
}

/// #875 review: the kind names of `get_page` and of the answer are taken back, a closing
/// point of a polygon is dropped, and an empty layer is the default layer while a named one
/// is looked up as given.
#[test]
fn shapes_take_back_their_listed_kinds_closing_points_and_layers() {
    let mut prj = Project::new_default();
    prj.layers.push(graphics::Layer::new("Links"));
    prj.default_layers.shape = "Links".into();
    let mut s = crate::builtin::testing::with_project(prj);
    let pg = s.project().unwrap().pages[0].name.clone();
    let run = crate::builtin::testing::run;
    let rect = run(&mut s, "add_shape", json!({ "page": pg, "kind": "rectangle", "points": [[20, 40], [60, 80]] })).unwrap();
    let again = run(&mut s, "add_shape", json!({ "page": pg, "kind": rect["kind"], "points": [[20, 40], [60, 80]], "layer": "" })).unwrap();
    assert_eq!((again["kind"].as_str(), again.get("layer")), (Some("Rect"), None), "Rect is taken back; empty: the default layer");
    for kind in ["Line", "Circle", "Ellipse", "Arc", "Polyline", "Polygon"] {
        let points = match kind {
            "Polygon" => json!([[100, 100], [140, 100], [120, 140]]),
            _ => json!([[100, 100], [120, 120]]),
        };
        let sweep = if kind == "Arc" { json!(90) } else { Value::Null };
        let out = run(&mut s, "add_shape", json!({ "page": pg, "kind": kind, "points": points, "sweep": sweep })).unwrap();
        assert_eq!(out["kind"], kind);
    }
    let closed = run(&mut s, "add_shape", json!({ "page": pg, "kind": "polygon", "points": [[20, 200], [60, 200], [40, 240], [20, 200]] })).unwrap();
    assert_eq!(shape_of(s.project().unwrap(), &closed["id"]).pts.len(), 3, "the closing point is dropped");
    assert_eq!(shape_of(s.project().unwrap(), &rect["id"]).layer, "Links");
    let blank = run(&mut s, "update_shape", json!({ "page": pg, "id": rect["id"], "layer": " " })).unwrap();
    assert_eq!(blank.get("layer"), None, "blank: the default layer");
}

fn label_texts(svg: &str, text: &str) -> usize {
    svg.matches(&format!(">{text}</text>")).count()
}

/// The page of issue #888: an L1 wire without a colour of its own, and a wire between
/// two coils set to RD and 1.5 mm²; returns the ids of both.
fn issue_888_page(s: &mut Session) -> (u64, u64) {
    run(s, "place_symbol", json!({"page":"1","symbol":"pot_l1","x":200,"y":80})).unwrap();
    for (tag, x, y) in [("-K3", 200, 140), ("-K1", 100, 100), ("-K2", 100, 160)] {
        run(s, "place_symbol", json!({"page":"1","symbol":"coil","x":x,"y":y,"tag":tag})).unwrap();
    }
    let l1 = run(s, "connect", json!({"page":"1","from":"L1:1","to":"-K3:A1"})).unwrap()["ids"][0].as_u64().unwrap();
    let k = run(s, "connect", json!({"page":"1","from":"-K1:A2","to":"-K2:A1"})).unwrap()["ids"][0].as_u64().unwrap();
    run(s, "update_wire", json!({"page":"1","id":k,"color":"RD","cross_section":"1.5 mm²"})).unwrap();
    (l1, k)
}

fn label(kind: &str) -> Value {
    json!({"items":[{"kind":kind,"along":0.5,"offset":[1,0],"size":3.5,"anchor":"Left","angle":0}]})
}

#[test]
fn colour_labels_show_the_resulting_colour_of_the_wire() {
    let mut s = crate::builtin::testing::new_session();
    let (l1, k) = issue_888_page(&mut s);
    let before = page_svg(s.project().unwrap(), 0);
    for id in [l1, k] {
        run(&mut s, "update_wire", json!({"page":"1","id":id,"labels":label("Color")})).unwrap();
    }
    let page = run(&mut s, "get_page", json!({"page":"1"})).unwrap();
    let resulting = |id: u64| page["wires"].as_array().unwrap().iter().find(|w| w["id"] == id).unwrap()["resulting_color"].clone();
    assert_eq!((resulting(l1), resulting(k)), (json!("BK"), json!("RD")));
    let svg = page_svg(s.project().unwrap(), 0);
    assert_eq!(label_texts(&svg, "BK") - label_texts(&before, "BK"), 1, "the L1 wire takes BK from its potential");
    assert_eq!(label_texts(&svg, "RD") - label_texts(&before, "RD"), 1, "the -K1/-K2 wire keeps its own RD");
}

#[test]
fn labels_of_a_wire_with_only_the_defaults_show_the_defaults() {
    let mut s = crate::builtin::testing::new_session();
    run(&mut s, "set_wire_defaults", json!({"color":"VT","cross_section":"0.75 mm²"})).unwrap();
    let id = run(&mut s, "add_wire", json!({"page":"1","points":[[40,40],[80,40]]})).unwrap()["ids"][0].as_u64().unwrap();
    let both = json!({"items":[{"kind":"Color","along":0.5,"offset":[0,-1]},{"kind":"CrossSection","along":0.5,"offset":[0,2]}]});
    run(&mut s, "update_wire", json!({"page":"1","id":id,"labels":both})).unwrap();
    let svg = page_svg(s.project().unwrap(), 0);
    assert_eq!((label_texts(&svg, "VT"), label_texts(&svg, "0.75 mm²")), (1, 1));
}

#[test]
fn cross_section_labels_show_the_own_or_the_resulting_cross_section() {
    let mut s = crate::builtin::testing::new_session();
    let (l1, k) = issue_888_page(&mut s);
    for id in [l1, k] {
        run(&mut s, "update_wire", json!({"page":"1","id":id,"labels":label("CrossSection")})).unwrap();
    }
    let page = run(&mut s, "get_page", json!({"page":"1"})).unwrap();
    let cross = |id: u64| page["wires"].as_array().unwrap().iter().find(|w| w["id"] == id).unwrap()["resulting_cross_section"].as_str().unwrap().to_string();
    let (own, resulting) = (cross(k), cross(l1));
    assert_ne!(own, resulting);
    let svg = page_svg(s.project().unwrap(), 0);
    assert_eq!((label_texts(&svg, &own), label_texts(&svg, &resulting)), (1, 1), "{own} and {resulting}");
    run(&mut s, "update_wire", json!({"page":"1","id":k,"cross_section":"4 mm²"})).unwrap();
    assert_eq!(label_texts(&page_svg(s.project().unwrap(), 0), "4 mm²"), 1, "the label follows the wire");
}

#[test]
fn cross_section_labels_round_trip_through_update_wire_and_the_project_file() {
    let mut s = crate::builtin::testing::new_session();
    let id = run(&mut s, "add_wire", json!({"page":"1","points":[[40,40],[80,40]]})).unwrap()["ids"][0].as_u64().unwrap();
    let layout = label("CrossSection");
    let changed = run(&mut s, "update_wire", json!({"page":"1","id":id,"cross_section":"1.5 mm²","labels":layout})).unwrap();
    assert_eq!(changed["labels"][0]["kind"], "CrossSection");
    let saved = s.project().unwrap().to_json();
    let reopened = Project::from_json(&saved).unwrap();
    assert_eq!(reopened.pages[0].wires[0].labels, s.project().unwrap().pages[0].wires[0].labels);
    assert_eq!(reopened.to_json(), saved);
    let read = run(&mut s, "update_wire", json!({"page":"1","id":id})).unwrap();
    assert_eq!(read["labels"], changed["labels"]);
}

#[test]
fn update_wire_refuses_label_kinds_it_does_not_know() {
    let mut s = crate::builtin::testing::new_session();
    let id = run(&mut s, "add_wire", json!({"page":"1","points":[[40,40],[80,40]]})).unwrap()["ids"][0].as_u64().unwrap();
    let before = s.project().unwrap().pages[0].wires[0].labels.clone();
    for kind in ["Colour", "cross_section", "Unknown"] {
        let err = run(&mut s, "update_wire", json!({"page":"1","id":id,"labels":label(kind)})).unwrap_err();
        assert!(err.contains("Invalid wire label layout"), "{kind}: {err}");
    }
    assert_eq!(s.project().unwrap().pages[0].wires[0].labels, before, "nothing stored");
    run(&mut s, "update_wire", json!({"page":"1","id":id,"labels":label("CrossSection")})).unwrap();
}

#[test]
fn user_pin_designation_sides_are_editable_and_invalid_changes_are_atomic() {
    use openecraft_core::symlib::{UserPin, UserSymbol};
    let mut s = new_session();
    s.project_mut().unwrap().symbols.push(UserSymbol { key: "user:port".into(), pins: vec![UserPin::default(); 2], ..Default::default() });
    let set = run(&mut s, "set_pin_designation_side", json!({ "symbol": "user:port", "pin": 1, "side": "right" })).unwrap();
    assert_eq!(set["side"], "right");
    assert_eq!(s.project().unwrap().symbols[0].pin_label_sides, [(1, LabelSide::Right)].into());
    let definitions = run(&mut s, "list_symbols", json!({ "query": "user:port" })).unwrap();
    assert_eq!(definitions[0]["pin_label_sides"]["1"], "right");
    let before = s.project().unwrap().symbols[0].clone();
    for (symbol, pin, side) in [("user:port", 2, "right"), ("user:port", 0, "up"), ("user:port", -1, "left"), ("user:none", 0, "left")] {
        assert!(run(&mut s, "set_pin_designation_side", json!({ "symbol": symbol, "pin": pin, "side": side })).is_err());
        assert_eq!(s.project().unwrap().symbols[0], before);
    }
    run(&mut s, "set_pin_designation_side", json!({ "symbol": "user:port", "pin": 1, "side": "auto" })).unwrap();
    assert!(s.project().unwrap().symbols[0].pin_label_sides.is_empty());
}

#[test]
fn macros_carry_the_preferred_designation_sides_of_their_symbols() {
    let mut s = new_session();
    let x = [0.0, 5.0, 10.0, 15.0];
    let m = json!({"name": "Breaker", "clip": {
        "symbol_defs": [{
            "key": "user:four_pole", "name": "Four-pole breaker",
            "prims": x.iter().map(|x| json!({"Line": {"a": {"x": x, "y": 0.0}, "b": {"x": x, "y": 5.0}, "dashed": false}})).collect::<Vec<_>>(),
            "pins": x.iter().enumerate().map(|(k, x)| json!({"pos": {"x": x, "y": 0.0}, "label": (2 * k + 1).to_string()})).collect::<Vec<_>>(),
            "pin_label_sides": {"0": "right", "1": "right", "2": "right", "3": "right"}
        }],
        "symbols": [{"id": 1, "sym": "user:four_pole", "pos": {"x": 0, "y": 0}, "rot": 1, "pins": ["1", "3", "5", "7"]}]
    }});
    run(&mut s, "insert_macro", json!({ "page": "1", "macro": m.to_string(), "x": 40, "y": 40 })).unwrap();
    let prj = s.project().unwrap();
    assert_eq!(prj.symbols[0].pin_label_sides.len(), 4);
    let id = prj.pages[0].symbols.iter().find(|x| x.sym == "user:four_pole").unwrap().id;
    for pin in ["1", "3", "5", "7"] {
        let place = run(&mut s, "place_pin_label", json!({ "page": "1", "id": id, "pin": pin })).unwrap();
        // Right of the symbol turned a quarter clockwise is below on the page.
        assert_eq!(place["side"], "below", "{place}");
    }
}

#[test]
fn a_further_placement_shows_and_changes_the_text_of_its_function() {
    use openecraft_core::model::{Page, PageKind, SymbolInst};
    let (p, mut prj) = setup();
    let (page, function) = prj.pages.iter().enumerate().find_map(|(i, pg)| pg.symbols.iter().find(|s| s.tag == "-K1").map(|s| (i, s.id))).unwrap();
    prj.pages[page].symbols.iter_mut().find(|s| s.id == function).unwrap().function_text = "Motor".into();
    let (page_id, id) = (prj.new_id(), prj.new_id());
    let mut overview = Page::new(page_id, "77", "Overview", PageKind::Schematic);
    overview.symbols.push(SymbolInst { id, sym: "sl_contactor".into(), tag: "-K1".into(), function, pos: openecraft_core::geom::p(100.0, 100.0), ..Default::default() });
    prj.pages.push(overview);
    let shown = |prj: &Project| {
        let v = crate::builtin::step_testing::attempt(&p, prj, "get_page", json!({ "page": "77" })).0.unwrap()["symbols"][0].clone();
        (v["placement_of"].clone(), v["function_text"].clone())
    };
    assert_eq!(shown(&prj), (json!(function), json!("Motor")));
    let args = json!({ "page": "77", "id": id, "function_text": "Fan", "x": 120 });
    let after = step(&p, &prj, "update_symbol", args.clone(), true, &[page_id, prj.pages[page].id]);
    let placed = &after.pages.last().unwrap().symbols[0];
    assert_eq!((placed.pos.x, placed.function_text.as_str()), (120.0, ""));
    assert_eq!(after.pages[page].symbols.iter().find(|s| s.id == function).unwrap().function_text, "Fan");
    assert_eq!(shown(&after).1, json!("Fan"));
    // The function on a released page stays as released.
    prj.pages[page].locked = true;
    crate::builtin::step_testing::refused(&p, &prj, "update_symbol", args);
}

#[test]
fn the_label_of_a_terminals_placement_goes_to_the_terminal_with_its_level() {
    use openecraft_core::model::{Page, PageKind, SymbolInst};
    let (p, mut prj) = setup();
    let (page, terminal, tag, sym) = prj.pages.iter().enumerate().find_map(|(i, pg)| pg.symbols.iter().find(|s| s.tag == "-X1" && s.label == "1").map(|s| (i, s.id, s.tag.clone(), s.sym.clone()))).unwrap();
    let (page_id, id) = (prj.new_id(), prj.new_id());
    let mut overview = Page::new(page_id, "77", "Overview", PageKind::Schematic);
    overview.symbols.push(SymbolInst { id, sym, tag, function: terminal, ..Default::default() });
    prj.pages.push(overview);
    let after = step(&p, &prj, "update_symbol", json!({ "page": "77", "id": id, "label": "93@2" }), true, &[prj.pages[page].id]);
    let function = after.pages[page].symbols.iter().find(|s| s.id == terminal).unwrap();
    assert_eq!((function.label.as_str(), function.own_level()), ("93", Some(2)));
    assert_eq!(after.pages.last(), prj.pages.last(), "the placement holds nothing of it");
}

/// -Q1 (id 100) on page 1, its single-line symbol (200) on page 2, pages of the other kinds and -K1 with two coils (400, 401)
/// and a contact (402).
fn placements_project() -> Project {
    let page = |id: u64, kind: PageKind| Page::new(id, &id.to_string(), "", kind);
    let mut prj = Project { pages: vec![page(1, PageKind::Schematic), page(2, PageKind::Schematic), page(3, PageKind::Overview), page(4, PageKind::Graphic), page(5, PageKind::Schematic)], next_id: 1000, ..Default::default() };
    let symbol = |id: u64, sym: &str, tag: &str, x: f32| {
        let def = symbols::builtin(sym).unwrap();
        let mut s = SymbolInst { id, sym: sym.into(), pos: p(x, 100.0), pins: def.pins.iter().map(|x| x.label.to_string()).collect(), ..Default::default() };
        s.set_tag(tag);
        s
    };
    prj.pages[0].symbols.push(SymbolInst { function_text: "Feed pump".into(), ..symbol(100, "cb3", "-Q1", 100.0) });
    prj.pages[0].symbols.extend([symbol(400, "coil", "-K1", 160.0), symbol(401, "coil", "-K1", 200.0), symbol(402, "no", "-K1", 240.0)]);
    prj.pages[1].symbols.push(SymbolInst { function: 100, ..symbol(200, "sl_cb", "-Q1", 100.0) });
    prj.normalize();
    prj
}

fn sym(prj: &Project, id: u64) -> (String, SymbolInst) {
    let (page, s) = openecraft_core::properties::find_symbol(prj, id).unwrap_or_else(|| panic!("no symbol {id}"));
    (prj.pages[page].name.clone(), s.clone())
}

fn active(prj: &mut Project, types: &str) {
    openecraft_core::properties::set(prj, &openecraft_core::properties::Object::Project, representation::ACTIVE_TYPES, types).unwrap();
}

#[test]
fn placement_commands_make_only_typed_ops() {
    let mut prj = placements_project();
    let plugins = setup().0;
    let go = |prj: &mut Project, name: &str, args: Value| *prj = step(&plugins, prj, name, args, true, &[]);
    go(&mut prj, "place_function", json!({"id": 100, "page": "3", "symbol": "cb3", "x": 60, "y": 60}));
    let overview = prj.pages[2].symbols[0].clone();
    assert_eq!((overview.function, overview.tag.as_str(), overview.function_text.as_str()), (100, "-Q1", ""));
    // A placement names its function too, and an overview page takes several.
    go(&mut prj, "place_function", json!({"id": 200, "page": "3", "symbol": "cb3", "x": 100, "y": 60, "rotation": 90}));
    assert_eq!((prj.pages[2].symbols[1].function, prj.pages[2].symbols[1].rot), (100, 1));
    go(&mut prj, "move_placement", json!({"id": 200, "x": 80, "y": 80, "page": "5"}));
    go(&mut prj, "replace_symbol", json!({"id": 401, "symbol": "coil_on"}));
    go(&mut prj, "set_main_function", json!({"id": 401}));
    go(&mut prj, "remove_placement", json!({"id": 100}));
    assert_eq!(sym(&prj, 200).1.function_text, "Feed pump");
    assert!(prj.pages[2].symbols.iter().all(|s| s.function == 200));
    // The function drawn in single-line gets its multi-line symbol again.
    go(&mut prj, "place_function", json!({"id": 200, "page": "1", "symbol": "cb3", "x": 100, "y": 100}));
    assert_eq!(openecraft_core::placements::faults(&prj), []);
}

#[test]
fn place_function_refuses_what_the_type_does_not_allow() {
    use crate::builtin::step_testing::refused;
    let (p, _) = setup();
    let at = |page: &str, symbol: &str| json!({"id": 100, "page": page, "symbol": symbol, "x": 60, "y": 60});
    let mut prj = placements_project();
    assert!(refused(&p, &prj, "place_function", at("4", "cb3")).contains("graphics"));
    assert!(refused(&p, &prj, "place_function", at("5", "sl_cb")).contains("already placed as single_line on page 2"));
    assert!(refused(&p, &prj, "place_function", at("5", "cb3")).contains("already placed as multi_line on page 1"));
    let on = |id: u64| json!({"id": id, "page": "3", "symbol": "cb3", "x": 60, "y": 60});
    assert!(refused(&p, &prj, "place_function", on(999)).contains("No symbol"));
    prj.pages[2].locked = true;
    refused(&p, &prj, "place_function", on(100));
    prj.pages[2].locked = false;
    // The function's own page may be released: it does not change.
    prj.pages[0].locked = true;
    step(&p, &prj, "place_function", on(100), true, &[3]);
    prj.pages[0].locked = false;
    active(&mut prj, "multi_line, single_line");
    assert!(refused(&p, &prj, "place_function", at("3", "cb3")).contains("overview is not active"));
}

#[test]
fn place_function_gives_a_single_line_function_its_multi_line_symbol() {
    use crate::builtin::step_testing::{attempt, refused};
    let (p, _) = setup();
    let mut prj = placements_project();
    prj.pages[0].symbols.retain(|s| s.id != 100);
    let s = &mut prj.pages[1].symbols[0];
    (s.function, s.function_text) = (0, "Feed pump".into());
    let args = json!({"id": 200, "page": "5", "symbol": "cb3", "x": 100, "y": 100});
    let (out, after, steps) = attempt(&p, &prj, "place_function", args.clone());
    let out = out.unwrap();
    let new = out["id"].as_u64().unwrap();
    assert_eq!((out["function_moved"].clone(), out["type"].as_str(), steps), (json!({"from": 200, "to": new}), Some("multi_line"), 1));
    assert_eq!((sym(&after, new).1.function_text.as_str(), sym(&after, new).1.function), ("Feed pump", 0));
    assert_eq!((sym(&after, 200).1.function_text.as_str(), sym(&after, 200).1.function), ("", new));
    prj.pages[1].locked = true;
    refused(&p, &prj, "place_function", args);
}

#[test]
fn move_placement_keeps_the_id_and_the_links_on_another_page() {
    let (plugins, _) = setup();
    let prj = placements_project();
    for id in [100, 200] {
        let after = step(&plugins, &prj, "move_placement", json!({"id": id, "x": 60, "y": 80, "page": "5"}), true, &[5]);
        let (page, s) = sym(&after, id);
        assert_eq!((page.as_str(), s.pos, s.tag.as_str()), ("5", p(60.0, 80.0), "-Q1"));
        assert_eq!(after.function_id(200), Ok(100));
        assert_eq!(after.pages.iter().flat_map(|p| &p.symbols).filter(|s| s.id == id).count(), 1);
    }
    let after = step(&plugins, &prj, "move_placement", json!({"id": 200, "x": 60, "y": 80}), true, &[2]);
    assert_eq!(sym(&after, 200).0, "2", "without a page it stays on its page");
}

#[test]
fn move_placement_refuses_what_place_function_refuses() {
    use crate::builtin::step_testing::refused;
    let (p, _) = setup();
    let mut prj = placements_project();
    let to = |id: u64, page: &str| json!({"id": id, "x": 60, "y": 80, "page": page});
    assert!(refused(&p, &prj, "move_placement", to(200, "4")).contains("graphics"));
    assert!(refused(&p, &prj, "move_placement", to(100, "3")).contains("place_function"), "the function itself on an overview page");
    // A multi-line symbol is a placement on an overview page only, also where the function is drawn in single-line.
    let lone = step(&p, &step(&p, &prj, "place_function", json!({"id": 100, "page": "3", "symbol": "cb3", "x": 60, "y": 60}), true, &[3]), "remove_placement", json!({"id": 100}), true, &[1]);
    assert!(refused(&p, &lone, "move_placement", to(lone.pages[2].symbols[0].id, "5")).contains("further placement"));
    // A second one of a type that stands once.
    let twice = step(&p, &prj, "place_function", json!({"id": 100, "page": "3", "symbol": "sl_cb", "x": 60, "y": 60}), true, &[3]);
    assert!(refused(&p, &twice, "move_placement", to(twice.pages[2].symbols[0].id, "5")).contains("already placed as single_line on page 2"));
    // The main function drawn in single-line alone would be an overview without a main function.
    let single = step(&p, &prj, "remove_placement", json!({"id": 100}), true, &[1, 2]);
    assert!(refused(&p, &single, "move_placement", to(200, "3")).contains("place_function"));
    refused(&p, &prj, "move_placement", json!({"id": 200, "x": 6000, "y": 80}));
    active(&mut prj, "multi_line");
    assert!(refused(&p, &prj, "move_placement", to(200, "5")).contains("single_line is not active"));
    active(&mut prj, "");
    for locked in [1, 4] {
        prj.pages[locked].locked = true;
        refused(&p, &prj, "move_placement", to(200, "5"));
        prj.pages[locked].locked = false;
    }
}

#[test]
fn remove_placement_hands_the_function_on_or_keeps_the_only_main_one() {
    use crate::builtin::step_testing::{attempt, refused};
    let (p, _) = setup();
    let mut prj = placements_project();
    let (out, after, _) = attempt(&p, &prj, "remove_placement", json!({"id": 100}));
    assert_eq!(out.unwrap(), json!({"removed": 100, "tag": "-Q1", "function": 200}));
    assert_eq!((sym(&after, 200).1.function, sym(&after, 200).1.function_text.as_str()), (0, "Feed pump"));
    // The single-line symbol is the only one left.
    assert!(refused(&p, &after, "remove_placement", json!({"id": 200})).contains("delete_device"));
    // An overview cannot be the main function.
    let after = step(&p, &after, "place_function", json!({"id": 200, "page": "3", "symbol": "cb3", "x": 60, "y": 60}), true, &[3]);
    refused(&p, &after, "remove_placement", json!({"id": 200}));
    let (out, _, _) = attempt(&p, &after, "remove_placement", json!({"id": after.pages[2].symbols[0].id}));
    assert_eq!(out.unwrap()["function"], 200);
    // A contact without another drawing goes with its function.
    let (out, _, _) = attempt(&p, &prj, "remove_placement", json!({"id": 402}));
    assert!(out.unwrap()["function"].is_null());
    prj.pages[1].locked = true;
    refused(&p, &prj, "remove_placement", json!({"id": 100}));
}

#[test]
fn set_main_function_moves_the_role_in_one_step() {
    use crate::builtin::step_testing::{attempt, refused};
    let (p, _) = setup();
    let mut prj = placements_project();
    let (out, after, steps) = attempt(&p, &prj, "set_main_function", json!({"id": 401}));
    assert_eq!((out.unwrap(), steps), (json!({"tag": "-K1", "main": 401, "auxiliary": [400]}), 1));
    assert_eq!([400, 401, 402].map(|id| sym(&after, id).1.auxiliary), [true, false, false]);
    // Again nothing changes, and back it is the other way round.
    assert_eq!(attempt(&p, &after, "set_main_function", json!({"id": 401})).2, 0);
    let back = step(&p, &after, "set_main_function", json!({"id": 400}), true, &[1]);
    assert_eq!([400, 401].map(|id| sym(&back, id).1.auxiliary), [false, true]);
    // The auxiliary one may go, the main one is the only one left.
    assert!(refused(&p, &after, "remove_placement", json!({"id": 401})).contains("set_main_function"));
    step(&p, &after, "remove_placement", json!({"id": 400}), true, &[1]);

    assert!(refused(&p, &prj, "set_main_function", json!({"id": 402})).contains("draws no main function"));
    prj.pages[0].symbols.retain(|s| s.id != 100);
    prj.pages[1].symbols.clear();
    let mut lone = prj.pages[0].symbols[0].clone();
    lone.id = 500;
    lone.set_tag("-Q9");
    prj.pages[2].symbols.push(lone);
    assert!(refused(&p, &prj, "set_main_function", json!({"id": 500})).contains("in no representation"));
}

#[test]
fn replace_symbol_refuses_another_number_of_connection_points() {
    use crate::builtin::step_testing::refused;
    let (p, _) = setup();
    let prj = placements_project();
    assert!(refused(&p, &prj, "replace_symbol", json!({"id": 100, "symbol": "cb1"})).contains("connection points"));
    // A further placement stays one, also by update_symbol.
    assert!(refused(&p, &prj, "replace_symbol", json!({"id": 200, "symbol": "cb1"})).contains("already placed as multi_line"));
    assert!(refused(&p, &prj, "update_symbol", json!({"id": 200, "page": "2", "symbol": "cb1"})).contains("further placement"));
}

#[test]
fn place_function_refuses_a_second_main_function_and_the_loss_of_the_only_one() {
    use crate::builtin::step_testing::{attempt, refused};
    let (p, _) = setup();
    let at = |id: u64, page: &str, symbol: &str| json!({"id": id, "page": page, "symbol": symbol, "x": 60, "y": 60});
    // A single-line symbol nobody linked to the breaker of its device.
    let mut prj = placements_project();
    prj.pages[1].symbols[0].function = 0;
    assert!(refused(&p, &prj, "place_function", at(200, "5", "cb3")).contains("at symbol 100"));
    assert!(refused(&p, &prj, "place_function", at(200, "3", "cb3")).contains("no function of this device"));
    // Drawn in single-line alone: no contact takes it over.
    prj.pages[0].symbols.retain(|s| s.id != 100);
    assert!(refused(&p, &prj, "place_function", at(200, "5", "no")).contains("draws no main function"));
    // A definition the new symbol cannot have is dropped.
    let breaker = openecraft_core::functions::default_for_symbol(&prj, "cb3").key.clone();
    prj.pages[1].symbols[0].function_def = breaker.clone();
    for (symbol, kept) in [("cb3", breaker.as_str()), ("coil", "")] {
        let (out, after, _) = attempt(&p, &prj, "place_function", at(200, "5", symbol));
        assert_eq!(sym(&after, out.unwrap()["id"].as_u64().unwrap()).1.function_def, kept, "{symbol}");
    }
    // The label of a P&ID symbol names its loop.
    let def = symbols::builtin("pid_instrument").unwrap();
    let mut instrument = SymbolInst { id: 600, sym: def.key.to_string(), label: "TIC 101".into(), pos: p_at(60.0), ..Default::default() };
    instrument.set_tag("-B1");
    prj.pages[4].symbols.push(instrument);
    assert!(refused(&p, &prj, "place_function", at(600, "1", "coil")).contains("further placement"));
}

fn p_at(x: f32) -> openecraft_core::geom::P {
    p(x, 60.0)
}

#[test]
fn a_device_left_with_auxiliary_functions_gets_a_main_one() {
    let (p, _) = setup();
    let prj = step(&p, &placements_project(), "set_main_function", json!({"id": 401}), true, &[1]);
    let auxiliary = |prj: &Project, id: u64| sym(prj, id).1.auxiliary;
    assert!(auxiliary(&prj, 400));
    // The main one deleted, given to another device or drawn as a contact.
    let gone = step(&p, &prj, "delete_items", json!({"page": "1", "ids": [401]}), true, &[1]);
    let retagged = step(&p, &prj, "update_symbol", json!({"page": "1", "id": 401, "tag": "-K2"}), true, &[1]);
    let contact = step(&p, &prj, "replace_symbol", json!({"id": 401, "symbol": "no"}), true, &[1]);
    for after in [&gone, &retagged, &contact] {
        assert!(!auxiliary(after, 400));
    }
    // The auxiliary one given to another device.
    let own = step(&p, &prj, "update_symbol", json!({"page": "1", "id": 400, "tag": "-K2"}), true, &[1]);
    assert!(!auxiliary(&own, 400) && !auxiliary(&own, 401));
    // Moving the contact changes no role.
    assert!(auxiliary(&step(&p, &prj, "move_placement", json!({"id": 402, "x": 60, "y": 60}), true, &[1]), 400));
}

#[test]
fn an_auxiliary_function_left_in_single_line_is_drawn_again_as_one() {
    let (p, _) = setup();
    let base = step(&p, &placements_project(), "set_main_function", json!({"id": 401}), true, &[1]);
    for removed in [400, 401] {
        let mut prj = step(&p, &base, "place_function", json!({"id": removed, "page": "2", "symbol": "sl_contactor", "x": 160, "y": 60}), true, &[2]);
        let single = prj.pages[1].symbols.last().unwrap().id;
        prj = step(&p, &prj, "remove_placement", json!({"id": removed}), true, &[1, 2]);
        prj = step(&p, &prj, "place_function", json!({"id": single, "page": "5", "symbol": "coil", "x": 60, "y": 60}), true, &[2, 5]);
        let other = 801 - removed;
        assert!(prj.pages[4].symbols[0].auxiliary && !sym(&prj, other).1.auxiliary, "{removed}");
    }
}

#[test]
fn a_protected_or_parked_auxiliary_function_is_not_made_the_main_one_at_once() {
    use openecraft_core::placements::changes;
    let (p, _) = setup();
    let before = step(&p, &placements_project(), "set_main_function", json!({"id": 401}), true, &[1]);
    let mut held = before.clone();
    held.protection.objects.insert(400, Default::default());
    let mut after = held.clone();
    after.pages[0].symbols.retain(|s| s.id != 401);
    assert!(changes(&after, &held).is_empty());
    // On a page that was released then: once it may be edited.
    let mut locked = before.clone();
    locked.pages[0].symbols.retain(|s| s.id != 401);
    let mut open = locked.clone();
    locked.pages[0].locked = true;
    assert!(!changes(&open, &locked).is_empty());
    changes(&open.clone(), &locked).apply(&mut open, &locked);
    assert!(!sym(&open, 400).1.auxiliary);
}

#[test]
fn move_placement_moves_an_unlinked_symbol_within_its_overview_page() {
    let (p, _) = setup();
    let mut prj = placements_project();
    let mut s = prj.pages[0].symbols[0].clone();
    s.id = 500;
    s.set_tag("-Q9");
    prj.pages[2].symbols.push(s);
    step(&p, &prj, "move_placement", json!({"id": 500, "x": 60, "y": 80}), true, &[3]);
}

#[test]
fn a_copied_auxiliary_function_is_the_main_one_of_its_copy() {
    use openecraft_core::ops;
    let (plugins, _) = setup();
    let mut prj = step(&plugins, &placements_project(), "set_main_function", json!({"id": 401}), true, &[1]);
    prj.devices.entry("-K1".into()).or_default().parts.push(openecraft_core::model::PartRef { number: "R1".into(), count: 1, total: false });
    let clip = ops::copy_with_data(&prj, 0, &[400].into());
    let pasted = ops::paste_mapped(&mut prj, 4, &clip, p(60.0, 60.0));
    let copy = sym(&prj, *pasted.items.first().unwrap()).1;
    assert!(copy.tag != "-K1" && !copy.auxiliary);
    assert_eq!(prj.devices.get(&copy.tag).map(|d| d.parts.len()), Some(1));
}

/// [`placements_project`] with an enclosure CAB.
fn with_enclosure() -> Project {
    let mut prj = placements_project();
    let id = prj.new_id();
    prj.layout.enclosures.push(panel::Enclosure { id, name: "CAB".into(), width: 600.0, height: 800.0, depth: 250.0, ..Default::default() });
    prj
}

/// The row of `list_placements` of the panel item of `tag`.
fn panel_row(plugins: &crate::Plugins, prj: &Project, tag: &str) -> Value {
    let rows = plugins.run(plugins.command("list_placements").unwrap(), &mut prj.clone(), json!({ "tag": tag }).as_object().unwrap()).unwrap();
    rows.as_array().unwrap().iter().find(|r| r["type"] == "panel_2d").cloned().unwrap_or_default()
}

/// The done-when of 2.19 PR 4.
#[test]
fn one_function_on_a_schematic_page_in_single_line_and_in_the_panel_is_edited_once() {
    let (p, _) = setup();
    let prj = step(&p, &with_enclosure(), "place_function", json!({"id": 200, "enclosure": "CAB", "x": 100, "y": 100}), true, &[]);
    let row = panel_row(&p, &prj, "-Q1");
    assert_eq!((row["function"].as_u64(), row["main"].as_bool(), row["enclosure"].as_str()), (Some(100), Some(true), Some("CAB")));
    let prj = step(&p, &prj, "update_symbol", json!({"page": "2", "id": 200, "function_text": "Booster pump"}), true, &[1]);
    let prj = step(&p, &prj, "set_properties", json!({"object": "function:200", "values": {"function.supplementary[2]": "Hall 3"}}), true, &[1]);
    let prj = step(&p, &prj, "rename_device", json!({"tag": "-Q1", "new_tag": "-Q7"}), true, &[1, 2]);
    let row = panel_row(&p, &prj, "-Q7");
    let shown = sym(&prj, row["function"].as_u64().unwrap()).1;
    assert_eq!((shown.id, shown.tag.as_str(), shown.function_text.as_str()), (100, "-Q7", "Booster pump"));
    assert!(serde_json::to_string(&shown).unwrap().contains("Hall 3"));
    assert!(!serde_json::to_string(&sym(&prj, 200).1).unwrap().contains("Hall 3"));
    let single = sym(&prj, 200).1;
    assert_eq!((single.tag.as_str(), prj.function_of(&single).id), ("-Q7", 100));
}

#[test]
fn cross_references_name_the_placements_of_a_function_but_no_panel_item() {
    let (p, _) = setup();
    let prj = step(&p, &with_enclosure(), "place_function", json!({"id": 100, "enclosure": "CAB", "x": 100, "y": 100}), true, &[]);
    let ids = |id: u64| {
        let rows = p.run(p.command("list_cross_references").unwrap(), &mut prj.clone(), json!({ "id": id }).as_object().unwrap()).unwrap();
        rows[0]["references"].as_array().unwrap().iter().map(|r| r["id"].as_u64()).collect::<Vec<_>>()
    };
    assert_eq!((ids(100), ids(200)), (vec![Some(200)], vec![Some(100)]));
}

#[test]
fn a_panel_item_shows_the_main_function_of_its_device() {
    let (p, _) = setup();
    let prj = step(&p, &with_enclosure(), "place_function", json!({"id": 400, "enclosure": "CAB", "x": 100, "y": 100}), true, &[]);
    let after = step(&p, &prj, "set_main_function", json!({"id": 401}), true, &[1]);
    assert_eq!((panel_row(&p, &prj, "-K1")["function"].as_u64(), panel_row(&p, &after, "-K1")["function"].as_u64()), (Some(400), Some(401)));
    assert_eq!(prj.layout, after.layout);
    // One terminal or one article by itself and a device without symbols show none.
    let item = || prj.layout.enclosures[0].items[0].clone();
    let function = |it: PanelItem| openecraft_core::placements::item_function(&prj, &it);
    assert_eq!(function(item()), Some(400));
    let mut other = item();
    other.set_tag("-X9");
    for it in [PanelItem { terminal: "1".into(), ..item() }, PanelItem { single_part: true, ..item() }, PanelItem { kind: panel::ItemKind::Rail, ..item() }, other] {
        assert_eq!(function(it), None);
    }
}

#[test]
fn place_function_refuses_in_the_panel_what_does_not_go_there() {
    use crate::builtin::step_testing::refused;
    let (p, _) = setup();
    let mut prj = with_enclosure();
    let at = |id: u64| json!({"id": id, "enclosure": "CAB", "x": 100, "y": 100});
    assert!(refused(&p, &prj, "place_function", at(402)).contains("at symbol 400"));
    assert!(refused(&p, &prj, "place_function", json!({"id": 100, "enclosure": "CAB", "page": "3", "x": 1, "y": 1})).contains("page does not go with enclosure"));
    assert!(refused(&p, &prj, "place_function", json!({"id": 100, "page": "3", "x": 1, "y": 1})).contains("symbol"));
    refused(&p, &prj, "place_function", json!({"id": 100, "enclosure": "NOPE", "x": 1, "y": 1}));
    for (name, value) in [("symbol", json!("sl_cb")), ("rotation", json!(90)), ("mirror", json!(true))] {
        let mut args = at(100);
        args[name] = value;
        assert!(refused(&p, &prj, "place_function", args).contains(&format!("{name} does not go with enclosure")), "{name}");
    }
    assert!(refused(&p, &prj, "place_function", json!({"id": 100, "page": "3", "symbol": "sl_cb", "face": "door", "x": 1, "y": 1})).contains("face does not go with page"));
    let mut room = prj.clone();
    room.layout.enclosures[0].kind = panel::EnclosureKind::Room;
    assert!(refused(&p, &room, "place_function", at(100)).contains("mount_on_wall"));
    let placed = step(&p, &prj, "place_function", at(100), true, &[]);
    assert!(refused(&p, &placed, "place_function", at(200)).contains("already placed as panel_2d in enclosure CAB"));
    // One article of the device by itself is not the device.
    let mut part = placed.clone();
    part.layout.enclosures[0].items[0].single_part = true;
    step(&p, &part, "place_function", at(100), true, &[]);
    active(&mut prj, "multi_line");
    assert!(refused(&p, &prj, "place_function", at(100)).contains("panel_2d is not active"));
    active(&mut prj, "");
    prj.pages[0].symbols.retain(|s| s.id == 402);
    assert!(refused(&p, &prj, "place_function", at(402)).contains("no main function"));
}

#[test]
fn place_function_takes_the_face_the_position_and_nulls() {
    let (p, _) = setup();
    let args = json!({"id": 100, "enclosure": "CAB", "face": "door", "page": null, "symbol": null, "rotation": null, "x": 120, "y": 200});
    let prj = step(&p, &with_enclosure(), "place_function", args, true, &[]);
    let item = &prj.layout.enclosures[0].items[0];
    assert_eq!((item.face, item.x, item.y), (panel::Face::Door, 120.0, 200.0));
    // The item stands for its function: drawn once more from its id.
    let mut args = json!({"id": item.id, "page": "3", "symbol": "sl_cb", "enclosure": null, "face": null, "x": 100, "y": 100});
    let drawn = step(&p, &prj, "place_function", args.clone(), true, &[3]);
    assert_eq!(drawn.pages[2].symbols[0].function, 100);
    let mut strip = prj.clone();
    strip.layout.enclosures[0].items[0].terminal = "1".into();
    args["id"] = item.id.into();
    assert!(crate::builtin::step_testing::refused(&p, &strip, "place_function", args).contains("set_panel_item"));
}

#[test]
fn remove_placement_takes_a_panel_item_and_leaves_what_is_mounted_on_it() {
    use crate::builtin::step_testing::attempt;
    let (p, _) = setup();
    let mut prj = step(&p, &with_enclosure(), "place_function", json!({"id": 100, "enclosure": "CAB", "x": 100, "y": 100}), true, &[]);
    let item = prj.layout.enclosures[0].items[0].id;
    let child = PanelItem { id: 900, mounted_on: item, ..prj.layout.enclosures[0].items[0].clone() };
    prj.layout.enclosures[0].items.push(PanelItem { tag: "-F1".into(), device: Default::default(), ..child });
    let (out, after, steps) = attempt(&p, &prj, "remove_placement", json!({ "id": item }));
    assert_eq!((out.unwrap(), steps), (json!({"removed": item, "tag": "-Q1", "function": 100}), 1));
    let left = &after.layout.enclosures[0].items;
    assert_eq!((left.len(), left[0].id, left[0].mounted_on), (1, 900, 0));
    assert_eq!(after.pages, prj.pages);
}

#[test]
fn placement_commands_name_the_panel_commands_for_a_panel_item() {
    use crate::builtin::step_testing::refused;
    let (p, demo) = setup();
    let items = || demo.layout.enclosures.iter().flat_map(|e| &e.items);
    let item = items().find(|it| it.kind == panel::ItemKind::Device).expect("a device").id;
    let rail = items().find(|it| it.kind == panel::ItemKind::Rail).expect("a rail").id;
    for (name, args) in [("move_placement", json!({"id": item, "x": 0, "y": 0})), ("remove_placement", json!({"id": rail})), ("set_main_function", json!({"id": item}))] {
        assert!(refused(&p, &demo, name, args).contains("set_panel_item"), "{name}");
    }
    let potential = demo.pages.iter().flat_map(|p| &p.symbols).find(|s| s.tag.is_empty()).unwrap().id;
    assert!(refused(&p, &demo, "remove_placement", json!({"id": potential})).contains("belongs to no device"));
}

/// Review of #849: splines from the command line and by agents, as the Spline tool draws them.
#[test]
fn polylines_and_polygons_become_splines_by_an_option() {
    let pl = crate::Plugins::new(Vec::<String>::new());
    let mut prj = Project::new_default();
    let (page, pg) = (prj.pages[0].id, prj.pages[0].name.clone());
    prj = step(&pl, &prj, "add_shape", json!({ "page": pg, "kind": "polyline", "points": [[20, 40], [60, 80], [100, 40]], "spline": true }), true, &[page]);
    let s = prj.pages[0].graphics().shapes()[0].clone();
    assert!(s.kind == ShapeKind::Polyline && graphics::is_spline(&s));
    // New points keep it a spline; `false` gives the straight lines back.
    prj = step(&pl, &prj, "update_shape", json!({ "page": pg, "id": s.id, "points": [[20, 40], [60, 100], [100, 40]] }), true, &[page]);
    assert!(prj.pages[0].graphics().shapes()[0].spline);
    prj = step(&pl, &prj, "update_shape", json!({ "page": pg, "id": s.id, "spline": false }), true, &[page]);
    assert!(!prj.pages[0].graphics().shapes()[0].spline);
    prj = step(&pl, &prj, "add_shape", json!({ "page": pg, "kind": "polygon", "points": [[20, 140], [60, 140], [40, 180]], "spline": true, "fill": true }), true, &[page]);
    let s = &prj.pages[0].graphics().shapes()[1];
    assert!(graphics::is_spline(s) && s.fill);
    let id = prj.new_id();
    prj.pages[0].graphics_mut().shapes_mut().push(Shape { id, kind: ShapeKind::named("Hatch"), pts: vec![p(20.0, 20.0), p(40.0, 20.0)], ..Default::default() });
    for (cmd, args, text) in [
        // The curve bulges beyond the points it runs through.
        ("add_shape", json!({ "page": pg, "kind": "polygon", "points": [[0, 40], [0, 80], [40, 60]], "spline": true }), "would leave the page"),
        ("add_shape", json!({ "page": pg, "kind": "line", "points": [[20, 20], [40, 20]], "spline": true }), "spline does not apply"),
        ("update_shape", json!({ "page": pg, "id": id, "points": [[20, 40], [40, 40]] }), "points does not apply"),
    ] {
        let mut p = prj.clone();
        let e = pl.run(pl.command(cmd).unwrap(), &mut p, args.as_object().unwrap()).unwrap_err();
        assert!(e.contains(text), "{args}: {e}");
    }
}

/// The done-when of roadmap 2.43: a connection point keeps its id and its logic attributes
/// when its symbol is replaced; the points the new symbol lacks are reported.
#[test]
fn connection_points_keep_their_ids_and_attributes_through_symbol_changes() {
    let mut s = new_session();
    let coil = run(&mut s, "place_symbol", json!({ "page": "1", "symbol": "coil", "x": 100, "y": 100, "tag": "-K1" })).unwrap();
    let id = coil["id"].clone();
    let set = run(&mut s, "set_point_property", json!({ "page": "1", "id": id, "point": "A2", "attribute": "direction", "value": "out" })).unwrap();
    assert_eq!((&set["id"], &set["value"]), (&json!(2), &json!("out")));
    run(&mut s, "set_point_property", json!({ "page": "1", "id": id, "point": "#1", "attribute": "description", "value": "Coil +" })).unwrap();
    assert!(run(&mut s, "set_point_property", json!({ "page": "1", "id": id, "point": "A2", "attribute": "type", "value": "fluid" })).is_err());
    assert!(run(&mut s, "set_point_property", json!({ "page": "1", "id": id, "point": "B7", "attribute": "direction", "value": "in" })).is_err());

    let point = |s: &mut Session, pin: usize| run(s, "list_points", json!({ "page": "1", "id": id })).unwrap()["points"][pin].clone();
    run(&mut s, "update_symbol", json!({ "page": "1", "id": id, "symbol": "no" })).unwrap();
    let (a1, a2) = (point(&mut s, 0), point(&mut s, 1));
    assert_eq!((&a1["id"], &a1["designation"], &a1["description"]), (&json!(1), &json!("A1"), &json!("Coil +")));
    assert_eq!((&a2["id"], &a2["designation"], &a2["direction"], &a2["type"]), (&json!(2), &json!("A2"), &json!("out"), &json!("electrical")));

    let fewer = run(&mut s, "update_symbol", json!({ "page": "1", "id": id, "symbol": "plc_in" })).unwrap();
    assert_eq!(fewer["dropped_points"], json!([{ "id": 2, "designation": "A2" }]));
    assert_eq!(point(&mut s, 0)["description"], "Coil +");
    run(&mut s, "update_symbol", json!({ "page": "1", "id": id, "symbol": "coil" })).unwrap();
    let again = point(&mut s, 1);
    assert_eq!((&again["id"], &again["direction"]), (&json!(3), &json!("")), "a new point, not the dropped one");

    run(&mut s, "reset_point_property", json!({ "page": "1", "id": id, "point": "A1", "attribute": "description" })).unwrap();
    assert_eq!(point(&mut s, 0)["set"], json!([]));
}

#[test]
fn a_function_placed_once_more_shows_its_connection_point_designations() {
    let (p, _) = setup();
    let mut prj = placements_project();
    let pins = |prj: &Project, page: usize| prj.pages[page].symbols.last().unwrap().pins.clone();
    prj.pages[0].symbols.iter_mut().find(|s| s.id == 402).unwrap().pins = vec!["23".into(), "24".into()];
    let after = step(&p, &prj, "place_function", json!({"id": 402, "page": "3", "symbol": "no", "x": 60, "y": 60}), true, &[3]);
    assert_eq!(pins(&after, 2), ["23", "24"]);
    // A symbol of another kind has its own.
    let after = step(&p, &prj, "place_function", json!({"id": 402, "page": "3", "symbol": "coil", "x": 60, "y": 60}), true, &[3]);
    assert_ne!(pins(&after, 2), ["23", "24"]);
}

#[test]
fn place_function_refuses_a_device_mounted_with_its_fluid_group_or_valve() {
    use crate::builtin::step_testing::refused;
    let (p, _) = setup();
    let mut prj = with_enclosure();
    prj.layout.enclosures[0].items.push(PanelItem { id: 900, tag: "-QM1".into(), ..Default::default() });
    let args = json!({"id": 400, "enclosure": "CAB", "x": 100, "y": 100});
    let placed = "already placed as panel_2d in enclosure CAB";
    let mut coil = prj.clone();
    coil.fluid.links.insert("-QM1".into(), vec!["-K1".into()]);
    assert!(refused(&p, &coil, "place_function", args.clone()).contains(placed));
    let mut member = prj.clone();
    member.fluid.groups.push(openecraft_core::electrofluid::DeviceGroup { tag: "-QM1".into(), members: vec!["-K1".into()], ..Default::default() });
    assert!(refused(&p, &member, "place_function", args.clone()).contains(placed));
    step(&p, &prj, "place_function", args, true, &[]);
}

/// A page "1" with two coils of -K1 and a potential.
fn two_coils() -> Project {
    let mut prj = Project::new_default();
    let mut page = Page::new(prj.new_id(), "1", "", PageKind::Schematic);
    for (x, sym, tag) in [(60.0, "coil", "-K1"), (120.0, "coil", "-K1"), (180.0, "pot_24", "")] {
        page.symbols.push(SymbolInst { id: prj.new_id(), sym: sym.into(), pos: p(x, 100.0), tag: tag.into(), pins: vec!["A1".into(), "A2".into()], ..Default::default() });
    }
    prj.pages = vec![page];
    prj
}

#[test]
fn list_symbol_replacements_names_the_symbols_all_of_them_take() {
    use crate::builtin::step_testing::{attempt, read};
    let (p, _) = setup();
    // The hand-made page as a transaction leaves it: with the rows of its devices.
    let (_, prj, _) = attempt(&p, &two_coils(), "list_symbol_replacements", json!({"page": "1", "ids": []}));
    let ids: Vec<u64> = prj.pages[0].symbols.iter().map(|s| s.id).collect();
    let list = read(&p, &prj, "list_symbol_replacements", json!({"page": "1", "ids": [ids[0], ids[1]]})).unwrap();
    let keys: Vec<&str> = list.as_array().unwrap().iter().filter_map(|r| r["key"].as_str()).collect();
    assert!(keys.contains(&"coil_on") && !keys.contains(&"coil") && !keys.contains(&"pot"), "{keys:?}");
    assert_eq!(list.as_array().unwrap().iter().find(|r| r["key"] == "coil_on").unwrap()["pins"], 2);
    // A coil and a potential share no symbol they could both take.
    assert_eq!(read(&p, &prj, "list_symbol_replacements", json!({"page": "1", "ids": [ids[0], ids[2]]})).unwrap(), json!([]));
}

#[test]
fn copy_symbol_to_project_draws_the_symbols_with_a_copy_of_their_symbol() {
    use crate::builtin::step_testing::{refused, step};
    let (p, _) = setup();
    let prj = two_coils();
    let ids: Vec<u64> = prj.pages[0].symbols.iter().map(|s| s.id).collect();
    let after = step(&p, &prj, "copy_symbol_to_project", json!({"page": "1", "ids": [ids[0], ids[1]]}), true, &[prj.pages[0].id]);
    let copy = after.symbols.iter().find(|u| !prj.symbols.iter().any(|v| v.key == u.key)).expect("the copy");
    assert_eq!((copy.name.as_str(), copy.library.as_str(), copy.pins.len()), ("Relay / contactor coil (copy)", "User", 2));
    assert!(after.pages[0].symbols[..2].iter().all(|s| s.sym == copy.key && s.tag == "-K1"));
    assert_eq!(after.pages[0].symbols[2].sym, "pot_24");
    assert!(refused(&p, &prj, "copy_symbol_to_project", json!({"page": "1", "ids": [ids[0], ids[2]]})).contains("different symbols"));
    assert!(refused(&p, &prj, "copy_symbol_to_project", json!({"page": "1", "ids": []})).contains("Select a placed symbol"));
}

#[test]
fn a_symbol_copied_into_the_project_keeps_what_its_functions_are() {
    let (p, _) = setup();
    let prj = openecraft_core::sample::demo_project();
    let issues = |prj: &Project| -> Vec<String> { crate::run_checks(p.checks(), prj, &Analysis::build(prj)).iter().map(|i| format!("{:?} {}", i.severity, i.message())).collect() };
    let pi = prj.pages.iter().position(|pg| pg.name == "3").unwrap();
    let coil = prj.pages[pi].symbols.iter().find(|s| s.tag == "-K1" && s.sym == "coil").unwrap().id;
    let after = step(&p, &prj, "copy_symbol_to_project", json!({"page": "3", "ids": [coil]}), true, &[prj.pages[pi].id]);
    let s = after.pages[pi].symbols.iter().find(|s| s.id == coil).unwrap();
    assert_eq!((s.sym.starts_with("user:"), s.function_def.as_str()), (true, "fn.coil"));
    // The simulation still switches -K1 with the copy.
    assert_eq!(issues(&after), issues(&prj));
}
