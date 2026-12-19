use super::*;
use crate::model::simulation::Fault;
use crate::model::Project;
use crate::netlist::Netlist;
use crate::parts::FnKind;
use crate::testkit::Kit;

fn run_of(prj: &Project) -> Run {
    Run::new(Circuit::build(prj, &Netlist::build(prj, true)))
}

/// The device whose tag ends with `tag` (the examples complete their tags).
fn dev(run: &Run, tag: &str) -> usize {
    run.circuit().devices.iter().position(|d| d.tag.ends_with(tag)).unwrap_or_else(|| panic!("no device {tag}"))
}

/// The first element of a device.
fn element(run: &Run, tag: &str) -> usize {
    run.circuit().devices[dev(run, tag)].elements[0]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.01 * b.abs().max(0.01)
}

/// A 24 V circuit: +24V, a push button -S1 and a lamp -P1 of 2.4 W to 0V.
fn lamp_circuit() -> Kit {
    let mut k = Kit::new();
    let plus = k.sym("pot_24", 20.0, 20.0, "", "");
    let minus = k.sym("pot_0v", 20.0, 120.0, "", "");
    let s1 = k.sym("pb_no", 60.0, 40.0, "-S1", "");
    let p1 = k.sym("lamp", 60.0, 80.0, "-P1", "");
    k.wire((plus, ""), (s1, "13"));
    k.wire((s1, "14"), (p1, "X1"));
    k.wire((p1, "X2"), (minus, ""));
    k.part("-P1", FnKind::Signal, "X1 X2", |p| {
        p.voltage = "24 V DC".into();
        p.power = "2.4 W".into();
    });
    k
}

#[test]
fn a_lamp_lights_while_its_button_is_pressed() {
    let k = lamp_circuit();
    let mut run = run_of(&k.prj);
    let (s1, p1) = (dev(&run, "-S1"), element(&run, "-P1"));
    assert!(!run.works(p1));
    assert!(run.operate(s1, true));
    assert!(run.works(p1));
    assert!(near(run.element_current(p1), 0.1), "{}", run.element_current(p1));
    assert!(near(run.power(p1), 2.4), "{}", run.power(p1));
    run.operate(s1, false);
    assert!(!run.works(p1));
    assert_eq!(run.element_current(p1), 0.0);
    assert!(!run.circuit().devices[s1].latching);
}

#[test]
fn a_contact_that_closes_bounces_when_the_project_asks_for_it() {
    let mut k = lamp_circuit();
    let lit = |k: &Kit| {
        let mut run = run_of(&k.prj);
        let (s1, p1) = (dev(&run, "-S1"), element(&run, "-P1"));
        run.operate(s1, true);
        // The lamp at the start and in the middle of every millisecond after it.
        let mut seen = vec![run.works(p1)];
        run.advance(0.0005);
        for _ in 0..6 {
            seen.push(run.works(p1));
            run.advance(0.001);
        }
        // Let go, the contact opens at once.
        run.operate(s1, false);
        seen.push(run.works(p1));
        run.advance(0.01);
        seen.push(run.works(p1));
        seen
    };
    assert_eq!(lit(&k), [true, true, true, true, true, true, true, false, false]);
    k.prj.simulation.bounce = true;
    // A push button bounces for 5 ms: closed, open, closed, open and closed for good.
    assert_eq!(lit(&k), [true, true, false, true, false, true, true, false, false]);
    // The time set on the device counts.
    k.prj.devices.entry("-S1".into()).or_default().values.insert("device.bounce_time".into(), "10".into());
    assert_eq!(lit(&k), [true, true, true, false, false, true, true, false, false]);
    let run = run_of(&k.prj);
    assert_eq!(run.circuit().devices[dev(&run, "-S1")].bounce, 0.01);
}

#[test]
fn the_net_behind_an_open_contact_is_not_fed() {
    let k = lamp_circuit();
    let mut run = run_of(&k.prj);
    let c = run.circuit();
    let lamp = &c.branches[c.elements[element(&run, "-P1")].branches.start];
    let (top, bottom) = (lamp.a, lamp.b);
    assert!(run.fed(top), "through the lamp to 0V");
    assert!(run.voltage(top).abs() < 1e-3);
    run.operate(dev(&run, "-S1"), true);
    assert!(near(run.voltage(top).re, 24.0), "{:?}", run.voltage(top));
    assert_eq!(run.voltage(bottom), Phasor::ZERO);
    assert!(!run.alternating(top));
}

#[test]
fn lamps_in_series_share_the_voltage_and_stay_dark() {
    let mut k = Kit::new();
    let plus = k.sym("pot_24", 20.0, 20.0, "", "");
    let minus = k.sym("pot_0v", 20.0, 140.0, "", "");
    let p1 = k.sym("lamp", 60.0, 40.0, "-P1", "");
    let p2 = k.sym("lamp", 60.0, 80.0, "-P2", "");
    k.wire((plus, ""), (p1, "X1"));
    k.wire((p1, "X2"), (p2, "X1"));
    k.wire((p2, "X2"), (minus, ""));
    for (tag, power) in [("-P1", "2.4 W"), ("-P2", "1.2 W")] {
        k.part(tag, FnKind::Signal, "X1 X2", |p| {
            p.voltage = "24 V DC".into();
            p.power = power.into();
        });
    }
    let run = run_of(&k.prj);
    let c = run.circuit();
    let (e1, e2) = (element(&run, "-P1"), element(&run, "-P2"));
    let (b1, b2) = (c.elements[e1].branches.start, c.elements[e2].branches.start);
    // 240 Ω and 480 Ω: a third and two thirds of the voltage, the same current.
    assert!(near(run.across(b1).re, 8.0), "{:?}", run.across(b1));
    assert!(near(run.across(b2).re, 16.0), "{:?}", run.across(b2));
    assert!(near(run.current(b1).re, 24.0 / 720.0));
    assert!(near(run.current(b2).re, 24.0 / 720.0));
    assert!(!run.works(e1), "8 V of 24 V");
    assert!(run.works(e2), "16 V of 24 V");
}

#[test]
fn the_current_splits_between_parallel_loads() {
    let mut k = lamp_circuit();
    let p2 = k.sym("lamp", 100.0, 80.0, "-P2", "");
    let (s1, minus) = (k.prj.pages[0].symbols[2].id, k.prj.pages[0].symbols[1].id);
    k.wire((s1, "14"), (p2, "X1"));
    k.wire((p2, "X2"), (minus, ""));
    k.part("-P2", FnKind::Signal, "X1 X2", |p| {
        p.voltage = "24 V DC".into();
        p.power = "4.8 W".into();
    });
    let mut run = run_of(&k.prj);
    run.operate(dev(&run, "-S1"), true);
    let c = run.circuit();
    let button = c.elements[element(&run, "-S1")].branches.start;
    let (i1, i2) = (run.element_current(element(&run, "-P1")), run.element_current(element(&run, "-P2")));
    assert!(near(i1, 0.1) && near(i2, 0.2), "{i1} {i2}");
    assert!(near(run.current(button).abs(), 0.3), "{:?}", run.current(button));
}

#[test]
fn a_load_without_data_takes_a_typical_power_that_is_listed() {
    let mut k = lamp_circuit();
    k.prj.devices.clear();
    k.prj.parts.clear();
    let mut run = run_of(&k.prj);
    assert_eq!(run.circuit().assumptions, [Assumption { device: "-P1".into(), what: Assumed::Power, value: 1.0 }]);
    run.operate(dev(&run, "-S1"), true);
    assert!(near(run.power(element(&run, "-P1")), 1.0));
}

/// A relay -K1 on 24 V behind the push button -S1, with a contact of `symbol` to the lamp -P1.
fn relay_circuit(coil: &str, contact: &str, pins: [&str; 2]) -> Kit {
    let mut k = Kit::new();
    let plus = k.sym("pot_24", 20.0, 20.0, "", "");
    let minus = k.sym("pot_0v", 20.0, 160.0, "", "");
    let s1 = k.sym("sel", 60.0, 40.0, "-S1", "");
    let k1 = k.sym(coil, 60.0, 100.0, "-K1", "");
    let c1 = k.sym(contact, 120.0, 40.0, "-K1", "");
    let p1 = k.sym("lamp", 120.0, 100.0, "-P1", "");
    k.wire((plus, ""), (s1, "13"));
    k.wire((s1, "14"), (k1, "A1"));
    k.wire((k1, "A2"), (minus, ""));
    k.wire((plus, ""), (c1, pins[0]));
    k.wire((c1, pins[1]), (p1, "X1"));
    k.wire((p1, "X2"), (minus, ""));
    k
}

#[test]
fn a_relay_picks_up_after_its_pick_up_time() {
    let k = relay_circuit("coil", "no", ["13", "14"]);
    let mut run = run_of(&k.prj);
    let (s1, k1, p1) = (dev(&run, "-S1"), dev(&run, "-K1"), element(&run, "-P1"));
    assert!(run.circuit().devices[s1].latching, "a selector switch stays");
    assert_eq!(run.circuit().devices[k1].drive, Drive::Coil);
    assert!(!run.operate(k1, true), "only its coil moves a relay");
    run.operate(s1, true);
    assert!(!run.is_on(k1) && !run.works(p1), "the contacts have not moved yet");
    run.advance(0.01);
    assert!(!run.is_on(k1));
    run.advance(0.02);
    assert!(run.is_on(k1) && run.works(p1));
    assert_eq!(run.events().last(), Some(&Event { time: 0.02, device: k1, on: true }));
    run.operate(s1, false);
    run.advance(0.005);
    assert!(run.is_on(k1), "drops out after 10 ms");
    run.advance(0.01);
    assert!(!run.is_on(k1) && !run.works(p1));
    assert!(near(run.time(), 0.045));
}

#[test]
fn a_normally_closed_contact_opens_when_the_relay_picks_up() {
    let k = relay_circuit("coil", "nc", ["21", "22"]);
    let mut run = run_of(&k.prj);
    let p1 = element(&run, "-P1");
    assert!(run.works(p1));
    run.operate(dev(&run, "-S1"), true);
    run.advance(0.1);
    assert!(!run.works(p1));
}

#[test]
fn an_on_delay_contact_follows_after_the_time_setting() {
    let mut k = relay_circuit("coil_on", "no_on", ["17", "18"]);
    crate::properties::set(&mut k.prj, &crate::properties::Object::Device("-K1".into()), "device.time_setting", "2").unwrap();
    let mut run = run_of(&k.prj);
    let (s1, k1, p1) = (dev(&run, "-S1"), dev(&run, "-K1"), element(&run, "-P1"));
    assert!(run.circuit().assumptions.iter().all(|a| a.what != Assumed::Time));
    run.operate(s1, true);
    run.advance(1.0);
    assert!(run.is_on(k1) && !run.works(p1));
    run.advance(1.5);
    assert!(run.works(p1));
    run.operate(s1, false);
    run.advance(0.1);
    assert!(!run.works(p1), "opens at once when the coil drops out");
}

#[test]
fn a_timer_coil_copied_into_the_project_is_still_a_timer() {
    let mut k = relay_circuit("coil_on", "no", ["13", "14"]);
    let coil = k.prj.pages[0].symbols.iter().find(|s| s.sym == "coil_on").unwrap().id;
    crate::ops::copy_symbol_to_project(&mut k.prj, 0, &[coil]).unwrap();
    let mut run = run_of(&k.prj);
    let p1 = element(&run, "-P1");
    run.operate(dev(&run, "-S1"), true);
    run.advance(1.0);
    assert!(!run.works(p1), "the plain contact waits for the timer");
    run.advance(2.5);
    assert!(run.works(p1));
}

#[test]
fn an_off_delay_contact_stays_for_the_time_setting() {
    let k = relay_circuit("coil_off", "no_off", ["17", "18"]);
    let mut run = run_of(&k.prj);
    let (s1, p1) = (dev(&run, "-S1"), element(&run, "-P1"));
    assert!(run.circuit().assumptions.contains(&Assumption { device: "-K1".into(), what: Assumed::Time, value: 3.0 }));
    run.operate(s1, true);
    run.advance(0.1);
    assert!(run.works(p1), "closes with the coil");
    run.operate(s1, false);
    run.advance(2.0);
    assert!(run.works(p1));
    run.advance(1.5);
    assert!(!run.works(p1));
}

#[test]
fn a_plain_contact_of_a_timer_coil_is_delayed_too() {
    let k = relay_circuit("coil_on", "no", ["13", "14"]);
    let mut run = run_of(&k.prj);
    let p1 = element(&run, "-P1");
    run.operate(dev(&run, "-S1"), true);
    run.advance(1.0);
    assert!(!run.works(p1));
    run.advance(2.5);
    assert!(run.works(p1));
}

#[test]
fn two_coils_in_series_do_not_pick_up() {
    let mut k = Kit::new();
    let plus = k.sym("pot_24", 20.0, 20.0, "", "");
    let minus = k.sym("pot_0v", 20.0, 160.0, "", "");
    let k1 = k.sym("coil", 60.0, 60.0, "-K1", "");
    let k2 = k.sym("coil", 60.0, 100.0, "-K2", "");
    k.wire((plus, ""), (k1, "A1"));
    k.wire((k1, "A2"), (k2, "A1"));
    k.wire((k2, "A2"), (minus, ""));
    let mut run = run_of(&k.prj);
    run.advance(1.0);
    assert!(!run.is_on(dev(&run, "-K1")) && !run.is_on(dev(&run, "-K2")), "12 V each");
}

#[test]
fn a_changeover_contact_moves_from_one_side_to_the_other() {
    let mut k = relay_circuit("coil", "co", ["11", "14"]);
    let co = k.prj.pages[0].symbols[4].id;
    let minus = k.prj.pages[0].symbols[1].id;
    let p2 = k.sym("lamp", 160.0, 100.0, "-P2", "");
    k.wire((co, "12"), (p2, "X1"));
    k.wire((p2, "X2"), (minus, ""));
    let mut run = run_of(&k.prj);
    let (p1, p2) = (element(&run, "-P1"), element(&run, "-P2"));
    assert!(!run.works(p1) && run.works(p2));
    run.operate(dev(&run, "-S1"), true);
    run.advance(0.1);
    assert!(run.works(p1) && !run.works(p2));
}

#[test]
fn switching_off_the_circuit_breaker_takes_the_voltage_away() {
    let mut k = Kit::new();
    let plus = k.sym("pot_24", 20.0, 20.0, "", "");
    let minus = k.sym("pot_0v", 20.0, 160.0, "", "");
    let f1 = k.sym("cb1", 60.0, 40.0, "-F1", "");
    let p1 = k.sym("lamp", 60.0, 100.0, "-P1", "");
    k.wire((plus, ""), (f1, "1"));
    k.wire((f1, "2"), (p1, "X1"));
    k.wire((p1, "X2"), (minus, ""));
    let mut run = run_of(&k.prj);
    let (f1, p1) = (dev(&run, "-F1"), element(&run, "-P1"));
    assert_eq!(run.circuit().devices[f1].drive, Drive::Protection);
    assert!(run.is_on(f1) && run.works(p1), "closed at the start");
    run.operate(f1, false);
    assert!(!run.works(p1));
}

#[test]
fn a_user_symbol_switches_as_the_function_definition_says() {
    let mut k = Kit::new();
    let mut fuse = crate::symlib::from_def(&k.prj.symbol("cb1").unwrap(), &k.prj.symbols);
    fuse.key = "user:my_fuse".into();
    k.prj.symbols.push(fuse);
    let plus = k.sym("pot_24", 20.0, 20.0, "", "");
    let minus = k.sym("pot_0v", 20.0, 160.0, "", "");
    let f1 = k.sym("user:my_fuse", 60.0, 40.0, "-F1", "");
    let p1 = k.sym("lamp", 60.0, 100.0, "-P1", "");
    k.wire((plus, ""), (f1, "1"));
    k.wire((f1, "2"), (p1, "X1"));
    k.wire((p1, "X2"), (minus, ""));
    // Without a function definition the simulation does not know what it is.
    let run = run_of(&k.prj);
    assert!(run.circuit().devices.iter().find(|d| d.tag.ends_with("-F1")).is_none_or(|d| d.drive != Drive::Protection));

    crate::functions::assign(&mut k.prj, f1, "fn.fuse").unwrap();
    let mut run = run_of(&k.prj);
    let (f1, p1) = (dev(&run, "-F1"), element(&run, "-P1"));
    assert_eq!(run.circuit().devices[f1].drive, Drive::Protection);
    assert!(run.is_on(f1) && run.works(p1), "closed at the start");
    run.operate(f1, false);
    assert!(!run.works(p1));
}

#[test]
fn a_three_phase_motor_takes_its_rated_current_in_every_phase() {
    let mut k = Kit::new();
    let l: Vec<u64> = [("pot_l1", 20.0), ("pot_l2", 28.0), ("pot_l3", 36.0)].into_iter().map(|(key, y)| k.sym(key, 20.0, y, "", "")).collect();
    let q1 = k.sym("mps3", 60.0, 60.0, "-Q1", "");
    let m1 = k.sym("motor3", 60.0, 120.0, "-M1", "");
    for (i, (top, bottom, phase)) in [("1", "2", "U1"), ("3", "4", "V1"), ("5", "6", "W1")].into_iter().enumerate() {
        k.wire((l[i], ""), (q1, top));
        k.wire((q1, bottom), (m1, phase));
    }
    k.part("-M1", FnKind::Motor3, "U1 V1 W1 PE", |p| {
        p.voltage = "400 V".into();
        p.current = "1.9 A".into();
        p.power = "0.75 kW".into();
    });
    let mut run = run_of(&k.prj);
    let m = element(&run, "-M1");
    assert!(run.works(m));
    let branches: Vec<usize> = run.circuit().elements[m].branches.clone().collect();
    assert_eq!(branches.len(), 3);
    for &b in &branches {
        assert!(near(run.current(b).abs(), 1.9), "{:?}", run.current(b));
        assert!(near(run.across(b).abs(), 400.0 / 3f64.sqrt()));
    }
    let turn = run.current(branches[0]).angle() - run.current(branches[1]).angle();
    assert!(near(turn.rem_euclid(360.0), 120.0), "{turn}");
    let top = run.circuit().branches[branches[0]].a;
    assert!(run.alternating(top));
    run.operate(dev(&run, "-Q1"), false);
    assert!(!run.works(m));
    assert_eq!(run.element_current(m), 0.0);
}

#[test]
fn a_transformer_feeds_its_secondary_and_takes_the_current_on_the_primary() {
    let mut k = Kit::new();
    let l1 = k.sym("pot_l1", 20.0, 20.0, "", "");
    let l2 = k.sym("pot_l2", 20.0, 28.0, "", "");
    let t1 = k.sym("trafo", 60.0, 60.0, "-T1", "");
    let e1 = k.sym("heater", 100.0, 120.0, "-E1", "");
    k.wire((l1, ""), (t1, "1.1"));
    k.wire((l2, ""), (t1, "1.2"));
    k.wire((t1, "2.1"), (e1, "1"));
    k.wire((e1, "2"), (t1, "2.2"));
    k.part("-T1", FnKind::Transformer, "1.1 1.2 2.1 2.2", |p| {
        p.voltage = "400 V / 230 V".into();
        p.power = "500 VA".into();
    });
    k.part("-E1", FnKind::Heater, "1 2", |p| {
        p.voltage = "230 V".into();
        p.power = "230 W".into();
    });
    let run = run_of(&k.prj);
    let c = run.circuit();
    assert!(c.assumptions.is_empty(), "{:?}", c.assumptions);
    assert!(near(c.transformers[0].ratio, 0.575));
    let heater = c.elements[element(&run, "-E1")].branches.start;
    // 230 V behind three percent of short-circuit voltage: a little less at 1 A.
    let u = run.across(heater).abs();
    assert!(u > 220.0 && u < 230.0, "{u}");
    assert!(near(run.secondary_current(0).abs(), run.current(heater).abs()));
    assert!(run.works(element(&run, "-E1")));
    assert!(run.alternating(c.branches[heater].a));
}

#[test]
fn a_power_supply_works_while_its_input_is_fed() {
    let mut k = Kit::new();
    let l1 = k.sym("pot_l1", 20.0, 20.0, "", "");
    let n = k.sym("pot_n", 20.0, 28.0, "", "");
    let f1 = k.sym("cb1", 60.0, 40.0, "-F1", "");
    let t1 = k.sym("psu", 60.0, 80.0, "-T1", "");
    let p1 = k.sym("lamp", 60.0, 140.0, "-P1", "");
    k.wire((l1, ""), (f1, "1"));
    k.wire((f1, "2"), (t1, "L"));
    k.wire((n, ""), (t1, "N"));
    k.wire((t1, "L+"), (p1, "X1"));
    k.wire((p1, "X2"), (t1, "M"));
    k.part("-T1", FnKind::PowerSupply, "L N PE L+ M", |p| {
        p.voltage = "230 V AC / 24 V DC".into();
        p.current = "5 A".into();
    });
    k.part("-P1", FnKind::Signal, "X1 X2", |p| {
        p.voltage = "24 V DC".into();
        p.power = "24 W".into();
    });
    let mut run = run_of(&k.prj);
    let (psu, lamp) = (element(&run, "-T1"), element(&run, "-P1"));
    let c = run.circuit();
    let (input, output) = (c.converters[0].input, c.converters[0].output);
    assert!(run.works(lamp));
    assert!(near(run.power(lamp), 24.0), "{}", run.power(lamp));
    // 24 W at 90 % and 1 W of its own from 230 V.
    assert!(near(run.power(psu), 24.0 / 0.9 + 1.0), "{}", run.power(psu));
    assert!(near(run.across(input).abs(), 400.0 / 3f64.sqrt()));
    assert!(!run.alternating(c.branches[output].a) && run.alternating(c.branches[input].a));
    assert_eq!(run.voltage(c.branches[output].b), Phasor::ZERO, "the output reads against M");
    run.operate(dev(&run, "-F1"), false);
    assert!(!run.works(lamp));
    assert_eq!(run.element_current(lamp), 0.0);
}

#[test]
fn the_self_holding_relay_holds_itself_until_stop() {
    let prj = crate::sample::example("self_holding_relay").unwrap();
    let mut run = run_of(&prj);
    let (k1, start, stop) = (dev(&run, "-K1"), dev(&run, "-S2"), dev(&run, "-S1"));
    let (on, off) = (element(&run, "-P1"), element(&run, "-P2"));
    run.advance(0.5);
    assert!(!run.is_on(k1) && !run.works(on) && run.works(off));
    run.operate(start, true);
    run.advance(0.2);
    run.operate(start, false);
    run.advance(0.5);
    assert!(run.is_on(k1) && run.works(on) && !run.works(off), "holds itself through 13/14");
    run.operate(stop, true);
    run.advance(0.2);
    run.operate(stop, false);
    run.advance(0.5);
    assert!(!run.is_on(k1) && !run.works(on) && run.works(off));
    // Without the circuit breaker nothing starts.
    run.operate(dev(&run, "-F1"), false);
    run.operate(start, true);
    run.advance(0.5);
    assert!(!run.is_on(k1));
    assert!(run.works(off), "the lamps are not behind -F1");
}

#[test]
fn the_star_delta_starter_changes_to_delta_after_its_time() {
    let prj = crate::sample::example("star_delta_starter").unwrap();
    let mut run = run_of(&prj);
    let [k1, k2, k3, k4] = ["-K1", "-K2", "-K3", "-K4"].map(|t| dev(&run, t));
    let motor = element(&run, "-M1");
    run.advance(0.5);
    assert!(![k1, k2, k3, k4].iter().any(|&d| run.is_on(d)) && !run.works(motor));
    let start = dev(&run, "-S2");
    run.operate(start, true);
    run.advance(0.2);
    run.operate(start, false);
    run.advance(0.5);
    assert!(run.is_on(k1) && run.is_on(k2) && !run.is_on(k3) && run.is_on(k4), "star");
    assert!(run.works(motor), "230 V at windings made for 400 V");
    // With a third of its torque the motor is still on its way to its speed.
    let starting = run.element_current(motor);
    run.advance(2.0);
    let star = run.element_current(motor);
    assert!(starting > 2.0 * star, "{starting} {star}");
    run.advance(1.0);
    assert!(run.is_on(k1) && !run.is_on(k2) && run.is_on(k3), "delta after the time of -K4");
    let delta = run.element_current(motor);
    // 3.4 A in the lines means 3.4 / √3 in each winding; in star a third of the line current.
    assert!(near(delta, 3.4 / 3f64.sqrt()), "{delta}");
    assert!(near(star, 3.4 / 3.0), "{star}");
    // The motor protection switch stops everything.
    run.operate(dev(&run, "-Q1"), false);
    run.advance(0.5);
    assert!(![k1, k2, k3].iter().any(|&d| run.is_on(d)) && !run.works(motor));
}

/// A three-phase motor of 4 kW behind the contactor -K1 and the motor protection
/// switch -Q1 (set to 8.5 A), switched by -S1.
fn motor_circuit() -> Kit {
    let mut k = Kit::new();
    let phases = [("pot_l1", 100.0), ("pot_l2", 108.0), ("pot_l3", 116.0)].map(|(key, x)| k.sym(key, x, 20.0, "", ""));
    let q1 = k.sym("mps3", 100.0, 40.0, "-Q1", "");
    let k1 = k.sym("main3", 100.0, 80.0, "-K1", "");
    let m1 = k.sym("motor3", 100.0, 130.0, "-M1", "");
    for (i, phase) in phases.into_iter().enumerate() {
        k.wire((phase, ""), (q1, ["1", "3", "5"][i]));
        k.wire((q1, ["2", "4", "6"][i]), (k1, ["1", "3", "5"][i]));
        k.wire((k1, ["2", "4", "6"][i]), (m1, ["U1", "V1", "W1"][i]));
    }
    let plus = k.sym("pot_24", 200.0, 20.0, "", "");
    let minus = k.sym("pot_0v", 200.0, 120.0, "", "");
    let s1 = k.sym("sel", 220.0, 40.0, "-S1", "");
    let coil = k.sym("coil", 220.0, 80.0, "-K1", "");
    k.wire((plus, ""), (s1, "13"));
    k.wire((s1, "14"), (coil, "A1"));
    k.wire((coil, "A2"), (minus, ""));
    k.part("-M1", FnKind::Motor3, "U1 V1 W1 PE", |p| {
        p.voltage = "400 V".into();
        p.power = "4 kW".into();
        p.current = "8.5 A".into();
        p.tech_data = "cos phi: 0.82\nLocked rotor current: 6 x In".into();
    });
    k.part("-Q1", FnKind::MotorProtection, "1 2 3 4 5 6", |p| {
        p.current = "8.5 A".into();
        p.tech_data = "Setting range: 6.3-10 A".into();
    });
    k
}

#[test]
fn a_motor_takes_its_starting_current_until_it_is_at_its_speed() {
    let k = motor_circuit();
    let mut run = run_of(&k.prj);
    let c = run.circuit();
    let (motor, s1) = (element(&run, "-M1"), dev(&run, "-S1"));
    let machine = c.machine(motor).unwrap();
    assert_eq!((c.machines[machine].ratio, c.machines[machine].runup), (6.0, circuit::RUN_UP));
    // The time is assumed, the ratio is data of the part.
    assert!(c.assumptions.iter().any(|a| a.device == "-M1" && a.what == Assumed::RunUp));
    assert!(!c.assumptions.iter().any(|a| a.what == Assumed::Starting));
    assert_eq!(run.speed(machine), 0.0);
    run.operate(s1, true);
    run.advance(0.03);
    let rated = run.element_current(motor) / 6.0;
    assert!(near(run.element_current(motor), 6.0 * rated) && rated > 5.0, "{rated}");
    // Half way the current has fallen by a quarter of what the start adds.
    run.advance(0.25);
    let speed = run.speed(machine);
    assert!(speed > 0.45 && speed < 0.55, "{speed}");
    let amps = run.element_current(motor);
    assert!(amps > (1.0 + 5.0 * 0.64) * rated && amps < (1.0 + 5.0 * 0.85) * rated, "{amps}");
    let id = run.circuit().elements[motor].id;
    let reading = probe::symbol(&run, id).unwrap().speed.unwrap();
    assert!(reading > 45.0 && reading < 55.0, "an instrument reads it in percent: {reading}");
    run.advance(0.4);
    assert_eq!(run.speed(machine), 1.0);
    assert_eq!(probe::symbol(&run, id).unwrap().speed, Some(100.0));
    assert!(near(run.element_current(motor), rated));
    assert!(run.trips().is_empty(), "a start is no overload");
    // Switched off it runs down; switched on again on its way it starts from there.
    run.operate(s1, false);
    run.advance(0.3);
    assert!(run.speed(machine) > 0.3 && run.speed(machine) < 0.5, "{}", run.speed(machine));
    run.operate(s1, true);
    run.advance(0.03);
    assert!(run.element_current(motor) < 5.9 * rated && run.element_current(motor) > 4.0 * rated);
}

#[test]
fn a_motor_that_is_on_at_rest_runs_at_its_speed() {
    let mut k = motor_circuit();
    // The selector switch bridged: the contactor is on from the start.
    let (s1, coil) = (k.prj.pages[0].symbols[8].id, k.prj.pages[0].symbols[9].id);
    let plus = k.prj.pages[0].symbols[6].id;
    assert_eq!(k.prj.pages[0].symbols[8].tag, "-S1");
    let _ = s1;
    k.wire((plus, ""), (coil, "A1"));
    let run = run_of(&k.prj);
    let motor = element(&run, "-M1");
    assert_eq!(run.speed(run.circuit().machine(motor).unwrap()), 1.0);
    assert!(run.element_current(motor) < 10.0, "{}", run.element_current(motor));
}

#[test]
fn a_blocked_motor_trips_its_protection() {
    let k = motor_circuit();
    let mut run = run_of(&k.prj);
    let (m1, q1, s1) = (dev(&run, "-M1"), dev(&run, "-Q1"), dev(&run, "-S1"));
    run.set_fault(m1, Some(Fault::Blocked));
    run.operate(s1, true);
    run.advance(0.5);
    let motor = element(&run, "-M1");
    assert_eq!(run.speed(run.circuit().machine(motor).unwrap()), 0.0);
    assert!(run.element_current(motor) > 40.0, "six times 8.5 A for as long as it is on");
    assert!(run.is_on(q1));
    run.advance(60.0);
    assert!(!run.is_on(q1), "the motor protection switch has tripped");
    assert_eq!(run.trips().len(), 1);
    assert!(run.trips()[0].time > 1.0, "{}", run.trips()[0].time);
}

#[test]
fn the_conveyor_starts_its_motor_and_stops_with_the_emergency_stop() {
    let prj = crate::sample::demo_project();
    let mut run = run_of(&prj);
    let (k1, start, estop) = (dev(&run, "-K1"), dev(&run, "-S3"), dev(&run, "-S1"));
    let (motor, lamp) = (element(&run, "-M1"), element(&run, "-P1"));
    assert!(run.circuit().devices[estop].latching && !run.circuit().devices[start].latching);
    run.operate(start, true);
    run.advance(0.2);
    run.operate(start, false);
    run.advance(0.5);
    assert!(run.is_on(k1) && run.works(motor) && run.works(lamp));
    // 0.75 kW, 1.9 A.
    assert!(near(run.element_current(motor), 1.9), "{}", run.element_current(motor));
    run.operate(estop, true);
    run.advance(0.5);
    assert!(!run.is_on(k1) && !run.works(motor) && !run.works(lamp));
    // The emergency stop stays pressed: start does nothing.
    run.operate(start, true);
    run.advance(0.5);
    assert!(!run.is_on(k1));
}

#[test]
fn every_example_can_be_simulated() {
    for e in crate::sample::EXAMPLES.iter() {
        let prj = (e.build)();
        let mut run = run_of(&prj);
        run.advance(1.0);
        let c = run.circuit();
        assert!((0..c.nodes.len()).all(|n| run.voltage(n).abs().is_finite()), "{}: a voltage is not a number", e.key);
        assert!((0..c.branches.len()).all(|b| run.current(b).abs().is_finite()), "{}: a current is not a number", e.key);
        let shorts: Vec<String> = run.shorts().iter().map(|s| s.message(c)).collect();
        assert!(shorts.is_empty(), "{}: {shorts:?}", e.key);
        // Nothing drawn in the examples is a short circuit.
        let heavy: Vec<String> = (0..c.branches.len())
            .filter(|&b| run.current(b).abs() > 5000.0)
            .map(|b| {
                let br = &c.branches[b];
                format!("{} {:?} {} - {}: {:.0} A", c.elements[br.element].tag, br.kind, c.nodes[br.a].name, c.nodes[br.b].name, run.current(b).abs())
            })
            .collect();
        assert!(heavy.is_empty(), "{}: {heavy:#?}", e.key);
    }
}

/// +24V, a circuit breaker -F1 (C 6 A), a push button -S1 and a lamp -P1 to 0V.
fn protected_lamp(power: &str) -> Kit {
    let mut k = Kit::new();
    let plus = k.sym("pot_24", 20.0, 20.0, "", "");
    let minus = k.sym("pot_0v", 20.0, 160.0, "", "");
    let f1 = k.sym("cb1", 60.0, 40.0, "-F1", "");
    let s1 = k.sym("pb_no", 60.0, 70.0, "-S1", "");
    let p1 = k.sym("lamp", 60.0, 110.0, "-P1", "");
    k.wire((plus, ""), (f1, "1"));
    k.wire((f1, "2"), (s1, "13"));
    k.wire((s1, "14"), (p1, "X1"));
    k.wire((p1, "X2"), (minus, ""));
    k.part("-F1", FnKind::Breaker1, "1 2", |p| {
        p.current = "6 A".into();
        p.tech_data = "Characteristic: C".into();
    });
    k.part("-P1", FnKind::Signal, "X1 X2", |p| {
        p.voltage = "24 V DC".into();
        p.power = power.into();
    });
    k
}

#[test]
fn a_short_circuit_trips_the_circuit_breaker_within_a_half_wave() {
    let k = protected_lamp("2.4 W");
    let mut run = run_of(&k.prj);
    let (f1, s1, p1) = (dev(&run, "-F1"), dev(&run, "-S1"), dev(&run, "-P1"));
    assert_eq!(run.circuit().guards.len(), 1);
    run.operate(s1, true);
    run.advance(1.0);
    assert!(run.is_on(f1) && run.trips().is_empty());
    assert_eq!(run.heat(f1), Some(0.0));
    assert_eq!(run.heat(s1), None, "a button is no protective device");
    run.set_fault(p1, Some(Fault::Short));
    assert_eq!(run.fault(p1), Some(Fault::Short));
    assert!(run.device_current(f1) > 100.0, "{}", run.device_current(f1));
    run.advance(trip::MAGNETIC / 2.0);
    assert!(run.is_on(f1), "not before its time");
    run.advance(trip::MAGNETIC);
    assert!(!run.is_on(f1));
    let trips = run.trips().to_vec();
    assert_eq!(trips.len(), 1);
    assert!(trips[0].device == f1 && near(trips[0].time, 1.0 + trip::MAGNETIC) && trips[0].current > 100.0, "{trips:?}");
    assert_eq!(run.device_current(f1), 0.0);
    // Switched on again onto the fault it trips again; after the repair it stays.
    run.operate(f1, true);
    run.advance(0.1);
    assert!(!run.is_on(f1));
    assert_eq!(run.trips().len(), 2);
    run.set_fault(p1, None);
    run.operate(f1, true);
    run.advance(1.0);
    assert!(run.is_on(f1) && run.works(element(&run, "-P1")));
    assert_eq!(run.trips().len(), 2);
}

#[test]
fn an_overload_heats_the_circuit_breaker_until_it_trips() {
    let k = protected_lamp("240 W");
    let mut run = run_of(&k.prj);
    let (f1, s1) = (dev(&run, "-F1"), dev(&run, "-S1"));
    run.operate(s1, true);
    let amps = run.device_current(f1);
    assert!(amps > 9.0 && amps < 10.0, "{amps}");
    let time = trip::time(&run.circuit().guards[0].protection, amps).unwrap();
    assert!(time > 60.0 && time < 600.0, "{time}");
    run.advance(time / 2.0);
    assert!(run.is_on(f1));
    assert!(near(run.heat(f1).unwrap(), 0.5), "{:?}", run.heat(f1));
    // Without current it cools down.
    run.operate(s1, false);
    run.advance(trip::COOLING / 4.0);
    assert!(near(run.heat(f1).unwrap(), 0.25), "{:?}", run.heat(f1));
    run.operate(s1, true);
    run.advance(time * 0.75 - 0.5);
    assert!(run.is_on(f1), "{:?}", run.heat(f1));
    run.advance(1.0);
    assert!(!run.is_on(f1));
    assert_eq!(run.trips().len(), 1);
    assert!(near(run.trips()[0].current, amps), "{:?}", run.trips());
}

#[test]
fn an_interruption_and_an_earth_fault_are_put_into_a_device_and_repaired() {
    let k = protected_lamp("2.4 W");
    let mut run = run_of(&k.prj);
    let (f1, s1, p1) = (dev(&run, "-F1"), dev(&run, "-S1"), dev(&run, "-P1"));
    let lamp = element(&run, "-P1");
    run.operate(s1, true);
    assert!(run.works(lamp));
    run.set_fault(p1, Some(Fault::Open));
    assert!(!run.works(lamp));
    assert_eq!(run.device_current(p1), 0.0);
    run.set_fault(p1, None);
    assert!(run.works(lamp));
    // A broken button does not close.
    run.set_fault(s1, Some(Fault::Open));
    assert!(!run.works(lamp));
    run.set_fault(s1, None);
    assert!(run.works(lamp));
    // The earth fault of the lamp is a short circuit of the earthed supply.
    run.set_fault(p1, Some(Fault::Earth));
    assert!(run.device_current(f1) > 100.0, "{}", run.device_current(f1));
    run.advance(0.1);
    assert!(!run.is_on(f1));
    assert_eq!(run.trips().len(), 1);
}

/// +24V, a push button -S1, a diode or LED -R1 and a lamp -P1 to 0V; turned: the
/// cathode at the button.
fn diode_circuit(key: &str, turned: bool) -> Kit {
    let mut k = Kit::new();
    let plus = k.sym("pot_24", 20.0, 20.0, "", "");
    let minus = k.sym("pot_0v", 20.0, 160.0, "", "");
    let s1 = k.sym("pb_no", 60.0, 40.0, "-S1", "");
    let r1 = k.sym(key, 60.0, 70.0, "-R1", "");
    let p1 = k.sym("lamp", 60.0, 110.0, "-P1", "");
    let (first, second) = if turned { ("K", "A") } else { ("A", "K") };
    k.wire((plus, ""), (s1, "13"));
    k.wire((s1, "14"), (r1, first));
    k.wire((r1, second), (p1, "X1"));
    k.wire((p1, "X2"), (minus, ""));
    k.part("-P1", FnKind::Signal, "X1 X2", |p| {
        p.voltage = "24 V DC".into();
        p.power = "2.4 W".into();
    });
    k
}

#[test]
fn a_diode_lets_the_current_pass_in_one_direction_only() {
    for (turned, lit) in [(false, true), (true, false)] {
        let k = diode_circuit("diode", turned);
        let mut run = run_of(&k.prj);
        let (s1, r1, lamp) = (dev(&run, "-S1"), dev(&run, "-R1"), element(&run, "-P1"));
        run.operate(s1, true);
        assert_eq!(run.works(lamp), lit, "turned {turned}");
        assert_eq!(near(run.device_current(r1), 0.1), lit, "{}", run.device_current(r1));
        // A diode shorted through conducts both ways, a broken one never.
        run.set_fault(r1, Some(Fault::Short));
        assert!(run.works(lamp));
        run.set_fault(r1, Some(Fault::Open));
        assert!(!run.works(lamp));
    }
}

#[test]
fn an_led_lights_with_the_current_in_its_direction() {
    for (turned, lit) in [(false, true), (true, false)] {
        let mut k = Kit::new();
        let plus = k.sym("pot_24", 20.0, 20.0, "", "");
        let minus = k.sym("pot_0v", 20.0, 120.0, "", "");
        let p1 = k.sym("led", 60.0, 70.0, "-P1", "");
        let (first, second) = if turned { ("K", "A") } else { ("A", "K") };
        k.wire((plus, ""), (p1, first));
        k.wire((p1, second), (minus, ""));
        let run = run_of(&k.prj);
        let led = element(&run, "-P1");
        assert_eq!(run.works(led), lit, "turned {turned}");
        assert_eq!(run.element_current(led) > 0.001, lit, "{}", run.element_current(led));
    }
}

#[test]
fn a_motor_turns_in_reverse_with_two_phases_changed() {
    for (order, forward) in [(["U1", "V1", "W1"], true), (["V1", "U1", "W1"], false), (["V1", "W1", "U1"], true)] {
        let mut k = Kit::new();
        let l: Vec<u64> = [("pot_l1", 20.0), ("pot_l2", 28.0), ("pot_l3", 36.0)].into_iter().map(|(key, y)| k.sym(key, 20.0, y, "", "")).collect();
        let q1 = k.sym("mps3", 60.0, 60.0, "-Q1", "");
        let m1 = k.sym("motor3", 60.0, 120.0, "-M1", "");
        for (i, (top, bottom)) in [("1", "2"), ("3", "4"), ("5", "6")].into_iter().enumerate() {
            k.wire((l[i], ""), (q1, top));
            k.wire((q1, bottom), (m1, order[i]));
        }
        let mut run = run_of(&k.prj);
        let (q, m) = (dev(&run, "-Q1"), dev(&run, "-M1"));
        assert_eq!(run.device_rotation(m), Some(forward), "{order:?}");
        assert_eq!(run.rotation(element(&run, "-M1")), Some(forward));
        assert_eq!(run.device_rotation(q), None, "a switch does not turn");
        run.operate(q, false);
        assert_eq!(run.device_rotation(m), None, "it stands");
    }
}
