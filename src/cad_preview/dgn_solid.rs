//! DGN V8 primitive solids and Smart Solid cells. The cell's display edges
//! are already in model space. Only embedded kernel data needs placement.
use super::{Feature, Point, dgn::axes};
use acadrust::{Vector3 as V, entities::Solid3D};
use ezdgn_core::{V8Element as Element, V8ElementData as Data, V8Model, V8ModelMetadata, V8Point3};
use serde_json::json;
use std::f64::consts::TAU;

fn word(b: &[u8], off: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?) as usize)
}

fn read<const N: usize>(b: &[u8], off: usize) -> Option<[f64; N]> {
    let mut a = [0.; N];
    for (p, s) in a.iter_mut().zip(b.get(off..off + 8 * N)?.chunks_exact(8)) {
        *p = f64::from_le_bytes(s.try_into().ok()?);
        if !p.is_finite() {
            return None;
        }
    }
    Some(a)
}

fn vector([x, y, z]: Point) -> V {
    V::new(x, y, z)
}
fn point(p: V) -> Point {
    [p.x, p.y, p.z]
}
fn master(md: &V8ModelMetadata, [x, y, z]: Point) -> Point {
    md.to_master(V8Point3::new(x, y, z)).as_array()
}
fn unit(p: V) -> Option<V> {
    let len = p.length();
    (len.is_finite() && len > 1e-12).then(|| p / len)
}

// A type 23 solid stores two centers, two radii, and an orientation frame.
// Only accept the closed right circular case with both end caps present.
fn cone(b: &[u8], md: &V8ModelMetadata, scale: f64, feature: &mut Feature) -> Option<()> {
    if b.len() != 208 || word(b, 104)? != 1 {
        return None;
    }
    let [u, v] = axes(None, &read::<4>(b, 112)?)?;
    let a = vector(master(md, read(b, 144)?));
    let c = vector(master(md, read(b, 176)?));
    let r = read::<1>(b, 168)?[0] * md.scale;
    let s = read::<1>(b, 200)?[0] * md.scale;
    let z = unit(c - a)?;
    let x = vector(u);
    if !(r > 0. && s > 0.) || z.dot(&x).abs() > 1e-7 || z.dot(&vector(v)).abs() > 1e-7 {
        return None;
    }
    let y = z.cross(&x);
    let slope = (s - r) / (c - a).length();
    let da = 2. * (1. - 0.00099 / (r.max(s) * scale)).clamp(-1., 1.).acos();
    let n = (TAU / da).ceil().max(72.) as usize;
    if n > 4096 {
        return None;
    }
    let ring = (0..n)
        .map(|i| {
            let (sin, cos) = (TAU * i as f64 / n as f64).sin_cos();
            let dir = x * cos + y * sin;
            Some((
                point(a + dir * r),
                point(c + dir * s),
                point(unit(dir - z * slope)?).map(|v| v as f32),
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    for i in 0..n {
        let (p, q, h) = ring[i];
        let (u, v, k) = ring[(i + 1) % n];
        feature
            .triangles
            .extend([[p, u, v], [p, v, q], [point(a), u, p], [point(c), q, v]]);
        feature.normals.extend([
            [h, k, k],
            [h, k, h],
            [point(z).map(|v| -v as f32); 3],
            [point(z).map(|v| v as f32); 3],
        ]);
    }
    feature.details["geometry"] = json!("DGN capped circular solid");
    Some(())
}

fn rectangle(points: &[Point]) -> Option<()> {
    let [a, b, c, d] = points else { return None };
    let [a, b, c, d] = [*a, *b, *c, *d].map(vector);
    let (x, y) = (b - a, d - a);
    if unit(x)?.dot(&unit(y)?).abs() > 1e-7 || (b + y - c).length() > 1e-7 {
        return None;
    }
    Some(())
}

fn box_faces(mut cap: [Point; 4], mut end: [Point; 4]) -> Option<Vec<[Point; 3]>> {
    rectangle(&cap)?;
    rectangle(&end)?;
    let push = vector(end[0]) - vector(cap[0]);
    if (1..4).any(|j| (vector(end[j]) - vector(cap[j]) - push).length() > 1e-7) {
        return None;
    }
    let normal = unit((vector(cap[1]) - vector(cap[0])).cross(&(vector(cap[3]) - vector(cap[0]))))?;
    let dir = normal.dot(&unit(push)?);
    if dir.abs() < 1e-8 {
        return None;
    }
    if dir < 0. {
        cap.reverse();
        end.reverse();
    }
    let [a, b, c, d] = cap;
    let [e, f, g, h] = end;
    let mut faces = vec![[a, c, b], [a, d, c], [e, f, g], [e, g, h]];
    for i in 0..4 {
        let j = (i + 1) % 4;
        faces.extend([[cap[i], cap[j], end[j]], [cap[i], end[j], end[i]]]);
    }
    Some(faces)
}

fn extrusion(kids: &[&Element], f: &mut Feature) -> Option<()> {
    let [a, b, lines @ ..] = kids else {
        return None;
    };
    if lines.len() != 4 {
        return None;
    }
    let ring = |e: &Element| -> Option<[Point; 4]> {
        let Data::Shape { vertices } = &e.data else {
            return None;
        };
        if vertices.len() != 5 || vertices[0].master != vertices[4].master {
            return None;
        }
        Some(std::array::from_fn(|i| vertices[i].master.as_array()))
    };
    let (a, b) = (ring(a)?, ring(b)?);
    // Confirm the actual side edges, including their end correspondence.
    for i in 0..4 {
        if !lines.iter().any(|l| match &l.data {
            Data::Line { start, end } => {
                let p = start.master.as_array();
                let q = end.master.as_array();
                (a[i] == p && b[i] == q) || (a[i] == q && b[i] == p)
            }
            _ => false,
        }) {
            return None;
        }
    }
    f.triangles = box_faces(a, b)?;
    f.details["geometry"] = json!("DGN rectangular extrusion");
    Some(())
}

pub(super) fn join_body(chunks: &[&[u8]]) -> Option<Vec<u8>> {
    let (&b, rest) = chunks.split_first()?;
    if word(b, 32)? != rest.len() || word(b, 36)? != 0 || b.get(40..48)? != b"rtSdpeRB" {
        return None;
    }
    let total = word(b, 52)?;
    if total == 0 || total > 64 * 1024 * 1024 {
        return None;
    }
    let mut data = Vec::new();
    for (index, &chunk) in chunks.iter().enumerate() {
        let start = if index == 0 { 60 } else { 40 };
        if index > 0 && word(chunk, 36)? != index {
            return None;
        }
        let len = word(chunk, if index == 0 { 56 } else { 32 })?;
        if len == 0 || len + data.len() > total || chunk.len() > (start + len + 1) {
            return None;
        }
        data.extend_from_slice(chunk.get(start..start + len)?);
    }
    (data.len() == total).then_some(data)
}

fn smart_cell(
    e: &Element,
    kids: &[&Element],
    md: &V8ModelMetadata,
    scale: f64,
    f: &mut Feature,
) -> Option<()> {
    let Data::Cell { transform: m, .. } = &e.data else {
        return None;
    };
    if m.len() != 12
        || !m.iter().all(|v| v.is_finite())
        || !e
            .linkages
            .iter()
            .any(|l| l.property_text.as_deref() == Some("Smart Solid"))
    {
        return None;
    }
    // Only suppress display geometry associated with this body.
    if kids
        .iter()
        .any(|k| !matches!(k.raw.element_type, 3 | 4 | 6 | 15 | 16 | 27 | 38 | 39))
    {
        return None;
    }
    let chunks: Vec<_> = kids
        .iter()
        .filter(|k| matches!(k.raw.element_type, 38 | 39))
        .map(|k| k.raw.primary_bytes())
        .collect();
    let data = join_body(&chunks)?;
    let mut local = Feature::default();
    let translation = vector(master(md, [m[9], m[10], m[11]]));
    let [x, y, z] = [0, 1, 2].map(|j| V::new(m[j], m[j + 3], m[j + 6]));
    let cofactor = [y.cross(&z), z.cross(&x), x.cross(&y)];
    let det = x.dot(&cofactor[0]);
    if det.abs() < 1e-12 || !det.is_finite() {
        return None;
    }
    if data.starts_with(b"ACIS BinaryFile") && data.ends_with(b"End-of-ACIS-data") {
        super::solid::draw(&Solid3D::from_sab(data), &mut local, 1., true);
        if local.details["partial"] != false {
            return None;
        }
    } else if data.starts_with(b"PS") || data.starts_with(b"B") {
        local.triangles = super::dgn_parasolid::triangulate(&data).ok()?;
        local.details = json!({"geometry":"DGN Parasolid faces"});
    } else {
        return None;
    }
    if local.triangles.is_empty() {
        return None;
    }
    for t in &mut local.triangles {
        for p in t.iter_mut() {
            *p = point(translation + (x * p[0] + y * p[1] + z * p[2]) / scale);
        }
        if det < 0. {
            t.swap(1, 2);
        }
    }
    for normals in &mut local.normals {
        for n in normals.iter_mut() {
            let [a, b, c] = n.map(f64::from);
            *n = point(unit(
                (cofactor[0] * a + cofactor[1] * b + cofactor[2] * c) * det.signum(),
            )?)
            .map(|v| v as f32);
        }
        if det < 0. {
            normals.swap(1, 2);
        }
    }
    f.triangles = local.triangles;
    f.normals = local.normals;
    f.details
        .as_object_mut()?
        .extend(local.details.as_object()?.clone());
    f.details["brep_chunks"] = json!(chunks.len());
    Some(())
}

pub(super) fn draw(model: &V8Model, e: &Element, scale: f64, feature: &mut Feature) -> Option<()> {
    let md = &model.metadata;
    if md.dimension.value() != 3 || e.common.dimension.value() != 3 {
        return None;
    }
    let kids: Vec<_> = e
        .child_indices
        .iter()
        .map(|i| &model.elements[*i])
        .collect();
    match e.raw.element_type {
        19 if kids.len() == 6 && kids.iter().all(|k| k.common.properties & 0x80 == 0) => {
            extrusion(&kids, feature)?
        }
        23 => cone(e.raw.primary_bytes(), md, scale, feature)?,
        2 => smart_cell(e, &kids, md, scale, feature)?,
        _ => return None,
    }
    let lo = e.common.range_master.low.as_array();
    let hi = e.common.range_master.high.as_array();
    let eps = 2. * md.scale + 0.002 / scale;
    if !feature
        .triangles
        .iter()
        .flatten()
        .all(|p| (0..3).all(|k| p[k].is_finite() && p[k] >= lo[k] - eps && p[k] <= hi[k] + eps))
    {
        feature.triangles.clear();
        feature.normals.clear();
        feature.details["geometry"] = json!("invalid solid range");
        return None;
    }
    feature.kind = "3DSOLID".into();
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn continuation_requires_matching_sizes_and_order() {
        let mut a = vec![0u8; 64];
        a[32] = 1;
        a[40..48].copy_from_slice(b"rtSdpeRB");
        a[52] = 7;
        a[56] = 4;
        a[60..].copy_from_slice(b"ABCD");
        let mut b = vec![0u8; 44];
        b[32] = 3;
        b[36] = 1;
        b[40..43].copy_from_slice(b"EFG");
        assert_eq!(join_body(&[&a, &b]).unwrap(), b"ABCDEFG");
        assert!(join_body(&[&a]).is_none());
        b[36] = 2;
        assert!(join_body(&[&a, &b]).is_none());
        b[36] = 1;
        a[52] = 6;
        assert!(join_body(&[&a, &b]).is_none());
    }
    #[test]
    fn extrusion_rejects_twisted_profiles() {
        let base = [[0., 0., 0.], [2., 0., 0.], [2., 3., 0.], [0., 3., 0.]];
        let mut cap = base.map(|[x, y, _]| [x, y, 2.]);
        assert_eq!(box_faces(base, cap).unwrap().len(), 12);
        cap.swap(0, 1);
        assert!(box_faces(base, cap).is_none());
    }
}
