//! Surfaces that `cadmpeg` decodes but `monstertruck` cannot convert.
//!
//! `cadmpeg` keeps a swept surface of STEP (`SURFACE_OF_LINEAR_EXTRUSION`,
//! `SURFACE_OF_REVOLUTION`) as an unclassified surface with the construction beside
//! it, which `monstertruck` refuses: one such face failed the whole file (Pro/ENGINEER
//! writes the elliptic cuts of Schneider Electric's TeSys VARIO switches this way). A
//! linear extrusion of a line, a conic or an open B-spline curve is itself a plane, an
//! (affinely placed) cylinder or a NURBS surface, so [`resolve_swept_surfaces`] writes
//! it as one. The faces of what is still left without a convertible surface (e.g. a
//! surface of revolution) are left out by [`drop_unconvertible_faces`], with a
//! warning, instead of failing the file.

use cadmpeg_ir::geometry::{CurveGeometry, NurbsSurface, ProceduralSurfaceDefinition, SurfaceGeometry};
use cadmpeg_ir::ids::{CurveId, SurfaceId};
use cadmpeg_ir::math::{Point3, Vector3};
use cadmpeg_ir::transform::Transform;
use cadmpeg_ir::CadIr;
use std::collections::{BTreeMap, HashMap, HashSet};

fn add(a: Point3, v: Vector3) -> Point3 {
    Point3 { x: a.x + v.x, y: a.y + v.y, z: a.z + v.z }
}

fn sub(a: Point3, b: Point3) -> Vector3 {
    Vector3 { x: a.x - b.x, y: a.y - b.y, z: a.z - b.z }
}

fn minus(a: Vector3, b: Vector3) -> Vector3 {
    Vector3 { x: a.x - b.x, y: a.y - b.y, z: a.z - b.z }
}

fn scale(v: Vector3, k: f64) -> Vector3 {
    Vector3 { x: v.x * k, y: v.y * k, z: v.z * k }
}

fn dot(a: Vector3, b: Vector3) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

fn cross(a: Vector3, b: Vector3) -> Vector3 {
    Vector3 { x: a.y * b.z - a.z * b.y, y: a.z * b.x - a.x * b.z, z: a.x * b.y - a.y * b.x }
}

fn unit(v: Vector3) -> Option<Vector3> {
    let length = dot(v, v).sqrt();
    (length.is_finite() && length > 1e-12).then(|| scale(v, 1.0 / length))
}

fn origin() -> Point3 {
    Point3 { x: 0.0, y: 0.0, z: 0.0 }
}

/// A NURBS curve: degree, full knot vector, poles and their weights.
struct Spline {
    degree: u32,
    knots: Vec<f64>,
    points: Vec<Point3>,
    weights: Vec<f64>,
}

/// The ellipse with the half axes `x` and `y` about `center` as a closed rational
/// quadratic curve (the affine image of the nine-pole circle), starting on `x` and
/// running towards `y` like the conics of STEP.
fn conic(center: Point3, x: Vector3, y: Vector3) -> Spline {
    let w = std::f64::consts::FRAC_1_SQRT_2;
    let corners = [(1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (-1.0, 1.0), (-1.0, 0.0), (-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (1.0, 0.0)];
    Spline {
        degree: 2,
        knots: vec![0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0],
        points: corners.iter().map(|&(a, b)| add(add(center, scale(x, a)), scale(y, b))).collect(),
        weights: (0..9).map(|k| if k % 2 == 1 { w } else { 1.0 }).collect(),
    }
}

/// The frame of a conic: its in-plane x and y directions.
fn conic_frame(axis: Vector3, reference: Vector3) -> Option<(Vector3, Vector3)> {
    let z = unit(axis)?;
    let x = unit(minus(reference, scale(z, dot(reference, z))))?;
    Some((x, cross(z, x)))
}

/// A bounded curve as a NURBS curve; `None` for lines (unbounded) and curves without
/// an exact form here.
fn spline(curve: &CurveGeometry) -> Option<Spline> {
    match curve {
        CurveGeometry::Circle { center, axis, ref_direction, radius } => {
            let (x, y) = conic_frame(*axis, *ref_direction)?;
            Some(conic(*center, scale(x, *radius), scale(y, *radius)))
        }
        CurveGeometry::Ellipse { center, axis, major_direction, major_radius, minor_radius } => {
            let (x, y) = conic_frame(*axis, *major_direction)?;
            Some(conic(*center, scale(x, *major_radius), scale(y, *minor_radius)))
        }
        CurveGeometry::Nurbs(c) if !c.periodic && c.knots.len() == c.control_points.len() + c.degree as usize + 1 => Some(Spline {
            degree: c.degree,
            knots: c.knots.clone(),
            points: c.control_points.clone(),
            weights: c.weights.clone().filter(|w| w.len() == c.control_points.len()).unwrap_or_else(|| vec![1.0; c.control_points.len()]),
        }),
        _ => None,
    }
}

/// The points that bound the faces on each surface: their vertices and the poles (or
/// the extent) of the curves of their edges.
fn face_points(ir: &CadIr) -> HashMap<SurfaceId, Vec<Point3>> {
    let m = &ir.model;
    let points: HashMap<_, _> = m.points.iter().map(|p| (&p.id, p.position)).collect();
    let vertices: HashMap<_, _> = m.vertices.iter().filter_map(|v| Some((&v.id, *points.get(&v.point)?))).collect();
    let curves: HashMap<_, _> = m.curves.iter().map(|c| (&c.id, &c.geometry)).collect();
    let edges: HashMap<_, _> = m.edges.iter().map(|e| (&e.id, e)).collect();
    let coedges: HashMap<_, _> = m.coedges.iter().map(|c| (&c.id, c)).collect();
    let loops: HashMap<_, _> = m.loops.iter().map(|l| (&l.id, l)).collect();
    let mut out: HashMap<SurfaceId, Vec<Point3>> = HashMap::new();
    for face in &m.faces {
        let bound = out.entry(face.surface.clone()).or_default();
        for coedge in face.loops.iter().filter_map(|l| loops.get(l)).flat_map(|l| &l.coedges) {
            let Some(edge) = coedges.get(coedge).and_then(|c| edges.get(&c.edge)) else { continue };
            bound.extend([&edge.start, &edge.end].into_iter().filter_map(|v| vertices.get(v)));
            match edge.curve.as_ref().and_then(|c| curves.get(c)) {
                // The poles of a conic bound it.
                Some(conic @ (CurveGeometry::Circle { .. } | CurveGeometry::Ellipse { .. })) => bound.extend(spline(conic).map_or(Vec::new(), |s| s.points)),
                Some(CurveGeometry::Nurbs(c)) => bound.extend(c.control_points.iter().copied()),
                _ => {}
            }
        }
    }
    out
}

/// The surface of a linear extrusion of `directrix` by `direction` over the faces
/// bounded by `bound`, with STEP's normal (the curve's tangent × the sweep): a plane
/// for a line; for a circle or an ellipse the unit cylinder about z placed by an
/// affine map that takes its x and y to the half axes and z along the sweep (a
/// cylinder has a seam the faces are trimmed across, a closed spline strip does not);
/// else a NURBS surface, u along the curve and v along the sweep.
fn extrusion(directrix: &CurveGeometry, direction: Vector3, bound: &[Point3]) -> Option<SurfaceGeometry> {
    let conic = match directrix {
        CurveGeometry::Line { origin: o, direction: along } => {
            let normal = unit(cross(*along, direction))?;
            return Some(SurfaceGeometry::Plane { origin: *o, normal, u_axis: unit(*along)? });
        }
        CurveGeometry::Circle { center, axis, ref_direction, radius } => Some((*center, *axis, *ref_direction, *radius, *radius)),
        CurveGeometry::Ellipse { center, axis, major_direction, major_radius, minor_radius } => Some((*center, *axis, *major_direction, *major_radius, *minor_radius)),
        _ => None,
    };
    if let Some((center, axis, reference, a, b)) = conic {
        let (x, y) = conic_frame(axis, reference)?;
        // `monstertruck` builds a cylinder as a line revolved about its axis, whose
        // normal points to the axis, against STEP's; the sweep is mapped from −z so
        // the face keeps STEP's normal (`surface_of_linear_extrusion_of_an_ellipse`
        // checks the volume it bounds).
        let (x, y, d) = (scale(x, a), scale(y, b), scale(direction, -1.0));
        let rows = [[x.x, y.x, d.x, center.x], [x.y, y.y, d.y, center.y], [x.z, y.z, d.z, center.z], [0.0, 0.0, 0.0, 1.0]];
        if !(dot(cross(x, y), d).abs() > 1e-12 && rows.iter().flatten().all(|v| v.is_finite())) {
            return None;
        }
        let z = Vector3 { x: 0.0, y: 0.0, z: 1.0 };
        let cylinder = SurfaceGeometry::Cylinder { origin: origin(), axis: z, ref_direction: Vector3 { x: 1.0, y: 0.0, z: 0.0 }, radius: 1.0 };
        return Some(SurfaceGeometry::Transformed { basis: Box::new(cylinder), transform: Transform { rows } });
    }
    let curve = spline(directrix)?;
    // A closed strip has no seam the faces could be trimmed across: they would cover
    // all of it, so such faces are rather left out.
    let (first, last) = (curve.points.first()?, curve.points.last()?);
    if dot(sub(*first, *last), sub(*first, *last)) < 1e-18 {
        return None;
    }
    let length = dot(direction, direction);
    if bound.is_empty() || length.is_nan() || length <= 1e-24 {
        return None;
    }
    // A point C(u) + v·d of the surface has v = (p − C(u))·d / |d|²; the poles of the
    // curve bound C(u)·d. The strip is widened a little so the trims lie inside it.
    let along = |p: &Point3| dot(sub(*p, origin()), direction);
    let range = |values: &mut dyn Iterator<Item = f64>| values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let (faces_lo, faces_hi) = range(&mut bound.iter().map(along));
    let (curve_lo, curve_hi) = range(&mut curve.points.iter().map(along));
    let (lo, hi) = ((faces_lo - curve_hi) / length, (faces_hi - curve_lo) / length);
    let margin = 0.05 * (hi - lo) + 1e-6;
    let (lo, hi) = (lo - margin, hi + margin);
    if !(lo.is_finite() && hi.is_finite()) {
        return None;
    }
    let points = curve.points.iter().flat_map(|p| [add(*p, scale(direction, lo)), add(*p, scale(direction, hi))]).collect();
    let weights = curve.weights.iter().flat_map(|w| [*w, *w]).collect();
    Some(SurfaceGeometry::Nurbs(NurbsSurface {
        u_degree: curve.degree,
        v_degree: 1,
        u_count: curve.points.len() as u32,
        v_count: 2,
        u_knots: curve.knots,
        v_knots: vec![0.0, 0.0, 1.0, 1.0],
        control_points: points,
        weights: Some(weights),
        u_periodic: false,
        v_periodic: false,
    }))
}

/// Writes the linear extrusions `cadmpeg` leaves unclassified as planes, cylinders or
/// NURBS surfaces, where their curve has an exact form.
pub(super) fn resolve_swept_surfaces(ir: &mut CadIr) {
    if ir.model.procedural_surfaces.is_empty() {
        return;
    }
    let bounds = face_points(ir);
    let curves: HashMap<&CurveId, &CurveGeometry> = ir.model.curves.iter().map(|c| (&c.id, &c.geometry)).collect();
    let mut resolved = HashMap::new();
    for procedural in &ir.model.procedural_surfaces {
        let geometry = match &procedural.definition {
            ProceduralSurfaceDefinition::LinearSweep { directrix, direction } => {
                let bound = bounds.get(&procedural.surface).map_or(&[][..], Vec::as_slice);
                curves.get(directrix).and_then(|c| extrusion(c, *direction, bound))
            }
            _ => None,
        };
        if let Some(geometry) = geometry {
            resolved.insert(procedural.surface.clone(), geometry);
        }
    }
    for surface in &mut ir.model.surfaces {
        if matches!(surface.geometry, SurfaceGeometry::Unknown { .. }) {
            if let Some(geometry) = resolved.remove(&surface.id) {
                surface.geometry = geometry;
            }
        }
    }
}

/// What a surface `monstertruck` cannot convert at all is, by name; `None` if it can.
fn unconvertible_surface(geometry: &SurfaceGeometry) -> Option<&'static str> {
    match geometry {
        SurfaceGeometry::Unknown { .. } => Some("unclassified"),
        SurfaceGeometry::Procedural { .. } => Some("procedural"),
        SurfaceGeometry::Polygonal { .. } => Some("polygonal"),
        SurfaceGeometry::Cone { ratio, .. } if (ratio - 1.0).abs() > f64::EPSILON.sqrt() => Some("elliptical cone"),
        SurfaceGeometry::Nurbs(n) if n.u_periodic || n.v_periodic => Some("periodic NURBS"),
        SurfaceGeometry::Transformed { basis, .. } => unconvertible_surface(basis),
        _ => None,
    }
}

/// Leaves out the faces whose surface, or the curve of one of whose edges, cannot be
/// converted, and the bodies left without a face. Returns a warning per kind of
/// surface or curve that was left out.
pub(super) fn drop_unconvertible_faces(ir: &mut CadIr) -> Vec<String> {
    let m = &ir.model;
    let surfaces: HashMap<_, _> = m.surfaces.iter().map(|s| (&s.id, &s.geometry)).collect();
    // The curves `monstertruck` refuses (ellipses are circles by now).
    let bad_curves: HashSet<_> = m
        .curves
        .iter()
        .filter(|c| {
            matches!(
                c.geometry,
                CurveGeometry::Unknown { .. }
                    | CurveGeometry::Procedural { .. }
                    | CurveGeometry::Parabola { .. }
                    | CurveGeometry::Hyperbola { .. }
                    | CurveGeometry::Ellipse { .. }
                    | CurveGeometry::Composite { .. }
                    | CurveGeometry::Polyline { .. }
                    | CurveGeometry::Degenerate { .. }
            )
        })
        .map(|c| &c.id)
        .collect();
    let bad_edges: HashSet<_> = m.edges.iter().filter(|e| e.curve.as_ref().is_some_and(|c| bad_curves.contains(c))).map(|e| &e.id).collect();
    let coedges: HashMap<_, _> = m.coedges.iter().map(|c| (&c.id, &c.edge)).collect();
    let loops: HashMap<_, _> = m.loops.iter().map(|l| (&l.id, l)).collect();
    let mut left_out: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut dropped = HashSet::new();
    for face in &m.faces {
        let why = match surfaces.get(&face.surface) {
            Some(geometry) => unconvertible_surface(geometry),
            None => Some("missing"),
        }
        .or_else(|| {
            let edges = face.loops.iter().filter_map(|l| loops.get(l)).flat_map(|l| &l.coedges).filter_map(|c| coedges.get(c));
            edges.into_iter().any(|e| bad_edges.contains(e)).then_some("edge curve")
        });
        if let Some(why) = why {
            *left_out.entry(why).or_default() += 1;
            dropped.insert(face.id.clone());
        }
    }
    if dropped.is_empty() {
        return Vec::new();
    }
    for shell in &mut ir.model.shells {
        shell.faces.retain(|f| !dropped.contains(f));
    }
    let empty_shells: HashSet<_> = ir.model.shells.iter().filter(|s| s.faces.is_empty()).map(|s| s.id.clone()).collect();
    let empty_regions: HashSet<_> = ir.model.regions.iter().filter(|r| r.shells.iter().all(|s| empty_shells.contains(s))).map(|r| r.id.clone()).collect();
    ir.model.bodies.retain(|b| !b.regions.iter().all(|r| empty_regions.contains(r)));
    for region in &mut ir.model.regions {
        region.shells.retain(|s| !empty_shells.contains(s));
    }
    left_out
        .into_iter()
        .map(|(kind, n)| match kind {
            "edge curve" => format!("{n} face(s) with an edge of an unsupported curve type left out of the model"),
            kind => format!("{n} face(s) on an unsupported surface ({kind}) left out of the model"),
        })
        .collect()
}
