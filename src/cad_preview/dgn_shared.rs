//! Named V8 shared cells. Child graphics use definition coordinates in UOR,
//! whereas a type-39 Parasolid body has its own local frame in metres.
use super::{Feature, Point, dgn::axes, solid::de_boor};
use ezdgn_core::{
    V8Document, V8Element, V8ElementData as Data, V8RawObject as Raw, decode_v8_linkages,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    f64::consts::TAU,
};

const MAX_DEFINITION_VERTICES: usize = 300_000;

fn word(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

fn values<const N: usize>(b: &[u8], offset: usize) -> Option<[f64; N]> {
    let mut out = [0.; N];
    for (n, chunk) in out
        .iter_mut()
        .zip(b.get(offset..offset + 8 * N)?.chunks_exact(8))
    {
        *n = f64::from_le_bytes(chunk.try_into().ok()?);
        if !n.is_finite() {
            return None;
        }
    }
    Some(out)
}

fn points(b: &[u8], min: usize) -> Option<Vec<Point>> {
    let count = word(b, 0x68)? as usize;
    if !(min..=8192).contains(&count) || b.len() != 112 + count * 24 {
        return None;
    }
    (0..count).map(|i| values(b, 112 + 24 * i)).collect()
}

/// Clamped cubic V8 curve, evaluated in storage coordinates. Unknown orders,
/// closed/periodic layouts and missing components must never become polylines.
pub(super) fn spline(records: &[&Raw]) -> Option<Vec<Point>> {
    let (head, children) = records.split_first()?;
    let b = head.primary_bytes();
    if head.element_type != 27
        || b.len() != 120
        || word(b, 104)? as usize != children.len()
        || children.iter().any(|r| !r.role.is_component())
    {
        return None;
    }
    let rational = match word(b, 108)? {
        0x22 => false,
        0xa2 => true,
        _ => return None,
    };
    let count = word(b, 112)? as usize;
    let interior = word(b, 116)? as usize;
    if !(4..=4096).contains(&count) || interior != count - 4 {
        return None;
    }
    let mut children = children.iter();
    let mut knots = vec![0.; 4];
    if interior > 0 {
        let r = children.next()?;
        let bytes = r.primary_bytes();
        if r.element_type != 26 || bytes.len() != 32 + 8 * interior {
            return None;
        }
        for i in 0..interior {
            let [t] = values(bytes, 32 + 8 * i)?;
            if t <= 0. || t >= 1. || t < *knots.last()? || t == knots[knots.len() - 3] {
                return None;
            }
            knots.push(t);
        }
    }
    knots.extend([1.; 4]);
    let r = children.next()?;
    if r.element_type != 21 || word(r.primary_bytes(), 40)? & 0x800 == 0 {
        return None;
    }
    let poles = points(r.primary_bytes(), 4)?;
    if poles.len() != count {
        return None;
    }
    let mut control: Vec<_> = poles.into_iter().map(|[x, y, z]| [x, y, z, 1.]).collect();
    if rational {
        let weights = children.next()?;
        let bytes = weights.primary_bytes();
        if weights.element_type != 28 || bytes.len() != 32 + count * 8 {
            return None;
        }
        for (i, entry) in control.iter_mut().enumerate() {
            let [w] = values(bytes, 32 + 8 * i)?;
            if w <= 1e-12 {
                return None;
            }
            // DGN stores unweighted XYZ and a separate weight vector.
            *entry = [entry[0] * w, entry[1] * w, entry[2] * w, w];
        }
    }
    if children.next().is_some() {
        return None;
    }
    let mut path = Vec::new();
    let mut sample = |t| {
        let p = de_boor(3, &knots, &control, t)?;
        let xyz = [p.x, p.y, p.z];
        if !xyz.iter().all(|v| v.is_finite()) {
            return None;
        }
        path.push(xyz);
        Some(())
    };
    sample(0.)?;
    for k in knots.windows(2).filter(|k| k[0] < k[1]) {
        for i in 1..12 {
            sample(k[0] + (k[1] - k[0]) * f64::from(i) / 12.)?;
        }
        sample(k[1])?;
    }
    Some(path)
}

fn path(records: &[&Raw]) -> Option<Vec<Point>> {
    let raw = records.first()?;
    let b = raw.primary_bytes();
    if word(b, 40)? & 0x800 == 0 || word(b, 36)? & 0x80 != 0 {
        return None;
    }
    match raw.element_type {
        3 if b.len() == 152 => Some(vec![values(b, 104)?, values(b, 128)?]),
        4 => points(b, 2),
        16 if b.len() == 192 => {
            let [start, sweep, a, b_axis] = values(b, 104)?;
            if sweep == 0. || sweep.abs() > TAU + 1e-8 || a <= 0. || b_axis <= 0. {
                return None;
            }
            let [u, v] = axes(None, &values::<4>(b, 136)?)?;
            let center = values::<3>(b, 168)?;
            let n = (sweep.abs() / TAU * 96.).ceil().clamp(2., 384.) as usize;
            Some(
                (0..=n)
                    .map(|i| {
                        let (s, c) = (start + sweep * i as f64 / n as f64).sin_cos();
                        std::array::from_fn(|k| center[k] + a * c * u[k] + b_axis * s * v[k])
                    })
                    .collect(),
            )
        }
        27 => spline(records),
        _ => None,
    }
}

fn transform(m: &[f64], p: Point, t: Point, divisor: f64) -> Point {
    std::array::from_fn(|i| {
        t[i] + (m[3 * i] * p[0] + m[3 * i + 1] * p[1] + m[3 * i + 2] * p[2]) / divisor
    })
}

fn body(chunks: &[&[u8]]) -> Option<Vec<u8>> {
    // Match the Parasolid decoder's input budget before joining any chunks.
    if word(chunks.first()?, 52)? > 2 * 1024 * 1024 {
        return None;
    }
    let data = super::dgn_solid::join_body(chunks)?;
    (data.starts_with(b"B") || data.starts_with(b"PS")).then_some(data)
}

fn linked_name(raw: &Raw) -> Option<String> {
    if raw.attribute_bytes().len() > 64 * 1024 {
        return None;
    }
    decode_v8_linkages(raw.attribute_bytes(), Default::default(), "cell")
        .ok()?
        .into_iter()
        .find(|l| l.property_id == Some(1))?
        .property_text
        .filter(|name| !name.is_empty() && name.len() <= 1024)
}

fn in_range(p: Point, low: Point, high: Point, unit: f64) -> bool {
    (0..3).all(|i| {
        p[i].is_finite()
            && low[i] <= high[i]
            && p[i] >= low[i] - 0.002 / unit
            && p[i] <= high[i] + 0.002 / unit
    })
}

fn determinant(m: &[f64]) -> f64 {
    m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6])
        + m[2] * (m[3] * m[7] - m[4] * m[6])
}

struct Definition {
    id: u64,
    color: u32,
    segments: Vec<[Point; 2]>,
    triangles: Vec<[Point; 3]>,
    placement: [f64; 12],
    skipped: usize,
}

impl Definition {
    fn parse(header: &Raw, records: &[&Raw]) -> Option<Self> {
        let (solid, children) = records.split_first()?;
        let start = children.iter().position(|r| r.element_type == 39)?;
        let (graphics, brep) = children.split_at(start);
        let b = solid.primary_bytes();
        // Restrict support to a single 3D Smart Solid. Do not guess transforms
        // for nested cells, multiple solids or other component families.
        if header.primary_bytes().len() != 256
            || word(header.primary_bytes(), 40)? & 0x800 == 0
            || word(header.primary_bytes(), 36)? & 0x80 != 0
            || values::<12>(header.primary_bytes(), 160)?
                != [1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.]
            || solid.element_type != 2
            || b.len() != 256
            || word(b, 40)? & 0x800 == 0
            || word(b, 36)? & 0x80 != 0
            || word(b, 104)? as usize != children.len()
            || linked_name(solid).as_deref() != Some("Smart Solid")
            || brep.iter().any(|r| r.element_type != 39)
            || records.iter().any(|r| !r.role.is_component())
        {
            return None;
        }
        let mut segments = Vec::new();
        let mut skipped = 0;
        let mut rest = graphics;
        while let Some(r) = rest.first() {
            let n = if r.element_type == 27 {
                1 + word(r.primary_bytes(), 104)? as usize
            } else {
                1
            };
            if let Some(points) = path(rest.get(..n)?) {
                if (segments.len() + points.len()) * 2 > MAX_DEFINITION_VERTICES {
                    return None;
                }
                segments.extend(points.windows(2).map(|w| [w[0], w[1]]));
            } else {
                skipped += 1;
            }
            rest = rest.get(n..)?;
        }
        let chunks: Vec<_> = brep.iter().map(|r| r.primary_bytes()).collect();
        let triangles = body(&chunks)
            .and_then(|p| super::dgn_parasolid::triangulate(&p).ok())
            .filter(|tris| tris.len() * 3 + segments.len() * 2 <= MAX_DEFINITION_VERTICES)
            .unwrap_or_default();
        Some(Self {
            id: header.element_id?,
            color: word(b, 52)?,
            segments,
            triangles,
            placement: values(b, 160)?,
            skipped,
        })
    }
}

pub(super) struct Library(BTreeMap<String, Definition>);

impl Library {
    pub(super) fn new(doc: &V8Document) -> Self {
        let wanted: BTreeSet<_> = doc
            .models
            .iter()
            .flat_map(|m| &m.elements)
            .filter_map(|e| {
                if let Data::SharedCellInstance {
                    name: Some(name), ..
                } = &e.data
                    && !name.is_empty()
                    && name.len() <= 1024
                {
                    Some(name.as_str())
                } else {
                    None
                }
            })
            .collect();
        let mut defs = BTreeMap::new();
        if wanted.is_empty() {
            return Self(defs);
        }
        let named: Vec<_> = doc
            .raw
            .named_pages
            .iter()
            .flat_map(|p| &p.objects)
            .collect();
        let mut seen = BTreeSet::new();
        let mut budget = super::MAX_VERTICES;
        for (i, header) in named.iter().enumerate() {
            if header.element_type != 34 || !header.role.is_header() || header.role.is_component() {
                continue;
            }
            let Some(name) = linked_name(header).filter(|name| wanted.contains(name.as_str()))
            else {
                continue;
            };
            // Duplicate linkage names are ambiguous, including anonymous definitions.
            if !seen.insert(name.clone()) {
                defs.remove(&name);
                continue;
            }
            let Some(n) = word(header.primary_bytes(), 104).filter(|n| (1..=16384).contains(n))
            else {
                continue;
            };
            let Some(children) = named.get(i + 1..i + 1 + n as usize) else {
                continue;
            };
            if let Some(def) = Definition::parse(header, children) {
                let size = def.segments.len() * 2 + def.triangles.len() * 3;
                if size <= budget {
                    budget -= size;
                    defs.insert(name, def);
                }
            }
        }
        Self(defs)
    }

    pub(super) fn draw(
        &self,
        e: &V8Element,
        uor: f64,
        units_to_meters: f64,
        feature: &mut Feature,
    ) -> Option<u32> {
        let Data::SharedCellInstance {
            name: Some(name),
            origin,
            transform: matrix,
        } = &e.data
        else {
            return None;
        };
        let def = self.0.get(name)?;
        if !uor.is_finite()
            || uor <= 0.
            || !units_to_meters.is_finite()
            || units_to_meters <= 0.
            || matrix.len() != 15
            || !matrix.iter().all(|v| v.is_finite())
        {
            return None;
        }
        let det = determinant(&matrix[6..]);
        if !det.is_finite() || det == 0. {
            return None;
        }
        // The six leading values are local bounds. The instance origin already
        // includes the model global origin, and enclosing model cells are in WCS.
        let world = |p| transform(&matrix[6..], p, origin.master.as_array(), uor);
        let low = e.common.range_master.low.as_array();
        let high = e.common.range_master.high.as_array();
        let valid = |p| in_range(p, low, high, units_to_meters);
        feature.details["shared_cell"] = name.as_str().into();
        feature.details["definition_id"] = def.id.to_string().into();
        let placement = &def.placement;
        let offset = [placement[9], placement[10], placement[11]];
        let placed = |p: Point| {
            world(transform(
                placement,
                p.map(|x| x * uor / units_to_meters),
                offset,
                1.,
            ))
        };
        let orientation = det * determinant(placement);
        if !def.triangles.is_empty()
            && orientation.is_finite()
            && orientation != 0.
            && def.triangles.iter().flatten().all(|&p| valid(placed(p)))
        {
            feature.triangles.extend(def.triangles.iter().map(|tri| {
                let mut out = tri.map(placed);
                if orientation < 0. {
                    out.swap(1, 2);
                }
                out
            }));
            feature.details["geometry"] = "shared Parasolid faces".into();
        } else {
            if def.segments.is_empty() || !def.segments.iter().flatten().all(|&p| valid(world(p))) {
                return None;
            }
            feature
                .segments
                .extend(def.segments.iter().map(|s| s.map(world)));
            feature.details["geometry"] = "shared cell boundary graphics".into();
            feature.details["partial"] = true.into();
            feature.details["reason"] = if def.triangles.is_empty() {
                "Shared solid faces unavailable"
            } else {
                "Shared solid placement exceeds instance bounds or is singular"
            }
            .into();
            feature.details["skipped_components"] = def.skipped.into();
        }
        Some(def.color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_placement_is_row_major_in_uor() {
        let m = [0., -1., 0., 1., 0., 0., 0., 0., 1.];
        let p = transform(&m, [5000., 10000., 20000.], [20., 30., 40.], 10000.);
        assert_eq!(p, [19., 30.5, 42.]);
        assert_eq!(determinant(&m), 1.);
        let mut mirrored = m;
        mirrored[8] = -1.;
        assert_eq!(determinant(&mirrored), -1.);
    }

    #[test]
    fn shared_instance_bounds_are_checked_in_metres() {
        assert!(in_range([1.0019; 3], [0.; 3], [1.; 3], 1.));
        assert!(!in_range([1.0021; 3], [0.; 3], [1.; 3], 1.));
        assert!(in_range([-2.; 3], [0.; 3], [1000.; 3], 0.001));
        assert!(!in_range([-2.1; 3], [0.; 3], [1000.; 3], 0.001));
        assert!(!in_range([f64::NAN; 3], [0.; 3], [1.; 3], 1.));
    }

    #[test]
    fn shared_body_excludes_alignment_and_rejects_truncated_chunks() {
        let mut b = [0_u8; 64];
        b[40..48].copy_from_slice(b"rtSdpeRB");
        b[52] = 3;
        b[56] = 3;
        b[60..63].copy_from_slice(b"B33");
        assert_eq!(body(&[&b]), Some(b"B33".to_vec()));
        assert_eq!(body(&[&b[..62]]), None);
        b[52] = 4;
        assert_eq!(body(&[&b]), None);
        assert!(spline(&[]).is_none());
    }
}
