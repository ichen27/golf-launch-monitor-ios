//! One right-handed seven-iron study with an authored club plane and grip.
use super::*;
use crate::{
    motion::WRISTS,
    video_club::{
        assets::sweet_spot,
        motion::{axes, reference::pchip},
        rig::{body, gaussian, limb, positions, CALF, LOWER, THIGH, UPPER},
        Body, World,
    },
};
use glam::DQuat;
use std::{array::from_fn, collections::BTreeSet};
pub mod fidelity;
pub mod source;

fn curve<const N: usize>(t: &[f64], points: [(f64, f64); N]) -> Vec<f64> {
    let (times, values) = (points.map(|v| v.0), points.map(|v| v.1));
    gaussian(
        &t.iter()
            .map(|&v| pchip(v, &times, &values))
            .collect::<Vec<_>>(),
        3.,
    )
}
fn project(v: V, axis: V) -> V {
    v - axis * v.dot(axis)
}
fn turn(input: &[V]) -> Vec<f64> {
    let mut yaw = 0.;
    input
        .iter()
        .map(|p| {
            let angle = (-p.z).atan2(p.x).to_degrees();
            yaw += (angle - yaw + 180.).rem_euclid(360.) - 180.;
            yaw
        })
        .collect()
}
fn line(yaw: f64) -> V {
    M::from_rotation_y(yaw.to_radians()).x_axis
}
fn tilt(yaw: f64, pitch: f64) -> M {
    M::from_rotation_y(yaw.to_radians()) * M::from_rotation_x(pitch.to_radians())
}

// Solve for second derivatives of a cubic spline with both end slopes
// fixed at zero. This preserves the complete wrap at the finish.
fn clamped<const N: usize>(t: &[f64], points: &[[f64; N]], column: usize) -> Vec<f64> {
    let n = points.len();
    let mut upper = vec![0.; n];
    let mut rhs = vec![0.; n];
    let interval = |i: usize| points[i + 1][0] - points[i][0];
    let slope = |i: usize| (points[i + 1][column] - points[i][column]) / interval(i);
    for i in 0..n {
        let (lo, prev) = if i == 0 {
            (0., 0.)
        } else {
            (interval(i - 1), slope(i - 1))
        };
        let (hi, next) = if i + 1 == n {
            (0., 0.)
        } else {
            (interval(i), slope(i))
        };
        let diag = 2. * (lo + hi) - if i == 0 { 0. } else { lo * upper[i - 1] };
        upper[i] = hi / diag;
        rhs[i] = (6. * (next - prev) - if i == 0 { 0. } else { lo * rhs[i - 1] }) / diag;
    }
    for i in (0..n - 1).rev() {
        rhs[i] -= upper[i] * rhs[i + 1];
    }
    t.iter()
        .map(|&v| {
            let v = v.clamp(points[0][0], points[n - 1][0]);
            let i = points.partition_point(|p| p[0] < v).saturating_sub(1);
            let h = interval(i);
            let b = (v - points[i][0]) / h;
            let a = 1. - b;
            a * points[i][column]
                + b * points[i + 1][column]
                + h * h * ((a * a * a - a) * rhs[i] + (b * b * b - b) * rhs[i + 1]) / 6.
        })
        .collect()
}
const DELIVERY: [[f64; 4]; 33] = [
    [-1.21, -2.6, 2., 0.],
    [-1.1, -42.63, 3.94, -15.95],
    [-0.98, -87.86, 3.97, -38.02],
    [-0.865, -121.98, 3.07, -57.84],
    [-0.71, -161.95, 5.95, -70.99],
    [-0.55, -195., 6.02, -81.03],
    [-0.4, -217.85, 6.97, -90.96],
    [-0.31, -222., 5.98, -93.9],
    [-0.27, -221.35, 4.6, -93.6],
    [-0.22, -214.5, 0.76, -91.63],
    [-0.157, -184.42, -0.56, -73.64],
    [-0.11, -150.6, -6.25, -73.16],
    [-0.075, -113.04, -5.9, -68.51],
    [-0.048, -77.52, -2.74, -55.06],
    [-0.026, -46., -0.09, -33.4],
    [0., -6.15, -0.27, 1.71],
    [0.025, 32.05, -0.29, 36.39],
    [0.05, 66.25, 2.13, 63.69],
    [0.075, 96.75, 2.79, 80.33],
    [0.11, 133.26, 1.46, 90.57],
    [0.155, 171.42, 0.81, 94.12],
    [0.19, 197.26, 0.98, 94.51],
    [0.26, 225.07, 1.19, 92.23],
    [0.35, 260.28, 11., 96.41],
    [0.4, 284.16, 27.18, 105.22],
    [0.47, 320.92, 40.8, 125.],
    [0.53, 346.7, 43., 144.],
    [0.57, 360.4, 46.5, 156.],
    [0.61, 372.46, 44.91, 179.],
    [0.68, 392.05, 39.48, 207.],
    [0.8, 410.24, 39.5, 224.],
    [0.94, 412.4, 43.1, 228.],
    [1.12, 410.1, 44.2, 226.],
];
const RELEASE: [[f64; 3]; 13] = [
    [-0.22, 0., 0.],
    [-0.157, -2.23, 0.75],
    [-0.11, -1.75, 1.68],
    [-0.075, -1.31, 0.61],
    [-0.048, -0.01, -2.04],
    [-0.026, 1.01, -3.86],
    [0., 1.2, -1.7],
    [0.025, 0.1, 3.1],
    [0.05, -0.48, 4.07],
    [0.075, -0.4, 2.47],
    [0.11, -0.11, 0.32],
    [0.155, 0.03, -0.19],
    [0.19, 0., 0.],
];

pub fn shaft_frame(t: &[f64]) -> Result<(Vec<M>, Vec<f64>)> {
    let phase = clamped(t, &DELIVERY, 1);
    let off_plane = clamped(t, &DELIVERY, 2);
    let roll = clamped(t, &DELIVERY, 3);
    let (s, c) = 62.5f64.to_radians().sin_cos();
    let base = V::new(0., -s, c);
    let normal = V::new(0., c, s);
    let mut out = Vec::with_capacity(t.len());
    for i in 0..t.len() {
        let (s, c) = phase[i].to_radians().sin_cos();
        let (st, ct) = off_plane[i].to_radians().sin_cos();
        out.push(axes(
            (c * base + s * V::X) * ct + normal * st,
            c * V::X - s * base,
            roll[i].to_radians(),
        )?);
    }
    Ok((out, phase))
}
fn torso(t: &[f64], p: &[Body]) -> Result<(Vec<V>, Vec<World>)> {
    let line_between =
        |a: usize, b: usize| gaussian(&p.iter().map(|row| row[a] - row[b]).collect::<Vec<_>>(), 6.);
    let upper = line_between(6, 10);
    let sy = turn(&upper);
    let hy = turn(&line_between(13, 17));
    let sy0 = sy[..20].iter().sum::<f64>() / 20.;
    let yaw_weight = curve(t, [(-1.3, 0.97), (-0.26, 0.97), (0., 0.87), (0.15, 1.)]);
    let x = curve(
        t,
        [
            (-1.3, 0.016),
            (-0.52, -0.032),
            (-0.35, -0.023),
            (-0.22, 0.005),
            (-0.08, 0.055),
            (0.08, 0.101),
            (0.42, 0.164),
            (0.78, 0.176),
        ],
    );
    let y = curve(
        t,
        [
            (-1.3, 0.897),
            (-0.42, 0.882),
            (-0.15, 0.852),
            (0., 0.864),
            (0.23, 0.907),
            (0.60, 0.932),
        ],
    );
    let z = curve(
        t,
        [
            (-1.3, -0.125),
            (-0.45, -0.132),
            (-0.16, -0.155),
            (0.08, -0.116),
            (0.38, -0.061),
            (0.7, -0.029),
        ],
    );
    let lean = curve(
        t,
        [
            (-1.3, 33.),
            (-0.42, 30.),
            (-0.13, 35.5),
            (0., 34.),
            (0.12, 30.),
            (0.31, 15.),
            (0.60, 6.),
            (0.86, 4.),
        ],
    );
    let side = curve(
        t,
        [
            (-1.3, -4.),
            (-0.49, -6.),
            (-0.28, -7.),
            (-0.08, -12.),
            (0.025, -13.),
            (0.25, -5.),
            (0.56, -6.),
            (0.82, -9.),
        ],
    );
    let offset = curve(
        t,
        [
            (-1.35, 7.6),
            (-1.13, 5.93),
            (-0.78, 2.),
            (-0.40, 2.),
            (-0.12, 1.),
            (0., 6.9),
            (0.11, 7.),
            (0.35, 0.),
            (0.8, 0.),
        ],
    );
    let slant = clamped(t, &RELEASE, 2);
    let yaw = curve(
        t,
        [
            (-1.3, 0.),
            (-0.43, -10.),
            (-0.08, -4.),
            (0.025, 0.),
            (0.14, 21.),
            (0.38, 76.),
            (0.63, 93.),
        ],
    );
    let pitch = curve(
        t,
        [
            (-1.3, 44.),
            (-0.33, 39.),
            (-0.065, 48.),
            (0.04, 45.),
            (0.21, 29.),
            (0.44, 6.),
            (0.65, -1.),
        ],
    );
    let mut root = Vec::with_capacity(t.len());
    let mut world = Vec::with_capacity(t.len());
    for i in 0..t.len() {
        root.push(V::new(x[i], y[i], z[i]));
        let along = |f: f64| {
            V::new(
                (side[i] * f).to_radians().tan(),
                1.,
                (lean[i] * f).to_radians().tan(),
            )
            .normalize()
        };
        let (hy, sy) = (hy[i] - hy[0], (sy[i] - sy0) * yaw_weight[i]);
        let mut r = [M::IDENTITY; 21];
        let up = along(0.51);
        let mut pelvis = line(hy);
        pelvis.y = -pelvis.dot(up) / up.y;
        r[0] = body(pelvis, up)?;
        r[1] = body(line((hy + sy) / 2.), along(1.36))?;
        let (s, c) =
            (upper[i].normalize().y.asin() + (offset[i] + slant[i]).to_radians()).sin_cos();
        let x = (line(sy) * c).with_y(s);
        let y = project(along(1.), x).normalize();
        for j in [2, 5, 9] {
            r[j] = M::from_cols(x, y, x.cross(y));
        }
        r[3] = body(line(yaw[i]), along(0.99))?;
        r[4] = tilt(yaw[i], pitch[i]);
        world.push(r);
    }
    Ok((root, world))
}

fn feet(t: &[f64], root: &mut [V], r: &mut [World]) -> Result<()> {
    let yaw = curve(
        t,
        [
            (-0.11, -8.),
            (0.04, 3.),
            (0.21, 31.),
            (0.42, 70.),
            (0.67, 99.),
        ],
    );
    let pitch = curve(
        t,
        [
            (-0.12, 0.),
            (-0.055, 2.),
            (0., 11.),
            (0.12, 29.),
            (0.31, 52.),
            (0.59, 76.),
            (0.85, 78.),
        ],
    );
    let pivot = V::new(0., -0.07, 0.200);
    let mut ankles = [vec![], vec![]];
    for (i, (k, sign)) in [(13, 1.), (17, -1.)].into_iter().enumerate() {
        let rest = V::new(sign * 0.205, 0.07, 0.);
        for j in 0..t.len() {
            let (yaw, pitch) = if i == 0 {
                (18., 0.)
            } else {
                (yaw[j], pitch[j])
            };
            let q = tilt(yaw, pitch);
            r[j][k + 2] = q;
            r[j][k + 3] = q;
            let mut ankle = rest + r[0][k + 2] * pivot - q * pivot;
            let (s, c) = pitch.to_radians().sin_cos();
            ankle.y = [
                (0., 0.185),
                (0.003, 0.194),
                (0.011, 0.205),
                (0.016, 0.206),
                (0.025, 0.206),
            ]
            .into_iter()
            .map(|(y, z)| (0.07 - y) * c + z * s)
            .fold(f64::NEG_INFINITY, f64::max);
            let hip = r[j][0].x_axis * sign * 0.098;
            let reach = ((THIGH + CALF - 0.003).powi(2)
                - (root[j] + hip - ankle).with_y(0.).length_squared())
            .max(0.1)
            .sqrt();
            root[j].y = root[j].y.min(ankle.y + reach - hip.y);
            ankles[i].push(ankle);
        }
    }
    let heights = gaussian(&root.iter().map(|v| v.y).collect::<Vec<_>>(), 2.);
    for (v, y) in root.iter_mut().zip(heights) {
        v.y = y;
    }
    for (i, (k, sign)) in [(13, 1.), (17, -1.)].into_iter().enumerate() {
        let hips = (0..t.len())
            .map(|j| root[j] + r[j][0].x_axis * sign * 0.098)
            .collect::<Vec<_>>();
        let heading = if i == 0 {
            [12., -5., 22., 31., 27.]
        } else {
            [-12., -16., 29., 60., 78.]
        };
        let times = [-1.3, -0.33, 0., 0.33, 0.75];
        let pole = curve(t, from_fn::<_, 5, _>(|j| (times[j], heading[j])))
            .into_iter()
            .map(|v| M::from_rotation_y(v.to_radians()).z_axis)
            .collect::<Vec<_>>();
        let hints = (0..t.len())
            .map(|j| (hips[j] + ankles[i][j]) * 0.5 + pole[j] * 0.15)
            .collect::<Vec<_>>();
        let links = limb(&hips, &hints, &ankles[i], THIGH, CALF, &pole)?;
        for (row, [a, b, h]) in r.iter_mut().zip(links) {
            for (joint, v) in [(k, a), (k + 1, b)] {
                let (x, y) = (-h, -v.normalize());
                row[joint] = M::from_cols(x, y, x.cross(y));
            }
        }
    }
    Ok(())
}

struct Grasp {
    grip: V,
    shoulders: [V; 2],
    sockets: [V; 2],
}

fn grasp(t: &[f64], p: &[Body], root: &[V], r: &[World], axes: &[M]) -> Result<Vec<Grasp>> {
    let flexion = |k: usize| {
        gaussian(
            &p.iter()
                .map(|row| {
                    let a = (row[k + 1] - row[k]).normalize();
                    let b = (row[k + 2] - row[k + 1]).normalize();
                    a.dot(b).clamp(-1., 1.).acos().to_degrees()
                })
                .collect::<Vec<_>>(),
            5.,
        )
    };
    let (lead, trail) = (flexion(6), flexion(10));
    let front = curve(
        t,
        [
            (-1.3, 6.),
            (-0.67, 5.),
            (-0.22, 3.),
            (0., 4.),
            (0.15, 3.),
            (0.36, 1.),
            (0.62, 23.),
            (0.78, 32.),
            (1.05, 30.),
        ],
    );
    let rear = curve(
        t,
        [
            (-1.3, 9.),
            (-0.64, 5.),
            (-0.30, 8.),
            (-0.16, 4.),
            (0., -3.),
            (0.062, -7.),
            (0.11, 1.),
            (0.35, -1.),
            (0.62, -9.),
            (0.84, -6.),
        ],
    );
    let release = clamped(t, &RELEASE, 1);
    let reach = curve(
        t,
        [
            (-1.35, 0.134),
            (-1.12, 0.17),
            (-0.84, 0.13),
            (-0.54, 0.05),
            (-0.25, 0.),
            (0.22, 0.),
        ],
    );
    let seat = curve(
        t,
        [
            (-1.35, 0.150),
            (-1.13, 0.150),
            (-0.75, 0.),
            (-0.30, 0.),
            (-0.10, 0.185),
            (0., 0.185),
            (0.10, 0.),
        ],
    );
    let wrap = curve(t, [(0.43, 0.), (0.67, 0.076), (0.80, 0.132), (1.12, 0.157)]);
    let radius =
        |a: f64| (UPPER.powi(2) + LOWER.powi(2) + 2. * UPPER * LOWER * a.to_radians().cos()).sqrt();
    let mut result = Vec::with_capacity(t.len());
    let mut poles = Vec::new();
    let mut circles = Vec::new();
    for i in 0..p.len() {
        let body = positions(root[i], &r[i]);
        let shoulders = [body[6], body[10]];
        let sockets = WRISTS.map(|w| axes[i] * w);
        let [left, right] = from_fn(|j| shoulders[j] - sockets[j]);
        let l = radius(lead[i] * 0.93 + front[i]);
        let h = radius(trail[i] * 1.02 + rear[i] + release[i]);
        let mut desired = (left
            + right
            + l * (p[i][8] - p[i][6]).normalize()
            + h * (p[i][12] - p[i][10]).normalize())
            / 2.;
        desired.z += reach[i] + seat[i] + wrap[i];
        let length = left.distance(right);
        let axis = (right - left) / length;
        let s = (l * l - h * h + length * length) / (2. * length);
        let height = (l * l - s * s).sqrt();
        if !height.is_finite() {
            return Err("paired wrist targets outside shared reach".into());
        }
        poles.push(desired - left);
        circles.push((axis, height));
        result.push(Grasp {
            grip: left + axis * s,
            shoulders,
            sockets,
        });
    }
    for ((frame, (axis, height)), pole) in result.iter_mut().zip(circles).zip(gaussian(&poles, 4.))
    {
        frame.grip += height * project(pole, axis).normalize();
    }
    Ok(result)
}
fn arms(p: &[Body], r: &mut [World], g: &[Grasp], t: &[f64]) -> Result<()> {
    let elbow = curve(t, [(0.40, 0.), (0.61, 0.048), (0.80, 0.135), (1.12, 0.135)]);
    for (i, k) in [6, 10].into_iter().enumerate() {
        let sign = 1. - 2. * i as f64;
        let observed = p
            .iter()
            .map(|v| project(v[k + 1] - v[k], (v[k + 2] - v[k]).normalize()))
            .collect::<Vec<_>>();
        let mut shoulders = vec![];
        let mut wrists = vec![];
        let mut hints = vec![];
        let mut fallback = vec![];
        for (j, mut pole) in gaussian(&observed, 7.).into_iter().enumerate() {
            let chest = r[j][2].z_axis;
            if i == 0 {
                pole -= 0.055 * chest;
            } else {
                pole.z -= elbow[j];
            }
            let shoulder = g[j].shoulders[i];
            let wrist = g[j].grip + g[j].sockets[i];
            shoulders.push(shoulder);
            wrists.push(wrist);
            hints.push((shoulder + wrist) * 0.5 + 0.13 * pole.normalize());
            fallback.push(-chest);
        }
        let links = limb(&shoulders, &hints, &wrists, UPPER, LOWER, &fallback)?;
        for (row, [a, b, _]) in r.iter_mut().zip(links) {
            let mut parent = row[2];
            for (j, v) in [(k, a), (k + 1, b)] {
                let start = parent.x_axis;
                let end = sign * v.normalize();
                let cos = start.dot(end);
                if cos < -0.99999 {
                    return Err("ambiguous upper arm rotation".into());
                }
                let cross = start.cross(end);
                let q = DQuat::from_xyzw(cross.x, cross.y, cross.z, 1. + cos).normalize();
                parent = M::from_quat(q) * parent;
                row[j] = parent;
            }
        }
    }
    Ok(())
}

pub struct Swing {
    pub body: Vec<Body>,
    pub world: Vec<World>,
    pub grip: Vec<V>,
    pub axes: Vec<M>,
    pub phase: Vec<f64>,
}
pub fn solve(t: &[f64], p: &[Body], head: &[V]) -> Result<Swing> {
    if t.len() < 530
        || p.len() != t.len()
        || head.is_empty()
        || p.iter().flatten().chain(head).any(|v| !v.is_finite())
        || t.iter()
            .enumerate()
            .any(|(i, &x)| !x.is_finite() || (x - (i as f64 - 324.) / FPS).abs() > 1e-8)
    {
        return Err("expected a complete 240 Hz reference and clubhead in metres".into());
    }
    let (mut root, mut world) = torso(t, p)?;
    let (axes, phase) = shaft_frame(t)?;
    let trial = grasp(t, p, &root, &world, &axes)?;
    let sole = |i: usize| {
        trial[i].grip.y
            + head
                .iter()
                .map(|&v| axes[i].row(1).dot(v))
                .fold(f64::INFINITY, f64::min)
    };
    let hit = 0.003 - sole(IMPACT);
    let start = 0.003 - sole(0);
    let lift = curve(t, [(-1.35, 1.), (-1.24, 1.), (-0.95, 0.)]);
    for (i, v) in root.iter_mut().enumerate() {
        v.y += hit * (-(t[i] / 0.11).powi(2)).exp() + start * lift[i];
    }
    feet(t, &mut root, &mut world)?;
    let solution = grasp(t, p, &root, &world, &axes)?;
    arms(p, &mut world, &solution, t)?;
    let mut body = Vec::with_capacity(t.len());
    for (i, g) in solution.iter().enumerate() {
        world[i][8] = axes[i];
        world[i][12] = axes[i];
        let poses = positions(root[i], &world[i]);
        if poses.iter().any(|v| !v.is_finite())
            || [8, 12]
                .into_iter()
                .zip(g.sockets)
                .any(|(k, s)| !poses[k].abs_diff_eq(g.grip + s, 1e-6))
        {
            return Err("could not seat both hands on grip".into());
        }
        body.push(poses);
    }
    let grip = solution.iter().map(|frame| frame.grip).collect();
    Ok(Swing {
        body,
        world,
        grip,
        axes,
        phase,
    })
}

impl Swing {
    pub fn landmarks(&self) -> Result<[usize; 10]> {
        let hit = IMPACT;
        let top = (0..self.phase.len())
            .min_by(|&i, &j| self.phase[i].total_cmp(&self.phase[j]))
            .ok_or("missing swing phase")?;
        let nearest = |lo: usize, hi: usize, shaft: bool| {
            let absolute = |i: usize| {
                if shaft {
                    self.axes[i].z_axis.y.abs()
                } else {
                    (self.body[i][8].y - self.body[i][6].y).abs()
                }
            };
            (lo..hi)
                .min_by(|&i, &j| absolute(i).total_cmp(&absolute(j)))
                .ok_or("missing phase interval")
        };
        let key2 = nearest(0, top, true)?;
        let key6 = nearest(top, hit, true)?;
        let key8 = nearest(hit, hit + 36, true)?;
        let events = [
            0,
            key2,
            nearest(key2 + 1, top, false)?,
            top,
            nearest(top + 1, key6, false)?,
            key6,
            hit,
            key8,
            nearest(key8 + 1, hit + 72, false)?,
            self.body.len() - 1,
        ];
        if events.windows(2).any(|w| w[0] >= w[1]) {
            return Err("unordered phase markers".into());
        }
        Ok(events)
    }
    pub fn shot(&self, events: &[usize; 10]) -> Result<Value> {
        let i = events[6];
        let center = self.grip[i] + self.axes[i] * sweet_spot("7i", false)?;
        let normal = self.axes[i] * face("7i", false)?.1.row(0);
        let ball = ball_center(center, normal)?;
        let (se, ce) = 18.7f64.to_radians().sin_cos();
        let (sr, cr) = 2.9f64.to_radians().sin_cos();
        Ok(
            json!({"ball_m":ball.to_array(),"velocity_mps":[38.8*ce*cr,38.8*se,38.8*ce*sr],"fps":240,"impact":i,"top":events[3]}),
        )
    }
}
pub fn ball_center(face: V, normal: V) -> Result<V> {
    let horizontal = normal.with_y(0.);
    let center = face.with_y(RADIUS)
        + horizontal * ((RADIUS - normal.y * (RADIUS - face.y)) / horizontal.length_squared());
    if !center.is_finite() {
        return Err("cannot seat ball on horizontal face".into());
    }
    Ok(center)
}
fn capture(events: &[usize; 10]) -> Value {
    let k = events[6];
    let keys = (0..=events[9])
        .step_by(4)
        .chain((k - 80..k + 78).step_by(2))
        .chain(k - 40..k + 29)
        .chain(events.iter().copied())
        .collect::<BTreeSet<_>>();
    json!({"keys":keys,"views":{
        "front":{"eye":[-0.06,1.08,9],"aim":[-0.06,1.08,0],"span":2.96},
        "line":{"eye":[-9,1.08,0.12],"aim":[0,1.08,0.12],"span":2.72},
        "angle":{"eye":[-6.6,3.15,5.3],"aim":[0,1.12,0.05],"span":2.95}
    }})
}
pub fn build(input: &Path, dest: &Path) -> Result<Value> {
    let (t, p) = source::read_track(input, "t", "xyz")?;
    let model = dest.join("assets/blue_R.usdc");
    let tool = dest.join("assets/7i_R.usdc");
    let path = dest.join("animated/Iron.usdc");
    if [
        "shot.json",
        "events.json",
        "capture.json",
        "animated/Iron.usdc",
    ]
    .iter()
    .any(|file| dest.join(file).exists())
    {
        return Err("expected a fresh swing study".into());
    }
    let swing = solve(&t, &p, &export::head_vertices(&tool)?)?;
    let keys = swing.landmarks()?;
    let events = Value::Object(
        keys.into_iter()
            .enumerate()
            .map(|(i, tick)| (format!("P{}", i + 1), json!(tick)))
            .collect(),
    );
    let shot = swing.shot(&keys)?;
    export::write(
        &path,
        &model,
        &tool,
        FPS,
        &swing.body,
        &swing.world,
        &swing.grip,
        &swing.axes,
    )?;
    write(&dest.join("shot.json"), &shot)?;
    write(&dest.join("events.json"), &events)?;
    write(&dest.join("capture.json"), &capture(&keys))?;
    Ok(json!({"events":events,"shot":shot}))
}
pub fn run(command: &str, args: &[String]) -> Result<()> {
    let [src, dest] = args else {
        return Err("expected swing-source TRACK OUTPUT or swing-axis NORMALIZED STUDY".into());
    };
    match command {
        "swing-source" => source::prepare(Path::new(src), Path::new(dest)),
        "swing-axis" => {
            println!("{}", build(Path::new(src), Path::new(dest))?);
            Ok(())
        }
        _ => Err("unknown swing study command".into()),
    }
}

#[cfg(test)]
mod tests;
