use super::*;

/// The six values of one lamp set: one LED module of 1000 lm, so that the candela per
/// 1000 lumens of a file are its candela.
const LAMP: [&str; 6] = ["1", "LED module", "1000", "4000 K", "80", "20"];

/// An EULUMDAT file: the C angles it lists, its gamma angles, the planes it holds
/// intensities for (in the order of the file) and the lines of its lamp sets.
fn ldt(isym: usize, c: &[f32], gamma: &[f32], rows: &[Vec<f32>], sets: usize, lamps: &[&str]) -> String {
    let head = ["Test works", "1"].map(String::from);
    let counts = [isym.to_string(), c.len().to_string(), "0".into(), gamma.len().to_string(), "0".into()];
    let texts = ["R-1", "Panel 600", "P600", "panel.ldt", "2026-12-06"].map(String::from);
    // Luminaire 600 x 300 x 50, luminous area 580 x 280, flat; all light down, no loss.
    let sizes = ["600", "300", "50", "580", "280", "0", "0", "0", "0", "100", "100", "1", "0"].map(String::from);
    let mut lines: Vec<String> = head.into_iter().chain(counts).chain(texts).chain(sizes).collect();
    lines.push(sets.to_string());
    lines.extend(lamps.iter().map(|s| s.to_string()));
    lines.extend((0..10).map(|_| "0.5".to_string()));
    lines.extend(c.iter().chain(gamma).map(|v| v.to_string()));
    lines.extend(rows.iter().flatten().map(|v| v.to_string()));
    lines.join("\n")
}

/// Twelve C planes, 30° apart.
fn twelve() -> Vec<f32> {
    (0..12).map(|i| i as f32 * 30.0).collect()
}

/// A plane whose intensities tell its angle: `100 + angle` straight down, half of it
/// at 90°.
fn plane(angle: f32) -> Vec<f32> {
    vec![100.0 + angle, (100.0 + angle) / 2.0]
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-3 * b.abs().max(1.0)
}

#[test]
fn an_ldt_file_gives_its_data_and_candela_from_the_lamp_flux() {
    let lamp = ["2", "T5 28 W", "5200", "3000 K", "1B", "62"];
    let p = parse_ldt(&ldt(1, &[0.0], &[0.0, 45.0, 90.0], &[vec![200.0, 100.0, 0.0]], 1, &lamp)).unwrap();
    assert_eq!(p.name, "Panel 600");
    assert_eq!(p.symmetry, Symmetry::Axial);
    assert_eq!((p.lamps, p.lamp.as_str(), p.lamp_flux, p.power), (2, "T5 28 W", 5200.0, 62.0));
    assert_eq!((p.colour.as_str(), p.colour_rendering.as_str()), ("3000 K", "1B"));
    assert!(!p.absolute);
    // 200 cd per 1000 lm with 5200 lm of lamps.
    assert!(close(p.intensity(0.0, 0.0), 1040.0));
    assert!(close(p.intensity(123.0, 45.0), 520.0));
    // The length of the luminous area lies in the plane C90-C270, its width in C0-C180.
    assert_eq!((p.luminous.c0, p.luminous.c90, p.luminous.round), (280.0, 580.0, false));
}

#[test]
fn an_ldt_file_without_symmetry_holds_every_plane_and_closes_the_turn() {
    let c = twelve();
    let rows: Vec<Vec<f32>> = c.iter().map(|a| plane(*a)).collect();
    let p = parse_ldt(&ldt(0, &c, &[0.0, 90.0], &rows, 1, &LAMP)).unwrap();
    assert_eq!((p.symmetry, p.c.len()), (Symmetry::None, 12));
    for a in &c {
        assert_eq!(p.intensity(*a, 0.0), 100.0 + a);
        assert_eq!(p.intensity(*a + 360.0, 90.0), (100.0 + a) / 2.0);
    }
    // Between the last plane (330°) and the first one a turn later.
    assert!(close(p.intensity(345.0, 0.0), (430.0 + 100.0) / 2.0));
    assert!(close(p.intensity(-15.0, 0.0), (430.0 + 100.0) / 2.0));
}

#[test]
fn an_ldt_file_mirrored_at_c0_c180_holds_half_the_planes() {
    let c = twelve();
    let rows: Vec<Vec<f32>> = c[..=6].iter().map(|a| plane(*a)).collect();
    let p = parse_ldt(&ldt(2, &c, &[0.0, 90.0], &rows, 1, &LAMP)).unwrap();
    assert_eq!((p.symmetry, p.c.len()), (Symmetry::C0C180, 7));
    assert_eq!(p.intensity(150.0, 0.0), 250.0);
    assert_eq!(p.intensity(210.0, 0.0), 250.0);
    assert_eq!(p.intensity(330.0, 0.0), 130.0);
    assert_eq!(p.intensity(180.0, 0.0), 280.0);
}

#[test]
fn an_ldt_file_mirrored_at_c90_c270_runs_from_c270_over_c0_to_c90() {
    let c = twelve();
    // The planes of the file in its order, each telling the angle it is kept at.
    let order = [270.0, 300.0, 330.0, 0.0, 30.0, 60.0, 90.0];
    let kept = [270.0, 240.0, 210.0, 180.0, 150.0, 120.0, 90.0];
    let rows: Vec<Vec<f32>> = kept.iter().map(|a| plane(*a)).collect();
    let p = parse_ldt(&ldt(3, &c, &[0.0, 90.0], &rows, 1, &LAMP)).unwrap();
    assert_eq!(p.symmetry, Symmetry::C90C270);
    assert_eq!(p.c, [90.0, 120.0, 150.0, 180.0, 210.0, 240.0, 270.0]);
    for (file, angle) in order.iter().zip(kept) {
        assert_eq!(p.intensity(*file, 0.0), 100.0 + angle, "plane {file} of the file");
        assert_eq!(p.intensity(angle, 0.0), 100.0 + angle, "its mirror image {angle}");
    }
}

#[test]
fn an_ldt_file_mirrored_at_both_planes_holds_a_quarter() {
    let c = twelve();
    let rows: Vec<Vec<f32>> = c[..=3].iter().map(|a| plane(*a)).collect();
    let p = parse_ldt(&ldt(4, &c, &[0.0, 90.0], &rows, 1, &LAMP)).unwrap();
    assert_eq!((p.symmetry, p.c.len()), (Symmetry::Both, 4));
    for (asked, kept) in [(60.0, 60.0), (120.0, 60.0), (210.0, 30.0), (270.0, 90.0), (330.0, 30.0), (180.0, 0.0)] {
        assert_eq!(p.intensity(asked, 0.0), 100.0 + kept, "C {asked}");
    }
}

#[test]
fn intensities_are_interpolated_between_planes_and_angles() {
    let p = Photometry { symmetry: Symmetry::Both, c: vec![0.0, 90.0], gamma: vec![0.0, 90.0], cd: vec![100.0, 0.0, 300.0, 100.0], ..Photometry::default() };
    assert_eq!(p.intensity(0.0, 45.0), 50.0);
    assert_eq!(p.intensity(45.0, 0.0), 200.0);
    assert_eq!(p.intensity(45.0, 45.0), 125.0);
    // Above the last gamma angle the luminaire is dark.
    assert_eq!(p.intensity(0.0, 91.0), 0.0);
    assert_eq!(p.max_intensity(), 300.0);
}

#[test]
fn the_flux_is_the_sum_over_every_direction() {
    // 100 cd in every direction: 4 pi times 100 lm, half of it downwards.
    let text = ldt(1, &[0.0], &[0.0, 90.0, 180.0], &[vec![100.0, 100.0, 100.0]], 1, &LAMP);
    let all = parse_ldt(&text).unwrap();
    assert!(close(all.flux(), 400.0 * std::f32::consts::PI));
    assert!(close(all.flux_between(0.0, 90.0), 200.0 * std::f32::consts::PI));
    assert!(close(all.flux_between(60.0, 120.0), 200.0 * std::f32::consts::PI));

    // Light into half of the turn only: half the flux.
    let c = twelve();
    let rows: Vec<Vec<f32>> = c.iter().map(|a| if *a < 180.0 { vec![100.0; 3] } else { vec![0.0; 3] }).collect();
    let half = parse_ldt(&ldt(0, &c, &[0.0, 90.0, 180.0], &rows, 1, &LAMP)).unwrap();
    assert!(close(half.flux(), 200.0 * std::f32::consts::PI));
}

#[test]
fn a_luminaire_known_by_its_flux_shines_like_a_matt_surface() {
    let p = Photometry::diffuse(3000.0);
    assert!(close(p.flux(), 3000.0));
    assert_eq!(p.flux_between(90.0, 180.0), 0.0);
    // The cosine law: the peak is the flux over pi, half of it at 60°.
    let peak = p.intensity(0.0, 0.0);
    assert!((peak - 3000.0 / std::f32::consts::PI).abs() < 0.005 * peak);
    assert!((p.intensity(77.0, 60.0) - peak / 2.0).abs() < 0.005 * peak);
    assert_eq!(p.intensity(0.0, 120.0), 0.0);
}

#[test]
fn several_lamp_sets_are_read_set_by_set_or_value_by_value() {
    let rows = [vec![100.0, 0.0]];
    let by_set = ["1", "LED 840", "2000", "4000 K", "80", "18", "1", "LED 830", "1900", "3000 K", "80", "18"];
    let by_value = ["1", "1", "LED 840", "LED 830", "2000", "1900", "4000 K", "3000 K", "80", "80", "18", "18"];
    for lamps in [by_set, by_value] {
        let p = parse_ldt(&ldt(1, &[0.0], &[0.0, 90.0], &rows, 2, &lamps)).unwrap();
        assert_eq!((p.lamp.as_str(), p.lamp_flux, p.colour.as_str(), p.power), ("LED 840", 2000.0, "4000 K", 18.0));
        assert_eq!(p.intensity(0.0, 0.0), 200.0);
    }
}

#[test]
fn an_ldt_file_may_have_decimal_commas_a_round_area_and_absolute_values() {
    let lamp = ["-1", "LED", "1500,5", "4000", "80", "12,5"];
    let text = ldt(1, &[0.0], &[0.0, 90.0], &[vec![100.0, 0.0]], 1, &lamp).replace("\n280\n", "\n0\n");
    let p = parse_ldt(&text).unwrap();
    assert!(p.absolute);
    assert_eq!((p.lamps, p.lamp_flux, p.power), (1, 1500.5, 12.5));
    assert_eq!((p.luminous.c0, p.luminous.c90, p.luminous.round), (580.0, 580.0, true));
}

#[test]
fn broken_ldt_files_are_refused_with_a_reason() {
    let good = ldt(1, &[0.0], &[0.0, 90.0], &[vec![100.0, 0.0]], 1, &LAMP);
    let lines: Vec<&str> = good.lines().collect();
    let with = |line: usize, text: &str| {
        let mut l = lines.clone();
        l[line - 1] = text;
        parse_ldt(&l.join("\n")).unwrap_err()
    };
    assert!(parse_ldt(&lines[..lines.len() - 1].join("\n")).unwrap_err().contains("the file ends at line"));
    assert!(with(3, "7").contains("unknown symmetry 7"));
    assert!(with(4, "many").contains("line 4: no number: many"));
    assert!(with(4, "0").contains("no C planes"));
    assert!(with(29, "0").contains("no luminous flux"));
    assert!(with(lines.len(), "-5").contains("negative"));
    assert!(with(lines.len() - 1, "0").contains("dark in every direction"));
    // Three planes cannot be mirrored at a plane.
    let odd = ldt(2, &[0.0, 120.0, 240.0], &[0.0, 90.0], &[vec![1.0, 0.0], vec![1.0, 0.0]], 1, &LAMP);
    assert!(parse_ldt(&odd).unwrap_err().contains("3 C planes do not fit the symmetry 2"));
    assert!(parse_ldt("").is_err());
}

const IES_DOWNLIGHT: &str = "IESNA:LM-63-2002
[TEST] T-1
[MANUFAC] Test works
[LUMCAT] DL-150
[LUMINAIRE] Downlight 150
[LAMP] LED module
TILT=NONE
2 1500 2 3 1 1 1 0.5 1 0.25
0.5 1 30
0 45 90
0
100 50 0
";

#[test]
fn an_ies_file_gives_its_data_and_candela() {
    let p = parse_ies(IES_DOWNLIGHT).unwrap();
    assert_eq!((p.name.as_str(), p.lamp.as_str()), ("Downlight 150", "LED module"));
    assert_eq!((p.symmetry, p.lamps, p.lamp_flux, p.power), (Symmetry::Axial, 2, 3000.0, 30.0));
    // Multiplier 2 and ballast factor 0.5.
    assert_eq!(p.intensity(200.0, 0.0), 100.0);
    assert_eq!(p.intensity(0.0, 45.0), 50.0);
    assert_eq!(p.intensity(0.0, 120.0), 0.0);
    // Feet; the length (1 ft) lies in the plane of 0°, the width (0.5 ft) across it.
    assert!(close(p.luminous.c0, 304.8) && close(p.luminous.c90, 152.4) && close(p.luminous.heights[2], 76.2));
    assert!(!p.luminous.round && !p.absolute);
}

/// An IES file in metres with two vertical angles (0° and 90°) and the given
/// horizontal angles; the plane of each tells its angle straight down.
fn ies(header: &str, factors: &str, horizontal: &[f32]) -> String {
    let angles: Vec<String> = horizontal.iter().map(|a| a.to_string()).collect();
    let values: Vec<String> = horizontal.iter().map(|a| format!("{},0", 100.0 + a)).collect();
    format!("{header}\nTILT=NONE\n1,1000,1,2,{},1,2,\n0.6,0.3,0\n{factors}\n0,90\n{}\n{}\n", horizontal.len(), angles.join(","), values.join(",\n"))
}

#[test]
fn the_horizontal_angles_of_an_ies_file_tell_its_symmetry() {
    let full = parse_ies(&ies("IESNA91", "1 1 10", &[0.0, 90.0, 180.0, 270.0, 360.0])).unwrap();
    // The plane of 360° repeats that of 0° and is dropped.
    assert_eq!((full.symmetry, full.c.len(), full.cd.len()), (Symmetry::None, 4, 8));
    assert_eq!(full.intensity(315.0, 0.0), (370.0 + 100.0) / 2.0);
    assert_eq!((full.luminous.c0, full.luminous.c90), (300.0, 600.0));

    let quarter = parse_ies(&ies("IESNA91", "1 1 10", &[0.0, 45.0, 90.0])).unwrap();
    assert_eq!(quarter.symmetry, Symmetry::Both);
    assert_eq!(quarter.intensity(225.0, 0.0), 145.0);

    let half = parse_ies(&ies("IESNA91", "1 1 10", &[0.0, 90.0, 180.0])).unwrap();
    assert_eq!(half.symmetry, Symmetry::C0C180);
    assert_eq!(half.intensity(270.0, 0.0), 190.0);

    let across = parse_ies(&ies("IESNA:LM-63-2002", "1 1 10", &[90.0, 180.0, 270.0])).unwrap();
    assert_eq!(across.symmetry, Symmetry::C90C270);
    assert_eq!(across.intensity(0.0, 0.0), 280.0);
    assert_eq!(across.intensity(45.0, 0.0), (190.0 + 280.0) / 2.0);

    assert!(parse_ies(&ies("IESNA91", "1 1 10", &[0.0, 60.0, 120.0])).unwrap_err().contains("end at 120"));
    assert!(parse_ies(&ies("IESNA91", "1 1 10", &[45.0, 90.0])).unwrap_err().contains("start at 45"));
}

#[test]
fn the_second_factor_of_an_ies_file_counts_only_in_the_old_editions() {
    let old = parse_ies(&ies("IESNA91", "1 2 10", &[0.0])).unwrap();
    assert_eq!(old.intensity(0.0, 0.0), 200.0);
    // Without a first line the file is of 1986.
    let oldest = parse_ies(&ies("Downlight", "0.5 2 10", &[0.0])).unwrap();
    assert_eq!(oldest.intensity(0.0, 0.0), 100.0);
    // Since 2019 the value says how the file was made.
    let new = parse_ies(&ies("IES:LM-63-2019", "1 1.10000 10", &[0.0])).unwrap();
    assert_eq!(new.intensity(0.0, 0.0), 100.0);
}

#[test]
fn an_ies_file_may_have_a_tilt_table_absolute_values_and_a_round_opening() {
    let text = "IESNA:LM-63-1995
TILT=INCLUDE
1
3
0 45 90
1 0.95 0.9
1 -1 1 3 1 1 2 -0.3 -0.3 0
1 1 18
0 90 180
0
100 100 100
";
    let p = parse_ies(text).unwrap();
    assert!(p.absolute);
    assert_eq!(p.intensity(0.0, 90.0), 100.0);
    // With absolute values the flux is that of the intensities.
    assert!(close(p.lamp_flux, 400.0 * std::f32::consts::PI));
    assert_eq!((p.luminous.c0, p.luminous.c90, p.luminous.round), (300.0, 300.0, true));
}

#[test]
fn broken_ies_files_are_refused_with_a_reason() {
    assert!(parse_ies("IESNA91\n1 1000 1 2 1 1 2 0 0 0").unwrap_err().contains("no TILT line"));
    assert!(parse_ies(&IES_DOWNLIGHT.replace("2 3 1 1 1", "2 3 1 2 1")).unwrap_err().contains("only type C"));
    assert!(parse_ies(&IES_DOWNLIGHT.replace("100 50 0", "100 50")).unwrap_err().contains("ends before the intensities"));
    assert!(parse_ies(&IES_DOWNLIGHT.replace("0 45 90", "0 x 90")).unwrap_err().contains("no number for the vertical angles: x"));
    assert!(parse_ies(&IES_DOWNLIGHT.replace("0 45 90", "0 90 45")).unwrap_err().contains("not ascending"));
}

#[test]
fn a_light_distribution_is_read_by_the_extension_of_its_file() {
    let ldt_text = ldt(1, &[0.0], &[0.0, 90.0], &[vec![100.0, 0.0]], 1, &LAMP);
    assert_eq!(parse_photometry("Panel.LDT", ldt_text.as_bytes()).unwrap().name, "Panel 600");
    assert_eq!(parse_photometry("downlight.ies", IES_DOWNLIGHT.as_bytes()).unwrap().name, "Downlight 150");
    assert!(parse_photometry("panel.pdf", b"%PDF").unwrap_err().contains("use LDT or IES"));

    // Latin-1, as most files of manufacturers are, and a byte order mark.
    let latin: Vec<u8> = ldt_text.replace("Panel 600", "Fl\u{e4}che").chars().map(|c| c as u8).collect();
    assert_eq!(parse_photometry("a.ldt", &latin).unwrap().name, "Fl\u{e4}che");
    let marked = format!("\u{feff}{IES_DOWNLIGHT}");
    assert_eq!(parse_photometry("a.ies", marked.as_bytes()).unwrap().intensity(0.0, 0.0), 100.0);
}

#[test]
fn a_light_distribution_survives_json() {
    let p = parse_ies(IES_DOWNLIGHT).unwrap();
    let json = serde_json::to_string(&p).unwrap();
    assert!(!json.contains("absolute") && !json.contains("colour"), "{json}");
    assert_eq!(serde_json::from_str::<Photometry>(&json).unwrap(), p);
    assert_eq!(serde_json::from_str::<Photometry>("{}").unwrap(), Photometry::default());
}
