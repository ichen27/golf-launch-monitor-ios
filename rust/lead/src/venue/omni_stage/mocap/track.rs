//! Convert scalar-first local orientations to world-space rotations and smooth
//! at 120 Hz. The clock is uneven, so filtering precedes final interpolation
//! only after a uniform resampling.
use super::*;
use glam::DQuat;
const PARENT: [usize; 21] = [
    0, 0, 1, 2, 0, 4, 5, 0, 7, 8, 9, 10, 11, 9, 13, 14, 15, 9, 17, 18, 19,
];
type Channels = [f64; 90];
struct Curve {
    x: Vec<f64>,
    y: Vec<Channels>,
    d: Vec<Channels>,
}
impl Curve {
    // C2 not-a-knot cubic. Eliminate the two boundary equations into
    // the tridiagonal system for first derivatives and reuse across columns.
    fn new(x: Vec<f64>, y: Vec<Channels>) -> Self {
        let n = x.len();
        let h = x.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>();
        let mut d = vec![[0.; 90]; n];
        let mut diag = vec![0.; n];
        let mut upper = vec![0.; n];
        let slope = |i: usize, j: usize| (y[i + 1][j] - y[i][j]) / h[i];
        let start = h[0] + h[1];
        diag[0] = h[1];
        upper[0] = start;
        d[0] = std::array::from_fn(|j| {
            ((h[0] + 2. * start) * h[1] * slope(0, j) + h[0].powi(2) * slope(1, j)) / start
        });
        for i in 1..n - 1 {
            let f = h[i] / diag[i - 1];
            diag[i] = 2. * (h[i] + h[i - 1]) - f * upper[i - 1];
            upper[i] = h[i - 1];
            d[i] = std::array::from_fn(|j| {
                3. * (h[i] * slope(i - 1, j) + h[i - 1] * slope(i, j)) - f * d[i - 1][j]
            });
        }
        let stop = h[n - 3] + h[n - 2];
        let f = stop / diag[n - 2];
        diag[n - 1] = h[n - 3] - f * upper[n - 2];
        d[n - 1] = std::array::from_fn(|j| {
            ((h[n - 2].powi(2) * slope(n - 3, j)
                + (h[n - 2] + 2. * stop) * h[n - 3] * slope(n - 2, j))
                / stop
                - f * d[n - 2][j])
                / diag[n - 1]
        });
        for i in (0..n - 1).rev() {
            d[i] = std::array::from_fn(|j| (d[i][j] - upper[i] * d[i + 1][j]) / diag[i]);
        }
        Self { x, y, d }
    }
    fn at(&self, t: f64) -> Channels {
        let i = self
            .x
            .partition_point(|&q| q < t)
            .saturating_sub(1)
            .min(self.x.len() - 2);
        let h = self.x[i + 1] - self.x[i];
        let u = (t - self.x[i]) / h;
        let v = 1. - u;
        std::array::from_fn(|j| {
            self.y[i][j] * v * v * (1. + 2. * u)
                + self.y[i + 1][j] * u * u * (1. + 2. * v)
                + h * u * v * (v * self.d[i][j] - u * self.d[i + 1][j])
        })
    }
}
pub struct Track {
    curve: Curve,
    pub offset_s: f64,
}
pub type Positions = [V; 21];
pub type Rotations = [[f64; 4]; 21];
impl Track {
    pub fn sample(&self, t: f64) -> Result<(Positions, [M; 3])> {
        if !(-1.8000001..=1.2000001).contains(&t) {
            return Err("outside the recorded motion".into());
        }
        Ok(self.at(t))
    }
    pub(super) fn at(&self, t: f64) -> (Positions, [M; 3]) {
        let a = self.curve.at(t.clamp(-1.8, 1.2));
        let joints = std::array::from_fn(|i| V::from_slice(&a[i * 3..]));
        let rot = std::array::from_fn(|i| {
            let mut m = M::from_cols_slice(&a[63 + i * 9..]);
            // Orthogonal polar factor, equal to U V^T for nonsingular data.
            for _ in 0..24 {
                let next = (m + m.inverse().transpose()) * 0.5;
                if next.abs_diff_eq(m, 1e-13) {
                    return next;
                }
                m = next;
            }
            m
        });
        (joints, rot)
    }
}
pub fn prepare(t: &[f64], p: &[Positions], q: &[Rotations]) -> Result<Track> {
    let n = t.len();
    if n < 4
        || n != p.len()
        || n != q.len()
        || t[0] > -1.77
        || t[n - 1] < 1.24
        || !t.iter().all(|v| v.is_finite())
        || t.windows(2).any(|v| v[1] <= v[0] || v[1] - v[0] > 0.022)
        || p.iter().flatten().any(|v| !v.is_finite())
        || q.iter().flatten().any(|v| {
            !v.iter().all(|w| w.is_finite()) || (DQuat::from_array(*v).length() - 1.).abs() > 0.01
        })
    {
        return Err("incomplete inertial track".into());
    }
    let window = t.partition_point(|&x| x < -1.77)..t.partition_point(|&x| x <= 1.24);
    let address = t.partition_point(|&x| x < -1.6)..t.partition_point(|&x| x <= -1.3);
    let base = |j: usize| {
        V::from_array(std::array::from_fn(|c| {
            median(address.clone().map(|i| p[i][j][c]))
        }))
    };
    let (left, right) = (base(6), base(3));
    let direction = (left - right).with_y(0.);
    if !(0.30..=0.60).contains(&direction.length())
        || window.clone().any(|i| p[i][6].distance(left) > 0.020)
    {
        return Err("unstable lead foot".into());
    }
    let axis = direction.normalize();
    let frame = M::from_cols(axis, axis.cross(V::Y), V::Y).transpose();
    let p = p
        .iter()
        .map(|row| row.map(|v| frame * (v - (left + right) / 2.)))
        .collect::<Vec<_>>();
    let pair = p
        .iter()
        .map(|row| (row[16] + row[20]) / 2.)
        .collect::<Vec<_>>();
    let max = window
        .clone()
        .map(|i| pair[i].z)
        .fold(f64::NEG_INFINITY, f64::max);
    let min = window
        .clone()
        .map(|i| pair[i].z)
        .fold(f64::INFINITY, f64::min);
    if max - min < 0.70
        || median(window.map(|i| p[i][16].distance(p[i][20]))) > 0.16
        || !(0..n).any(|i| t[i] > -0.6 && t[i] < -0.18 && pair[i].x <= -0.28)
        || !(0..n).any(|i| t[i] > 0.1 && t[i] < 0.35 && pair[i].x >= 0.25)
    {
        return Err("expected a full right-handed swing".into());
    }
    let origin = median(address.map(|i| pair[i].x));
    let crossing = (0..n - 1)
        .filter(|&i| {
            t[i] > -0.05 && t[i + 1] < 0.065 && pair[i].x <= origin && pair[i + 1].x > origin
        })
        .collect::<Vec<_>>();
    let &[k] = crossing.as_slice() else {
        return Err("ambiguous hand crossing".into());
    };
    let offset_s = t[k] + (t[k + 1] - t[k]) * (origin - pair[k].x) / (pair[k + 1].x - pair[k].x);
    if t[0] > -1.8 + offset_s || t[n - 1] < 1.2 + offset_s {
        return Err("short aligned track".into());
    }
    let world = |row: &Rotations| {
        let mut transforms =
            row.map(|[w, x, y, z]| M::from_quat(DQuat::from_xyzw(x, y, z, w).normalize()));
        for (j, &k) in PARENT.iter().enumerate().skip(1) {
            transforms[j] = transforms[k] * transforms[j]
        }
        [12, 6, 3].map(|j| frame * transforms[j])
    };
    let start = (0..n)
        .min_by(|&i, &j| (t[i] + 1.45).abs().total_cmp(&(t[j] + 1.45).abs()))
        .unwrap();
    let inv = world(&q[start]).map(|x| x.transpose());
    let channels = p
        .iter()
        .zip(q)
        .map(|(p, q)| {
            let mut row = [0.; 90];
            for (dst, v) in row[..63].as_chunks_mut::<3>().0.iter_mut().zip(p) {
                dst.copy_from_slice(&v.to_array())
            }
            for (dst, (m, b)) in row[63..]
                .as_chunks_mut::<9>()
                .0
                .iter_mut()
                .zip(world(q).into_iter().zip(inv))
            {
                dst.copy_from_slice(&(m * b).to_cols_array())
            }
            row
        })
        .collect();
    let curve = Curve::new(t.to_vec(), channels);
    let grid = (0..361).map(|i| i as f64 / 120. - 1.8).collect::<Vec<_>>();
    let samples = grid
        .iter()
        .map(|&v| curve.at(v + offset_s))
        .collect::<Vec<_>>();
    let filtered = smooth(&samples, 1.65);
    Ok(Track {
        curve: Curve::new(grid, filtered),
        offset_s,
    })
}
#[cfg(test)]
mod tests {
    use super::super::reference::linear;
    use super::*;
    #[test]
    fn clock_stance_and_parent_rotation() -> Result<()> {
        let t = (0..350).map(|i| i as f64 / 100. - 2.).collect::<Vec<_>>();
        let mut p = vec![[V::ZERO; 21]; t.len()];
        let mut q = vec![[[1., 0., 0., 0.]; 21]; t.len()];
        for (i, &s) in t.iter().enumerate() {
            p[i][3].x = -0.20;
            p[i][6].x = 0.20;
            let at = |values: [f64; 4]| linear(&[-1.1, -0.35, 0.03, 0.25], &values, s);
            for (j, z) in [(16, 0.51), (20, 0.43)] {
                p[i][j] = V::new(at([0., -0.51, 0., 0.38]), at([0.74, 1.6, 0.78, 1.4]), z)
            }
            let (a, b) = (s.clamp(0., 1.) * std::f64::consts::FRAC_PI_4).sin_cos();
            q[i][9] = [b, 0., a, 0.];
        }
        let track = prepare(&t, &p, &q)?;
        assert!((track.offset_s - 0.03).abs() < 1e-9);
        let (points, delta) = track.sample(1.1)?;
        assert!(points[6].abs_diff_eq(0.2 * V::X, 1e-8));
        assert!((delta[0] * V::Y).abs_diff_eq(V::X, 1e-6));
        assert!(delta[1..].iter().all(|&r| r.abs_diff_eq(M::IDENTITY, 1e-6)));
        assert!(track.sample(1.3).is_err());
        let mut tied = t.clone();
        tied[4] = t[3];
        assert!(prepare(&tied, &p, &q).is_err());
        for row in &mut p {
            for j in [16, 20] {
                row[j].x *= -1.
            }
        }
        assert!(prepare(&t, &p, &q).is_err());
        Ok(())
    }
    #[test]
    fn irregular_knots_preserve_cubic() {
        let x = vec![0.0_f64, 0.1, 0.17, 0.44, 0.75, 0.94, 1.0];
        let c = Curve::new(x.clone(), x.iter().map(|&v| [v.powi(3); 90]).collect());
        for i in 0..100 {
            let u = i as f64 / 100.;
            assert!((c.at(u)[0] - u.powi(3)).abs() < 1e-12);
        }
    }
}
