//! Sample the shared edges once, including trims used by both neighboring faces.
use std::collections::HashMap;
use std::f64::consts::TAU;

use super::{Feature, Point};
use acadrust::{
    SatDocument, SatPointer, Vector3,
    entities::{
        Solid3D,
        acis::{SatEdge, SatEllipseCurve, SatIntCurve, SatVertex, Sense},
    },
};
use serde_json::json;

fn vertex(doc: &SatDocument, ptr: SatPointer) -> Option<Vector3> {
    let v = SatVertex::from_record(doc.resolve(ptr)?)?;
    let p = doc.resolve(v.point())?;
    if p.entity_type != "point" {
        return None;
    }
    Some(Vector3::new(
        p.token_float(1)?,
        p.token_float(2)?,
        p.token_float(3)?,
    ))
}

fn vec3((x, y, z): (f64, f64, f64)) -> Vector3 {
    Vector3::new(x, y, z)
}

// Require the evaluated ends to match the topology within 0.01 mm. Reversed
// ACIS edges usually store negated curve parameters.
fn trim(
    edge: &SatEdge<'_>,
    start: Vector3,
    end: Vector3,
    scale: f64,
    at: impl Fn(f64) -> Option<Vector3>,
) -> Option<(f64, f64)> {
    let (a, b) = edge.parameters()?;
    if !a.is_finite() || !b.is_finite() || (a - b).abs() < 1e-12 {
        return None;
    }
    let matches = |a, b| {
        at(a).is_some_and(|p| (p - start).length() * scale <= 1e-5)
            && at(b).is_some_and(|p| (p - end).length() * scale <= 1e-5)
    };
    if edge.sense() == Sense::Reversed && matches(-a, -b) {
        Some((-a, -b))
    } else if matches(a, b) {
        Some((a, b))
    } else {
        None
    }
}

// ACIS provides homogeneous control points. Work in each nonempty knot span
// and divide by weight only after the final de Boor interpolation.
pub(super) fn de_boor(d: usize, k: &[f64], control: &[[f64; 4]], t: f64) -> Option<Vector3> {
    let lo = k[d];
    let hi = k[control.len()];
    if !(lo - 1e-10..=hi + 1e-10).contains(&t) {
        return None;
    }
    let t = t.clamp(lo, hi);
    let span = k
        .partition_point(|x| *x <= t)
        .checked_sub(1)?
        .min(control.len() - 1);
    let mut p = [[0.; 4]; 13];
    p[..=d].copy_from_slice(&control[span - d..=span]);
    for r in 1..=d {
        for j in (r..=d).rev() {
            let i = span + j - d;
            let u = (t - k[i]) / (k[i + d + 1 - r] - k[i]);
            if !(0.0..=1.0).contains(&u) {
                return None;
            }
            let previous = p[j - 1];
            for (value, prev) in p[j].iter_mut().zip(previous) {
                *value += (1. - u) * (prev - *value);
            }
        }
    }
    let [x, y, z, w] = p[d];
    (w > 1e-12).then(|| Vector3::new(x / w, y / w, z / w))
}

fn spline(
    doc: &SatDocument,
    edge: &SatEdge<'_>,
    start: Vector3,
    end: Vector3,
    world: &impl Fn(Vector3) -> Point,
    scale: f64,
) -> Option<Vec<Point>> {
    let curve = SatIntCurve::from_record(doc.resolve(edge.curve())?)?;
    let (d, k, c) = curve.bspline_in(doc)?;
    if !(1..=12).contains(&d)
        || c.len() <= d
        || c.len() > 4096
        || k.len() != c.len() + d + 1
        || k[d] >= k[c.len()]
        || !k.iter().all(|x| x.is_finite())
        || k.windows(2).any(|w| w[0] > w[1])
        || c.iter()
            .any(|p| p[3] <= 0. || !p.iter().all(|x| x.is_finite()))
    {
        return None;
    }
    let at = |t| de_boor(d, &k, &c, t);
    let (a, b) = trim(edge, start, end, scale, at)?;
    // Avoid crossing a discontinuity or a tight knot span in one step.
    if k.windows(d + 1)
        .any(|w| w[0] == w[d] && w[0] > a.min(b) && w[0] < a.max(b))
    {
        return None;
    }
    let mut limits = vec![a];
    for &x in &k {
        if x > a.min(b) && x < a.max(b) && limits.last() != Some(&x) {
            limits.push(x)
        }
    }
    if a > b {
        limits[1..].reverse();
    }
    limits.push(b);
    let mut path = vec![world(start)];
    for range in limits.windows(2) {
        let mut stack = vec![(range[0], range[1], at(range[0])?, at(range[1])?, 0)];
        while let Some((lo, hi, p, q, depth)) = stack.pop() {
            let m = (lo + hi) * 0.5;
            let mid = at(m)?;
            let mut error = 0f64;
            for (t, point) in [
                (0.25, at((lo + m) * 0.5)?),
                (0.5, mid),
                (0.75, at((m + hi) * 0.5)?),
            ] {
                error = error.max((point - (p + (q - p) * t)).length() * scale);
            }
            // Leave a margin below 1 mm for endpoint tolerances.
            if error > 0.0009 {
                if depth >= 12 {
                    return None;
                }
                stack.push((m, hi, mid, q, depth + 1));
                stack.push((lo, m, p, mid, depth + 1));
            } else {
                if path.len() > 4096 {
                    return None;
                }
                path.push(world(q));
            }
        }
    }
    *path.last_mut()? = world(end);
    Some(path)
}

fn ellipse(
    has_torus: bool,
    edge: &SatEdge<'_>,
    curve: SatEllipseCurve<'_>,
    start: Vector3,
    end: Vector3,
    world: &impl Fn(Vector3) -> Point,
    scale: f64,
) -> Option<Vec<Point>> {
    let center = vec3(curve.center());
    let major = vec3(curve.major_axis());
    let normal = vec3(curve.normal());
    let ratio = curve.ratio();
    if normal.length() < 1e-12 || major.length() < 1e-12 || !(ratio > 0. && ratio <= 1.) {
        return None;
    }
    let axis = normal * (1. / normal.length());
    if axis.dot(&major).abs() > 1e-7 * major.length() {
        return None;
    }
    let minor = axis.cross(&major) * ratio;
    let at = |t: f64| center + major * t.cos() + minor * t.sin();
    let (a, b) = trim(edge, start, end, scale, |t| Some(at(t)))?;
    let span = (b - a).abs();
    if !(1e-10..=TAU + 1e-8).contains(&span) {
        return None;
    }
    let radius = major.length() * scale;
    // A full revolution can differ by one ULP across the two ends of a
    // cylinder. Use its topological closure before rounding the sample count.
    let closed = start == end && (span - TAU).abs() <= 1e-8;
    let span = if closed { TAU } else { span };
    // Repeated small bends multiply the meridian count by every sweep step.
    // Keep the cross-section chord error under 0.1 mm and share all samples.
    let n = if has_torus && closed && ratio == 1. && radius <= 0.02 {
        let step = 2. * (1. - 0.0001 / radius).clamp(-1., 1.).acos();
        24.max((TAU / step).ceil() as usize)
    } else {
        let step = (2. * (1. - 0.00099 / radius).clamp(-1., 1.).acos()).min(TAU / 72.);
        (span / step).ceil() as usize
    };
    if !(1..=4096).contains(&n) {
        return None;
    }
    let mut path = Vec::with_capacity(n + 1);
    path.push(world(start));
    for i in 1..n {
        path.push(world(at(a + (b - a) * i as f64 / n as f64)));
    }
    path.push(world(end));
    Some(path)
}

pub(super) fn draw(solid: &Solid3D, feature: &mut Feature, scale: f64, shade: bool) {
    let Some(doc) = solid.acis_data.parse() else {
        feature.details = json!({"partial":true,"reason":"Missing or unreadable ACIS data"});
        return;
    };
    if doc.bodies().len() != 1 || doc.records_of_type("transform").len() > 1 {
        feature.details = json!({"partial":true,"reason":"Ambiguous ACIS body placement"});
        return;
    }
    let (m, t, s) = doc.placement();
    // Expanded inserts may bake non-uniform scale into the matrix. Bound
    // the largest stretch by the maximum absolute row sum of M M^T.
    let axes = m.map(|[x, y, z]| Vector3::new(x, y, z));
    let stretch = axes
        .iter()
        .map(|a| axes.iter().map(|b| a.dot(b).abs()).sum::<f64>())
        .fold(0., f64::max)
        .sqrt();
    let world_scale = s.abs() * scale * stretch;
    if s.abs() < 1e-12
        || !world_scale.is_finite()
        || world_scale <= 0.
        || !m.iter().flatten().chain(&t).all(|n| n.is_finite())
    {
        feature.details = json!({"partial":true,"reason":"Invalid ACIS scale"});
        return;
    }
    // ACIS stores row vectors. The stored placement already includes the
    // transform for solids obtained from Insert::explode_from_document.
    let world = |p: Vector3| {
        std::array::from_fn(|i| t[i] + s * (p.x * m[0][i] + p.y * m[1][i] + p.z * m[2][i]))
    };
    let edges = doc
        .records
        .iter()
        .filter_map(|record| Some((SatPointer(record.index), SatEdge::from_record(record)?)))
        .collect::<Vec<_>>();
    let mut paths = HashMap::new();
    let local = |p: Vector3| [p.x, p.y, p.z];
    let mut drawn = 0usize;
    let mut skipped_splines = 0usize;
    let mut drawn_splines = 0usize;
    let has_torus = doc.records.iter().any(|r| r.entity_type == "torus-surface");
    for (id, edge) in &edges {
        let (Some(start), Some(end), Some(c)) = (
            vertex(&doc, edge.start_vertex()),
            vertex(&doc, edge.end_vertex()),
            doc.resolve(edge.curve()),
        ) else {
            continue;
        };
        let path = match c.entity_type.as_str() {
            "straight-curve" if (end - start).length() > 1e-12 => vec![local(start), local(end)],
            "ellipse-curve" if (1..=10).all(|i| c.token_float(i).is_some()) => {
                let Some(path) = SatEllipseCurve::from_record(c).and_then(|curve| {
                    ellipse(has_torus, edge, curve, start, end, &local, world_scale)
                }) else {
                    continue;
                };
                path
            }
            "intcurve-curve" => {
                let Some(path) = spline(&doc, edge, start, end, &local, world_scale) else {
                    skipped_splines += 1;
                    continue;
                };
                path
            }
            _ => continue,
        };
        if !path.iter().flatten().all(|x| x.is_finite()) {
            continue;
        }
        if feature.segments.len() + path.len() - 1 > 1_000_000 {
            break;
        }
        let points: Vec<_> = path
            .into_iter()
            .map(|[x, y, z]| Vector3::new(x, y, z))
            .collect();
        feature
            .segments
            .extend(points.windows(2).map(|p| [world(p[0]), world(p[1])]));
        if shade {
            paths.insert(*id, points);
        }
        drawn += 1;
        if c.entity_type == "intcurve-curve" {
            drawn_splines += 1;
        }
    }
    let faces = doc.faces();
    let mut missed = std::collections::BTreeMap::new();
    let mut count = 0;
    if !shade {
        missed.insert("preview vertex limit".to_string(), faces.len());
    }
    for face in faces.iter().filter(|_| shade) {
        if let Err(reason) = super::surface::facet(&doc, face, &paths, world_scale, &world, feature)
        {
            let name = doc
                .resolve(face.surface())
                .map(|r| r.entity_type.as_str())
                .unwrap_or("unknown");
            *missed.entry(format!("{name}: {reason}")).or_insert(0usize) += 1;
        } else {
            count += 1;
        }
    }
    let complete = drawn > 0 && drawn == edges.len() && count > 0 && count == faces.len();
    if complete {
        feature.segments = Vec::new();
    }
    feature.details = json!({
        "geometry": if count==0 {"ACIS boundary edges"} else {"ACIS trimmed faces"},
        "partial": !complete,
        "edge_count": edges.len(),
        "drawn_edges": drawn,
        "skipped_edges": edges.len() - drawn,
        "skipped_intcurves": skipped_splines,
        "drawn_intcurves": drawn_splines,
        "face_count": faces.len(),
        "tessellated_count":count,
        "unmeshed":missed,
        "faces_tessellated":count>0 && count==faces.len()
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quarter_circle_uses_rational_control_weights_and_rejects_extrapolation() {
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let c = [[1., 0., 0., 1.], [w, w, 0., w], [0., 1., 0., 1.]];
        let knots = [0., 0., 0., 1., 1., 1.];
        let p = de_boor(2, &knots, &c, 0.5).unwrap();
        assert!((p.x - w).abs() < 1e-12 && (p.y - w).abs() < 1e-12);
        assert!(de_boor(2, &knots, &c, 1.1).is_none());
    }

    #[test]
    fn sab_box_boundaries_use_body_placement() {
        let mut doc = acadrust::primitives::build_box([0.; 3], 2., 4., 6.);
        doc.set_placement(
            [[0., 1., 0.], [-1., 0., 0.], [0., 0., 1.]],
            [10., 20., 30.],
            1.,
        );
        let solid = Solid3D::from_sab(acadrust::SabWriter::write(&doc));
        let mut f = Feature::default();
        draw(&solid, &mut f, 1., true);
        assert_eq!(f.triangles.len(), 12, "{:?}", f.details);
        assert_eq!(f.normals.len(), 12);
        assert!(f.segments.is_empty());
        assert_eq!(f.details["partial"], false);
        assert!(
            f.triangles
                .iter()
                .flatten()
                .all(|p| (p[0] - 10.).abs() == 2. && (p[1] - 20.).abs() == 1.)
        );
        let mut wire = Feature::default();
        draw(&solid, &mut wire, 1., false);
        assert_eq!(wire.segments.len(), 12);
        assert!(wire.triangles.is_empty());
        assert_eq!(wire.details["partial"], true);
    }

    #[test]
    fn cylinder_edges_stay_on_the_source_radius() {
        let doc = acadrust::primitives::build_cylinder([0.; 3], 2., 4.);
        let solid = Solid3D::from_sab(acadrust::SabWriter::write(&doc));
        let mut f = Feature::default();
        draw(&solid, &mut f, 1., true);
        assert!(f.triangles.len() >= 280, "{:?}", f.details);
        assert_eq!(f.details["partial"], false);
        assert!(f.segments.is_empty());
        assert!(f.normals.iter().any(|n| n[0] != n[1]));
        assert!(
            f.triangles
                .iter()
                .flatten()
                .all(|p| (p[0].hypot(p[1]) - 2.).abs() < 1e-8)
        );
    }

    #[test]
    fn insert_scale_controls_world_chord_error() {
        let mut doc = acadrust::primitives::build_cylinder([0.; 3], 1., 4.);
        doc.set_placement([[10., 0., 0.], [0., 10., 0.], [0., 0., 10.]], [0.; 3], 1.);
        let solid = Solid3D::from_sab(acadrust::SabWriter::write(&doc));
        let mut f = Feature::default();
        draw(&solid, &mut f, 1., false);
        assert!(!f.segments.is_empty());
        for [a, b] in f.segments {
            let radius = (a[0] + b[0]).hypot(a[1] + b[1]) * 0.5;
            assert!((10. - radius).abs() < 0.001);
        }
    }

    #[test]
    fn missing_acis_does_not_create_substitute_edges() {
        let mut f = Feature::default();
        draw(&Solid3D::new(), &mut f, 1., true);
        assert!(f.segments.is_empty());
        assert_eq!(f.details["partial"], true);
    }
}
