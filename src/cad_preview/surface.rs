//! Facet trimmed ACIS faces in their parameter domains, retaining the original
//! samples on shared boundaries. The same vertices therefore meet on both sides.
use std::{
    collections::{HashMap, HashSet},
    f64::consts::{PI, TAU},
};

use super::{Feature, Point, spline_surface::Surface};
use acadrust::{
    SatDocument, SatPointer, Vector3 as V,
    entities::acis::{
        SatCoedge, SatConeSurface, SatFace, SatLoop, SatPlaneSurface, SatRecord, SatSplineSurface,
        SatToken, SatTorusSurface, Sense,
    },
};
use spade::{ConstrainedDelaunayTriangulation as Cdt, Point2, Triangulation};

type Uv = [f64; 2];
type Result<T> = std::result::Result<T, &'static str>;
const MAX_POINTS: usize = 32_768;
const TOLERANCE: f64 = 0.001;

fn vector((x, y, z): (f64, f64, f64)) -> V {
    V::new(x, y, z)
}
fn unit(v: V) -> Result<V> {
    let len = v.length();
    if !len.is_finite() || len <= 1e-15 {
        return Err("invalid direction");
    }
    Ok(v / len)
}

struct Basis {
    origin: V,
    x: V,
    y: V,
    z: V,
}
impl Basis {
    fn new(origin: V, axis: V) -> Result<Self> {
        let z = unit(axis)?;
        let x = unit(
            if z.x.abs() < 0.9 {
                V::UNIT_X
            } else {
                V::UNIT_Y
            }
            .cross(&z),
        )?;
        Ok(Self {
            origin,
            x,
            y: z.cross(&x),
            z,
        })
    }
    fn project(&self, p: V) -> [f64; 3] {
        let v = p - self.origin;
        [v.dot(&self.x), v.dot(&self.y), v.dot(&self.z)]
    }
    fn radial(&self, t: f64) -> V {
        self.x * t.cos() + self.y * t.sin()
    }
}

// ACIS sumsur stores two generating curves and the point common to both.
// Keep the two angular ranges for UV inversion at trimmed ends of the sweep.
struct Generator {
    x: V,
    y: V,
    range: [f64; 2],
}
impl Generator {
    fn eval(&self, a: f64) -> (V, V) {
        let (s, c) = a.sin_cos();
        (self.x * c + self.y * s, self.y * c - self.x * s)
    }
}
struct Sum {
    base: V,
    u: Generator,
    v: Generator,
}
impl Sum {
    fn new(doc: &SatDocument, rec: &SatRecord) -> Option<Self> {
        let s = SatSplineSurface::from_record(rec)?;
        let tokens = s.definition_tokens(doc)?;
        let start = tokens
            .iter()
            .position(|t| t.as_string() == Some("sumsur"))?;
        let ts = tokens.get(start..start + 25)?;
        let xyz = |i: usize| {
            let ([x, y, z], 3) = ts[i].coordinate_components()? else {
                return None;
            };
            Some(V::new(x, y, z))
        };
        let generate = |i: usize, r: usize| {
            let labels =
                |i: usize, name: &str| matches!(&ts[i],SatToken::Enum(label) if label==name);
            if ts[i].as_string() != Some("ellipse")
                || !labels(i + 5, "I")
                || !labels(i + 6, "I")
                || !labels(r, "F")
                || !labels(r + 2, "F")
            {
                return None;
            }
            let x = xyz(i + 3)?;
            let y = unit(xyz(i + 2)?).ok()?.cross(&x) * ts[i + 4].as_float()?;
            let range = [ts[r + 1].as_float()?, ts[r + 3].as_float()?];
            if !range.iter().all(|v| v.is_finite())
                || range[0] >= range[1]
                || range[1] - range[0] > TAU + 1e-6
            {
                return None;
            }
            Some(Generator { x, y, range })
        };
        Some(Self {
            base: xyz(2)? + xyz(9)? - xyz(15)?,
            u: generate(1, 17)?,
            v: generate(8, 21)?,
        })
    }
    fn eval(&self, [u, v]: Uv) -> (V, V, V) {
        let (x, dx) = self.u.eval(u);
        let (y, dy) = self.v.eval(v);
        (self.base + x + y, dx, dy)
    }
    fn uv(&self, p: V) -> Result<Uv> {
        let mut best = f64::INFINITY;
        let mut uv = [0.; 2];
        let axes = [&self.u, &self.v];
        for i in 0..=6 {
            for j in 0..=6 {
                let guess = std::array::from_fn(|k| {
                    let [a, b] = axes[k].range;
                    a + (b - a) * [i, j][k] as f64 / 6.
                });
                let dist = (p - self.eval(guess).0).length_squared();
                if dist < best {
                    best = dist;
                    uv = guess;
                }
            }
        }
        for _ in 0..24 {
            let (q, u, v) = self.eval(uv);
            let r = p - q;
            let (a, b, c, d, e) = (u.dot(&u), u.dot(&v), v.dot(&v), r.dot(&u), r.dot(&v));
            let det = a * c - b * b;
            if det <= 1e-15 * a * c {
                return Err("singular sum surface");
            }
            let step = [(c * d - b * e) / det, (a * e - b * d) / det];
            if step[0].abs() + step[1].abs() < 1e-13 {
                break;
            }
            for k in 0..2 {
                let [lo, hi] = axes[k].range;
                uv[k] = (uv[k] + step[k]).clamp(lo, hi);
            }
        }
        Ok(uv)
    }
}

enum Patch {
    Plane(Basis),
    Cone {
        basis: Basis,
        radius: f64,
        slope: f64,
        ratio: f64,
    },
    Torus {
        basis: Basis,
        major: f64,
        minor: f64,
    },
    Spline(Box<Surface>),
    Sum(Box<Sum>),
}
impl Patch {
    fn new(doc: &SatDocument, r: &SatRecord) -> Result<Self> {
        if let Some(p) = SatPlaneSurface::from_record(r) {
            Ok(Self::Plane(Basis::new(
                vector(p.root_point()),
                vector(p.normal()),
            )?))
        } else if let Some(c) = SatConeSurface::from_record(r) {
            let radius = vector(c.major_axis()).length();
            let ratio = c.ratio();
            if !(1e-9..=1.00000001).contains(&ratio)
                || radius <= 0.
                || c.cos_half_angle().abs() < 1e-10
            {
                return Err("singular cone");
            }
            let mut basis = Basis::new(vector(c.center()), vector(c.axis()))?;
            if (ratio - 1.).abs() > 1e-8 {
                basis.x = unit(vector(c.major_axis()))?;
                basis.y = unit(basis.z.cross(&basis.x))?;
            }
            Ok(Self::Cone {
                basis,
                ratio,
                radius,
                slope: c.sin_half_angle() / c.cos_half_angle(),
            })
        } else if let Some(t) = SatTorusSurface::from_record(r) {
            let major = t.major_radius();
            let minor = t.minor_radius().abs();
            if minor <= 0. || major <= minor {
                return Err("singular torus");
            }
            Ok(Self::Torus {
                basis: Basis::new(vector(t.center()), vector(t.normal()))?,
                major,
                minor,
            })
        } else if let Some(surface) = Surface::new(doc, r) {
            Ok(Self::Spline(Box::new(surface)))
        } else if let Some(surface) = Sum::new(doc, r) {
            Ok(Self::Sum(Box::new(surface)))
        } else {
            Err("unsupported surface")
        }
    }
    fn uv(&self, p: V) -> Result<Uv> {
        Ok(match self {
            Self::Plane(b) => {
                let [x, y, _] = b.project(p);
                [x, y]
            }
            Self::Cone {
                basis,
                radius,
                ratio,
                ..
            } => {
                let [x, y, z] = basis.project(p);
                [(y / ratio).atan2(x) * radius, z]
            }
            Self::Torus {
                basis,
                major,
                minor,
            } => {
                let [x, y, z] = basis.project(p);
                [y.atan2(x) * major, z.atan2(x.hypot(y) - major) * minor]
            }
            Self::Spline(s) => s.uv(p).ok_or("spline projection")?,
            Self::Sum(s) => s.uv(p)?,
        })
    }
    fn point(&self, [u, v]: Uv) -> Result<V> {
        Ok(match self {
            Self::Plane(b) => b.origin + b.x * u + b.y * v,
            Self::Cone {
                basis,
                radius,
                slope,
                ratio,
            } => {
                let (s, c) = (u / radius).sin_cos();
                basis.origin
                    + (basis.x * c + basis.y * (s * ratio)) * (radius + slope * v)
                    + basis.z * v
            }
            Self::Torus {
                basis,
                major,
                minor,
            } => {
                let (sin, cos) = (v / minor).sin_cos();
                basis.origin
                    + basis.radial(u / major) * (major + minor * cos)
                    + basis.z * (minor * sin)
            }
            Self::Spline(s) => s.point([u, v]).ok_or("spline evaluation")?,
            Self::Sum(s) => s.eval([u, v]).0,
        })
    }
    fn normal(&self, [u, v]: Uv) -> Option<V> {
        match self {
            Self::Plane(b) => Some(b.z),
            Self::Cone {
                basis,
                radius,
                slope,
                ratio,
            } => {
                let (s, c) = (u / radius).sin_cos();
                Some(basis.x * c + basis.y * (s / ratio) - basis.z * *slope)
            }
            Self::Torus {
                basis,
                major,
                minor,
            } => {
                let (sin, cos) = (v / minor).sin_cos();
                Some(basis.radial(u / major) * cos + basis.z * sin)
            }
            Self::Spline(s) => s.normal([u, v]),
            Self::Sum(s) => {
                let (_, du, dv) = s.eval([u, v]);
                Some(du.cross(&dv))
            }
        }
    }
    fn periods(&self) -> Uv {
        match self {
            Self::Cone { radius, .. } => [TAU * radius, 0.],
            Self::Torus { major, minor, .. } => [TAU * major, TAU * minor],
            _ => [0., 0.],
        }
    }
}

fn boundaries(
    doc: &SatDocument,
    face: &SatFace<'_>,
    paths: &HashMap<SatPointer, Vec<V>>,
) -> Result<Vec<Vec<V>>> {
    let mut rings = Vec::new();
    let mut seen = HashSet::new();
    let mut lp = face.first_loop();
    let mut n = 0;
    while !lp.is_null() {
        let loop_rec = doc
            .resolve(lp)
            .and_then(SatLoop::from_record)
            .ok_or("invalid loop")?;
        let mut ring = Vec::new();
        let mut cp = loop_rec.first_coedge();
        let mut prev = None;
        loop {
            if !seen.insert(cp) {
                return Err("cyclic loop");
            }
            let co = doc
                .resolve(cp)
                .and_then(SatCoedge::from_record)
                .ok_or("invalid coedge")?;
            let edge = paths.get(&co.edge()).ok_or("missing edge")?;
            n += edge.len() - 1;
            if n > MAX_POINTS {
                return Err("boundary limit");
            }
            let rev = co.sense() == Sense::Reversed;
            let start = if rev { edge.len() - 1 } else { 0 };
            if prev.is_some_and(|p| p != edge[start]) {
                return Err("open boundary");
            }
            prev = Some(edge[edge.len() - 1 - start]);
            if rev {
                ring.extend(edge[1..].iter().rev().copied());
            } else {
                ring.extend_from_slice(&edge[..edge.len() - 1]);
            }
            cp = co.next();
            if cp == loop_rec.first_coedge() {
                break;
            }
        }
        if ring.len() < 3 || prev != ring.first().copied() {
            return Err("short or open loop");
        }
        rings.push(ring);
        lp = loop_rec.next_loop();
    }
    if rings.is_empty() {
        return Err("no trim loops");
    }
    Ok(rings)
}

// Flood from the unbounded face. Crossing any trim switches inside/outside,
// so a hole is respected even if it appears before the outer loop in the file.
fn triangulate(uv: &[Uv], constraints: &[[usize; 2]]) -> Result<Vec<[usize; 3]>> {
    let pts = uv
        .iter()
        .map(|&[x, y]| spade::mitigate_underflow(Point2::new(x, y)))
        .collect();
    let mut conflict = false;
    let cdt = Cdt::<Point2<f64>>::try_bulk_load_cdt(pts, constraints.to_vec(), |_| conflict = true)
        .map_err(|_| "invalid parameters")?;
    if conflict || cdt.num_constraints() != constraints.len() || cdt.num_vertices() != uv.len() {
        return Err("crossing or duplicate trims");
    }
    let mut adj = vec![Vec::new(); cdt.num_all_faces()];
    for e in cdt.undirected_edges() {
        let a = e.as_directed();
        let (i, j) = (a.face().index(), a.rev().face().index());
        adj[i].push((j, e.is_constraint_edge()));
        adj[j].push((i, e.is_constraint_edge()));
    }
    let mut inside = vec![None; adj.len()];
    let mut stack = vec![0usize];
    inside[0] = Some(false);
    while let Some(i) = stack.pop() {
        for &(j, flip) in &adj[i] {
            let val = inside[i].unwrap() ^ flip;
            match inside[j] {
                Some(old) if old != val => return Err("inconsistent trim"),
                None => {
                    inside[j] = Some(val);
                    stack.push(j);
                }
                _ => {}
            }
        }
    }
    let mut tris = cdt
        .inner_faces()
        .filter(|f| inside[f.index()] == Some(true))
        .map(|f| f.vertices().map(|v| v.index()))
        .collect::<Vec<_>>();
    if tris.is_empty() {
        return Err("empty triangulation");
    }
    // Bulk loading may visit the same faces in different orders. Stable
    // corner and face order also fixes the order of adaptive midpoint samples.
    for tri in &mut tris {
        let [a, b, c] = *tri;
        *tri = (*tri).min([b, c, a]).min([c, a, b]);
    }
    tris.sort_unstable();
    Ok(tris)
}

#[derive(Default)]
struct Mesh {
    uv: Vec<Uv>,
    points: Vec<V>,
    indices: Vec<[usize; 3]>,
}
fn midpoint(a: Uv, b: Uv) -> Uv {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

impl Mesh {
    fn build(patch: &Patch, rings: &[Vec<V>], scale: f64) -> Result<Self> {
        let mut mesh = Mesh::default();
        let mut edges = Vec::new();
        let mut sign = 0.;
        let periods = patch.periods();
        for ring in rings {
            let first = mesh.points.len();
            for &p in ring {
                let mut uv = patch.uv(p)?;
                if (patch.point(uv)? - p).length() * scale > TOLERANCE {
                    return Err("surface residual");
                }
                if let Some(&prev) = mesh.uv.last() {
                    for k in 0..2 {
                        if periods[k] > 0. {
                            uv[k] += periods[k] * ((prev[k] - uv[k]) / periods[k]).round();
                        }
                    }
                }
                mesh.uv.push(uv);
                mesh.points.push(p);
            }
            let n = ring.len();
            let [u, v] = mesh.uv[first];
            for i in 0..n {
                let a = first + i;
                let b = first + (i + 1) % n;
                edges.push([a, b]);
                let ([s, t], [x, y]) = (mesh.uv[a], mesh.uv[b]);
                sign += (s - u) * (y - v) - (t - v) * (x - u);
            }
        }
        // Periodic side wall bounded by two complete parallel circles.
        if let Patch::Cone { radius, .. } = patch
            && rings.len() == 2
        {
            let n = rings[0].len();
            if (mesh.uv[0][0] - mesh.uv[n - 1][0]).abs() > PI * radius {
                mesh.bridge(n, *radius, scale)?;
                return Ok(mesh);
            }
        }
        if sign == 0. || !sign.is_finite() {
            return Err("zero trim area");
        }
        let boundary = edges
            .iter()
            .map(|&[a, b]| (a.min(b), a.max(b)))
            .collect::<HashSet<_>>();
        const MAX_ROUNDS: usize = 36;
        for round in 0..=MAX_ROUNDS {
            mesh.indices = triangulate(&mesh.uv, &edges)?;
            if matches!(patch, Patch::Plane(_)) {
                break;
            }
            let before = mesh.uv.len();
            for &[i, j, k] in &mesh.indices {
                // A triangular spline trim has no interior edge to test on its
                // first pass. Its three straight sides can still enclose a bulge.
                if mesh.indices.len() == 1
                    && let Patch::Spline(s) = patch
                {
                    let uv = std::array::from_fn(|n| {
                        (mesh.uv[i][n] + mesh.uv[j][n] + mesh.uv[k][n]) / 3.
                    });
                    let center = (mesh.points[i] + mesh.points[j] + mesh.points[k]) / 3.;
                    let projected = s
                        .uv(center)
                        .and_then(|uv| s.point(uv))
                        .ok_or("spline projection")?;
                    if (center - projected).length() * scale > TOLERANCE {
                        mesh.uv.push(uv);
                        mesh.points.push(patch.point(uv)?);
                    }
                }
                for (a, b) in [(i, j), (j, k), (k, i)] {
                    if a >= b || boundary.contains(&(a, b)) {
                        continue;
                    }
                    let uv = midpoint(mesh.uv[a], mesh.uv[b]);
                    let p = patch.point(uv)?;
                    let chord = (mesh.points[a] + mesh.points[b]) * 0.5;
                    // Parameter speed is not uniform on splines. A tangential
                    // shift of the midpoint alone should not trigger refinement.
                    let deviation = (p - chord).length() * scale;
                    if deviation > TOLERANCE
                        && let Patch::Spline(s) = patch
                        && let Some(q) = s.uv(chord).and_then(|uv| s.point(uv))
                        && (q - chord).length() * scale <= TOLERANCE
                    {
                        continue;
                    }
                    if deviation > TOLERANCE {
                        if mesh.points.len() >= MAX_POINTS || round == MAX_ROUNDS {
                            return Err("refinement limit");
                        }
                        mesh.uv.push(uv);
                        mesh.points.push(p);
                    }
                }
            }
            if mesh.uv.len() == before {
                break;
            }
        }
        if sign < 0. {
            for t in &mut mesh.indices {
                t.swap(1, 2);
            }
        }
        Ok(mesh)
    }

    fn bridge(&mut self, n: usize, r: f64, scale: f64) -> Result<()> {
        if self.points.len() != 2 * n {
            return Err("unmatched circular trims");
        }
        let j = (n..2 * n)
            .min_by(|&a, &b| {
                let dist = |i: usize| (self.points[i] - self.points[0]).length_squared();
                dist(a).total_cmp(&dist(b))
            })
            .ok_or("missing second ring")?;
        let other = |i: usize| n + (j - i) % n;
        for i in 0..n {
            let next = (i + 1) % n;
            let a = other(i);
            let b = other(next);
            let angle = (self.uv[i][0] - self.uv[a][0]) / r;
            if (angle.sin().abs() * r * scale) > 1e-5 || angle.cos() < 0. {
                return Err("unmatched circular seam");
            }
            self.indices.extend([[i, next, b], [i, b, a]]);
        }
        Ok(())
    }
}

pub(super) fn triangulate_torus(
    rings: &[Vec<V>],
    origin: V,
    axis: V,
    major: f64,
    minor: f64,
) -> Result<Vec<[Point; 3]>> {
    if !major.is_finite() || !minor.is_finite() || minor <= 0. || major <= minor {
        return Err("invalid torus");
    }
    ring_mesh(
        rings,
        Patch::Torus {
            basis: Basis::new(origin, axis)?,
            major,
            minor,
        },
    )
}

pub(super) fn triangulate_rings(
    rings: &[Vec<V>],
    origin: V,
    axis: V,
    kind: Option<(f64, f64)>,
) -> Result<Vec<[Point; 3]>> {
    let basis = Basis::new(origin, axis)?;
    let patch = match kind {
        None => Patch::Plane(basis),
        Some((radius, slope)) if radius > 0. && radius.is_finite() && slope.is_finite() => {
            Patch::Cone {
                basis,
                radius,
                slope,
                ratio: 1.,
            }
        }
        _ => return Err("invalid cone"),
    };
    ring_mesh(rings, patch)
}

pub(super) fn triangulate_spline(rings: &[Vec<V>], patch: Surface) -> Result<Vec<[Point; 3]>> {
    ring_mesh(rings, Patch::Spline(Box::new(patch)))
}

fn ring_mesh(rings: &[Vec<V>], patch: Patch) -> Result<Vec<[Point; 3]>> {
    if rings.is_empty()
        || rings.iter().any(|r| r.len() < 3)
        || rings.iter().map(Vec::len).sum::<usize>() > MAX_POINTS
    {
        return Err("invalid boundary size");
    }
    let mesh = Mesh::build(&patch, rings, 1.)?;
    Ok(mesh
        .indices
        .iter()
        .map(|ids| {
            ids.map(|i| {
                let p = mesh.points[i];
                [p.x, p.y, p.z]
            })
        })
        .collect())
}

// Equal full meridians, each covered exactly once in opposite directions.
// Test every sample before choosing this special case over ordinary UV trims.
fn torus_pipe(patch: &Patch, rings: &[Vec<V>], scale: f64, reversed: bool) -> Result<Mesh> {
    let &Patch::Torus { major, minor, .. } = patch else {
        return Err("not a torus");
    };
    if rings.len() != 2
        || rings[0].len() != rings[1].len()
        || !(3..=MAX_POINTS / 2).contains(&rings[0].len())
        || !(scale > 0. && scale.is_finite() && major > minor && minor > 0. && major.is_finite())
    {
        return Err("invalid torus rings");
    }
    let mut mesh = Mesh::default();
    let n = rings[0].len();
    for ring in rings {
        for &p in ring {
            let uv = patch.uv(p)?;
            if (patch.point(uv)? - p).length() * scale > 1e-5 {
                return Err("torus residual");
            }
            mesh.uv.push(uv);
            mesh.points.push(p);
        }
    }
    let wrap = |x: f64| x - TAU * (x / TAU).round();
    let winding = wrap((mesh.uv[1][1] - mesh.uv[0][1]) / minor).signum();
    let u0 = mesh.uv[0][0];
    let u1 = mesh.uv[n][0];
    // In our right-handed (u, v) domain, dP/du x dP/dv points out.
    // A forward face leaves the interior on the left of the first coedge.
    // Use oriented U, including bends beyond 180 degrees.
    let dir = if reversed { winding } else { -winding };
    let sweep = dir * ((u1 - u0) * dir / major).rem_euclid(TAU);
    if !(1e-7..TAU - 1e-7).contains(&sweep.abs()) {
        return Err("torus angle");
    }
    let v0 = mesh.uv[0][1];
    let j = (n..2 * n)
        .min_by(|&a, &b| {
            let d = |i: usize| wrap((mesh.uv[i][1] - v0) / minor).abs();
            d(a).total_cmp(&d(b))
        })
        .ok_or("missing torus meridian")?;
    let other = |i: usize| n + (j - i) % n;
    for i in 0..n {
        let v = v0 + winding * TAU * minor * (i as f64) / (n as f64);
        for (idx, u) in [(i, u0), (other(i), u1)] {
            let residual = (patch.point([u, v])? - mesh.points[idx]).length() * scale;
            if !residual.is_finite() || residual > 1e-5 {
                return Err("torus samples");
            }
        }
    }
    // Deduct the sampled meridian sagitta and endpoint tolerance before
    // budgeting the outermost bend's chord error.
    let budget = TOLERANCE - 1e-5 - minor * scale * (1. - (PI / n as f64).cos());
    if budget <= 0. {
        return Err("torus chord tolerance");
    }
    let step = (2.
        * (1. - budget / ((major + minor) * scale))
            .clamp(-1., 1.)
            .acos())
    .min(PI / 2.);
    let slices = (sweep.abs() / step).ceil() as usize;
    if slices == 0 || slices >= MAX_POINTS / n {
        return Err("torus too many");
    }
    let mut a = (0..n).collect::<Vec<_>>();
    for k in 1..=slices {
        let mut b = vec![];
        for i in 0..n {
            if k == slices {
                b.push(other(i));
                continue;
            }
            let uv = [
                u0 + major * sweep * (k as f64) / (slices as f64),
                mesh.uv[i][1],
            ];
            b.push(mesh.points.len());
            mesh.points.push(patch.point(uv)?);
            mesh.uv.push(uv);
        }
        for i in 0..n {
            let next = (i + 1) % n;
            mesh.indices
                .extend([[a[i], a[next], b[next]], [a[i], b[next], b[i]]]);
        }
        a = b;
    }
    Ok(mesh)
}

pub(super) fn facet(
    doc: &SatDocument,
    face: &SatFace<'_>,
    paths: &HashMap<SatPointer, Vec<V>>,
    scale: f64,
    world: &impl Fn(V) -> Point,
    f: &mut Feature,
) -> Result<()> {
    let record = doc.resolve(face.surface()).ok_or("missing surface")?;
    let patch = Patch::new(doc, record)?;
    let rings = boundaries(doc, face, paths)?;
    let mesh = if rings.len() == 2
        && matches!(patch, Patch::Torus { .. })
        && SatTorusSurface::from_record(record).is_some_and(|t| t.minor_radius() > 0.)
        && matches!(
            face.record().token_string(6),
            Some("forward" | "reversed" | "FORWARD" | "REVERSED" | "0" | "1")
        ) {
        torus_pipe(&patch, &rings, scale, face.sense() == Sense::Reversed)
            .or_else(|_| Mesh::build(&patch, &rings, scale))?
    } else {
        Mesh::build(&patch, &rings, scale)?
    };
    if f.triangles.len() + mesh.indices.len() > 1_000_000 {
        return Err("triangle limit");
    }
    let base = world(V::ZERO);
    let axis = [V::UNIT_X, V::UNIT_Y, V::UNIT_Z]
        .map(world)
        .map(|q| V::new(q[0] - base[0], q[1] - base[1], q[2] - base[2]));
    let [x, y, z] = axis;
    let flip = x.cross(&y).dot(&z) < 0.;
    let cofactor = [y.cross(&z), z.cross(&x), x.cross(&y)];
    let normals: Vec<_> = mesh
        .uv
        .iter()
        .map(|&uv| {
            patch
                .normal(uv)
                .and_then(|n| unit(cofactor[0] * n.x + cofactor[1] * n.y + cofactor[2] * n.z).ok())
        })
        .collect();
    let xyz: Vec<_> = mesh.points.into_iter().map(world).collect();
    // A skinny first triangle near a trim can be almost tangent to the
    // analytic normal. Use the area-weighted orientation of the whole face.
    let alignment: f64 = mesh
        .indices
        .iter()
        .map(|&[i, j, k]| {
            let [a, b, c] = [i, j, k].map(|v| {
                let [x, y, z] = xyz[v];
                V::new(x, y, z)
            });
            (b - a).cross(&(c - a)).dot(&normals[i].unwrap_or(V::ZERO))
        })
        .sum();
    let sign = if (alignment < 0.) ^ flip { -1. } else { 1. };
    let start = f.triangles.len();
    for mut ids in mesh.indices {
        if flip {
            ids.swap(1, 2);
        }
        let tri = ids.map(|i| xyz[i]);
        let [a, b, c] = tri.map(|[x, y, z]| V::new(x, y, z));
        let Ok(face_n) = unit((b - a).cross(&(c - a))) else {
            continue;
        };
        let ns = ids.map(|i| {
            let n = normals[i]
                .map(|n| n * sign)
                .filter(|n| n.dot(&face_n) > 0.)
                .unwrap_or(face_n);
            [n.x as f32, n.y as f32, n.z as f32]
        });
        f.triangles.push(tri);
        f.normals.push(ns);
    }
    if f.triangles.len() == start {
        return Err("degenerate face");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn torus_bend_uses_oriented_sweep_and_both_source_rings() {
        let (major, minor) = (0.0875, 0.0125);
        let pipe = Patch::Torus {
            basis: Basis::new(V::ZERO, V::UNIT_Z).unwrap(),
            major,
            minor,
        };
        let section = |u: f64, sign: f64| {
            (0..25)
                .map(|i| {
                    pipe.point([u * major, sign * TAU * minor * i as f64 / 25.])
                        .unwrap()
                })
                .collect::<Vec<_>>()
        };
        let mut rings = [section(0., -1.), section(PI * 0.75, 1.)];
        rings[1].rotate_left(6);
        let bend = torus_pipe(&pipe, &rings, 1., false).unwrap();
        assert_eq!(bend.indices.len(), 450);
        assert!(bend.points[50..].iter().all(|p| p.x > 0.));
        assert_eq!(&bend.points[..25], &rings[0]);
        assert_eq!(&bend.points[25..50], &rings[1]);
        let reverse = torus_pipe(&pipe, &rings, 1., true).unwrap();
        assert!(reverse.indices.len() > bend.indices.len());
        assert!(reverse.points[50].x < 0.);
        rings[1].reverse();
        assert!(torus_pipe(&pipe, &rings, 1., false).is_err());
        rings[1].pop();
        assert!(torus_pipe(&pipe, &rings, 1., false).is_err());
    }

    #[test]
    fn elliptical_cone_and_sum_preserve_parameters_and_normals() {
        let ellipse = Patch::Cone {
            basis: Basis::new(V::ZERO, V::UNIT_Z).unwrap(),
            radius: 3.,
            slope: 0.25,
            ratio: 0.42,
        };
        let generator = |y| Generator {
            x: V::UNIT_X,
            y,
            range: [-0.6, 0.7],
        };
        let sum = Patch::Sum(Box::new(Sum {
            base: V::UNIT_Z,
            u: generator(V::UNIT_Y),
            v: generator(V::UNIT_Z),
        }));
        for patch in [ellipse, sum] {
            for uv in [[0.23, -0.41], [-0.6, 0.7]] {
                let p = patch.point(uv).unwrap();
                let [u, v] = patch.uv(p).unwrap();
                assert!((u - uv[0]).abs() + (v - uv[1]).abs() < 1e-9);
                let n = unit(patch.normal(uv).unwrap()).unwrap();
                for axis in 0..2 {
                    let mut q = uv;
                    q[axis] += 1e-6;
                    let tangent = unit(patch.point(q).unwrap() - p).unwrap();
                    assert!(n.dot(&tangent).abs() < 1e-5);
                }
            }
        }
        let singular = Sum {
            base: V::ZERO,
            u: generator(V::UNIT_Y),
            v: generator(V::UNIT_Y),
        };
        assert!(singular.uv(singular.eval([-0.6, -0.6]).0).is_err());
    }

    #[test]
    fn inner_loop_before_outer_retains_the_hole() {
        let plane = Patch::Plane(Basis::new(V::ZERO, V::UNIT_Z).unwrap());
        let rings = [
            [[1., 1.], [1., 3.], [3., 3.], [3., 1.]],
            [[0., 0.], [4., 0.], [4., 4.], [0., 4.]],
        ]
        .map(|ring| ring.map(|[x, y]| V::new(x, y, 0.)).to_vec());
        let mesh = Mesh::build(&plane, &rings, 1.).unwrap();
        let area: f64 = mesh
            .indices
            .iter()
            .map(|&ids| {
                let [a, b, c] = ids.map(|i| mesh.points[i]);
                (b - a).cross(&(c - a)).z * 0.5
            })
            .sum();
        assert_eq!(area, 12.);
        assert_eq!(mesh.indices.len(), 8);
    }

    #[test]
    fn crossing_trims_are_rejected() {
        let uv = [[0., 0.], [1., 1.], [1., 0.], [0., 1.]];
        assert!(triangulate(&uv, &[[0, 1], [1, 2], [2, 3], [3, 0]]).is_err());
    }
}
