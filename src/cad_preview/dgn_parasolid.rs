//! Closed solids inside DGN type 38/39 B-Rep payloads. Coordinates stay in
//! Parasolid metres until the DGN cell placement is applied by the caller.
use std::{collections::HashMap, f64::consts::TAU};

use acadrust::{Vector3 as V, entities::acis::SatBSplineSurface};
use anyhow::{Context, Result, bail, ensure};
use parasolid_core::{
    BuiltinProfileRegistry, DocumentLimits, FieldType, InspectionLimits, SchemaKey, SchemaProvider,
    brep::{
        BodyKind, BrepId, BrepModel, CurveGeometry, CurveKind, Edge, NurbsCurve, NurbsSurface,
        Sense, SurfaceKind, Vector3, map_xb_brep,
    },
    inspect_xb, parse_xb,
};

use super::{
    Point,
    spline_surface::{Surface, basis},
    surface,
};

const LIMITS: DocumentLimits = DocumentLimits {
    max_file_size: 2 * 1024 * 1024,
    max_nodes: 16_384,
    max_schema_types: 128,
    max_fields_per_type: 128,
    max_string_bytes: 4096,
    max_variable_elements: 32_768,
};

fn text<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = u32::from_le_bytes(input.get(..4)?.try_into().ok()?) as usize;
    if n > LIMITS.max_string_bytes {
        return None;
    }
    let bytes = input.get(4..4 + n)?;
    *input = input.get(4 + n..)?;
    Some(bytes)
}

fn swap(input: &mut &[u8], out: &mut Vec<u8>, n: usize) -> Option<()> {
    out.extend(input.get(..n)?.iter().rev());
    *input = input.get(n..)?;
    Some(())
}

fn index(input: &mut &[u8], out: &mut Vec<u8>) -> Option<()> {
    // Negative remainders in the compact XT index carry a second short.
    let extended = *input.get(1)? >= 128;
    swap(input, out, 2)?;
    if extended {
        swap(input, out, 2)?;
    }
    Some(())
}

// DGN's little-endian 'B' stream has 32-bit string lengths, followed by the
// typed XT fields. The 12006 parser profile omits CONE. Normalize the checked
// 12006 subset to the neutral 13006 profile, including its null field-label
// pointer in ATTRIB_DEF. All other transmitted fields must match exactly.
fn neutral(bytes: &[u8], registry: &BuiltinProfileRegistry) -> Option<Vec<u8>> {
    let mut input = bytes.strip_prefix(b"B")?;
    let header = text(&mut input)?;
    if text(&mut input)? != b"SCH_1200000_12006" {
        return None;
    }
    let src = registry.provider_for_key(&SchemaKey::parse("SCH_1200000_12006").ok()?)?;
    let cone = registry.provider_for_key(&SchemaKey::parse("SCH_1200000_12103").ok()?)?;
    let dst = registry.provider_for_key(&SchemaKey::parse("SCH_1300000_13006").ok()?)?;
    let mut out = b"PS\0\0".to_vec();
    out.extend(u16::try_from(header.len()).ok()?.to_be_bytes());
    out.extend(header);
    let key = b"SCH_1300000_13006";
    out.extend((key.len() as u32).to_be_bytes());
    out.extend(key);
    input = input.strip_prefix(&[0; 4])?;
    out.extend([0; 4]);
    for _ in 0..=LIMITS.max_nodes {
        let t = u16::from_le_bytes(input.get(..2)?.try_into().ok()?);
        swap(&mut input, &mut out, 2)?;
        if t == 1 {
            if input != [1, 0] {
                return None;
            }
            out.extend([0, 1]);
            return Some(out);
        }
        let source = if t == 52 {
            cone.type_definition("12103", t)?
        } else {
            src.type_definition("12006", t)?
        };
        let target = dst.type_definition("13006", t)?;
        let extra = |f: &parasolid_core::FieldDefinition| t == 80 && f.name == "field_labels";
        if source.variable != target.variable
            || !target
                .fields
                .iter()
                .filter(|f| !extra(f))
                .eq(&source.fields)
        {
            return None;
        }
        let count = if source.variable {
            let len = u32::from_le_bytes(input.get(..4)?.try_into().ok()?);
            if len as usize > LIMITS.max_variable_elements {
                return None;
            }
            swap(&mut input, &mut out, 4)?;
            len
        } else {
            0
        };
        index(&mut input, &mut out)?;
        for f in &target.fields {
            if !f.transmitted {
                continue;
            }
            if extra(f) {
                out.extend([0, 1]);
                continue;
            }
            let reps = match f.element_count {
                0 => 1,
                1 => count,
                n => n,
            };
            if reps as usize > input.len() {
                return None;
            }
            for _ in 0..reps {
                use FieldType::*;
                let (width, components) = match f.field_type {
                    UnsignedByte | Character | Logical => (1, 1),
                    ShortInteger | UnicodeCharacter => (2, 1),
                    PointerIndex => {
                        index(&mut input, &mut out)?;
                        continue;
                    }
                    Integer | Tag => (4, 1),
                    OpaquePointer => return None,
                    Double => (8, 1),
                    Interval => (8, 2),
                    Vector | IntersectionPoint => (8, 3),
                    Box3 => (8, 6),
                };
                for _ in 0..components {
                    swap(&mut input, &mut out, width)?;
                }
            }
        }
    }
    None
}

pub(super) fn triangulate(bytes: &[u8]) -> Result<Vec<[Point; 3]>> {
    ensure!(bytes.len() <= LIMITS.max_file_size, "Parasolid byte limit");
    let registry = BuiltinProfileRegistry::compiled()?;
    let normalized;
    let bytes = if bytes.starts_with(b"B") {
        normalized =
            neutral(bytes, registry).context("unsupported or malformed DGN Parasolid binary")?;
        normalized.as_slice()
    } else {
        bytes
    };
    let header = inspect_xb(bytes, InspectionLimits::default())?;
    let key = SchemaKey::parse(&header.schema_key)?;
    let provider = registry
        .provider_for_key(&key)
        .context("unsupported Parasolid schema")?;
    let doc = parse_xb(bytes, &provider, LIMITS)?;
    let model = map_xb_brep(&doc)?;
    ensure!(
        model.complete
            && model.bodies.len() == 1
            && model.bodies[0].kind == BodyKind::Solid
            && model.instances.is_empty()
            && !model.faces.is_empty(),
        "expected one complete Parasolid solid"
    );
    facet(&model)
}

fn v(p: Vector3) -> V {
    V::new(p.x, p.y, p.z)
}
fn xyz([x, y, z]: Point) -> V {
    V::new(x, y, z)
}
fn unit(p: V) -> Result<V> {
    let n = p.length();
    ensure!(n.is_finite() && n > 1e-14, "invalid Parasolid axis");
    Ok(p / n)
}

fn vertex(model: &BrepModel, id: Option<BrepId>) -> Result<V> {
    let index = id.context("vertexless Parasolid edge")?;
    let vertex = model
        .vertices
        .get(index as usize)
        .context("missing vertex")?;
    let p = model
        .points
        .get(vertex.point as usize)
        .context("missing point")?;
    ensure!(
        p.position.to_array().iter().all(|n| n.is_finite()),
        "nonfinite Parasolid point"
    );
    Ok(v(p.position))
}

fn surface_kind(model: &BrepModel, id: BrepId) -> Result<&SurfaceKind> {
    Ok(&model
        .surfaces
        .get(id as usize)
        .context("missing surface")?
        .kind)
}

// Intersection of a cone and a plane parallel to its axis. Interpolate the
// projected point in the normal section and solve for height on the cone.
fn section(model: &BrepModel, [i, j]: [BrepId; 2], a: V, b: V) -> Result<Vec<V>> {
    let pair = (surface_kind(model, i)?, surface_kind(model, j)?);
    let (
        SurfaceKind::Plane {
            normal,
            point: plane,
            ..
        },
        SurfaceKind::Cone {
            point,
            axis,
            radius,
            sin_half_angle,
            cos_half_angle,
            ..
        },
    ) = (if matches!(pair.0, SurfaceKind::Plane { .. }) {
        pair
    } else {
        (pair.1, pair.0)
    })
    else {
        bail!("unsupported Parasolid intersection")
    };
    let z = unit(v(*axis))?;
    let n = unit(v(*normal))?;
    let origin = v(*point);
    let slope = sin_half_angle / cos_half_angle;
    ensure!(
        n.dot(&z).abs() < 1e-9 && slope.abs() > 1e-10 && slope.is_finite(),
        "invalid cone section"
    );
    let solve = |p: V| {
        let d = p - origin;
        let r = d - z * d.dot(&z);
        origin + r + z * ((r.length() - radius) / slope)
    };
    for p in [a, b] {
        ensure!(
            (solve(p) - p).length() < 1e-7 && (p - v(*plane)).dot(&n).abs() < 1e-7,
            "invalid intersection endpoint"
        );
    }
    let mut path = vec![a];
    for k in 1..8 {
        path.push(solve(a + (b - a) * (k as f64 / 8.)));
    }
    path.push(b);
    Ok(path)
}

fn knots(
    distinct: &[f64],
    multiplicities: &[u16],
    degree: usize,
    count: usize,
) -> Result<Vec<f64>> {
    ensure!(
        (1..=12).contains(&degree)
            && count > degree
            && count <= 8192
            && distinct.len() == multiplicities.len()
            && multiplicities.iter().map(|m| *m as usize).sum::<usize>() == count + degree + 1
            && distinct.iter().all(|v| v.is_finite())
            && distinct.windows(2).all(|p| p[0] < p[1]),
        "invalid NURBS knots"
    );
    Ok(distinct
        .iter()
        .zip(multiplicities)
        .flat_map(|(&k, &m)| std::iter::repeat_n(k, m as usize))
        .collect())
}

fn normalize(t: f64, lo: f64, hi: f64) -> Result<f64> {
    let value = (t - lo) / (hi - lo);
    ensure!((-1e-7..=1. + 1e-7).contains(&value), "outside NURBS domain");
    Ok(value.clamp(0., 1.))
}

// XT stores V as its fast index. Reorder the homogeneous net for the shared
// tensor-product evaluator (U fast). The coordinates already include weights.
fn patch(s: &NurbsSurface) -> Result<SatBSplineSurface> {
    let (nu, nv) = (
        s.u_control_vertex_count as usize,
        s.v_control_vertex_count as usize,
    );
    let (du, dv) = (s.u_degree as usize, s.v_degree as usize);
    let u_knots = knots(&s.u_knots, &s.u_knot_multiplicities, du, nu)?;
    let v_knots = knots(&s.v_knots, &s.v_knot_multiplicities, dv, nv)?;
    ensure!(
        nu * nv == s.control_vertices.len(),
        "invalid NURBS control net"
    );
    let mut points = Vec::with_capacity(nu * nv);
    for j in 0..nv {
        for i in 0..nu {
            points.push(match *s.control_vertices[i * nv + j].as_slice() {
                [x, y, z] if !s.rational => [x, y, z, 1.],
                [x, y, z, w] if s.rational => [x, y, z, w],
                _ => bail!("unsupported control point"),
            });
        }
    }
    Ok(SatBSplineSurface {
        rational: s.rational,
        degree_u: du,
        degree_v: dv,
        control_count_u: nu,
        control_count_v: nv,
        control_points: points,
        u_knots,
        v_knots,
        u_closure: None,
        v_closure: None,
        u_singularity: None,
        v_singularity: None,
        fit_tolerance: None,
    })
}

fn spline(s: &NurbsSurface) -> Result<Surface> {
    Surface::from_patch(patch(s)?).context("invalid NURBS surface")
}

fn curve_at(model: &BrepModel, id: BrepId) -> Result<&CurveGeometry> {
    model.curves.get(id as usize).context("missing curve")
}

fn samples(curve: &NurbsCurve, range: [f64; 2], dim: usize) -> Result<Vec<V>> {
    let n = curve.control_vertices.len();
    let d = curve.degree as usize;
    ensure!(
        !curve.rational && curve.control_vertices.iter().all(|c| c.len() == dim),
        "unsupported NURBS curve"
    );
    let mut k = knots(&curve.knots, &curve.knot_multiplicities, d, n)?;
    let lo = k[d];
    let hi = k[n];
    ensure!(lo < hi && (hi - lo).is_finite(), "invalid spline domain");
    let a = normalize(range[0], lo, hi)?;
    let b = normalize(range[1], lo, hi)?;
    for x in &mut k {
        *x = (*x - lo) / (hi - lo);
    }
    let count = (2 * n).clamp(24, 256);
    (0..=count)
        .map(|i| {
            let t = a + (b - a) * i as f64 / count as f64;
            let (start, coeff, _) = basis(&k, d, t).context("invalid curve basis")?;
            let mut p = [0.; 3];
            for (c, w) in curve.control_vertices[start..]
                .iter()
                .zip(coeff)
                .take(d + 1)
            {
                for j in 0..dim {
                    p[j] += w * c[j];
                }
            }
            Ok(xyz(p))
        })
        .collect()
}

fn orient(mut p: Vec<V>, a: V, b: V) -> Result<Vec<V>> {
    ensure!(p.len() >= 2, "short edge");
    let last = p.len() - 1;
    if (p[0] - b).length() < (p[0] - a).length() {
        p.reverse();
    }
    ensure!(
        (p[0] - a).length() < 1e-6 && (p[last] - b).length() < 1e-6,
        "inconsistent trim endpoints"
    );
    p[0] = a;
    p[last] = b;
    Ok(p)
}

// Tolerant edges have no spatial curve. Evaluate one of their parameter
// curves on its own spline, then share that sample sequence with both faces.
fn tolerant(model: &BrepModel, edge: &Edge, a: V, b: V) -> Result<Vec<V>> {
    for id in &edge.half_edges {
        let Some(cid) = model.half_edges.get(*id as usize).and_then(|f| f.curve) else {
            continue;
        };
        let CurveKind::Trimmed {
            basis_curve,
            start_parameter,
            end_parameter,
            ..
        } = curve_at(model, cid)?.kind
        else {
            continue;
        };
        let CurveKind::SurfaceParametric {
            surface,
            parameter_curve,
            ..
        } = curve_at(model, basis_curve)?.kind
        else {
            continue;
        };
        let SurfaceKind::Nurbs(s) = surface_kind(model, surface)? else {
            continue;
        };
        let CurveKind::Nurbs(c) = &curve_at(model, parameter_curve)?.kind else {
            continue;
        };
        let net = patch(s)?;
        let u = [net.u_knots[net.degree_u], net.u_knots[net.control_count_u]];
        let v = [net.v_knots[net.degree_v], net.v_knots[net.control_count_v]];
        let surface = Surface::from_patch(net).context("invalid spline")?;
        let mut path = samples(c, [start_parameter, end_parameter], 2)?;
        for p in &mut path {
            *p = surface
                .point([normalize(p.x, u[0], u[1])?, normalize(p.y, v[0], v[1])?])
                .context("invalid pcurve")?;
        }
        return orient(path, a, b);
    }
    bail!("unsupported tolerant edge")
}

// Use XT chart points to select the intersection branch. Refine each chord
// by solving the two local tangent-plane equations near the interpolated point.
fn intersection(
    model: &BrepModel,
    [i, j]: [BrepId; 2],
    points: &[Vector3],
    a: V,
    b: V,
) -> Result<Vec<V>> {
    let pair = (surface_kind(model, i)?, surface_kind(model, j)?);
    let (SurfaceKind::Nurbs(s), other) = (if matches!(pair.0, SurfaceKind::Nurbs(_)) {
        pair
    } else {
        (pair.1, pair.0)
    }) else {
        return section(model, [i, j], a, b);
    };
    ensure!(points.len() <= 256, "oversized intersection");
    let spline = spline(s)?;
    let project = |mut p: V| -> Result<V> {
        for _ in 0..24 {
            let uv = spline.uv(p).context("missing intersection uv")?;
            let q = spline.point(uv).context("intersection point")?;
            let n = spline.normal(uv).context("intersection normal")?;
            let (dist, m) = match other {
                SurfaceKind::Plane { point, normal, .. } => {
                    let m = unit(v(*normal))?;
                    ((q - v(*point)).dot(&m), m)
                }
                SurfaceKind::Cone {
                    point,
                    axis,
                    radius,
                    sin_half_angle,
                    cos_half_angle,
                    ..
                } => {
                    let z = unit(v(*axis))?;
                    let d = q - v(*point);
                    let h = d.dot(&z);
                    let r = d - z * h;
                    let slope = sin_half_angle / cos_half_angle;
                    (r.length() - radius - h * slope, unit(r)? - z * slope)
                }
                _ => bail!("unsupported spline intersection"),
            };
            if dist.abs() < 1e-7 {
                return Ok(q);
            }
            let tangent = m - n * m.dot(&n);
            ensure!(tangent.length_squared() > 1e-12, "singular section");
            p = q - tangent * (dist / tangent.length_squared());
        }
        bail!("intersection did not converge")
    };
    let chart = orient(points.iter().copied().map(v).collect(), a, b)?;
    let mut result = vec![a];
    for pair in chart.windows(2) {
        for k in 1..4 {
            result.push(project(pair[0] + (pair[1] - pair[0]) * (k as f64 / 4.))?);
        }
        result.push(pair[1]);
    }
    Ok(result)
}

// A cyclic patch has two UV images for points on its seam. For trims
// lying on just one side, drop the opposite end span of the knot vector
// and its one unused column. The retained surface is unchanged there.
fn trimmed_patch(s: &NurbsSurface, rings: &[Vec<V>]) -> Result<Surface> {
    let full = spline(s)?;
    if !s.u_periodic {
        return Ok(full);
    }
    let mut left = false;
    let mut right = false;
    for &p in rings.iter().flatten() {
        let [u, _] = full.uv(p).context("invalid periodic projection")?;
        left |= (1e-5..0.49999).contains(&u);
        right |= (0.50001..0.99999).contains(&u);
    }
    ensure!(left != right, "unsupported periodic trim");
    let mut net = patch(s)?;
    let n = net.control_count_u;
    let unused = if left { n - 1 } else { 0 };
    if left {
        net.u_knots.pop();
    } else {
        net.u_knots.remove(0);
    }
    net.control_points = net
        .control_points
        .into_iter()
        .enumerate()
        .filter_map(|(i, p)| (i % n != unused).then_some(p))
        .collect();
    net.control_count_u -= 1;
    Surface::from_patch(net).context("invalid trimmed spline")
}

fn path(model: &BrepModel, edge: &Edge) -> Result<Vec<V>> {
    let a = vertex(model, edge.start_vertex)?;
    let b = vertex(model, edge.end_vertex)?;
    let Some(id) = edge.curve else {
        return tolerant(model, edge, a, b);
    };
    let curve = curve_at(model, id)?;
    let (curve, range) = if let CurveKind::Trimmed {
        basis_curve,
        start_parameter,
        end_parameter,
        ..
    } = curve.kind
    {
        (
            curve_at(model, basis_curve)?,
            Some([start_parameter, end_parameter]),
        )
    } else {
        (curve, None)
    };
    match &curve.kind {
        CurveKind::Line { .. } => Ok(vec![a, b]),
        CurveKind::Nurbs(c) => orient(samples(c, range.context("unbounded spline")?, 3)?, a, b),
        CurveKind::Intersection {
            surfaces,
            chart_points,
            ..
        } => intersection(model, *surfaces, chart_points, a, b),
        CurveKind::Circle {
            center,
            normal,
            radius,
            ..
        } => {
            let c = v(*center);
            let z = unit(v(*normal))? * curve.sense.multiplier().context("unknown circle sense")?;
            let x = unit(a - c)?;
            let y = z.cross(&x);
            let r = *radius;
            for p in [a - c, b - c] {
                ensure!(
                    (p.length() - r).abs() < 1e-7 && p.dot(&z).abs() < 1e-7,
                    "invalid arc endpoint"
                );
            }
            let angle = if edge.start_vertex == edge.end_vertex {
                TAU
            } else {
                (b - c).dot(&y).atan2((b - c).dot(&x)).rem_euclid(TAU)
            };
            if let Some([start, end]) = range {
                ensure!(
                    r * (angle - (end - start).abs()).abs() < 1e-6,
                    "ambiguous circular trim"
                );
            }
            let step = (2. * (1. - 0.0002 / r).clamp(-1., 1.).acos()).min(TAU / 32.);
            let count = (angle / step - 1e-7).ceil().max(1.) as usize;
            ensure!(r > 0. && count <= 512, "invalid or oversized circle");
            let mut path = vec![a];
            for i in 1..count {
                let (s, t) = (angle * i as f64 / count as f64).sin_cos();
                path.push(c + (x * t + y * s) * r);
            }
            path.push(b);
            Ok(path)
        }
        _ => bail!("unsupported Parasolid boundary"),
    }
}

// Use the very same samples for both fins of an edge. No seam welding or
// endpoint snapping is needed to certify the resulting closed surface.
fn ring(model: &BrepModel, paths: &[Vec<V>], id: BrepId) -> Result<Vec<V>> {
    let l = model.loops.get(id as usize).context("missing loop")?;
    let mut ring = Vec::new();
    for &fid in &l.half_edges {
        let fin = model.half_edges.get(fid as usize).context("missing fin")?;
        let edge = paths
            .get(fin.edge.context("isolated fin")? as usize)
            .context("missing fin edge")?;
        ensure!(ring.len() + edge.len() <= 32768, "oversized trim loop");
        if let Some(p) = ring.pop() {
            let start = if fin.sense == Sense::Positive {
                edge.first()
            } else {
                edge.last()
            };
            ensure!(Some(&p) == start, "disconnected Parasolid trim");
        }
        match fin.sense {
            Sense::Positive => ring.extend(edge.iter().copied()),
            Sense::Negative => ring.extend(edge.iter().rev().copied()),
            _ => bail!("unknown Parasolid fin sense"),
        }
    }
    ensure!(
        ring.len() >= 4 && ring.first() == ring.last(),
        "open Parasolid trim"
    );
    ring.pop();
    Ok(ring)
}

fn facet(model: &BrepModel) -> Result<Vec<[Point; 3]>> {
    let paths = model
        .edges
        .iter()
        .map(|e| path(model, e).with_context(|| format!("Parasolid edge {}", e.id)))
        .collect::<Result<Vec<_>>>()?;
    let mut tris = Vec::new();
    for face in &model.faces {
        let rings = face
            .loops
            .iter()
            .map(|id| ring(model, &paths, *id))
            .collect::<Result<Vec<_>>>()?;
        let s = surface_kind(model, face.surface.context("missing face surface")?)?;
        let batch = match s {
            SurfaceKind::Plane { point, normal, .. } => {
                surface::triangulate_rings(&rings, v(*point), v(*normal), None)
            }
            SurfaceKind::Cylinder {
                point,
                axis,
                radius,
                ..
            } => surface::triangulate_rings(&rings, v(*point), v(*axis), Some((*radius, 0.))),
            SurfaceKind::Cone {
                point,
                axis,
                radius,
                sin_half_angle,
                cos_half_angle,
                ..
            } => surface::triangulate_rings(
                &rings,
                v(*point),
                v(*axis),
                Some((*radius, sin_half_angle / cos_half_angle)),
            ),
            SurfaceKind::Torus {
                center,
                axis,
                major_radius,
                minor_radius,
                ..
            } => surface::triangulate_torus(
                &rings,
                v(*center),
                v(*axis),
                *major_radius,
                *minor_radius,
            ),
            SurfaceKind::Nurbs(s) => surface::triangulate_spline(&rings, trimmed_patch(s, &rings)?),
            _ => bail!("unsupported Parasolid face"),
        }
        .map_err(anyhow::Error::msg)
        .with_context(|| format!("Parasolid face {}", face.id))?;
        ensure!(
            !batch.is_empty() && tris.len() + batch.len() <= 250_000,
            "empty or oversized Parasolid mesh"
        );
        tris.extend(batch);
    }
    validate(&mut tris)?;
    Ok(tris)
}

fn validate(tris: &mut [[Point; 3]]) -> Result<()> {
    let mut edges = HashMap::new();
    let mut volume = 0.;
    let origin = xyz(tris.first().context("empty Parasolid mesh")?[0]);
    for tri in tris.iter() {
        let [a, b, c] = tri.map(xyz);
        let normal = (b - a).cross(&(c - a));
        ensure!(normal.length() > 1e-20, "degenerate Parasolid triangle");
        volume += (a - origin).dot(&normal);
        let keys = tri.map(|p| p.map(|n| if n == 0. { 0 } else { n.to_bits() }));
        for k in 0..3 {
            let (a, b) = (keys[k], keys[(k + 1) % 3]);
            let (key, sign) = if a < b { ((a, b), 1) } else { ((b, a), -1) };
            let entry = edges.entry(key).or_insert((0, 0));
            entry.0 += 1;
            entry.1 += sign;
        }
    }
    ensure!(
        edges.values().all(|e| *e == (2, 0)),
        "nonmanifold Parasolid mesh"
    );
    ensure!(
        volume.is_finite() && volume != 0.,
        "invalid Parasolid volume"
    );
    if volume < 0. {
        for tri in tris {
            tri.swap(1, 2);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn little_endian_framing_requires_full_payload() {
        let mut bytes = b"B\x04\0\0\0test\x11\0\0\0SCH_1200000_12006\0\0\0\0\x01\0\x01\0".to_vec();
        let registry = BuiltinProfileRegistry::compiled().unwrap();
        for len in 0..bytes.len() {
            assert!(neutral(&bytes[..len], registry).is_none());
        }
        assert_eq!(
            neutral(&bytes, registry).unwrap(),
            b"PS\0\0\0\x04test\0\0\0\x11SCH_1300000_13006\0\0\0\0\0\x01\0\x01"
        );
        assert!(triangulate(&bytes).is_err()); // No body.
        bytes.push(0);
        assert!(neutral(&bytes, registry).is_none());
    }

    #[test]
    fn closed_volume_rejects_incomplete_and_inconsistent_faces() {
        let (a, b, c, d) = ([0.; 3], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]);
        let mut faces = [[a, b, c], [a, c, d], [a, d, b], [b, d, c]];
        validate(&mut faces).unwrap();
        assert_eq!(faces[0], [a, c, b]); // Outward normal.
        assert!(validate(&mut faces[..3]).is_err());
        faces[0].swap(1, 2);
        assert!(validate(&mut faces).is_err());
        faces[0] = [a, a, a];
        assert!(validate(&mut faces).is_err());
    }

    #[test]
    fn trimmed_quadratic_uses_source_knot_interval() {
        let mut curve = NurbsCurve {
            degree: 2,
            control_vertex_count: 3,
            vertex_dimension: 3,
            knot_type: 1,
            periodic: false,
            closed: false,
            rational: false,
            curve_form: 1,
            control_vertices: vec![vec![0., 0., 0.], vec![1., 2., 0.], vec![2., 0., 0.]],
            knots: vec![2., 6.],
            knot_multiplicities: vec![3, 3],
            sources: vec![],
        };
        let p = samples(&curve, [3., 5.], 3).unwrap();
        assert_eq!(p[0], V::new(0.5, 0.75, 0.));
        assert_eq!(p[p.len() / 2], V::new(1., 1., 0.));
        assert_eq!(*p.last().unwrap(), V::new(1.5, 0.75, 0.));
        assert!(samples(&curve, [0., 1.], 3).is_err());
        curve.knot_multiplicities[0] = u16::MAX;
        assert!(samples(&curve, [3., 5.], 3).is_err());
    }
}
