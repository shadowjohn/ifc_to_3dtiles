//! Evaluate ACIS tensor-product splines before applying the body placement.
//! The public parameter square is [0,1]², restricted to the active knot spans.
use acadrust::{
    SatDocument, Vector3,
    entities::acis::{SatBSplineSurface, SatRecord, SatSplineSurface},
};

const MAX_DEGREE: usize = 12;
type Coeffs = [f64; MAX_DEGREE + 1];
type Uv = [f64; 2];

pub(super) struct Surface {
    patch: SatBSplineSurface,
    origin: Vector3,
    seeds: Vec<(Vector3, Uv)>,
}

fn normalize(k: &mut [f64], degree: usize, count: usize) -> Option<()> {
    if !(1..=MAX_DEGREE).contains(&degree)
        || count <= degree
        || k.len() != count + degree + 1
        || k.windows(2).any(|pair| pair[0] > pair[1])
    {
        return None;
    }
    let base = k[degree];
    let width = k[count] - base;
    if width <= 0. || !width.is_finite() {
        return None;
    }
    for x in k {
        *x = (*x - base) / width;
        if !x.is_finite() {
            return None;
        }
    }
    Some(())
}

// Local Cox-de Boor basis. The degree-(p-1) values in the final pass also
// give first derivatives, without differencing large world coordinates.
pub(super) fn basis(k: &[f64], degree: usize, t: f64) -> Option<(usize, Coeffs, Coeffs)> {
    if !(-1e-12..=1.0 + 1e-12).contains(&t) {
        return None;
    }
    let t = t.clamp(0., 1.);
    let i = k
        .partition_point(|x| *x <= t)
        .checked_sub(1)?
        .min(k.len() - degree - 2);
    let mut n = [0.; MAX_DEGREE + 1];
    let mut dn = n;
    n[0] = 1.;
    for p in 1..=degree {
        let (mut saved, mut dsaved) = (0., 0.);
        for j in 0..p {
            let low = k[i + 1 + j - p];
            let high = k[i + 1 + j];
            if high <= low {
                return None;
            }
            let ratio = n[j] / (high - low);
            n[j] = saved + (high - t) * ratio;
            saved = (t - low) * ratio;
            dn[j] = dsaved - p as f64 * ratio;
            dsaved = p as f64 * ratio;
        }
        n[p] = saved;
        dn[p] = dsaved;
    }
    Some((i - degree, n, dn))
}

fn finite(p: Vector3) -> bool {
    p.x.is_finite() && p.y.is_finite() && p.z.is_finite()
}

impl Surface {
    pub(super) fn new(doc: &SatDocument, record: &SatRecord) -> Option<Self> {
        Self::from_patch(SatSplineSurface::from_record(record)?.bspline(doc)?)
    }

    pub(super) fn from_patch(mut patch: SatBSplineSurface) -> Option<Self> {
        let (nu, nv) = (patch.control_count_u, patch.control_count_v);
        if nu.checked_mul(nv)? != patch.control_points.len()
            || patch.control_points.len() > 1_000_000
        {
            return None;
        }
        normalize(&mut patch.u_knots, patch.degree_u, nu)?;
        normalize(&mut patch.v_knots, patch.degree_v, nv)?;
        let [x, y, z, w] = *patch.control_points.first()?;
        let origin = Vector3::new(x / w, y / w, z / w);
        if !finite(origin) {
            return None;
        }
        // The reader stores [x*w, y*w, z*w, w], with v indexing rows.
        for p in &mut patch.control_points {
            if p[3] <= 0. || !p.iter().all(|v| v.is_finite()) {
                return None;
            }
            p[0] -= origin.x * p[3];
            p[1] -= origin.y * p[3];
            p[2] -= origin.z * p[3];
        }
        let mut surface = Self {
            patch,
            origin,
            seeds: Vec::new(),
        };
        let (m, n) = (nu.clamp(6, 16), nv.clamp(6, 16));
        for j in 0..=n {
            for i in 0..=m {
                let uv = [i as f64 / m as f64, j as f64 / n as f64];
                let p = surface.sample(uv)?.0;
                surface.seeds.push((p, uv));
            }
        }
        Some(surface)
    }

    fn sample(&self, [u, v]: Uv) -> Option<(Vector3, Vector3, Vector3)> {
        let p = &self.patch;
        let (i, x, dx) = basis(&p.u_knots, p.degree_u, u)?;
        let (j, y, dy) = basis(&p.v_knots, p.degree_v, v)?;
        let mut sum = [[0.; 4]; 3];
        for b in 0..=p.degree_v {
            for a in 0..=p.degree_u {
                let c = p.control_points[(j + b) * p.control_count_u + i + a];
                let weights = [x[a] * y[b], dx[a] * y[b], x[a] * dy[b]];
                for (row, f) in sum.iter_mut().zip(weights) {
                    for k in 0..4 {
                        row[k] += f * c[k];
                    }
                }
            }
        }
        let w = sum[0][3];
        let project = |q: [f64; 4]| Vector3::new(q[0] / w, q[1] / w, q[2] / w);
        let point = project(sum[0]);
        let tangent = |q: [f64; 4]| project(q) - point * (q[3] / w);
        let (du, dv) = (tangent(sum[1]), tangent(sum[2]));
        (finite(point) && finite(du) && finite(dv)).then_some((point, du, dv))
    }

    pub(super) fn point(&self, uv: Uv) -> Option<Vector3> {
        let p = self.sample(uv)?.0 + self.origin;
        finite(p).then_some(p)
    }

    pub(super) fn normal(&self, uv: Uv) -> Option<Vector3> {
        let (_, du, dv) = self.sample(uv)?;
        let n = du.cross(&dv);
        (n.length_squared() > 0.).then(|| n.normalize())
    }

    // Damped Gauss-Newton on the local tangent plane. This is a projection:
    // the caller checks the residual in drawing units against the metric tolerance.
    pub(super) fn uv(&self, p: Vector3) -> Option<Uv> {
        let target = p - self.origin;
        if !finite(target) {
            return None;
        }
        let mut uv = self
            .seeds
            .iter()
            .min_by(|a, b| {
                (target - a.0)
                    .length_squared()
                    .total_cmp(&(target - b.0).length_squared())
            })?
            .1;
        for _ in 0..24 {
            let (q, du, dv) = self.sample(uv)?;
            let r = target - q;
            let error = r.length_squared();
            if error < 1e-22 {
                break;
            }
            let (a, b, c) = (du.dot(&du), du.dot(&dv), dv.dot(&dv));
            let (x, y) = (du.dot(&r), dv.dot(&r));
            let det = a * c - b * b;
            if det <= 1e-14 * a * c {
                break;
            }
            let (su, sv) = ((x * c - y * b) / det, (y * a - x * b) / det);
            let mut step = 1.0;
            let previous = uv;
            for _ in 0..10 {
                let next = [
                    (uv[0] + su * step).clamp(0., 1.),
                    (uv[1] + sv * step).clamp(0., 1.),
                ];
                if (target - self.sample(next)?.0).length_squared() < error {
                    uv = next;
                    break;
                }
                step *= 0.5;
            }
            if uv == previous {
                break;
            }
        }
        Some(uv)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Quarter cylinder with a rational cross-section, offset to survey coordinates.
    fn cylinder() -> SatBSplineSurface {
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let mut points = Vec::new();
        for z in [0., 5.] {
            for (x, y, weight) in [(1., 0., 1.), (1., 1., w), (0., 1., 1.)] {
                points.push([
                    (292000. + x) * weight,
                    (2784700. + y) * weight,
                    z * weight,
                    weight,
                ]);
            }
        }
        SatBSplineSurface {
            rational: true,
            degree_u: 2,
            degree_v: 1,
            u_closure: None,
            v_closure: None,
            u_singularity: None,
            v_singularity: None,
            u_knots: vec![-2., -2., -2., 4., 4., 4.],
            v_knots: vec![3., 3., 5., 5.],
            control_count_u: 3,
            control_count_v: 2,
            control_points: points,
            fit_tolerance: None,
        }
    }

    #[test]
    fn rational_patch_roundtrips_in_normalized_coordinates() {
        let s = Surface::from_patch(cylinder()).unwrap();
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let p = s.point([0.5, 0.6]).unwrap();
        assert!((p - Vector3::new(292000. + w, 2784700. + w, 3.)).length() < 1e-9);
        for uv in [[0., 0.], [0.238, 0.917], [1., 0.42], [0.65, 1.]] {
            let xyz = s.point(uv).unwrap();
            let back = s.uv(xyz).unwrap();
            assert!((uv[0] - back[0]).abs() < 1e-8 && (uv[1] - back[1]).abs() < 1e-8);
        }
        assert!(s.point([1.1, 0.]).is_none());
        assert!(s.uv(Vector3::new(f64::NAN, 0., 0.)).is_none());
    }

    #[test]
    fn malformed_patch_is_rejected() {
        let mut patch = cylinder();
        patch.v_knots.fill(0.);
        assert!(Surface::from_patch(patch).is_none());
        let mut patch = cylinder();
        patch.control_points[3][3] = 0.;
        assert!(Surface::from_patch(patch).is_none());
    }
}
