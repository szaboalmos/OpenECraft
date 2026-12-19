//! The circuit of a project: its nets as nodes, the paths through its symbols as
//! branches, its devices with what moves them. Built once from the project and its
//! netlist; a [`super::Run`] holds the states.

use super::devices::{Drive, Follow, Path};
use super::leads::{self, Lead};
use super::pressure::Plan;
use super::models::{self, Model};
use super::phasor::Phasor;
use super::plc::{self, Point};
use super::ratings::{self, Assumed, Assumption};
use super::motion::Motion;
use super::trip::Guard;
use super::st::Type;
use super::Uf;
use crate::electrical::net_kind;
use crate::model::potentials::PotentialKind;
use crate::model::{Project, SymbolInst};
use crate::netlist::Netlist;
use crate::parts::FnKind;
use crate::properties::{stored, Object};
use crate::sizing::parse_voltage;
use crate::symbols;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// A point of the circuit with one voltage: a net, or a point inside a device (the
/// star point of a motor).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub name: String,
    /// The name is one of a potential.
    pub named: bool,
    /// Index into the nets of the netlist.
    pub net: Option<usize>,
    /// The voltage is given: earth, a potential fed from outside, the reference of a
    /// circuit without connection to earth.
    pub fixed: Option<Phasor>,
    /// The given voltage is an alternating one.
    pub ac: bool,
    /// Resistance behind the given voltage, Ω: what limits the short-circuit current
    /// of a supply; 0: none.
    pub r: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Closed while its function is actuated (`closes`) or while it is not.
    Pole { closes: bool },
    /// Always conducting: thermal element, meter, converter in its main circuit.
    Link,
    /// Impedance in Ω and the voltage it is made for.
    Load { z: Phasor, rated: f64 },
    /// Voltage from `b` to `a` behind the resistance `r`.
    Source { e: Phasor, r: f64, ac: bool },
    /// Input of a power supply: takes what its output delivers.
    Input { rated: f64 },
    /// Conducts a direct current from `a` to `b` only.
    Diode,
    /// Output of the PLC: a source from `b` to `a` while the run has it on.
    Output { point: usize },
}

/// A path between two nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub element: usize,
    pub a: usize,
    pub b: usize,
    /// Connection points of the symbol at `a` and `b` (none at an inner point).
    pub pins: (usize, Option<usize>),
    pub kind: Kind,
}

/// A placed symbol that takes part in the simulation.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub page: usize,
    /// Id of the symbol.
    pub id: u64,
    pub tag: String,
    pub kind: FnKind,
    pub device: usize,
    /// What its function says moves the device.
    pub drive: Drive,
    pub follow: Follow,
    pub branches: Range<usize>,
}

/// A device: the functions with the same tag, moved together.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub tag: String,
    pub drive: Drive,
    /// Stays where it was put; a push button returns when it is let go.
    pub latching: bool,
    pub elements: Vec<usize>,
    /// Time setting of its delayed contacts, s.
    pub delay: f64,
    /// Time from the coil voltage to the contacts, s.
    pub pickup: f64,
    pub dropout: f64,
    /// Time its contacts bounce for when they close, s; 0: they do not.
    pub bounce: f64,
}

/// A power supply: its output is there while its input is.
#[derive(Clone, Debug, PartialEq)]
pub struct Converter {
    pub element: usize,
    /// Branches of the input and the output.
    pub input: usize,
    pub output: usize,
    pub efficiency: f64,
}

/// A motor: while it comes to its speed it takes its starting current.
#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    pub element: usize,
    /// Starting current as a multiple of the rated one.
    pub ratio: f64,
    /// Seconds to its speed at its rated voltage.
    pub runup: f64,
    /// Angle between voltage and current at rest, degrees.
    pub angle: f64,
}

/// Starting current of a motor without data, as a multiple of its rated one
/// (IEC 60909-0, 3.8.2), and the time it takes to its speed, s.
pub const STARTING: f64 = 5.0;
pub const RUN_UP: f64 = 0.5;
/// Power factor of an alternating current motor at rest.
const COS_AT_REST: f64 = 0.4;

/// A transformer between two pairs of nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct Transformer {
    pub element: usize,
    pub primary: (usize, usize),
    pub secondary: (usize, usize),
    /// Secondary to primary voltage.
    pub ratio: f64,
    /// Resistance of the windings seen from the secondary, Ω.
    pub r: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Circuit {
    /// Node 0 is earth, node `i + 1` net `i` of the netlist.
    pub nodes: Vec<Node>,
    pub branches: Vec<Branch>,
    pub elements: Vec<Element>,
    pub devices: Vec<Device>,
    pub converters: Vec<Converter>,
    pub transformers: Vec<Transformer>,
    pub machines: Vec<Machine>,
    /// Values without data in the project.
    pub assumptions: Vec<Assumption>,
    /// The protective devices that trip: those with data.
    pub guards: Vec<Guard>,
    /// The inputs and outputs of the PLC.
    pub points: Vec<Point>,
    /// The program of the PLC and its cycle time in s (0: the usual one).
    pub program: String,
    pub cycle: f64,
    /// What the circuit moves.
    pub motions: Vec<Motion>,
    /// The fluid power plans.
    pub fluid: Plan,
    /// The cores of the cables with a resistance.
    pub leads: Vec<Lead>,
    wire_node: HashMap<u64, usize>,
    wire_lead: HashMap<u64, usize>,
    by_tag: HashMap<String, usize>,
    by_symbol: HashMap<u64, usize>,
}

/// Earth.
pub const EARTH: usize = 0;

/// Resistance behind a direct voltage fed from outside, Ω.
pub const DC_SUPPLY: f64 = 0.05;

/// Conductance of a closed contact, S: a milliohm.
pub(super) const CLOSED: f64 = 1000.0;

impl Circuit {
    /// The circuit of the schematic pages; `nl` is the netlist with the terminals
    /// bridged.
    pub fn build(prj: &Project, nl: &Netlist) -> Circuit {
        Circuit::build_with(prj, nl, &models::builtin())
    }

    /// Like [`Circuit::build`], with the device models of a host: the built-in ones
    /// and those of its plugins.
    pub fn build_with(prj: &Project, nl: &Netlist, models: &[Model]) -> Circuit {
        let mut b = Builder { prj, nl, models, c: Circuit::default(), pins: HashMap::new(), notes: Vec::new(), loads: Vec::new() };
        b.nodes();
        for (pi, page) in prj.pages.iter().enumerate().filter(|(_, p)| prj.analysed(p)) {
            for s in &page.symbols {
                b.symbol(pi, s);
            }
        }
        b.devices();
        b.guards();
        b.potentials();
        b.references();
        b.plc();
        b.rate();
        let (plan, assumed) = super::pressure::build(prj, nl, &b.c);
        b.c.fluid = plan;
        b.c.assumptions.extend(assumed);
        b.c.motions = super::motion::build(prj, nl, &b.c);
        b.c.fluid.link(&b.c.motions);
        b.c
    }

    /// The motion with this name, otherwise the only one whose name ends with it.
    pub fn motion(&self, name: &str) -> Option<usize> {
        if let Some(m) = self.motions.iter().position(|m| m.name == name) {
            return Some(m);
        }
        let mut found = self.motions.iter().enumerate().filter(|(_, m)| !name.is_empty() && m.name.ends_with(name)).map(|(i, _)| i);
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }

    pub fn device(&self, tag: &str) -> Option<usize> {
        self.by_tag.get(tag).copied()
    }

    /// The device with this tag, otherwise the only one whose tag ends with it
    /// (`-K1` for `=A1+S1-K1`).
    pub fn find_device(&self, name: &str) -> Option<usize> {
        if let Some(d) = self.device(name) {
            return Some(d);
        }
        let mut found = self.devices.iter().enumerate().filter(|(_, d)| !name.is_empty() && d.tag.ends_with(name)).map(|(i, _)| i);
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }

    /// The motor an element is.
    pub fn machine(&self, element: usize) -> Option<usize> {
        self.machines.iter().position(|m| m.element == element)
    }

    /// The element of a placed symbol.
    pub fn element(&self, symbol: u64) -> Option<usize> {
        self.by_symbol.get(&symbol).copied()
    }

    /// The node of a net of the netlist: of a net with cable cores, the one of the
    /// side that feeds it.
    pub fn net_node(&self, net: usize) -> usize {
        net + 1
    }

    /// The node of a wire of a net: behind a cable core, the one at its far end.
    pub fn wire_node(&self, wire: u64, net: usize) -> usize {
        self.wire_node.get(&wire).copied().unwrap_or(net + 1)
    }

    /// The cable core a wire is.
    pub fn wire_lead(&self, wire: u64) -> Option<usize> {
        self.wire_lead.get(&wire).copied()
    }
}

/// What the builder remembers of an element until its device is known.
struct Note {
    drive: Drive,
    latching: bool,
    trip: bool,
    /// Timer coil: on-delay (`true`) or off-delay.
    timer: Option<bool>,
    contact: bool,
    /// Power and voltage its model gives for a device without data.
    power: Option<f64>,
    voltage: Option<f64>,
}

/// How the loads of an element share its power.
enum Loads {
    Single,
    Star,
    Windings,
}

struct Builder<'a> {
    prj: &'a Project,
    nl: &'a Netlist,
    models: &'a [Model],
    c: Circuit,
    pins: HashMap<(u64, usize), usize>,
    notes: Vec<Note>,
    loads: Vec<(usize, Loads)>,
}

/// The connection point of the signal of a PLC point.
fn signal_pin(def: &symbols::SymbolDef, p: &crate::plc::Point) -> Option<usize> {
    if let Some(i) = p.channel_index {
        let c = def.plc_channels.get(i)?;
        return c.signal_pin.or_else(|| c.pins.first().copied());
    }
    let terminal = def.plc_channel.as_ref().and_then(|c| c.signal_terminal());
    Some(terminal.and_then(|t| def.pins.iter().position(|pin| pin.label == t)).unwrap_or(0))
}

/// Voltage of a potential fed from outside and whether it alternates.
fn potential(prj: &Project, name: &str, kind: PotentialKind) -> Option<(Phasor, bool)> {
    let text = prj.potential(name).map(|d| d.voltage.as_str()).unwrap_or("");
    let given = parse_voltage(text).map(f64::from);
    match kind {
        PotentialKind::Pe | PotentialKind::N | PotentialKind::DcMinus => Some((Phasor::ZERO, false)),
        PotentialKind::DcPlus => Some((Phasor::real(given.unwrap_or(24.0)), false)),
        PotentialKind::L if text.contains("DC") => Some((Phasor::real(given.unwrap_or(24.0)), false)),
        PotentialKind::L => {
            let u = given.unwrap_or(f64::from(prj.electrical.supply.voltage));
            // Above 250 V the voltage is the one between two phases.
            let u = if u > 250.0 { u / 3f64.sqrt() } else { u };
            let angle = match name.trim_end_matches('\'').chars().last() {
                Some('2') => -120.0,
                Some('3') => 120.0,
                _ => 0.0,
            };
            Some((Phasor::polar(u, angle), true))
        }
        PotentialKind::Signal | PotentialKind::Other => None,
    }
}

impl Builder<'_> {
    fn nodes(&mut self) {
        self.c.nodes.push(Node { name: "PE".into(), fixed: Some(Phasor::ZERO), ..Default::default() });
        for (i, net) in self.nl.nets.iter().enumerate() {
            self.c.nodes.push(Node { name: net.name.clone(), named: net.named && !net.fluid, net: Some(i), ..Default::default() });
        }
        let split = leads::split(self.prj, self.nl, &mut self.c.nodes);
        (self.c.leads, self.c.wire_node, self.c.wire_lead, self.pins) = (split.leads, split.wire_node, split.wire_lead, split.pins);
    }

    fn inner(&mut self) -> usize {
        self.c.nodes.push(Node::default());
        self.c.nodes.len() - 1
    }

    /// The node of a connection point: its net (behind a cable core, the node there),
    /// or a node of its own when nothing is connected to it.
    fn node(&mut self, s: &SymbolInst, pin: usize) -> usize {
        if let Some(&n) = self.pins.get(&(s.id, pin)) {
            return n;
        }
        if let Some(&net) = self.nl.pin_net.get(&(s.id, pin)) {
            return net + 1;
        }
        let n = self.inner();
        self.pins.insert((s.id, pin), n);
        n
    }

    fn device_of(&mut self, s: &SymbolInst, element: usize) -> usize {
        if !s.tag.is_empty() {
            if let Some(&d) = self.c.by_tag.get(&s.tag) {
                self.c.devices[d].elements.push(element);
                return d;
            }
            self.c.by_tag.insert(s.tag.clone(), self.c.devices.len());
        }
        self.c.devices.push(Device { tag: s.tag.clone(), drive: Drive::None, latching: false, elements: vec![element], delay: 0.0, pickup: 0.0, dropout: 0.0, bounce: 0.0 });
        self.c.devices.len() - 1
    }

    fn symbol(&mut self, page: usize, s: &SymbolInst) {
        let Some(def) = self.prj.symbol(&s.sym) else { return };
        let Some(shape) = models::shape(self.models, self.prj, s, &def) else { return };
        let element = self.c.elements.len();
        let device = self.device_of(s, element);
        let start = self.c.branches.len();
        let mut loads = 0;
        for path in &shape.paths {
            loads += usize::from(matches!(path, Path::Load { .. } | Path::Led { .. }));
            self.path(element, s, path, shape.voltage);
        }
        if shape.paths.iter().any(|p| matches!(p, Path::Star(_))) {
            self.loads.push((element, Loads::Star));
        } else if loads > 0 {
            self.loads.push((element, if loads == 3 { Loads::Windings } else { Loads::Single }));
        }
        // By the symbol or by the function definition (a copy of the symbol in the project).
        let key = symbols::iec_equivalent(&s.sym).unwrap_or(&s.sym);
        let function = crate::functions::of_symbol(self.prj, s).map_or("", |d| d.key.as_str());
        let timer = match (key, function) {
            ("coil_on" | "nfpa_tr_coil", _) | (_, "fn.timer_on") => Some(true),
            ("coil_off", _) | (_, "fn.timer_off") => Some(false),
            _ => None,
        };
        let contact = matches!(shape.kind, FnKind::No | FnKind::Nc | FnKind::Changeover) && shape.drive == Drive::None;
        self.notes.push(Note { drive: shape.drive, latching: shape.latching, trip: shape.trip, timer, contact, power: shape.power, voltage: shape.voltage });
        self.c.by_symbol.insert(s.id, element);
        self.c.elements.push(Element { page, id: s.id, tag: s.tag.clone(), kind: shape.kind, device, drive: shape.drive, follow: shape.follow, branches: start..self.c.branches.len() });
    }

    fn branch(&mut self, element: usize, a: usize, b: usize, pins: (usize, Option<usize>), kind: Kind) -> usize {
        self.c.branches.push(Branch { element, a, b, pins, kind });
        self.c.branches.len() - 1
    }

    /// `given` is the voltage the model gives a source without data.
    fn path(&mut self, element: usize, s: &SymbolInst, path: &Path, given: Option<f64>) {
        let unrated = Kind::Load { z: Phasor::real(1.0), rated: 0.0 };
        match path {
            Path::Pole { a, b, closes } => {
                let (na, nb) = (self.node(s, *a), self.node(s, *b));
                self.branch(element, na, nb, (*a, Some(*b)), Kind::Pole { closes: *closes });
            }
            Path::Link { a, b } => {
                let (na, nb) = (self.node(s, *a), self.node(s, *b));
                self.branch(element, na, nb, (*a, Some(*b)), Kind::Link);
            }
            Path::Load { a, b } => {
                let (na, nb) = (self.node(s, *a), self.node(s, *b));
                self.branch(element, na, nb, (*a, Some(*b)), unrated);
            }
            Path::Star(pins) => {
                let star = self.inner();
                for &pin in pins {
                    let n = self.node(s, pin);
                    self.branch(element, n, star, (pin, None), unrated);
                }
            }
            Path::Source { plus, minus } => {
                let (na, nb) = (self.node(s, *plus), self.node(s, *minus));
                let u = ratings::source_voltage(self.prj, &s.tag, FnKind::Battery).or(given).unwrap_or_else(|| self.assume(&s.tag, Assumed::Voltage, 24.0));
                self.branch(element, na, nb, (*plus, Some(*minus)), Kind::Source { e: Phasor::real(u), r: 0.05, ac: false });
            }
            Path::Converter { input, output } => self.converter(element, s, *input, *output),
            Path::Diode { anode, cathode } => {
                let (na, nb) = (self.node(s, *anode), self.node(s, *cathode));
                self.branch(element, na, nb, (*anode, Some(*cathode)), Kind::Diode);
            }
            Path::Led { anode, cathode } => {
                let (na, inner, nb) = (self.node(s, *anode), self.inner(), self.node(s, *cathode));
                self.branch(element, na, inner, (*anode, None), Kind::Diode);
                self.branch(element, inner, nb, (*cathode, None), unrated);
            }
            Path::Transformer { primary, secondary } => {
                let primary = (self.node(s, primary.0), self.node(s, primary.1));
                let secondary = (self.node(s, secondary.0), self.node(s, secondary.1));
                self.c.transformers.push(Transformer { element, primary, secondary, ratio: 1.0, r: 1.0 });
            }
        }
    }

    fn converter(&mut self, element: usize, s: &SymbolInst, input: (usize, usize), output: (usize, usize)) {
        let data = ratings::converter(self.prj, &s.tag);
        let u = data.output.unwrap_or_else(|| self.assume(&s.tag, Assumed::Voltage, 24.0));
        // The output falls by one percent at the rated current.
        let r = data.current.filter(|i| *i > 0.0).map(|i| 0.01 * u / i).unwrap_or(0.05);
        let (ia, ib) = (self.node(s, input.0), self.node(s, input.1));
        let (oa, ob) = (self.node(s, output.0), self.node(s, output.1));
        let input = self.branch(element, ia, ib, (input.0, Some(input.1)), Kind::Input { rated: data.input.unwrap_or(0.0) });
        let output = self.branch(element, oa, ob, (output.0, Some(output.1)), Kind::Source { e: Phasor::real(u), r, ac: false });
        self.c.converters.push(Converter { element, input, output, efficiency: data.efficiency });
    }

    /// The inputs and outputs of the PLC: an input is a small load from its
    /// connection point to earth, an output a source the run switches. They come
    /// after the references: a circuit does not get its reference through the PLC.
    fn plc(&mut self) {
        let (prj, rated) = (self.prj, self.control_voltage());
        let mut by_symbol: Vec<(u64, Vec<(String, crate::plc::Point)>)> = Vec::new();
        for (name, p) in crate::plc::tags(prj, self.nl) {
            match by_symbol.iter_mut().find(|(id, _)| *id == p.id) {
                Some((_, list)) => list.push((name, p)),
                None => by_symbol.push((p.id, vec![(name, p)])),
            }
        }
        for (id, list) in by_symbol {
            let page = list[0].1.page;
            let Some(s) = prj.pages.get(page).and_then(|pg| pg.symbols.get(list[0].1.sym)) else { continue };
            let Some(def) = prj.symbol(&s.sym).filter(|_| !self.c.by_symbol.contains_key(&id)) else { continue };
            let element = self.c.elements.len();
            let device = self.device_of(s, element);
            let start = self.c.branches.len();
            let mut kind = FnKind::PlcInput;
            for (name, p) in list {
                let Some(pin) = signal_pin(&def, &p).filter(|pin| *pin < def.pins.len()) else { continue };
                let node = self.node(s, pin);
                let ty = plc::type_of(p.analog_type.as_deref());
                let point = self.c.points.len();
                let (path, volts) = match (p.input, ty == Type::Bool) {
                    (true, true) => (Kind::Load { z: Phasor::real(rated * rated / plc::INPUT_POWER), rated }, rated),
                    (true, false) => (Kind::Load { z: Phasor::real(plc::ANALOG_INPUT), rated: plc::VOLTS_FULL }, plc::VOLTS_FULL),
                    (false, true) => (Kind::Output { point }, rated),
                    (false, false) => (Kind::Output { point }, plc::VOLTS_FULL),
                };
                kind = match (p.input, ty == Type::Bool) {
                    (true, true) => FnKind::PlcInput,
                    (true, false) => FnKind::PlcAnalogInput,
                    (false, true) => FnKind::PlcOutput,
                    (false, false) => FnKind::PlcAnalogOutput,
                };
                let branch = self.branch(element, node, EARTH, (pin, None), path);
                self.c.points.push(Point { name, address: p.address, card: p.card, input: p.input, ty, symbol: id, pin, node, branch, rated: volts });
            }
            self.notes.push(Note { drive: Drive::None, latching: false, trip: false, timer: None, contact: false, power: None, voltage: None });
            self.c.by_symbol.insert(id, element);
            self.c.elements.push(Element { page, id, tag: s.tag.clone(), kind, device, drive: Drive::None, follow: Follow::Direct, branches: start..self.c.branches.len() });
        }
        self.c.program = prj.simulation.program.clone();
        self.c.cycle = f64::from(prj.simulation.cycle_ms) / 1000.0;
    }

    fn assume(&mut self, tag: &str, what: Assumed, value: f64) -> f64 {
        if !self.c.assumptions.iter().any(|a| a.device == tag && a.what == what) {
            self.c.assumptions.push(Assumption { device: tag.into(), what, value });
        }
        value
    }

    /// What moves each device, from its functions: a coil before a protective device
    /// before a switch.
    fn devices(&mut self) {
        for d in 0..self.c.devices.len() {
            let elements = self.c.devices[d].elements.clone();
            let drive = elements.iter().map(|&e| self.notes[e].drive).max().unwrap_or(Drive::None);
            let timer = elements.iter().find_map(|&e| self.notes[e].timer).or_else(|| ratings::time_function(self.prj, &self.c.devices[d].tag));
            let mut delayed = false;
            for &e in &elements {
                let follow = &mut self.c.elements[e].follow;
                if drive == Drive::Protection && self.notes[e].trip {
                    *follow = Follow::Inverse;
                }
                if let (Some(on), true, Follow::Direct) = (timer, self.notes[e].contact, *follow) {
                    *follow = if on { Follow::OnDelay } else { Follow::OffDelay };
                }
                delayed |= matches!(*follow, Follow::OnDelay | Follow::OffDelay);
            }
            let tag = self.c.devices[d].tag.clone();
            let (pickup, dropout, setting) = ratings::times(self.prj, &tag);
            let delay = match setting {
                Some(t) => t,
                None if delayed => self.assume(&tag, Assumed::Time, 3.0),
                None => 0.0,
            };
            let latching = drive != Drive::Hand || elements.iter().any(|&e| self.notes[e].drive == Drive::Hand && self.notes[e].latching);
            let bounce = if self.prj.simulation.bounce { ratings::bounce(self.prj, &tag, drive) } else { 0.0 };
            let dev = &mut self.c.devices[d];
            (dev.drive, dev.latching, dev.delay, dev.pickup, dev.dropout, dev.bounce) = (drive, latching, delay, pickup, dropout, bounce);
        }
    }

    /// The protective devices with a rated current: circuit breakers, fuses and
    /// motor protection switches with their characteristic, overload relays with the
    /// one of a motor protection.
    fn guards(&mut self) {
        for (device, d) in self.c.devices.iter().enumerate() {
            let protection = match d.drive {
                Drive::Protection => crate::protection::of_device(self.prj, &d.tag),
                Drive::Overload => crate::sizing::device_parts(self.prj, &d.tag).into_iter().find_map(|p| crate::protection::Protection::of_part(p, FnKind::MotorProtection)),
                _ => None,
            };
            if let Some(protection) = protection {
                self.c.guards.push(Guard { device, protection });
            }
        }
    }

    /// What limits the short-circuit current of a potential fed from outside, Ω: the
    /// mains by the short-circuit current at the supply point, a direct voltage like
    /// a power supply.
    fn supply_resistance(&self, v: Phasor, ac: bool) -> f64 {
        let ik = f64::from(self.prj.electrical.supply.ik_max) * 1000.0;
        match (v.abs() > 1e-6, ac) {
            (false, _) => 0.0,
            (true, true) if ik > 0.0 => v.abs() / ik,
            (true, true) => 0.0,
            (true, false) => DC_SUPPLY,
        }
    }

    /// Potentials are fed from outside unless a source of the project feeds them: a
    /// power supply, a transformer or a battery reached through contacts.
    fn potentials(&mut self) {
        let mut uf = Uf::new(self.c.nodes.len());
        for b in &self.c.branches {
            if matches!(b.kind, Kind::Pole { .. } | Kind::Link) {
                uf.union(b.a, b.b);
            }
        }
        for l in &self.c.leads {
            uf.union(l.a, l.b);
        }
        let mut fed = vec![false; self.c.nodes.len()];
        for b in &self.c.branches {
            if matches!(b.kind, Kind::Source { .. }) {
                fed[uf.find(b.a)] = true;
                fed[uf.find(b.b)] = true;
            }
        }
        for t in &self.c.transformers {
            fed[uf.find(t.secondary.0)] = true;
            fed[uf.find(t.secondary.1)] = true;
        }
        for (i, net) in self.nl.nets.iter().enumerate().filter(|(_, n)| n.named && !n.fluid) {
            let kind = net_kind(self.prj, &net.name);
            if kind != PotentialKind::Pe && fed[uf.find(i + 1)] {
                continue;
            }
            if let Some((v, ac)) = potential(self.prj, &net.name, kind) {
                let r = self.supply_resistance(v, ac);
                let node = &mut self.c.nodes[i + 1];
                (node.fixed, node.ac, node.r) = (Some(v), ac, r);
            }
        }
    }

    /// A circuit without connection to a given voltage gets its reference at the
    /// negative connection of its source, so that its voltages read against that.
    fn references(&mut self) {
        let mut uf = Uf::new(self.c.nodes.len());
        for b in &self.c.branches {
            uf.union(b.a, b.b);
        }
        for l in &self.c.leads {
            uf.union(l.a, l.b);
        }
        let mut grounded = vec![false; self.c.nodes.len()];
        for i in 0..self.c.nodes.len() {
            if self.c.nodes[i].fixed.is_some() {
                grounded[uf.find(i)] = true;
            }
        }
        let sources = self.c.branches.iter().filter(|b| matches!(b.kind, Kind::Source { .. })).map(|b| b.b);
        let minus: Vec<usize> = sources.chain(self.c.transformers.iter().map(|t| t.secondary.1)).collect();
        for m in minus {
            let root = uf.find(m);
            if !grounded[root] {
                self.c.nodes[m].fixed = Some(Phasor::ZERO);
                grounded[root] = true;
            }
        }
    }

    /// Voltage of the control circuits when nothing else tells it.
    fn control_voltage(&self) -> f64 {
        stored(self.prj, &Object::Project, "project.control_voltage").and_then(|v| v.trim().replace(',', ".").parse().ok()).filter(|v: &f64| *v > 0.0).unwrap_or(24.0)
    }

    /// The impedances of the loads, the ratio of the transformers and the input
    /// voltage of the power supplies, from the voltages the circuit is drawn for.
    fn rate(&mut self) {
        let mut design = Design::new(&self.c);
        for t in 0..self.c.transformers.len() {
            self.rate_transformer(t, &mut design);
        }
        for i in 0..self.c.branches.len() {
            let (a, b) = (self.c.branches[i].a, self.c.branches[i].b);
            if let Kind::Input { rated } = &mut self.c.branches[i].kind {
                if *rated <= 0.0 {
                    *rated = design.between(a, b).unwrap_or(230.0);
                }
            }
        }
        let fallback = self.control_voltage();
        for (element, loads) in std::mem::take(&mut self.loads) {
            self.rate_loads(element, &loads, &design, fallback);
        }
    }

    fn rate_transformer(&mut self, t: usize, design: &mut Design) {
        let tr = self.c.transformers[t].clone();
        let tag = self.c.elements.get(tr.element).map(|e| e.tag.clone()).unwrap_or_default();
        let data = ratings::transformer(self.prj, &tag);
        let drawn = design.between(tr.primary.0, tr.primary.1);
        let primary = data.primary.or(drawn).unwrap_or(400.0);
        let secondary = match data.secondary {
            Some(u) => u,
            None => self.assume(&tag, Assumed::Secondary, if primary > 300.0 { 230.0 } else { 24.0 }),
        };
        let out = secondary * drawn.unwrap_or(primary) / primary;
        design.set(tr.secondary.1, Phasor::ZERO);
        let base = design.nominal[tr.secondary.1].unwrap_or(Phasor::ZERO);
        design.set(tr.secondary.0, base + Phasor::real(out));
        let tr = &mut self.c.transformers[t];
        tr.ratio = secondary / primary;
        // Short-circuit voltage of three percent.
        tr.r = 0.03 * secondary * secondary / data.power.max(1.0);
    }

    fn rate_loads(&mut self, element: usize, loads: &Loads, design: &Design, fallback: f64) {
        let e = self.c.elements[element].clone();
        let ends: Vec<(usize, usize)> = e.branches.clone().map(|i| (self.c.branches[i].a, self.c.branches[i].b)).collect();
        let drawn = match loads {
            // Between two phases.
            Loads::Star => ends.first().zip(ends.get(1)).and_then(|(x, y)| design.between(x.0, y.0)),
            _ => ends.iter().filter_map(|&(a, b)| design.between(a, b)).fold(None, |m: Option<f64>, u| Some(m.map_or(u, |m| m.max(u)))),
        };
        let three_phase = !matches!(loads, Loads::Single);
        let mut rating = ratings::of_load(self.prj, &e.tag, e.kind, drawn.unwrap_or(fallback), three_phase);
        let note = &self.notes[element];
        if let (true, Some(power)) = (rating.assumed, note.power) {
            (rating.power, rating.cos, rating.assumed) = (power.max(1e-6), 1.0, false);
        }
        rating.voltage = rating.voltage.or(note.voltage);
        let machine = matches!(e.kind, FnKind::Motor1 | FnKind::Motor3);
        let u = match (rating.voltage, drawn) {
            (Some(u), None) => u,
            (Some(u), Some(_)) if !machine => u,
            (_, Some(u)) => u,
            (None, None) => self.assume(&e.tag, Assumed::Voltage, fallback),
        };
        if rating.assumed {
            self.assume(&e.tag, Assumed::Power, rating.power * rating.cos);
        }
        let angle = if machine { rating.cos.acos().to_degrees() } else { 0.0 };
        if machine || e.kind == FnKind::MotorDc {
            let (ratio, runup) = ratings::start(self.prj, &e.tag, e.kind);
            let ratio = ratio.unwrap_or_else(|| self.assume(&e.tag, Assumed::Starting, STARTING));
            let runup = runup.unwrap_or_else(|| self.assume(&e.tag, Assumed::RunUp, RUN_UP));
            let at_rest = if machine { angle.max(COS_AT_REST.acos().to_degrees()) } else { 0.0 };
            self.c.machines.push(Machine { element, ratio, runup, angle: at_rest });
        }
        let (factor, rated) = match loads {
            Loads::Single => (1.0, u),
            Loads::Star => (1.0, u / 3f64.sqrt()),
            Loads::Windings => (3.0, u),
        };
        let z = Phasor::polar(factor * u * u / rating.power, angle);
        for i in e.branches {
            if matches!(self.c.branches[i].kind, Kind::Load { .. }) {
                self.c.branches[i].kind = Kind::Load { z, rated };
            }
        }
    }
}

/// The voltages the circuit is drawn for: those of its sources, reached from a
/// connection point through the contacts as if all were closed.
struct Design {
    nominal: Vec<Option<Phasor>>,
    /// Neighbours through poles, links and cable cores.
    next: Vec<Vec<usize>>,
}

impl Design {
    fn new(c: &Circuit) -> Design {
        let mut d = Design { nominal: c.nodes.iter().map(|n| n.fixed).collect(), next: vec![Vec::new(); c.nodes.len()] };
        for l in &c.leads {
            d.next[l.a].push(l.b);
            d.next[l.b].push(l.a);
        }
        for b in &c.branches {
            match b.kind {
                Kind::Pole { .. } | Kind::Link | Kind::Diode => {
                    d.next[b.a].push(b.b);
                    d.next[b.b].push(b.a);
                }
                Kind::Source { e, .. } => {
                    d.set(b.b, Phasor::ZERO);
                    let base = d.nominal[b.b].unwrap_or(Phasor::ZERO);
                    d.set(b.a, base + e);
                }
                _ => {}
            }
        }
        d
    }

    fn set(&mut self, node: usize, v: Phasor) {
        self.nominal[node].get_or_insert(v);
    }

    /// The source voltages reached from a node.
    fn reach(&self, start: usize) -> Vec<Phasor> {
        let mut seen = HashSet::from([start]);
        let mut todo = vec![start];
        let mut found = Vec::new();
        while let Some(n) = todo.pop() {
            if let Some(v) = self.nominal[n] {
                found.push(v);
                continue;
            }
            for &m in &self.next[n] {
                if seen.insert(m) {
                    todo.push(m);
                }
            }
        }
        found
    }

    /// The largest voltage between the sources two nodes reach.
    fn between(&self, a: usize, b: usize) -> Option<f64> {
        let (ra, rb) = (self.reach(a), self.reach(b));
        let mut best: Option<f64> = None;
        for x in &ra {
            for y in &rb {
                let u = (*x - *y).abs();
                best = Some(best.map_or(u, |m| m.max(u)));
            }
        }
        best.filter(|u| *u > 1e-6)
    }
}
