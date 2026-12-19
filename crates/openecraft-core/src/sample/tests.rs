use super::*;
use crate::index::Index;
use crate::analysis::Analysis;
use crate::issue::Severity;

fn checked(key: &str) -> (Project, Analysis) {
    let prj = example(key).unwrap_or_else(|| panic!("example {key}"));
    let an = Analysis::build(&prj);
    (prj, an)
}

#[test]
fn the_demo_is_simulated_with_a_program_a_part_and_scenarios() {
    use crate::simulation::{scenario, Circuit, Run};
    let prj = demo_project();
    let nl = crate::netlist::Netlist::build(&prj, true);
    let circuit = Circuit::build(&prj, &nl);
    assert_eq!(prj.simulation.program, DEMO_PROGRAM);
    assert!(Run::new(circuit.clone()).plc().error().is_none(), "the program is read");
    let part = circuit.motion("Part").expect("the part on the conveyor");
    assert_eq!(circuit.motions[part].cams.len(), 1, "the proximity switch is on its way");
    let names: Vec<&str> = prj.simulation.scenarios.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Start and stop", "Emergency stop", "Part ejected", "Part stuck"]);
    for s in &prj.simulation.scenarios {
        assert!(s.steps.len() > 5, "{}: the steps are read", s.name);
        let outcome = scenario::play(circuit.clone(), &s.steps);
        let failed: Vec<String> = outcome.steps.iter().zip(&s.steps).filter(|(p, _)| p.failure.is_some()).map(|(p, step)| format!("{} at {} s", scenario::step_text(step), p.time)).collect();
        assert!(failed.is_empty(), "{}: {failed:?}", s.name);
    }
}

#[test]
fn examples_are_consistent() {
    let mut keys: Vec<&str> = EXAMPLES.iter().map(|e| e.key).collect();
    keys.dedup();
    assert_eq!(keys.len(), EXAMPLES.len());
    assert!(EXAMPLES.windows(2).all(|w| w[0].level < w[1].level), "levels rise");
    for e in &EXAMPLES {
        let (prj, an) = checked(e.key);
        let problems: Vec<String> =
            an.issues.iter().filter(|i| i.severity <= Severity::Warning).map(|i| format!("{:?}: {}", i.severity, i.message())).collect();
        assert!(problems.is_empty(), "{}: {problems:#?}", e.key);
        // No wire, cable or tube routed in 3D runs through itself or back alongside
        // itself closer than it is thick.
        for it in an.routing.items.iter().filter(|i| i.routed()) {
            let searched = it.wire.and_then(|wi| an.wiring.get(wi)).is_none_or(|w| crate::routing3d::wire_in_3d(&prj.layout, w));
            for (_, points) in it.stretches().into_iter().filter(|_| searched) {
                let at = crate::routing3d::grid::meets_itself(points, it.bend_radius, it.diameter + 0.5, 0);
                assert_eq!(at, None, "{}: {} comes back to itself: {points:?}", e.key, it.label);
            }
        }
        // Every device with a function in the schematic has a part (fluid ports and
        // the solenoid coils of the valves aside).
        let idx = Index::build(&prj);
        let missing: Vec<&String> = idx
            .devices
            .keys()
            .filter(|t| !prj.devices.get(*t).is_some_and(|d| !d.parts.is_empty()))
            .filter(|t| !["-BP1", "-GQ1", "-MB1", "-MB2"].contains(&t.as_str()))
            .collect();
        assert!(missing.is_empty(), "{}: devices without part {missing:?}", e.key);
        // Saved and opened again unchanged.
        let json = serde_json::to_string(&prj).unwrap();
        let back: Project = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), json, "{}", e.key);
    }
}

#[test]
fn workflow_marks_the_change_since_the_release() {
    use crate::revision::{pending, status, Status};
    let (prj, _) = checked("engineering_workflow");
    assert_eq!(status(&prj, 0), Status::Released);
    assert_eq!(status(&prj, 1), Status::InReview);
    let changed: Vec<String> = pending(&prj).into_iter().map(|c| c.name).collect();
    assert_eq!(changed, ["3"]);
    assert!(prj.pages.iter().filter(|p| p.name != "3").all(|p| p.locked));
    assert_eq!(prj.review.requests[0].number, "CR-001");
    assert!(!prj.revisions[0].project.is_default() && prj.revisions[1].project.is_default());
}

#[test]
fn electrical_room_holds_the_line_up() {
    use crate::model::panel::Opening;
    use crate::panel::{cabinets_in, locate, mount_ok, Face};
    let (prj, _) = checked("electrical_room");
    let l = &prj.layout;
    let r = l.enclosures.iter().position(|e| e.is_room()).expect("room");
    let room = &l.enclosures[r];
    assert_eq!((room.outline.len(), room.inner_walls.len()), (6, 1));
    let openings: Vec<Opening> = room.items.iter().map(|i| i.opening).filter(|o| !o.is_cutout()).collect();
    assert_eq!(openings, [Opening::Door, Opening::Window]);
    assert_eq!(cabinets_in(l, r), [0, 1]);
    assert!(room.items.iter().all(|i| mount_ok(&prj, room, i)));
    assert!(matches!(locate(&prj, "=SUP+ER1-X2"), Some((e, it)) if e == r && it.face == Face::Wall(5)));
    assert!(room.items.iter().any(|i| i.part == room::LIGHT && i.tag.is_empty()));
    assert!(room.items.iter().any(|i| i.part == room::TRAY && i.face == Face::Roof));
}

#[test]
fn pump_room_routes_pipes_and_motor_cables() {
    use crate::panel::{mount_ok, Face};
    use crate::routing3d::RouteKind;
    let (prj, an) = checked("pump_room");
    let l = &prj.layout;
    let r = l.enclosures.iter().position(|e| e.is_room()).expect("room");
    let room = &l.enclosures[r];
    // Vessel, pump and both motors stand on the floor; valves and gauge on the wall.
    let on = |face: Face| room.items.iter().filter(|i| i.face == face && !i.tag.is_empty()).map(|i| i.tag.as_str()).collect::<Vec<_>>();
    assert_eq!(on(Face::Bottom), ["=P1+ER1-CM1", "=P1+ER1-GP1", "=P1+FLD-M1", "=P2+FLD-M1"]);
    assert!(["=P1+ER1-QM1", "=P1+ER1-QM2", "=P1+ER1-BP1"].iter().all(|t| on(Face::Wall(2)).contains(t)));
    assert!(room.items.iter().all(|i| mount_ok(&prj, room, i)));
    assert_eq!(room.paths.iter().filter(|p| p.face.is_some()).count(), 1);
    // The pipes run through the room only, along the pipe runs (the pressure side to
    // the gauge and on to the vessel are two).
    let pipes: Vec<_> = an.routing.items.iter().filter(|i| i.kind == RouteKind::Tube).collect();
    assert_eq!(pipes.len(), 5);
    assert!(pipes.iter().all(|i| i.routed() && i.legs.is_empty() && i.enclosures == [r] && i.diameter == 25.0), "{pipes:#?}");
    assert!(an.routing.paths.iter().any(|u| u.enclosure == r && u.items >= 2), "{:?}", an.routing.paths);
    // The motor cables leave their cabinets through the roof.
    for tag in ["=P1-W1", "=P2-W1"] {
        let c = an.routing.item(tag).expect(tag);
        assert!(c.routed() && c.legs.len() == 2 && c.enclosures.contains(&r), "{tag}: {:?} {:?}", c.status, c.enclosures);
    }
    assert!(!an.issues.iter().any(|i| i.message().contains("enters through the roof")));
}

#[test]
fn plant_buildings_route_through_the_trench() {
    use crate::panel::{self, buildings as bld, Face, Via};
    let (prj, an) = checked("plant_buildings");
    let l = &prj.layout;
    let room = |name: &str| l.enclosures.iter().position(|e| e.name == name).unwrap_or_else(|| panic!("{name}"));
    let (er, cr, ph) = (room("+ER1"), room("+CR1"), room("+PH1"));
    assert_eq!(l.buildings.len(), 2);
    assert_eq!(bld::building_rooms(l, 0), [er, cr]);
    assert_eq!(bld::building_rooms(l, 1), [ph]);
    // The control room stands on the level above the electrical room.
    let poses = panel::site_poses(&prj);
    assert_eq!((poses[er].at[1], poses[cr].at[1]), (0.0, 3500.0));
    let links = panel::wall_links(&prj);
    assert!(links.iter().any(|w| w.via == Via::Shaft && (w.from, w.to) == (er, cr)), "{links:?}");
    assert!(links.iter().any(|w| w.via == Via::Site && (w.from, w.to) == (er, ph)), "{links:?}");
    // The motor cable of pump 2 runs from its cabinet through the electrical room, the
    // trench and the pump house to the motor.
    let c = an.routing.item("=P2-W1").expect("=P2-W1");
    assert!(c.routed() && c.enclosures.contains(&er) && c.enclosures.contains(&ph), "{:?} {:?}", c.status, c.enclosures);
    let trench = bld::site_link_length(&prj, &poses, &l.site_links[0]).unwrap();
    assert!(c.length > trench, "{} {trench}", c.length);
    // On the outside of the buildings.
    let outside = |ri: usize, face: Face| l.enclosures[ri].items.iter().filter(|i| i.face == face).map(|i| i.part.as_str()).collect::<Vec<_>>();
    assert_eq!(outside(er, Face::Outside(0)), [site::FACADE_LIGHT]);
    assert_eq!(outside(ph, Face::Outside(2)), [site::FACADE_LIGHT]);
    assert_eq!(outside(cr, Face::RoofTop), [site::WEATHER]);
}

#[test]
fn terminal_strips_are_drawn_with_their_models() {
    use crate::panel::{part_by_number, strip_cells, ItemKind};
    let mut strips = 0;
    for ex in &EXAMPLES {
        let prj = example(ex.key).unwrap();
        for it in prj.layout.enclosures.iter().flat_map(|e| &e.items).filter(|i| i.kind == ItemKind::Device) {
            let cells = strip_cells(&prj, it);
            if cells.is_empty() {
                continue;
            }
            strips += 1;
            // Every terminal, end plate and end bracket has its 3D model (no plain box).
            for c in &cells {
                assert!(part_by_number(&prj, &c.part).is_some_and(|p| p.model_3d.is_some()), "{}: {} {:?}", ex.key, it.tag, c.part);
            }
            // Side by side on the rail: the strip is as deep as its deepest part.
            let deepest = cells.iter().filter_map(|c| part_by_number(&prj, &c.part).and_then(|p| p.size())).map(|s| s[2]).fold(0.0, f32::max);
            assert!((it.d - deepest).abs() < 0.01, "{}: {} {} deep, parts {}", ex.key, it.tag, it.d, deepest);
            // Strips on a rail end in end brackets.
            if part_by_number(&prj, &it.part).is_some_and(|p| p.mounting.starts_with("Mounting rail")) {
                let bracket = |c: &crate::panel::Cell| part_by_number(&prj, &c.part).is_some_and(|p| p.subgroup == "End bracket");
                assert!(bracket(&cells[0]) && bracket(&cells[cells.len() - 1]), "{}: {}", ex.key, it.tag);
            }
        }
    }
    assert!(strips > 20, "{strips}");
}

#[test]
fn pumps_and_the_compressor_are_driven_by_their_motors() {
    use crate::panel::{drives, DriveKind};
    let kinds = |prj: &Project| -> Vec<DriveKind> { prj.layout.enclosures.iter().flat_map(|e| drives(prj, e)).map(|d| d.kind).collect() };
    assert_eq!(kinds(&example("pump_room").unwrap()), [DriveKind::Coupling]);
    let building = kinds(&example("building_services").unwrap());
    let count = |k: DriveKind| building.iter().filter(|b| **b == k).count();
    assert_eq!((count(DriveKind::Coupling), count(DriveKind::Belt)), (2, 1), "{building:?}");
}

#[test]
fn office_building_has_its_roof_stair_and_installation() {
    let (prj, _) = checked("office_building");
    let b = prj.layout.buildings.iter().find(|b| b.name == "+B3").unwrap();
    assert_eq!((b.levels.len(), b.stairs.len(), b.roofs.len(), b.roofs[0].windows.len()), (2, 1, 1, 2));
    let g = crate::panel::stairs::geometry(b, &b.stairs[0]).unwrap();
    assert!(g.pieces.iter().any(|p| p.landing) && (160.0..=190.0).contains(&g.rise));
    // The attic's ceiling slopes down to the knee wall, the office's stays flat.
    let room = |n: &str| prj.layout.enclosures.iter().position(|e| e.name == n).unwrap();
    let (office, attic) = (room("+OF1"), room("+AT1"));
    assert!(crate::panel::roofs::ceiling(&prj, office).is_none());
    let c = crate::panel::roofs::ceiling(&prj, attic).unwrap();
    let (lo, hi) = c.range(&crate::panel::roofs::floor_polys(&prj.layout.enclosures[attic]));
    assert!((1000.0..1400.0).contains(&lo) && (hi - 2700.0).abs() < 1.0, "{lo} {hi}");
    // Outlets and switches at their mounting heights, from the shipped catalogs.
    let e = &prj.layout.enclosures[office];
    let middle = |part: &str| e.items.iter().find(|i| i.part == part).map(|i| e.height - i.y - i.h / 2.0).unwrap();
    assert_eq!((middle("GIRA.418803").round(), middle("GIRA.310600").round()), (300.0, 1050.0));
    for n in ["GIRA.418803", "GIRA.021103", "COSMO.CVS6", "MDT.BE-TA55P4.01"] {
        assert!(prj.parts.iter().any(|p| p.number == n), "{n} in the project");
    }
    assert!(prj.layout.enclosures[attic].items.iter().any(|i| i.part == "COSMO.CBRTLTH"));
    // The PV array in the rear slope: ten LONGi modules, 4.3 kWp, with its rails and hooks
    // in the bill of materials.
    let a = &b.roofs[0].solar[0];
    assert_eq!((crate::panel::solar::module_count(a), crate::panel::solar::peak_power(&prj, a)), (10, Some(4.3)));
    let material = crate::panel::layout_material(&prj);
    for (part, qty) in [("LONGI.LR5-54HTH-430M", 10.0), ("GEN.PV-RAIL-40", 8.0), ("GEN.PV-CLAMP-MID", 16.0)] {
        assert!(material.iter().any(|(p, q, _)| p == part && *q == qty), "{part} {qty}: {material:?}");
    }
    // One string of ten on the inverter: 423 V at -10 °C, within its 1000 V.
    let strings = crate::panel::solar::strings::all_strings(&prj);
    let v = strings[0].values.unwrap();
    assert_eq!((strings.len(), strings[0].string.series, strings[0].string.inverter.as_str()), (1, 10, "=PV-T1"));
    assert!((v.voc_max - 422.8).abs() < 0.1 && v.vmp_min > 160.0, "{v:?}");
    // The string runs down to the generator junction box on the attic's gable wall, the
    // DC main cable on to the inverter beside it, the earthing
    // conductor of the rails to the bonding busbar under it; each rail has its clamp.
    let lines = crate::panel::solar::cabling::cabling(&prj, &crate::panel::site_poses(&prj), crate::panel::solar::Support::Roof(b, &b.roofs[0]), a);
    use crate::panel::solar::cabling::Lead;
    for (lead, to) in [(Lead::Plus, "=PV-U1"), (Lead::Minus, "=PV-U1"), (Lead::MainPlus, "=PV-T1"), (Lead::MainMinus, "=PV-T1"), (Lead::Earth, "=PV-PE1")] {
        assert!(lines.iter().any(|l| l.lead == lead && l.to == to && l.reached), "{lead:?} to {to}");
    }
    assert_eq!(lines.iter().filter(|l| l.lead == Lead::Connector).count(), 9, "ten modules in series");
    assert!(material.iter().any(|(p, q, _)| p == "GEN.PV-EARTH-CLAMP" && *q == 4.0));
    assert!(prj.layout.enclosures[attic].items.iter().any(|i| i.tag == "=PV-T1") && prj.layout.enclosures[attic].items.iter().any(|i| i.tag == "=PV-PE1"));
    // Earthed by a foundation earth electrode on the main earthing busbar and a ring
    // earth electrode; the lightning protection (class III) with two down conductors for
    // its 28 m of walls, ending on the ring, the PV array in its protection.
    let bi = prj.layout.buildings.iter().position(|x| x.name == "+B3").unwrap();
    let poses = crate::panel::site_poses(&prj);
    let kinds: Vec<_> = b.electrodes.iter().map(|e| e.kind).collect();
    assert_eq!(kinds, vec![crate::panel::ElectrodeKind::Foundation, crate::panel::ElectrodeKind::Ring]);
    assert!(crate::panel::earthing::busbar_lead(&prj, &poses, bi, &b.electrodes[0]).is_some());
    let g = crate::panel::lightning::geometry(&prj, &poses, bi).unwrap();
    use crate::panel::lightning::LpsKind;
    assert_eq!((g.count(LpsKind::Down), g.count(LpsKind::Entry), g.count(LpsKind::Rod)), (2, 2, 1));
    assert!(crate::panel::lightning::unprotected_arrays(&prj, &poses, bi).is_empty());
    for part in ["GEN.ER-STRIP-FE30", "GEN.ER-STRIP-V4A30", "GEN.LP-WIRE-AL8", "GEN.LP-TEST-JOINT", "GEN.LP-ROD-AL16"] {
        assert!(material.iter().any(|(p, ..)| p == part), "{part}");
    }
}

#[test]
fn office_installation_plans_draw_both_levels() {
    let prj = example("office_installation_plans").expect("example");
    let plans: Vec<usize> = (0..prj.pages.len()).filter(|&i| matches!(prj.pages[i].kind, crate::model::PageKind::InstallationPlan(_))).collect();
    assert_eq!(plans.len(), 2, "one page per level");
    assert_eq!(prj.pages[plans[1]].scale, 50.0);
    assert_eq!(prj.pages[plans[1]].plan.legend_at, crate::model::LegendAt::Bottom);
    // The pages draw the rooms with their identifier and description.
    #[derive(Default)]
    struct Texts(Vec<String>);
    impl crate::render::Draw for Texts {
        fn line(&mut self, _: crate::geom::P, _: crate::geom::P, _: f32, _: crate::render::Ink, _: bool) {}
        fn poly(&mut self, _: &[crate::geom::P], _: bool, _: f32, _: crate::render::Ink, _: bool) {}
        fn circle(&mut self, _: crate::geom::P, _: f32, _: f32, _: crate::render::Ink, _: bool) {}
        fn text(&mut self, _: crate::geom::P, text: &str, _: f32, _: crate::symbols::Anchor, _: crate::render::VAnchor, _: crate::render::Ink) {
            self.0.push(text.into());
        }
    }
    let an = Analysis::build(&prj);
    let idx = crate::index::Index::build(&prj);
    for (i, room, description) in [(plans[0], "+OF1", "Office"), (plans[1], "+AT1", "Attic")] {
        let mut t = Texts::default();
        crate::render::draw_page(&mut t, &prj, &idx, &an, i, &crate::render::Opts::default());
        assert!(t.0.iter().any(|x| x == room) && t.0.iter().any(|x| x == description), "{room} {description} on page {i}");
    }
}

#[test]
fn star_delta_motor_has_a_custom_quantity_property() {
    use crate::properties::{self, Object, PropValue};
    let (prj, an) = checked("star_delta_starter");
    let motor = Object::Device("-M1".into());
    // Stored in SI, shown in the display unit of its definition, no check complains.
    assert_eq!(properties::get(&prj, &motor, "user.drive_power"), "1500");
    assert_eq!(properties::display(&prj, &motor, "user.drive_power"), "1.5 kW");
    assert!(matches!(properties::get_value(&prj, &motor, "user.drive_power"), PropValue::Quantity { si, .. } if si == 1500.0));
    assert!(an.issues.iter().all(|i| i.severity != Severity::Error), "{:#?}", an.issues);
    // The devices table has a column of it, in any unit of the group.
    let (nl, open) = (crate::netlist::Netlist::build(&prj, true), crate::netlist::Netlist::build(&prj, false));
    let column = crate::tables::column_index(&prj, crate::tables::TableKind::Devices, "Drive power").unwrap();
    let row = |units: &crate::tables::ViewUnits| {
        crate::tables::rows_in(&prj, &nl, &open, crate::tables::TableKind::Devices, units).into_iter().find(|r| r.key == "-M1").unwrap().cells[column].clone()
    };
    assert_eq!(row(&Default::default()), "1.5 kW");
    assert_eq!(row(&[("user.drive_power".to_string(), "W".to_string())].into()), "1500 W");
}

#[test]
fn star_delta_motor_has_a_block_property_with_a_format() {
    use crate::block_format;
    use crate::properties::{self, Object};
    let (mut prj, _) = checked("star_delta_starter");
    let motor = Object::Device("-M1".into());
    let def = properties::def(&prj, "user.drive_label").expect("the block property");
    assert!(!def.format.is_empty() && !def.format.bindings.is_empty(), "the name is bound to the drive power");
    assert_eq!(properties::get(&prj, &motor, "user.drive_label"), "Drive 1.5 kW");
    assert_eq!(properties::get(&prj, &Object::Device("-Q0".into()), "user.drive_label"), "no drive");
    assert_eq!(block_format::error(&prj, &motor, "user.drive_label"), None);
    // It is cheap, and a rename of the power keeps the label.
    assert!(block_format::cost(&prj, def).unwrap() < block_format::EXPENSIVE_STEPS / 10);
    let id = def.format.bindings[0].id;
    crate::schema::rename(&mut prj, id, "user.rated_drive").unwrap();
    assert_eq!(properties::get(&prj, &motor, "user.drive_label"), "Drive 1.5 kW");
    assert!(properties::def(&prj, "user.drive_label").unwrap().format.text.contains("rated_drive"));
}

#[test]
fn mounting_planes_example_shows_its_wires_and_sheets() {
    let (prj, an) = checked("mounting_planes");
    let e = &prj.layout.enclosures[0];
    let pl = crate::panel::find_plane(e, planes::PLANE).and_then(|id| crate::panel::plane(e, id)).expect("the plate on stand-offs");
    use crate::panel::Face;
    let front = Face::Plane(pl.id, 0);
    // The relay is on the plate; the wires to it are routed in 3D and clear its sheet.
    let relay = e.items.iter().find(|i| i.tag == "-K1").unwrap();
    assert_eq!(relay.face, front);
    let to_relay: Vec<_> = an.wiring.iter().filter(|w| crate::routing3d::on_plane(&prj.layout, w)).collect();
    assert!(to_relay.len() >= 4, "{}", to_relay.len());
    for w in &to_relay {
        assert!(w.length > 100.0 && w.length < 3000.0, "{} {} {}", w.from, w.to, w.length);
    }
    // Those from the mounting plate go round the plate: up to its level and none
    // through its sheet.
    let sheet = crate::panel::sheet_box(e, pl);
    let in_3d: Vec<_> = an.routing.items.iter().filter(|i| i.wire.and_then(|wi| an.wiring.get(wi)).is_some_and(|w| crate::routing3d::wire_in_3d(&prj.layout, w))).collect();
    assert!(in_3d.len() >= 4, "{}", in_3d.len());
    for it in &in_3d {
        assert!(it.routed(), "{} {:?}", it.label, it.status);
        assert!(it.points.iter().any(|q| q[2] > sheet.1[2]), "{}: {:?}", it.label, it.points);
        let through = it.points.windows(2).any(|s| {
            (0..=20).any(|k| {
                let q: Vec<f32> = (0..3).map(|i| s[0][i] + (s[1][i] - s[0][i]) * k as f32 / 20.0).collect();
                (0..3).all(|i| q[i] > sheet.0[i] + 0.5 && q[i] < sheet.1[i] - 0.5)
            })
        });
        assert!(!through, "{}: {:?}", it.label, it.points);
    }
    // The plate is a sheet of its own in the drilling patterns; its stand-offs are in
    // the mounting plate.
    let patterns = crate::production::drilling(e, &prj.parts);
    assert!(patterns.iter().any(|f| f.face == front));
    assert_eq!(crate::production::holes_on(e, &prj.parts, Face::Plate).iter().filter(|h| h.item == pl.id).count(), 4);
    assert!(crate::panel::validate(&prj, e).is_empty(), "{:#?}", crate::panel::validate(&prj, e));
}

#[test]
fn office_lighting_example_reaches_what_its_rooms_ask_for() {
    use crate::lighting::{self, arrange};
    let (prj, _) = checked("office_lighting");
    assert_eq!(prj.pages.iter().map(|p| p.kind).collect::<Vec<_>>().len(), 3);
    assert!(matches!(prj.pages[1].kind, PageKind::InstallationPlan(_)) && prj.pages[2].kind == PageKind::Report(ReportKind::Lighting.into()));
    assert!(lighting::problems(&prj).is_empty());
    for office_lighting::Room { name, usage, luminaire: part, field: (columns, rows), .. } in office_lighting::ROOMS {
        let ri = prj.layout.enclosures.iter().position(|e| e.name == name).unwrap();
        let e = &prj.layout.enclosures[ri];
        let target = lighting::target(&e.lighting).unwrap();
        assert_eq!(target.lux, lighting::use_of(usage).unwrap().lux);
        let c = lighting::calculate(&prj, ri).unwrap();
        assert!(c.meets(&target), "{name}: {:.0} lx, uniformity {:.2}", c.average, c.uniformity);
        assert_eq!((c.lights, c.dark, c.estimated), (columns * rows, 0, false), "{name}");

        // The field is the one Arrange finds for the room: no smaller one is enough.
        let field = arrange::field(&prj, ri, part, None, false).unwrap();
        assert_eq!((field.columns, field.rows, field.reached), (columns, rows, true), "{name}");
        let hung: Vec<[f32; 2]> = lighting::luminaires(&prj, ri).iter().map(|l| l.at).collect();
        assert_eq!(hung.len(), field.places.len());
        assert!(hung.iter().zip(&field.places).all(|(a, b)| (a[0] - b[0]).abs() < 1.0 && (a[1] - b[1]).abs() < 1.0), "{name}: {hung:?}");
        assert!((field.average - c.average).abs() < 0.5, "{name}: the field promised {} lx", field.average);

        // Reference: no light is lost or made. What the surfaces of the room take up is
        // the luminous flux of the luminaires that is left with the maintenance factor.
        let l = &e.lighting;
        let mut glass = false;
        let taken: f64 = c
            .patches
            .iter()
            .map(|patch| {
                let [a, b, _, d] = patch.corners;
                let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [d[0] - a[0], d[1] - a[1], d[2] - a[2]]);
                let cross = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let area = f64::from((cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt());
                // A little behind a side of a piece of furniture lies the furniture.
                let [x, z, up] = [0, 1, 2].map(|k| (patch.corners.iter().map(|q| q[k]).sum::<f32>() / 4.0 - patch.normal[k] * 0.002) * 1000.0);
                let own = lighting::furniture::holding(e, [x, up, z]).and_then(|id| e.obstructions.iter().find(|o| o.id == id));
                let reflectance = own.map_or(if patch.normal[2] > 0.5 { l.floor } else if patch.normal[2] < -0.5 { l.ceiling } else { l.walls }, |o| o.reflectance);
                // Glass sends less back than the wall it lies in, and nothing sends more.
                assert!(patch.reflectance <= reflectance + 1e-6 && (patch.reflectance == reflectance || patch.normal[2].abs() < 0.5), "{name}: {} of {reflectance}", patch.reflectance);
                glass |= patch.reflectance < reflectance - 0.1;
                area * f64::from(patch.lux) * f64::from(1.0 - patch.reflectance)
            })
            .sum();
        assert_eq!(glass, name != "+CO1", "{name}: the windows are dark panes in the walls");
        let left = c.flux * f64::from(l.maintenance);
        assert!((taken / left - 1.0).abs() < 0.03, "{name}: {taken:.0} lm taken up of {left:.0} lm");

        // Every desk and the table is a task area that reaches what its room asks for,
        // with the band around it.
        assert_eq!(c.tasks.len(), e.task_areas.len());
        for t in &c.tasks {
            let around = t.around.unwrap();
            assert_eq!(t.target, Some(lighting::Target { ugr: 0.0, ..target }), "{name} {}", t.name);
            assert_eq!(t.meets(), Some(true), "{name} {}: {:.0} lx, uniformity {:.2}; around it {:.0} lx, {:.2}", t.name, t.average, t.uniformity, around[0], around[1]);
            assert!(t.points >= 12 && t.height == 0.75, "{name} {}", t.name);
        }

        // The luminaires do not glare more than the use allows: at the observers of the
        // office, at assumed seats in the rooms without.
        let g = c.glare.as_ref().unwrap();
        assert_eq!((g.unrated, g.meets(), c.meets_glare()), (None, Some(true), Some(true)), "{name}: UGR {:?}", g.ugr());
        assert_eq!((g.limit, g.assumed), (f64::from(target.ugr), e.observers.is_empty()), "{name}");
        assert!(g.ugr().unwrap() < g.limit - 2.0 && g.ugr().unwrap() > 10.0, "{name}: UGR {:?}", g.ugr());
        if !g.assumed {
            assert_eq!(g.seats.iter().map(|s| s.id).collect::<Vec<_>>(), e.observers.iter().map(|o| o.id).collect::<Vec<_>>());
        }
    }
    // An observer at every desk of the office, looking across it.
    let office = prj.layout.enclosures.iter().find(|e| e.name == "+OF1").unwrap();
    assert_eq!(office.observers.len(), office_lighting::DESKS.len());
    for (o, desk) in office.observers.iter().zip(office_lighting::DESKS) {
        let ahead = if o.angle == 90.0 { 1.0 } else { -1.0 };
        assert!(o.x == desk[0] && (o.z + ahead * office_lighting::SEAT - desk[1]).abs() < 0.5 && [90.0, 270.0].contains(&o.angle), "{o:?}");
    }
    let furnished = |name: &str| prj.layout.enclosures.iter().find(|e| e.name == name).map(|e| (e.obstructions.len(), e.task_areas.len()));
    assert_eq!((furnished("+OF1"), furnished("+CO1"), furnished("+MR1")), (Some((office_lighting::DESKS.len() + 1, office_lighting::DESKS.len())), Some((0, 0)), Some((1, 1))));

    // Reference: with black surfaces the illuminance at every point of the open-plan
    // office is the sum over its panels by the inverse square law, each with a beam of
    // its own (intensity flux (n + 1) / 2 pi straight down, falling with the cosine to
    // the power n).
    let mut black = prj.clone();
    let ri = black.layout.enclosures.iter().position(|e| e.name == "+OF1").unwrap();
    // Without the furniture: it reflects too, and the shelf takes points of the plane.
    black.layout.enclosures[ri].obstructions.clear();
    black.layout.enclosures[ri].task_areas.clear();
    let l = &mut black.layout.enclosures[ri].lighting;
    (l.ceiling, l.walls, l.floor) = (0.0, 0.0, 0.0);
    let (plane, maintenance) = (f64::from(l.plane) / 1000.0, f64::from(l.maintenance));
    let c = lighting::calculate(&black, ri).unwrap();
    let panels = lighting::luminaires(&black, ri);
    let law = |q: [f64; 2]| -> f64 {
        panels
            .iter()
            .map(|p| {
                let h = f64::from(p.height) / 1000.0 - plane;
                let d2 = h * h + (f64::from(p.at[0]) / 1000.0 - q[0]).powi(2) + (f64::from(p.at[1]) / 1000.0 - q[1]).powi(2);
                let n = f64::from(office_lighting::PANEL_BEAM);
                maintenance * f64::from(office_lighting::PANEL_FLUX) * (n + 1.0) / (2.0 * std::f64::consts::PI) * (h / d2.sqrt()).powf(n + 1.0) / d2
            })
            .sum()
    };
    let points = c.grid.points();
    assert!(points.len() > 50);
    let mut worst: f64 = 0.0;
    for &i in &points {
        let (got, want) = (f64::from(c.values[i]), law(c.grid.point(i)));
        worst = worst.max((got / want - 1.0).abs());
    }
    assert!(worst < 0.03, "a point is {:.1} % off the inverse square law", worst * 100.0);
    let mean = points.iter().map(|&i| law(c.grid.point(i))).sum::<f64>() / points.len() as f64;
    assert!((c.average / mean - 1.0).abs() < 0.01, "{:.1} lx on average, {mean:.1} lx by the law", c.average);
    assert!(c.reflected.abs() < 1e-6);

    // The report lists the three rooms and below each its task areas, each reaching
    // what it asks for.
    let table = openecraft_i18n::with_lang(openecraft_i18n::Lang::En, || lighting::report::table(&prj));
    let rows: Vec<(&str, &str, &str, &str)> = table.rows.iter().map(|r| (r[0].as_str(), r[1].as_str(), r[6].as_str(), r[11].as_str())).collect();
    let want = [
        ("+OF1", "Office", "16.3", "Reached"),
        ("+OF1: Desk 1", "", "", "Reached"),
        ("+OF1: Desk 2", "", "", "Reached"),
        ("+OF1: Desk 3", "", "", "Reached"),
        ("+OF1: Desk 4", "", "", "Reached"),
        ("+CO1", "Corridor", "23.0", "Reached"),
        ("+MR1", "Meeting room", "16.0", "Reached"),
        ("+MR1: Table", "", "", "Reached"),
        ("Escape route 1", "Escape route", "", "Reached"),
        ("+OF1", "Open area", "", "Reached"),
        ("+OF1", "Daylight factor", "", "Reached"),
        ("+MR1", "Daylight factor", "", "Reached"),
    ];
    assert_eq!(rows, want);
    assert!(table.rows.iter().all(|r| r.len() == 12));
}

#[test]
fn office_lighting_example_keeps_its_escape_route_lit() {
    use crate::lighting::emergency;
    let (prj, _) = checked("office_lighting");
    assert!(emergency::problems(&prj).is_empty(), "{:?}", emergency::problems(&prj).iter().map(|i| i.message()).collect::<Vec<_>>());
    // One route, through the office and the corridor, with a luminaire at its door, its
    // bend and its exit.
    let routes = emergency::routes(&prj);
    let [route] = &routes[..] else { panic!("{} routes", routes.len()) };
    let room = |name: &str| prj.layout.enclosures.iter().position(|e| e.name == name).unwrap();
    assert_eq!(route.rooms, vec![room("+OF1"), room("+CO1")]);
    assert!(route.meets() && route.minimum >= emergency::ROUTE.lux && route.band >= emergency::ROUTE.lux * emergency::BAND_SHARE, "{} {}", route.minimum, route.band);
    assert!(route.ratio().is_some_and(|r| r <= emergency::ROUTE.ratio), "{:?}", route.ratio());
    let kinds: Vec<_> = route.places.iter().map(|p| (p.kind, p.lit)).collect();
    assert_eq!(kinds.iter().filter(|(_, lit)| !lit).count(), 0, "{kinds:?}");
    assert!(kinds.iter().any(|(k, _)| *k == emergency::PlaceKind::Door) && kinds.iter().any(|(k, _)| *k == emergency::PlaceKind::Exit), "{kinds:?}");
    assert!((route.length - 6.7).abs() < 0.5, "{}", route.length);
    // It leaves the office through its door: where the door is in the wall to the corridor.
    let (office, door) = (&prj.layout.enclosures[room("+OF1")], emergency::first_line(&prj.layout.enclosures[room("+OF1")])[1]);
    let opening = office.items.iter().find(|i| i.opening == crate::model::panel::Opening::Door).unwrap();
    assert!((door[1] - office.depth).abs() < 1.0 && (door[0] - 7500.0).abs() < opening.w, "{door:?}");
    assert_eq!(kinds.iter().filter(|(k, _)| *k == emergency::PlaceKind::Bend).count(), 2, "{kinds:?}");

    // The office is the open area: every second panel shines, the others are dark.
    assert_eq!(emergency::rooms(&prj), vec![room("+OF1")]);
    let c = emergency::calculate(&prj, room("+OF1")).expect("office");
    assert!(c.emergency() && c.lights == 6 && emergency::open_meets(&c), "{} lights, {} to {} lx", c.lights, c.minimum, c.maximum);
    assert!(c.minimum >= emergency::OPEN.lux && c.flux == f64::from(6.0 * office_lighting::PANEL_UNIT), "{} lx, {} lm", c.minimum, c.flux);
    // The usual lighting does not know of it: the same field, the same light.
    let usual = crate::lighting::calculate(&prj, room("+OF1")).expect("office");
    assert!(!usual.emergency() && usual.lights == 12);
    // The report lists the route and the open area below the rooms.
    let table = crate::lighting::report::table(&prj);
    let names: Vec<&str> = table.rows.iter().map(|r| r[0].as_str()).collect();
    assert!(names.contains(&"Escape route 1") && table.rows.iter().any(|r| r[1] == "Open area"), "{names:?}");
}

#[test]
fn office_lighting_example_has_daylight() {
    use crate::lighting::daylight;
    let (prj, _) = checked("office_lighting");
    let room = |name: &str| prj.layout.enclosures.iter().position(|e| e.name == name).unwrap();
    // The office and the meeting room ask for what gives 300 lx in half of the daylight
    // hours of the place, 2.2 %; the corridor asks for none.
    assert_eq!(daylight::of_place(&prj.layout.daylight).map(|d| daylight::written(f64::from(d))), Some("2.2".to_string()));
    assert_eq!(daylight::rooms(&prj), vec![room("+OF1"), room("+MR1")]);
    assert!(daylight::problems(&prj).is_empty());
    for (name, windows) in [("+OF1", 4), ("+MR1", 1)] {
        let (ri, e) = (room(name), &prj.layout.enclosures[room(name)]);
        let panes = daylight::panes(&prj, ri);
        assert!(panes.len() == windows && panes.iter().all(|p| p.open && p.wall > 0), "{name}: {panes:?}");
        let c = daylight::calculate(&prj, ri).expect(name);
        // Lit from one side: bright at the windows, half of the plane above what is asked for.
        assert!(c.kind == crate::lighting::SceneKind::Daylight && daylight::meets(&c, daylight::target(&prj.layout.daylight, &e.lighting)), "{name}: {} % on half of the plane", c.median);
        assert!(c.median > 2.4 && c.median < c.average && c.average < 6.0 && c.minimum > 0.5 && c.maximum > 8.0 && c.maximum < 20.0, "{name}: {} to {} %, {} on average", c.minimum, c.maximum, c.average);
    }
    // The corridor lies between the rooms: no window of its own.
    assert!(daylight::panes(&prj, room("+CO1")).is_empty());
    let rows = openecraft_i18n::with_lang(openecraft_i18n::Lang::En, || crate::lighting::report::daylight_rows(&prj));
    assert_eq!(rows.iter().map(|r| (r.name.as_str(), r.kind.as_str(), r.required.as_str(), r.verdict)).collect::<Vec<_>>(), [("+OF1", "Daylight factor", "2.2 % on half of the working plane: 300 lx at 13900 lx outside", crate::lighting::report::Verdict::Reached), ("+MR1", "Daylight factor", "2.2 % on half of the working plane: 300 lx at 13900 lx outside", crate::lighting::report::Verdict::Reached)]);
    // With the luminaires on under an overcast sky of 10 000 lx the office has both lights.
    let (night, day) = (crate::lighting::calculate(&prj, room("+OF1")).unwrap(), daylight::calculate(&prj, room("+OF1")).unwrap());
    let both = crate::lighting::result::with_daylight(&night, &day, f64::from(prj.layout.daylight.outside)).unwrap();
    assert!(prj.layout.daylight.outside == 10_000.0 && both.average > night.average + 300.0 && both.minimum > night.minimum + 80.0, "{} lx after {} lx", both.average, night.average);
}

#[test]
fn office_lighting_example_has_daylight_over_a_year() {
    use crate::lighting::{weather, year, SceneKind};
    let (prj, _) = checked("office_lighting");
    let room = |name: &str| prj.layout.enclosures.iter().position(|e| e.name == name).unwrap();
    // A year made up of typical days where the building stands; the median of the place
    // is the one stated, not that of this year.
    let w = prj.layout.weather.as_ref().unwrap();
    let sum = weather::summary(w).unwrap();
    assert!(w.hours.name.is_empty() && w.place == "Berlin" && w.latitude == office_lighting::LATITUDE as f32 && w.zone == 1.0);
    assert!(sum.sunshine > 1200 && sum.sunshine < 2600 && sum.global > 800.0 && sum.global < 1400.0, "{sum:?}");
    assert_eq!(prj.layout.daylight.median, office_lighting::MEDIAN_OUTSIDE);
    // The meeting room on the north side, in use from 8 to 18 o'clock on five days: its
    // window gives it the 500 lx it asks for in part of those hours, near the window
    // in most; the sun reaches it only early and late in summer.
    let y = year::calculate(&prj, room("+MR1")).unwrap();
    assert_eq!((y.target, y.times.hours(), y.used, y.lowered), (500.0, 2610, 2610, None));
    assert!(y.autonomy > 10.0 && y.autonomy < 60.0 && y.half > 0.0 && y.half < 0.6, "{} %, {} of the plane", y.autonomy, y.half);
    assert!((y.bands.iter().sum::<f64>() - 1.0).abs() < 1e-6 && y.bands[1] > 0.5 && y.bands[2] < 0.05, "{:?}", y.bands);
    assert!(y.sun[0] < 150.0 && y.sun[1] < 400.0, "{:?} h of sun", y.sun);
    let [autonomy, sun] = &y.maps;
    assert!(autonomy.kind == SceneKind::Autonomy && sun.kind == SceneKind::SunHours && autonomy.maximum > 2.0 * autonomy.minimum && autonomy.maximum <= 100.0);
    assert!((autonomy.average - y.autonomy).abs() < 1e-3);
    // Its window glares at the assumed seats nearest to it, in some of the hours of use.
    let worst = y.glare.worst().unwrap();
    assert!(y.glare.assumed && y.glare.seats.len() > 4 && worst.share > 0.02 && worst.share < 0.4 && y.glare.seats.iter().any(|s| s.share < worst.share), "{:?}", y.glare);
    // Noon in June is brighter than noon in December, and the nights are dark.
    assert!(y.at(172, 12) > 2.0 * y.at(355, 12) && y.at(355, 12) > 0.0 && y.at(172, 1) == 0.0);
    // The office to the south has blinds: its year knows the hours they are lowered in.
    assert!(year::Run::new(&prj, room("+OF1")).is_some_and(|run| run.steps() == 2 * crate::lighting::dome::PATCHES + 2));
    // The corridor has no window: its year is dark.
    let dark = year::calculate(&prj, room("+CO1")).unwrap();
    assert_eq!((dark.autonomy, dark.sun, dark.most()), (0.0, [0.0; 2], 0.0));
}

#[test]
fn office_lighting_example_has_the_sun_of_a_morning_in_march() {
    use crate::lighting::{daylight, sun, SceneKind};
    let (prj, _) = checked("office_lighting");
    let room = |name: &str| prj.layout.enclosures.iter().position(|e| e.name == name).unwrap();
    // Berlin on 21 March at ten: the sun stands in the south-east, a third of the way up.
    let place = sun::place(&prj).unwrap();
    assert_eq!((place.latitude, place.longitude, place.zone), (office_lighting::LATITUDE, office_lighting::LONGITUDE, 1.0));
    let at = sun::of_moment(&prj).unwrap();
    assert!(at.altitude > 28.0 && at.altitude < 34.0 && at.azimuth > 135.0 && at.azimuth < 150.0, "{at:?}");
    assert!(sun::problems(&prj).is_empty());
    // It shines into the office through the windows to the south, not into the meeting
    // room on the north side; the corridor has no window.
    let (office, meeting) = (daylight::calculate_at_moment(&prj, room("+OF1")).unwrap(), daylight::calculate_at_moment(&prj, room("+MR1")).unwrap());
    assert!(office.kind == SceneKind::Moment && !office.sunlit.is_empty() && meeting.sunlit.is_empty());
    assert!(office.maximum > 10_000.0 && office.average > 2.0 * meeting.average && meeting.maximum < 5000.0 && meeting.minimum > 50.0, "{} and {} lx", office.average, meeting.average);
    assert_eq!(daylight::calculate_at_moment(&prj, room("+CO1")).unwrap().maximum, 0.0);
    let hours = |name: &str| sun::hours(&prj, room(name), 3, 21).unwrap();
    assert!(hours("+OF1") > 6.0 && hours("+MR1") == 0.0 && hours("+CO1") == 0.0, "{} h and {} h", hours("+OF1"), hours("+MR1"));
    // The windows to the south have venetian blinds half lowered: the patches end where
    // the blinds begin, and without them more comes in.
    let blinds = &prj.layout.enclosures[room("+OF1")].blinds;
    assert!(blinds.len() == 3 && blinds.iter().all(|b| b.kind == crate::model::lighting::BlindKind::Slats && b.lowered == office_lighting::BLINDS));
    assert_eq!((office.blinds.len(), meeting.blinds.len()), (3, 0));
    let mut bare = prj.clone();
    bare.layout.enclosures[room("+OF1")].blinds.clear();
    let open = daylight::calculate_at_moment(&bare, room("+OF1")).unwrap();
    assert!(open.average > 1.2 * office.average && open.blinds.is_empty() && !open.sunlit.is_empty(), "{} lx without, {} lx with", open.average, office.average);
    // The glare from the windows at the desks: the blinds keep it below what is noticed.
    let (with, without) = (office.window_glare.as_ref().unwrap(), open.window_glare.as_ref().unwrap());
    let desks = prj.layout.enclosures[room("+OF1")].observers.len();
    assert!(!with.assumed && with.seats.len() == desks && desks > 0 && meeting.window_glare.as_ref().is_some_and(|g| g.assumed && !g.seats.is_empty()));
    let (worst, bare_worst) = (with.worst().unwrap(), without.worst().unwrap());
    assert!(worst.class() == crate::lighting::window_glare::Class::Imperceptible && bare_worst.dgp > worst.dgp, "{worst:?} {bare_worst:?}");
    // The sheet of the office says so.
    let notes = openecraft_i18n::with_lang(openecraft_i18n::Lang::En, || crate::lighting::report::moment_notes(&prj, room("+OF1")));
    assert!(notes.len() == 3 && notes[0].starts_with("Daylight on 03-21 at 10:00, Clear sky: ") && notes[0].contains(" h"), "{notes:?}");
    assert_eq!(notes[1], "Blinds are lowered at 3 of the 4 windows to the sky");
    assert!(notes[2].starts_with("The glare from the windows at the seat with the most: DGP 0.") && notes[2].ends_with(", imperceptible"), "{notes:?}");
    assert_eq!(crate::lighting::report::moment_notes(&prj, room("+MR1")).len(), 2);
}
