//! Light distributions of luminaires: the luminous intensity a luminaire sends in every
//! direction, read from the files manufacturers publish (EULUMDAT `.ldt`, IESNA LM-63
//! `.ies`), with interpolation between the measured directions and the luminous flux.
//!
//! Directions are given in the C-gamma system: gamma is the angle from straight down
//! (0°) to straight up (180°), C the angle of the vertical half plane about the vertical
//! axis. Intensities are kept in candela, whatever the file gave them in.

use serde::{Deserialize, Serialize};

/// Which C planes a light distribution stores; the others follow by mirroring.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Symmetry {
    /// Every plane from 0° to below 360°.
    #[default]
    None,
    /// One plane: the same light all around the vertical axis.
    Axial,
    /// 0° to 180°: mirrored at the plane C0-C180.
    C0C180,
    /// 90° to 270°: mirrored at the plane C90-C270.
    C90C270,
    /// 0° to 90°: mirrored at both planes.
    Both,
}

/// The light distribution of a luminaire.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Photometry {
    /// Name of the luminaire as the file gives it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub symmetry: Symmetry,
    /// Angles of the stored C planes, degrees, ascending (see [`Symmetry`]).
    pub c: Vec<f32>,
    /// Gamma angles, degrees, ascending; outside them the luminaire sends no light.
    pub gamma: Vec<f32>,
    /// Luminous intensity in candela: for each C plane one value per gamma angle.
    pub cd: Vec<f32>,
    /// Luminous flux of the lamps, lm; with absolute photometry that of the luminaire.
    pub lamp_flux: f32,
    /// The intensities do not scale with a lamp: an LED luminaire measured as a whole.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub absolute: bool,
    /// Number of lamps.
    pub lamps: u32,
    /// Type of the lamps.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub lamp: String,
    /// Colour temperature or colour appearance as the file words it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub colour: String,
    /// Colour rendering index or group as the file words it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub colour_rendering: String,
    /// Power with the ballast, W; 0 if the file does not say.
    pub power: f32,
    /// The part of the luminaire that shines.
    pub luminous: LuminousArea,
}

/// The shining part of a luminaire, mm. Its sizes are named by the C planes they lie
/// in, not "length" and "width", because the two file formats turn those differently:
/// EULUMDAT has the length in the plane C90-C270, LM-63 in the plane of 0°.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LuminousArea {
    /// Size along the plane C0-C180 (the diameter of a round one).
    pub c0: f32,
    /// Size along the plane C90-C270 (the diameter of a round one).
    pub c90: f32,
    /// Height seen from the directions C0, C90, C180 and C270.
    pub heights: [f32; 4],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub round: bool,
}

impl Photometry {
    /// A luminaire of which only the luminous flux is known: it shines downwards
    /// evenly in every direction like a matt surface (intensity falls with the cosine).
    pub fn diffuse(flux: f32) -> Photometry {
        let gamma: Vec<f32> = (0..=18).map(|i| i as f32 * 5.0).collect();
        // The flux of the cosine law is pi times its peak; the table is scaled to the
        // flux it really integrates to, so that `flux()` gives the asked value.
        let shape: Vec<f32> = gamma.iter().map(|g| g.to_radians().cos().max(0.0)).collect();
        let mut p = Photometry { symmetry: Symmetry::Axial, c: vec![0.0], gamma, cd: shape, lamp_flux: flux, absolute: true, lamps: 1, ..Photometry::default() };
        let unit = p.flux();
        if unit > 0.0 {
            p.cd.iter_mut().for_each(|v| *v *= flux / unit);
        }
        p
    }

    /// The intensities of the stored C plane `i`, one per gamma angle.
    pub fn plane(&self, i: usize) -> &[f32] {
        let n = self.gamma.len();
        &self.cd[i * n..(i + 1) * n]
    }

    /// Luminous intensity in candela towards the direction (C, gamma), degrees,
    /// interpolated between the measured directions.
    pub fn intensity(&self, c: f32, gamma: f32) -> f32 {
        let Some((g0, g1, tg)) = bracket(&self.gamma, gamma) else { return 0.0 };
        let along = |plane: usize| {
            let row = self.plane(plane);
            row[g0] + (row[g1] - row[g0]) * tg
        };
        let (p0, p1, tc) = self.planes(c);
        let a = along(p0);
        if p0 == p1 {
            a
        } else {
            a + (along(p1) - a) * tc
        }
    }

    /// The two stored planes a C angle lies between and how far from the first to the
    /// second (0 to 1), after mirroring the angle into the stored range.
    fn planes(&self, c: f32) -> (usize, usize, f32) {
        let n = self.c.len();
        if n <= 1 || self.symmetry == Symmetry::Axial {
            return (0, 0, 0.0);
        }
        let c = c.rem_euclid(360.0);
        let c = match self.symmetry {
            Symmetry::None | Symmetry::Axial => c,
            Symmetry::C0C180 => {
                if c > 180.0 {
                    360.0 - c
                } else {
                    c
                }
            }
            Symmetry::C90C270 => {
                if c < 90.0 {
                    180.0 - c
                } else if c > 270.0 {
                    540.0 - c
                } else {
                    c
                }
            }
            Symmetry::Both => {
                let half = if c > 180.0 { 360.0 - c } else { c };
                if half > 90.0 {
                    180.0 - half
                } else {
                    half
                }
            }
        };
        if let Some((a, b, t)) = bracket(&self.c, c) {
            return (a, b, t);
        }
        if self.symmetry == Symmetry::None {
            // Between the last plane and the first one a full turn later.
            let (first, last) = (self.c[0], self.c[n - 1]);
            let gap = first + 360.0 - last;
            let from_last = if c >= last { c - last } else { c + 360.0 - last };
            return (n - 1, 0, if gap > 0.0 { (from_last / gap).clamp(0.0, 1.0) } else { 0.0 });
        }
        // A mirrored range the file does not fill to its end: the nearest plane.
        if c < self.c[0] {
            (0, 0, 0.0)
        } else {
            (n - 1, n - 1, 0.0)
        }
    }

    /// Luminous flux the luminaire sends out, lm: the intensities summed over every
    /// direction, exactly for the straight lines `intensity` draws between them.
    pub fn flux(&self) -> f32 {
        self.flux_between(0.0, 180.0)
    }

    /// Luminous flux sent into the gamma angles from `from` to `to`, degrees, lm.
    pub fn flux_between(&self, from: f32, to: f32) -> f32 {
        let weights = self.plane_weights();
        let mut sum = 0.0f64;
        for (i, w) in weights.iter().enumerate() {
            if *w > 0.0 {
                sum += w * zone(&self.gamma, self.plane(i), from, to);
            }
        }
        (sum * 2.0 * std::f64::consts::PI) as f32
    }

    /// The share of the full turn each stored plane stands for (they add up to 1).
    fn plane_weights(&self) -> Vec<f64> {
        let n = self.c.len();
        if n <= 1 || self.symmetry == Symmetry::Axial {
            let mut w = vec![0.0; n.max(1)];
            w[0] = 1.0;
            return w;
        }
        let c: Vec<f64> = self.c.iter().map(|v| *v as f64).collect();
        let mut w = vec![0.0f64; n];
        for i in 0..n - 1 {
            let half = (c[i + 1] - c[i]) / 2.0;
            w[i] += half;
            w[i + 1] += half;
        }
        let mut span = c[n - 1] - c[0];
        if self.symmetry == Symmetry::None {
            let half = (c[0] + 360.0 - c[n - 1]) / 2.0;
            w[n - 1] += half;
            w[0] += half;
            span = 360.0;
        }
        if span > 0.0 {
            w.iter_mut().for_each(|v| *v /= span);
        }
        w
    }

    /// The largest intensity, cd.
    pub fn max_intensity(&self) -> f32 {
        self.cd.iter().copied().fold(0.0, f32::max)
    }

    /// Checks the table and puts it in order: ascending angles, a value for every
    /// direction, nothing negative or not a number.
    fn checked(self) -> Result<Photometry, String> {
        if self.c.is_empty() || self.gamma.is_empty() {
            return Err("the light distribution has no angles".into());
        }
        if self.cd.len() != self.c.len() * self.gamma.len() {
            return Err("the light distribution has not one intensity per direction".into());
        }
        let ascending = |v: &[f32]| v.windows(2).all(|w| w[0] < w[1]);
        if !ascending(&self.c) || !ascending(&self.gamma) {
            return Err("the angles of the light distribution are not ascending".into());
        }
        if self.cd.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Err("the light distribution has an intensity that is no number or negative".into());
        }
        if self.max_intensity() <= 0.0 {
            return Err("the light distribution is dark in every direction".into());
        }
        Ok(self)
    }
}

/// The two neighbours of `x` in the ascending `list` and how far from the first to the
/// second (0 to 1); `None` outside the list.
fn bracket(list: &[f32], x: f32) -> Option<(usize, usize, f32)> {
    let n = list.len();
    if n == 0 || !(list[0]..=list[n - 1]).contains(&x) {
        return None;
    }
    let hi = list.partition_point(|v| *v < x).min(n - 1);
    if hi == 0 || list[hi] == x {
        return Some((hi, hi, 0.0));
    }
    let lo = hi - 1;
    Some((lo, hi, (x - list[lo]) / (list[hi] - list[lo])))
}

/// The intensities of one plane times the sine of gamma, summed from `from` to `to`
/// degrees: per radian of C it is the flux of that plane.
fn zone(gamma: &[f32], row: &[f32], from: f32, to: f32) -> f64 {
    let mut sum = 0.0f64;
    for i in 0..gamma.len().saturating_sub(1) {
        let (g0, g1) = (gamma[i] as f64, gamma[i + 1] as f64);
        let (a, b) = (g0.max(from as f64), g1.min(to as f64));
        if b <= a {
            continue;
        }
        // The intensity is a straight line between the two angles: I = k + m * g.
        let m = (row[i + 1] as f64 - row[i] as f64) / (g1 - g0).to_radians();
        let k = row[i] as f64 - m * g0.to_radians();
        let part = |g: f64| -(k + m * g) * g.cos() + m * g.sin();
        sum += part(b.to_radians()) - part(a.to_radians());
    }
    sum
}

/// Reads a light distribution by file name extension (`.ldt` or `.ies`). The files of
/// manufacturers are seldom UTF-8: other bytes are read as Latin-1.
pub fn parse_photometry(name: &str, bytes: &[u8]) -> Result<Photometry, String> {
    let text = match std::str::from_utf8(bytes) {
        Ok(t) => t.trim_start_matches('\u{feff}').to_string(),
        Err(_) => bytes.iter().map(|b| *b as char).collect(),
    };
    let lower = name.to_lowercase();
    if lower.ends_with(".ldt") {
        parse_ldt(&text)
    } else if lower.ends_with(".ies") {
        parse_ies(&text)
    } else {
        Err("unsupported light distribution format (use LDT or IES)".into())
    }
}

/// A number of a file, with a decimal comma or point; empty is 0.
fn number(text: &str) -> Option<f32> {
    let t = text.trim();
    if t.is_empty() {
        return Some(0.0);
    }
    t.replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite())
}

// ----------------------------------------------------------------- EULUMDAT

/// Reads an EULUMDAT file (`.ldt`): one value per line, intensities in candela per
/// 1000 lumens of the lamps.
pub fn parse_ldt(text: &str) -> Result<Photometry, String> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let line = |i: usize| lines.get(i).copied().ok_or_else(|| format!("the file ends at line {}", lines.len()));
    let num = |i: usize| line(i).and_then(|t| number(t).ok_or_else(|| format!("line {}: no number: {t}", i + 1)));
    let count = |i: usize| num(i).map(|v| v.max(0.0) as usize);

    let isym = count(2)?;
    let (mc, ng) = (count(3)?, count(5)?);
    if isym > 4 {
        return Err(format!("line 3: unknown symmetry {isym}"));
    }
    if mc == 0 || ng == 0 {
        return Err("the file has no C planes or no gamma angles".into());
    }
    if (isym == 2 && mc % 2 != 0) || (matches!(isym, 3 | 4) && mc % 4 != 0) {
        return Err(format!("{mc} C planes do not fit the symmetry {isym}"));
    }
    let name = line(8)?.to_string();
    let (length, width) = (num(15)?, num(16)?);
    let heights = [num(17)?, num(18)?, num(19)?, num(20)?];
    let factor = num(23)?;
    let factor = if factor > 0.0 { factor } else { 1.0 };
    let sets = count(25)?.max(1);

    // The lamp sets: six values each. The format does not say whether a file with
    // several sets lists them set by set or value by value; the numbers tell.
    let base = 26;
    let set_by_set = (0..sets).all(|s| [0, 2, 5].iter().all(|k| lines.get(base + s * 6 + k).is_some_and(|t| number(t).is_some())));
    let at = |field: usize| if set_by_set { base + field } else { base + field * sets };
    let lamps = num(at(0))?;
    let flux = num(at(2))?;
    if flux <= 0.0 {
        return Err("the file gives no luminous flux of the lamps".into());
    }

    let angles = base + sets * 6 + 10; // after the ten direct ratios
    let c_all: Vec<f32> = (0..mc).map(|i| num(angles + i)).collect::<Result<_, _>>()?;
    let gamma: Vec<f32> = (0..ng).map(|i| num(angles + mc + i)).collect::<Result<_, _>>()?;
    // The planes the file holds intensities for, in its order, with the angle each is
    // kept at. With the symmetry at C90-C270 the file runs from C270 over C0 to C90;
    // mirrored, that is the range 90° to 270°.
    let (symmetry, stored): (Symmetry, Vec<f32>) = match isym {
        0 => (Symmetry::None, c_all.clone()),
        1 => (Symmetry::Axial, vec![0.0]),
        2 => (Symmetry::C0C180, c_all[..=mc / 2].to_vec()),
        3 => (Symmetry::C90C270, (0..=mc / 2).map(|k| (180.0 - c_all[(3 * mc / 4 + k) % mc]).rem_euclid(360.0)).collect()),
        _ => (Symmetry::Both, c_all[..=mc / 4].to_vec()),
    };
    let values = angles + mc + ng;
    let scale = flux / 1000.0 * factor;
    let mut planes: Vec<(f32, Vec<f32>)> = Vec::with_capacity(stored.len());
    for (p, angle) in stored.iter().enumerate() {
        let row: Vec<f32> = (0..ng).map(|g| num(values + p * ng + g).map(|v| v * scale)).collect::<Result<_, _>>()?;
        planes.push((*angle, row));
    }
    planes.sort_by(|a, b| a.0.total_cmp(&b.0));

    let round = width <= 0.0;
    Photometry {
        name,
        symmetry,
        c: planes.iter().map(|p| p.0).collect(),
        gamma,
        cd: planes.into_iter().flat_map(|p| p.1).collect(),
        lamp_flux: flux,
        absolute: lamps < 0.0,
        lamps: lamps.abs().max(1.0) as u32,
        lamp: line(at(1))?.to_string(),
        colour: line(at(3))?.to_string(),
        colour_rendering: line(at(4))?.to_string(),
        power: num(at(5))?.max(0.0),
        luminous: LuminousArea { c0: if round { length } else { width }, c90: length, heights, round },
    }
    .checked()
}

// ---------------------------------------------------------------- IES LM-63

/// Reads an IESNA LM-63 file (`.ies`) of any edition from 1986 to 2019 with type C
/// photometry: keyword lines, `TILT=`, then numbers in free format, intensities in
/// candela.
pub fn parse_ies(text: &str) -> Result<Photometry, String> {
    let mut name = String::new();
    let mut lamp = String::new();
    let mut header = "";
    let mut rest: Option<(&str, std::str::Lines)> = None;
    let mut lines = text.lines();
    while let Some(raw) = lines.next() {
        let line = raw.trim();
        if header.is_empty() && !line.is_empty() {
            header = line;
        }
        if let Some(tilt) = line.strip_prefix("TILT=") {
            rest = Some((tilt.trim(), lines));
            break;
        }
        let keyword = |key: &str| line.strip_prefix(key).map(|v| v.trim().to_string());
        if let Some(v) = keyword("[LUMINAIRE]").or_else(|| keyword("[LUMCAT]").filter(|_| name.is_empty())) {
            name = v;
        } else if let Some(v) = keyword("[LAMP]") {
            lamp = v;
        }
    }
    let Some((tilt, lines)) = rest else { return Err("the file has no TILT line".into()) };
    let body: Vec<&str> = lines.collect();
    let mut tokens = body.iter().copied().flat_map(|l| l.split(|c: char| c.is_whitespace() || c == ',')).filter(|t| !t.is_empty());
    let mut read = 0usize;
    let mut next = |what: &str| -> Result<f32, String> {
        read += 1;
        let t = tokens.next().ok_or_else(|| format!("the file ends before the {what} (value {read})"))?;
        t.parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("no number for the {what}: {t}"))
    };

    if tilt == "INCLUDE" {
        // How the lamp output changes with the tilt of the luminaire: not used.
        next("lamp geometry")?;
        let pairs = next("number of tilt angles")?.max(0.0) as usize;
        for _ in 0..pairs * 2 {
            next("tilt table")?;
        }
    }
    let lamps = next("number of lamps")?;
    let lumens = next("lumens per lamp")?;
    let multiplier = next("candela multiplier")?;
    let nv = next("number of vertical angles")?.max(0.0) as usize;
    let nh = next("number of horizontal angles")?.max(0.0) as usize;
    let kind = next("photometric type")?;
    let unit = if next("units type")? == 1.0 { 304.8 } else { 1000.0 };
    let (width, length, height) = (next("width")?, next("length")?, next("height")?);
    let ballast = next("ballast factor")?;
    // Up to 1995 a second factor of lamp and ballast; later editions use the place
    // for something that is no factor.
    let second = next("ballast-lamp factor")?;
    let power = next("input watts")?;
    if kind != 1.0 {
        return Err("only type C photometry is supported".into());
    }
    if nv == 0 || nh == 0 {
        return Err("the file has no vertical or no horizontal angles".into());
    }
    let old = !header.contains("LM-63-2002") && !header.contains("LM-63-2019");
    let positive = |v: f32| if v > 0.0 { v } else { 1.0 };
    let scale = positive(multiplier) * positive(ballast) * if old { positive(second) } else { 1.0 };

    let gamma: Vec<f32> = (0..nv).map(|_| next("vertical angles")).collect::<Result<_, _>>()?;
    let mut c: Vec<f32> = (0..nh).map(|_| next("horizontal angles")).collect::<Result<_, _>>()?;
    let mut cd: Vec<f32> = (0..nv * nh).map(|_| next("intensities").map(|v| v * scale)).collect::<Result<_, _>>()?;

    let (first, last) = (c[0], c[nh - 1]);
    let symmetry = if nh == 1 {
        c[0] = 0.0;
        Symmetry::Axial
    } else if first == 90.0 && last == 270.0 {
        Symmetry::C90C270
    } else if first != 0.0 {
        return Err(format!("the horizontal angles start at {first}, not at 0 or 90"));
    } else if last == 90.0 {
        Symmetry::Both
    } else if last == 180.0 {
        Symmetry::C0C180
    } else if last > 180.0 && last <= 360.0 {
        if last == 360.0 {
            // The plane of 360° repeats that of 0°.
            c.pop();
            cd.truncate(nv * (nh - 1));
        }
        Symmetry::None
    } else {
        return Err(format!("the horizontal angles end at {last}, not at 0, 90, 180 or 360"));
    };

    let absolute = lumens < 0.0;
    let count = lamps.max(1.0);
    let mut p = Photometry {
        name,
        symmetry,
        c,
        gamma,
        cd,
        lamp_flux: if absolute { 0.0 } else { lumens * count },
        absolute,
        lamps: count as u32,
        lamp,
        power: power.max(0.0),
        // The length lies in the plane of 0°; a negative size is that of a round opening.
        luminous: LuminousArea { c0: length.abs() * unit, c90: width.abs() * unit, heights: [height.abs() * unit; 4], round: width < 0.0 || length < 0.0 },
        ..Photometry::default()
    }
    .checked()?;
    if absolute {
        p.lamp_flux = p.flux();
    }
    Ok(p)
}

#[cfg(test)]
mod tests;
