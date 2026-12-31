//! Retiming and stance solve in the Y-up rig. All joints and both hands
//! move with the grip, including at address and on the follow-through.
use super::*;
use crate::{
    motion::{fk, read_body_range, Body, Pose, PARENT, WRISTS},
    pilot::tool::{self, Tool},
};
use glam::{DMat3 as M, DQuat as Q};

pub const N: usize = 593;
pub const RATES: [f64; 4] = [1.10, 0.82, 1.32, 0.98];
pub const AIMS: [f64; 4] = [0., -4., 4., -2.25];

pub fn clock(rate: f64) -> Result<Vec<f64>> {
    let ticks = (0..N)
        .map(|i| {
            let delta = i as f64 - IMPACT as f64;
            let span = if i < IMPACT { IMPACT } else { N - 1 - IMPACT } as f64;
            i as f64 + (rate - 1.) * delta * (1. - (delta / span).powi(2)).powi(2)
        })
        .collect::<Vec<_>>();
    if ticks.iter().any(|v| !v.is_finite()) || ticks.windows(2).any(|t| t[1] <= t[0]) {
        return Err("invalid retiming".into());
    }
    Ok(ticks)
}

pub(super) struct Source {
    joints: Vec<Body>,
    gear: Tool,
}
impl Source {
    pub(super) fn read(path: &Path) -> Result<Self> {
        let layer = tool::usdcat(path, None)?;
        let joints = read_body_range(&layer, 0, N)?;
        let gear = Tool::parse(&layer)?;
        Ok(Self { joints, gear })
    }
    pub(super) fn local(&self, t: f64) -> Result<Body> {
        if !(0.0..=(N - 1) as f64).contains(&t) {
            return Err("swing sample outside source motion".into());
        }
        let i = t as usize;
        let j = (i + 1).min(N - 1);
        let dt = t.fract();
        let mut local = self.joints[i];
        for (x, y) in local.iter_mut().zip(self.joints[j]) {
            x.p = x.p.lerp(y.p, dt);
            x.q = x.q.slerp(y.q, dt);
        }
        Ok(local)
    }
    pub(super) fn sample(&self, t: f64) -> Result<Frame> {
        let gear = self.gear.at(t)?;
        Ok(Frame {
            body: fk(&self.local(t)?),
            grip: Pose {
                p: gear.w_axis.truncate(),
                q: Q::from_mat4(&gear).normalize(),
            },
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub(super) body: Body,
    pub(super) grip: Pose,
}
fn lowest(points: &[V], row: V) -> f64 {
    points
        .iter()
        .map(|p| p.dot(row))
        .fold(f64::INFINITY, f64::min)
}
fn project(v: V, axis: V) -> V {
    v - axis * v.dot(axis)
}

/// Fill the bend direction across nearly straight poses, parallel-transport
/// it down the changing limb axis and smooth the unwrapped twist.
fn knees(keys: &mut [Frame], k: usize, dy: f64) -> Result<()> {
    let mut axes = Vec::new();
    let mut poles = Vec::new();
    let mut good = Vec::new();
    for (i, f) in keys.iter().enumerate() {
        let hip = f.body[k].p + V::Y * dy;
        let axis = (f.body[k + 2].p - hip).normalize();
        let pole = project(f.body[k + 1].p - hip, axis);
        if pole.length() > 0.035 {
            good.push(i);
        }
        axes.push(axis);
        poles.push(pole);
    }
    let mut bend = Vec::new();
    let mut rolls = vec![0.];
    for (i, &axis) in axes.iter().enumerate() {
        let j = good.partition_point(|&index| index < i);
        let pole = match (j.checked_sub(1).map(|n| good[n]), good.get(j)) {
            (Some(a), Some(&b)) => poles[a].lerp(poles[b], (i - a) as f64 / (b - a) as f64),
            (Some(a), None) => poles[a],
            (None, Some(&b)) => poles[b],
            _ => V::Z,
        };
        let mut b = project(pole, axis);
        if b.length() <= 1e-5 {
            let fallback = [V::X, V::Y, V::Z]
                .into_iter()
                .min_by(|a, b| axis.dot(*a).abs().total_cmp(&axis.dot(*b).abs()))
                .unwrap();
            b = project(fallback, axis);
        }
        bend.push(b.normalize());
        if i > 0 {
            let v = axes[i - 1].cross(axis);
            let turn = v.cross(bend[i - 1]);
            let prev = bend[i - 1] + turn + v.cross(turn) / (1. + axes[i - 1].dot(axis)).max(1e-9);
            rolls.push(rolls[i - 1] + prev.cross(bend[i]).dot(axis).atan2(prev.dot(bend[i])));
        }
    }
    let window = (-6i32..=6)
        .map(|d| (d, (-0.5 * (d as f64 / 1.5).powi(2)).exp()))
        .collect::<Vec<_>>();
    let sum = window.iter().map(|p| p.1).sum::<f64>();
    for (i, frame) in keys.iter_mut().enumerate() {
        let twist = window
            .iter()
            .map(|(d, w)| w * rolls[(i as i32 + d).clamp(0, N as i32 - 1) as usize])
            .sum::<f64>()
            / sum
            - rolls[i];
        let axis = axes[i];
        let pole = bend[i] * twist.cos() + axis.cross(bend[i]) * twist.sin();
        let distance = frame.body[k + 2]
            .p
            .distance(frame.body[k].p + V::Y * dy)
            .clamp(0.01001, 0.86999);
        let along = (0.44f64.powi(2) - 0.43f64.powi(2) + distance * distance) / (2. * distance);
        let first = axis * along + pole * (0.44f64.powi(2) - along * along).max(0.).sqrt();
        let x = -axis.cross(pole).normalize();
        for (j, segment) in [(k, first), (k + 1, distance * axis - first)] {
            let y = -segment.normalize();
            let q = Q::from_mat3(&M::from_cols(x, y, x.cross(y))).normalize();
            if !q.is_finite() {
                return Err("invalid leg posture".into());
            }
            frame.body[j].q = q;
        }
    }
    Ok(())
}

pub(super) struct Motion<'a> {
    pub(super) club: &'a str,
    pub(super) rate: f64,
    pub(super) aim: f64,
    pub(super) ball: V,
    pub(super) sole: f64,
    pub(super) vertices: &'a [V],
}
impl Motion<'_> {
    pub(super) fn solve(&self, source: &Source) -> Result<Vec<Frame>> {
        if !(0.0..=0.025).contains(&self.sole) || self.vertices.is_empty() {
            return Err("invalid target sole height or empty head".into());
        }
        let mut keys = clock(self.rate)?
            .into_iter()
            .map(|t| source.sample(t))
            .collect::<Result<Vec<_>>>()?;
        let hit = keys[IMPACT];
        let g = hit.grip;
        let mut dy = self.sole - (g.p.y + lowest(self.vertices, g.q.inverse() * V::Y));
        if dy > 0.001 {
            let spine = hit.body[1].p;
            let height = |a: f64| {
                let turn = Q::from_rotation_x(a);
                spine.y
                    + (turn * (g.p - spine)).y
                    + lowest(self.vertices, (turn * g.q).inverse() * V::Y)
                    - self.sole
            };
            let (mut left, mut right) = (-26f64.to_radians(), 0.);
            if height(left) * height(right) > 0. {
                return Err("shaft clearance outside available spine tilt".into());
            }
            for _ in 0..56 {
                let mid = (left + right) * 0.5;
                if height(mid).is_sign_positive() == height(left).is_sign_positive() {
                    left = mid;
                } else {
                    right = mid;
                }
            }
            let turn = Q::from_rotation_x((left + right) * 0.5);
            for frame in &mut keys {
                let center = frame.body[1].p;
                for joint in &mut frame.body[1..13] {
                    joint.q = turn * joint.q;
                }
                frame.grip.p = center + turn * (frame.grip.p - center);
                frame.grip.q = turn * frame.grip.q;
            }
            dy = 0.;
        }
        for frame in &mut keys {
            frame.grip.p.y += dy;
            frame.body[0].p.y += dy;
        }
        for k in [13, 17] {
            knees(&mut keys, k, dy)?;
        }
        let (center, basis) = face(self.club, false)?;
        let g = keys[IMPACT].grip;
        let normal = g.q * basis.row(0);
        let origin = g.point(center);
        let xz = V::new(normal.x, 0., normal.z);
        let pivot = V::new(origin.x, self.ball.y, origin.z)
            + xz * ((RADIUS - normal.y * (self.ball.y - origin.y)) / xz.length_squared());
        let turn = Q::from_rotation_y(-self.aim.to_radians());
        let offsets = crate::video_club::offsets();
        for f in &mut keys {
            let ankles = [f.body[15].p, f.body[19].p];
            for i in 1..21 {
                let parent = f.body[PARENT[i]];
                f.body[i].p = parent.point(offsets[i]);
            }
            if !ankles[0].abs_diff_eq(f.body[15].p, 1e-5)
                || !ankles[1].abs_diff_eq(f.body[19].p, 1e-5)
            {
                return Err("ankle moved during club refit".into());
            }
            for p in f.body.iter_mut().chain([&mut f.grip]) {
                p.p = turn * (p.p - pivot) + self.ball;
                p.q = turn * p.q;
            }
        }
        Ok(keys)
    }
}

pub(super) fn validate_frames(frames: &[Frame], vertices: &[V]) -> Result<(f64, f64)> {
    let mut max_gap = 0f64;
    let mut min_sole = f64::INFINITY;
    for frame in frames {
        let grip = frame.grip;
        for (i, local) in [8, 12].into_iter().zip(WRISTS) {
            max_gap = max_gap.max(frame.body[i].p.distance(grip.point(local)));
        }
        min_sole = min_sole.min(grip.p.y + lowest(vertices, grip.q.inverse() * V::Y));
    }
    if !min_sole.is_finite() || !max_gap.is_finite() || max_gap > 0.0004 || min_sole < 0. {
        return Err(format!(
            "wrist gap {max_gap} m or minimum sole {min_sole} m outside tolerance"
        )
        .into());
    }
    Ok((max_gap * 1000., min_sole * 1000.))
}
