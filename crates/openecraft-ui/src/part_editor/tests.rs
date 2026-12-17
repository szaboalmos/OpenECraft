use super::*;
use openecraft_i18n::{with_lang, Lang};

#[test]
fn the_model_of_a_mounting_plate_gives_its_size() {
    let mut part = Part { number: "RIT.1050000".into(), group: "Enclosure".into(), width: 500.0, height: 500.0, depth: 210.0, ..Default::default() };
    // A plate of 450 × 475 mm lying on its back, 2.5 mm thick.
    let obj = "v 0 0 0
v 450 0 0
v 450 2.5 475
v 0 2.5 475
f 1 2 3
f 1 3 4
";
    let msg = with_lang(Lang::En, || apply_model(&mut part, ModelKind::MountingPlate, "CAD_MPL_1050.000.obj", obj.as_bytes())).unwrap();
    assert_eq!(msg, "CAD_MPL_1050.000.obj: mounting plate of 450 × 475 mm for RIT.1050000");
    assert_eq!((part.tech_value("Mounting size"), part.model_3d.is_none()), (Some("450 x 475"), true));
    // The model of the enclosure is no plate of it.
    let body = "v 0 0 0
v 500 0 0
v 500 504 216
f 1 2 3
";
    let msg = with_lang(Lang::En, || apply_model(&mut part, ModelKind::MountingPlate, "1050.000.obj", body.as_bytes())).unwrap();
    assert!(msg.contains("does not fit"), "{msg}");
    assert_eq!(part.tech_value("Mounting size"), Some("450 x 475"));
    assert_eq!(ModelKind::MountingPlate.filter().1, ModelKind::Mesh3d.filter().1);
}

#[test]
fn models_are_assigned_to_the_part() {
    let mut part = Part { number: "NEW.PART".into(), ..Default::default() };
    let svg = r#"<svg width="45mm" height="74mm" viewBox="0 0 45 74"><rect x="0" y="0" width="45" height="74"/></svg>"#;
    let msg = apply_model(&mut part, ModelKind::Front2d, "C:\\drawings\\front.svg", svg.as_bytes()).unwrap();
    assert!(msg.starts_with("front.svg"), "{msg}");
    assert_eq!(part.model_2d.as_ref().unwrap().prims.len(), 1);

    // Without mounting data the part takes the model size.
    let obj = "v 0 0 0\nv 30 0 0\nv 30 20 0\nv 0 20 10\nf 1 2 3\nf 1 3 4\n";
    let msg = apply_model(&mut part, ModelKind::Mesh3d, "/models/part.obj", obj.as_bytes()).unwrap();
    assert!(msg.contains("part.obj") && msg.contains("NEW.PART"), "{msg}");
    assert_eq!((part.width, part.height, part.depth), (30.0, 20.0, 10.0));
    assert_eq!(part.model_3d.as_ref().unwrap().triangles.len(), 2);

    // Existing mounting data is kept.
    part.width = 45.0;
    apply_model(&mut part, ModelKind::Mesh3d, "part.obj", obj.as_bytes()).unwrap();
    assert_eq!(part.width, 45.0);

    // Broken files are reported, the part keeps its model.
    assert!(apply_model(&mut part, ModelKind::Mesh3d, "bad.stl", b"garbage").is_err());
    assert!(part.model_3d.is_some());
}

#[test]
fn model_file_filters() {
    assert_eq!(ModelKind::Front2d.filter().1, &["svg"]);
    assert_eq!(ModelKind::Mesh3d.filter().1, &["stl", "obj", "step", "stp", "igs", "iges", "x_t", "x_b", "xmt_txt", "xmt_bin", "ifc", "jt", "sc"]);
}

#[test]
fn files_go_to_the_reader_of_their_format() {
    let mut part = Part::default();
    for (name, format) in [("Model.STEP", "STEP"), ("model.stp", "STEP"), ("model.IGS", "IGES"), ("model.iges", "IGES"), ("model.x_t", "Parasolid"), ("model.X_B", "Parasolid"), ("model.ifc", "IFC"), ("model.jt", "JT"), ("model.sc", "SolidCraft")] {
        let err = apply_model(&mut part, ModelKind::Mesh3d, name, b"garbage").unwrap_err();
        assert!(err.contains(format), "{name}: {err}");
    }
    assert!(part.model_3d.is_none());
}

#[test]
fn jt_and_ifc_models_are_assigned() {
    let tris = [[[0.0, 0.0, 0.0], [12.0, 0.0, 0.0], [0.0, 8.0, 3.0]]];
    let jt = openecraft_jt::write_jt("part", &[openecraft_jt::Group { name: "g", bodies: vec![openecraft_jt::Body { name: "b", color: [0; 3], transparent: false, triangles: &tris }] }]);
    let mut part = Part::default();
    apply_model(&mut part, ModelKind::Mesh3d, "part.jt", &jt).unwrap();
    assert_eq!((part.width, part.height, part.depth), (12.0, 8.0, 3.0));
    let ifc = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n#3=IFCBLOCK(#2,5.,6.,7.);\n#4=IFCSHAPEREPRESENTATION($,'Body','CSG',(#3));\n#5=IFCPRODUCTDEFINITIONSHAPE($,$,(#4));\n#6=IFCBUILDINGELEMENTPROXY('x',$,$,$,$,$,#5,$,$);\nENDSEC;\nEND-ISO-10303-21;\n";
    apply_model(&mut part, ModelKind::Mesh3d, "part.ifc", ifc.as_bytes()).unwrap();
    assert_eq!(part.model_3d.as_ref().unwrap().size(), [5.0, 6.0, 7.0]);
    let design = r#"{"format": "solidcraft/76", "features": [{"id": 1, "type": "mesh_import", "meshes": [{"name": "m",
        "positions": [0, 0, 0, 4, 0, 0, 0, 9, 0, 0, 0, 2], "triangles": [0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3]}]}]}"#;
    apply_model(&mut part, ModelKind::Mesh3d, "part.sc", design.as_bytes()).unwrap();
    assert_eq!(part.model_3d.as_ref().unwrap().size(), [4.0, 9.0, 2.0]);
}

#[test]
fn the_3d_preview_glides_the_shorter_way_round() {
    use std::f32::consts::PI;
    // From just left of the rear to just right of it: across the rear, not the front.
    let (yaw, _, goal) = glide_angles((PI - 0.1, 0.0), (-PI + 0.1, 0.0), 0.01);
    assert!(yaw > PI - 0.1 && goal.is_some(), "{yaw}");
    let mut at = (0.6, 0.35);
    let mut goal = Some((0.0, 1.5));
    for _ in 0..200 {
        let Some(g) = goal else { break };
        let (y, p, next) = glide_angles(at, g, 1.0 / 60.0);
        (at, goal) = ((y, p), next);
    }
    assert_eq!((at, goal), ((0.0, 1.5), None));
}

#[test]
fn the_view_cube_of_the_3d_preview_turns_the_model() {
    let mut mesh = Mesh3d::default();
    mesh.add_box([0.0; 3], [100.0, 50.0, 20.0]);
    let ctx = egui::Context::default();
    let size = vec2(180.0, 160.0);
    let cube = ViewCube::compact();
    // The preview at the top left of the screen: its cube in the top right corner.
    let at = egui::pos2(size.x - cube.size().x / 2.0 - 2.0, cube.size().y / 2.0 + 2.0);
    let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    let mut events = vec![vec![], vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)]];
    events.extend((0..120).map(|_| vec![]));
    let mut id = None;
    for ev in events {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0))), events: ev, predicted_dt: 1.0 / 60.0, ..Default::default() };
        ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                id = Some(ui.next_auto_id().with("angles"));
                mesh_preview(ui, &mesh, size);
            });
        })
        .textures_delta
        .clear();
    }
    // The model is now seen from the part of the cube clicked.
    let (yaw, pitch) = PREVIEW_VIEW;
    let clicked = crate::view_cube::region_at(&crate::view_cube::Projection::new(yaw, pitch, at, cube.half).regions(), at).unwrap();
    let (yaw, pitch) = view_from(clicked, yaw);
    let angles: Option<(f32, f32)> = ctx.data(|d| d.get_temp(id.unwrap()));
    assert_eq!(angles, Some((yaw, pitch)));
}

#[test]
fn the_3d_preview_finds_the_edges_and_splits_large_faces() {
    let mut mesh = Mesh3d::default();
    mesh.add_box([0.0; 3], [100.0, 50.0, 20.0]);
    let normals: Vec<[f32; 3]> = mesh.triangles.iter().map(|t| {
        let v = t.map(|i| mesh.vertices[i as usize]);
        norm(cross(sub(v[1], v[0]), sub(v[2], v[0])))
    }).collect();
    // The 12 edges of the box, not the diagonals of its faces.
    assert_eq!(sharp_edges(&mesh, &normals).len(), 12);
    let mut pieces = Vec::new();
    split_triangle([[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [0.0, 50.0, 0.0]], 30.0, &mut pieces);
    let area = |v: &[[f32; 3]; 3]| {
        let c = cross(sub(v[1], v[0]), sub(v[2], v[0]));
        dot(c, c).sqrt() / 2.0
    };
    assert!(pieces.len() > 4);
    assert!((pieces.iter().map(area).sum::<f32>() - 2500.0).abs() < 0.1);
    // Each piece keeps the turning direction of the face.
    assert!(pieces.iter().all(|v| cross(sub(v[1], v[0]), sub(v[2], v[0]))[2] > 0.0));
}

#[test]
fn wire_and_clearance_summaries() {
    openecraft_i18n::with_lang(openecraft_i18n::Lang::En, || {
        let point = |min, max, wires| ConnectionPoint { pin: "1".into(), min_cross_section: min, max_cross_section: max, max_wires: wires, ..Default::default() };
        let mut p = Part::default();
        assert_eq!(wire_summary(&p), "");
        p.connection_points = vec![point(0.2, 1.5, 1), point(0.5, 4.0, 2), ConnectionPoint::default()];
        assert_eq!(wire_summary(&p), "0.2 – 4 mm², 2 wires per connection point");
        p.connection_points = vec![point(0.0, 2.5, 0)];
        assert_eq!(wire_summary(&p), "up to 2.5 mm²");
        p.connection_points = vec![point(0.0, 0.0, 3)];
        assert_eq!(wire_summary(&p), "3 wires per connection point");
        let md = MountingData { clearance_top: 25.0, clearance_bottom: 25.0, clearance_front: 12.5, ..Default::default() };
        assert_eq!(clearance_summary(&md), "25 mm above, 25 mm below, 12.5 mm in front");
        assert_eq!(clearance_summary(&MountingData::default()), "");
    });
}

#[test]
fn the_preview_shows_the_front_cutouts() {
    let mut part = Part { number: "MCCB".into(), width: 105.0, height: 161.0, ..Default::default() };
    part.mounting_data.front_cutouts = vec![PlacedCutout { offset: [0.0, -10.0], ..PlacedCutout::centered(Cutout::Rect { w: 95.0, h: 77.0 }) }];
    let lists = preview_cutouts(&part, Color32::BLUE);
    let front = lists.iter().find(|(_, c, _)| *c == FRONT_CUTOUT).unwrap();
    assert_eq!(front.0, part.mounting_data.front_cutouts);
    assert_ne!(FRONT_CUTOUT, DOOR_CUTOUT);
}

#[test]
fn import_warnings_are_part_of_the_message() {
    let mut part = Part { number: "VCF4".into(), ..Default::default() };
    let mesh = parse_model_3d("part.obj", b"v 0 0 0\nv 30 0 0\nv 30 20 0\nf 1 2 3\n").unwrap();
    let warning = "12 face(s) on an unsupported surface (unclassified) left out of the model".to_string();
    let msg = with_lang(Lang::En, || assign_model(&mut part, "vcf4.stp", Model::Mesh3d(mesh, vec![warning.clone()])));
    assert!(msg.starts_with("vcf4.stp: 3D model with 1 triangles"), "{msg}");
    assert!(msg.ends_with(&format!(". Warning: {warning}")), "{msg}");
    assert!(part.model_3d.is_some());
}
