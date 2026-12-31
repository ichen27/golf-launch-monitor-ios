//! Fixed Y-up humanoid. Shoulder and hip midpoints determine the trunk.
//! The bend plane is transported continuously across extension.
use super::*;
use std::{
    array::from_fn,
    f64::consts::{PI, TAU},
};
pub type Landmarks = [V; 33];
pub const UPPER: f64 = 0.326;
pub const LOWER: f64 = 0.273;
pub const THIGH: f64 = 0.44;
pub const CALF: f64 = 0.43;

pub(crate) fn gaussian<T>(values: &[T], sigma: f64) -> Vec<T>
where
    T: Copy + std::ops::Mul<f64, Output = T> + std::ops::Add<Output = T>,
{
    if sigma <= 0. {
        return values.to_vec();
    }
    let half = (4. * sigma + 0.5) as isize;
    let mut taps: Vec<_> = (-half..=half)
        .map(|i| (-0.5 * (i as f64 / sigma).powi(2)).exp())
        .collect();
    let norm = taps.iter().sum::<f64>();
    taps.iter_mut().for_each(|v| *v /= norm);
    (0..values.len())
        .map(|i| {
            taps.iter()
                .enumerate()
                .map(|(k, &weight)| {
                    let at = (i as isize + k as isize - half).clamp(0, values.len() as isize - 1);
                    values[at as usize] * weight
                })
                .reduce(|s, v| s + v)
                .unwrap()
        })
        .collect()
}
pub(super) fn linear<T>(data: &[(usize, T)], key: usize) -> T
where
    T: Copy + std::ops::Mul<f64, Output = T> + std::ops::Add<Output = T>,
{
    let i = data.partition_point(|(k, _)| *k < key);
    if i == 0 {
        return data[0].1;
    }
    if i == data.len() {
        return data[i - 1].1;
    }
    let (a, x) = data[i - 1];
    let (b, y) = data[i];
    let t = (key - a) as f64 / (b - a) as f64;
    x * (1. - t) + y * t
}
pub(super) fn unwrap(prev: f64, angle: f64) -> f64 {
    prev + (angle - prev + PI).rem_euclid(TAU) - PI
}
fn project(v: V, axis: V) -> V {
    v - axis * v.dot(axis)
}
fn continuous_pole(axis: &[V], bend: &mut [V]) {
    let mut roll = vec![0.; bend.len()];
    for i in 1..bend.len() {
        let cross = axis[i - 1].cross(axis[i]);
        let turn = cross.cross(bend[i - 1]);
        let prev =
            bend[i - 1] + turn + cross.cross(turn) / (1. + axis[i - 1].dot(axis[i])).max(1e-9);
        roll[i] = roll[i - 1] + prev.cross(bend[i]).dot(axis[i]).atan2(prev.dot(bend[i]));
    }
    for (i, angle) in gaussian(&roll, 1.5).into_iter().enumerate() {
        let (s, c) = (angle - roll[i]).sin_cos();
        bend[i] = bend[i] * c + axis[i].cross(bend[i]) * s;
    }
}

pub fn grip(shoulders: &[[V; 2]], wrists: &[[V; 2]]) -> Result<Vec<[V; 2]>> {
    if shoulders.len() != wrists.len() {
        return Err("expected one shoulder pair per wrist pair".into());
    }
    let reach = UPPER + LOWER - 1e-5;
    let clamp = |p: V, c: V| c + (p - c) * (reach / p.distance(c).max(1e-9)).min(1.);
    let mut result = vec![];
    let mut displacements = vec![];
    let mut centers = vec![];
    for (&s, &w) in shoulders.iter().zip(wrists) {
        let mid = (w[0] + w[1]) / 2.;
        let d = w.map(|v| v - mid);
        let [a, b] = [s[0] - d[0], s[1] - d[1]];
        let p = clamp(mid, a);
        let mut q = if p.distance(b) <= reach {
            p
        } else {
            clamp(mid, b)
        };
        if q.distance(a) > reach + 1e-9 {
            let center = (a + b) / 2.;
            let axis = a - b;
            if axis.length() >= 2. * reach {
                return Err("wrist separation exceeds reach".into());
            }
            let radial = unit(project(mid - center, unit(axis)?))?;
            q = center + (reach.powi(2) - 0.25 * axis.length_squared()).sqrt() * radial;
        }
        result.push(q);
        displacements.push(d);
        centers.push([a, b]);
    }
    for side in 0..2 {
        let radii: Vec<_> = result
            .iter()
            .zip(&centers)
            .map(|(a, b)| a.distance(b[side]))
            .collect();
        if radii.iter().all(|&r| r >= 0.30) {
            continue;
        }
        let mut directions: Vec<_> = result
            .iter()
            .zip(&centers)
            .zip(&radii)
            .map(|((&v, c), &r)| if r > 1e-8 { (v - c[side]) / r } else { -V::Y })
            .collect();
        for _ in 0..4 {
            let mut previous = V::ZERO;
            for i in 0..directions.len() {
                let a = directions[i];
                let step = if let Some(&b) = directions.get(i + 1) {
                    let cross = a.cross(b);
                    let s = cross.length();
                    cross * (s.atan2(a.dot(b)) / s.max(1e-8))
                } else {
                    V::ZERO
                };
                let turn = step - previous;
                let weight = ((0.30 - radii[i]) / 0.10).clamp(0., 1.);
                let gain = 0.24 * weight * (turn.length() / 0.4).min(1.);
                directions[i] = Q::from_scaled_axis(turn * gain) * a;
                previous = step;
            }
        }
        for i in 0..result.len() {
            result[i] = centers[i][side] + directions[i] * radii[i];
        }
    }
    Ok(result
        .into_iter()
        .zip(centers)
        .zip(displacements)
        .map(|((mut p, c), d)| {
            for v in c {
                p = clamp(p, v);
            }
            for v in c {
                let r = p.distance(v);
                if r < 0.10 {
                    p = v + 0.10 * if r > 1e-8 { (p - v) / r } else { -V::Y };
                }
            }
            d.map(|x| p + x)
        })
        .collect())
}

pub fn limb(
    start: &[V],
    hint: &[V],
    target: &[V],
    upper: f64,
    lower: f64,
    pole: &[V],
) -> Result<Vec<[V; 3]>> {
    if [hint.len(), target.len(), pole.len()]
        .iter()
        .any(|&n| n != start.len())
    {
        return Err("misaligned limb inputs".into());
    }
    let axes = start
        .iter()
        .zip(target)
        .map(|(&a, &b)| unit(b - a))
        .collect::<Result<Vec<_>>>()?;
    let valid: Vec<_> = axes
        .iter()
        .enumerate()
        .filter_map(|(i, &axis)| {
            let v = project(hint[i] - start[i], axis);
            (v.length() > 0.035).then_some((i, v))
        })
        .collect();
    let mut bend = vec![];
    for (i, &axis) in axes.iter().enumerate() {
        let candidate = if valid.is_empty() {
            pole[i]
        } else {
            linear(&valid, i)
        };
        let mut v = project(candidate, axis);
        if v.length() <= 1e-5 {
            let fallback = [V::X, V::Y, V::Z]
                .into_iter()
                .min_by(|a, b| axis.dot(*a).abs().total_cmp(&axis.dot(*b).abs()))
                .unwrap();
            v = project(fallback, axis);
        }
        bend.push(unit(v)?);
    }
    continuous_pole(&axes, &mut bend);
    axes.iter()
        .enumerate()
        .map(|(i, &axis)| {
            let d = start[i]
                .distance(target[i])
                .clamp((upper - lower).abs() + 1e-5, upper + lower - 1e-5);
            let along = (upper * upper - lower * lower + d * d) / (2. * d);
            let height = (upper * upper - along * along).max(0.).sqrt();
            let first = along * axis + height * bend[i];
            Ok([first, d * axis - first, unit(axis.cross(bend[i]))?])
        })
        .collect()
}

pub fn foot_pitch(toe: &[V]) -> Vec<f64> {
    gaussian(
        &toe.iter()
            .map(|v| (-v.y).atan2(v.x.hypot(v.z).max(1e-6)))
            .collect::<Vec<_>>(),
        1.,
    )
}
pub(crate) fn body(left: V, up: V) -> Result<M> {
    let y = unit(up)?;
    let x = unit(project(left, y))?;
    Ok(M::from_cols(x, y, x.cross(y)))
}
pub struct Trunk {
    pub root: V,
    pub torso: V,
    pub pelvis: M,
    pub chest: M,
}
pub fn trunk_frames(points: &[Landmarks]) -> Result<Vec<Trunk>> {
    let mut rows = vec![];
    for p in points {
        let root = 0.5 * (p[23] + p[24]);
        let torso = 0.5 * (p[11] + p[12]) - root;
        rows.push(Trunk {
            root,
            torso,
            pelvis: body(p[23] - p[24], torso)?,
            chest: body(p[11] - p[12], torso)?,
        });
    }
    let axis: Vec<_> = rows.iter().map(|v| v.chest.y_axis).collect();
    for chest in [true, false] {
        let mut x: Vec<_> = rows
            .iter()
            .map(|r| if chest { r.chest } else { r.pelvis }.x_axis)
            .collect();
        continuous_pole(&axis, &mut x);
        for (r, x) in rows.iter_mut().zip(x) {
            let basis = if chest { &mut r.chest } else { &mut r.pelvis };
            basis.x_axis = x;
            basis.z_axis = x.cross(basis.y_axis);
        }
    }
    Ok(rows)
}

pub fn orientations(points: &[Landmarks]) -> Result<(Vec<V>, Vec<World>)> {
    let trunk = trunk_frames(points)?;
    let mut world = vec![[M::IDENTITY; 21]; points.len()];
    let mut shoulders = vec![];
    let mut wrists = vec![];
    let mut angle = 0.;
    for (i, (p, t)) in points.iter().zip(&trunk).enumerate() {
        let twist = t.pelvis.transpose() * t.chest;
        angle = unwrap(angle, twist.z_axis.x.atan2(twist.x_axis.x));
        let w = &mut world[i];
        w[0] = t.pelvis;
        w[1] = t.pelvis * M::from_rotation_y(0.5 * angle);
        w[2] = t.chest;
        let ears = 0.5 * (p[7] + p[8]);
        let neck = ears - 0.5 * (p[11] + p[12]);
        w[3] = body(
            t.chest.x_axis,
            if neck.length() > 0.06 { neck } else { t.torso },
        )?;
        let across = p[7] - p[8];
        let up = (p[0] - ears).cross(across);
        w[4] = if up.length() > 0.001 && across.length() > 0.045 {
            body(across, up)?
        } else {
            body(t.chest.x_axis, t.torso)?
        };
        let pos = t.root + 0.52 * t.chest.y_axis;
        shoulders.push([1., -1.].map(|s| pos + 0.195 * s * t.chest.x_axis));
        wrists.push([p[15], p[16]]);
    }
    let hands = grip(&shoulders, &wrists)?;
    let take = |j: usize| points.iter().map(|p| p[j]).collect::<Vec<_>>();
    for (side, sign) in [(0, 1.), (1, -1.)] {
        let arm = 5 + 4 * side;
        let leg = 13 + 4 * side;
        let arms = limb(
            &shoulders.iter().map(|p| p[side]).collect::<Vec<_>>(),
            &take(13 + side),
            &hands.iter().map(|p| p[side]).collect::<Vec<_>>(),
            UPPER,
            LOWER,
            &trunk.iter().map(|t| -t.chest.z_axis).collect::<Vec<_>>(),
        )?;
        let legs = limb(
            &trunk
                .iter()
                .map(|t| t.root + sign * 0.098 * t.pelvis.x_axis)
                .collect::<Vec<_>>(),
            &take(25 + side),
            &take(27 + side),
            THIGH,
            CALF,
            &trunk.iter().map(|t| t.pelvis.z_axis).collect::<Vec<_>>(),
        )?;
        let toe: Vec<_> = points.iter().map(|p| p[31 + side] - p[29 + side]).collect();
        let pitch = foot_pitch(&toe);
        let mut measured = vec![];
        let mut yaw = 0.;
        for (i, v) in toe.iter().enumerate() {
            if v.x.hypot(v.z) > 0.045 {
                yaw = unwrap(yaw, v.x.atan2(v.z));
                measured.push((i, yaw));
            }
        }
        let angles = if measured.is_empty() {
            vec![0.; points.len()]
        } else {
            gaussian(
                &(0..points.len())
                    .map(|i| linear(&measured, i))
                    .collect::<Vec<_>>(),
                1.35,
            )
        };
        for (i, w) in world.iter_mut().enumerate() {
            w[arm] = trunk[i].chest;
            let [a, b, hinge] = arms[i];
            for (j, d) in [a, b].into_iter().enumerate() {
                let x = sign * unit(d)?;
                let y = sign * hinge;
                w[arm + j + 1] = M::from_cols(x, y, x.cross(y));
            }
            let p = points[i];
            let palm = 0.5 * (p[17 + side] + p[19 + side]) - p[15 + side];
            let forward = unit(b)?;
            let aim = palm / palm.length().max(0.04);
            let axis = forward.cross(aim);
            let q = Q::from_xyzw(axis.x, axis.y, axis.z, 1. + forward.dot(aim).max(0.)).normalize();
            w[arm + 3] = M::from_quat(q) * w[arm + 2];
            let [a, b, h] = legs[i];
            for (j, d) in [a, b].into_iter().enumerate() {
                let x = -h;
                let y = -unit(d)?;
                w[leg + j] = M::from_cols(x, y, x.cross(y));
            }
            w[leg + 2] = M::from_rotation_y(angles[i]) * M::from_rotation_x(pitch[i]);
            w[leg + 3] = w[leg + 2];
        }
    }
    for j in [4, 8, 12] {
        let mut prev = Q::IDENTITY;
        let local: Vec<_> = world
            .iter()
            .map(|w| {
                let mut q = Q::from_mat3(&(w[PARENT[j]].transpose() * w[j]));
                if prev.dot(q) < 0. {
                    q = -q;
                }
                prev = q;
                q
            })
            .collect();
        for (w, q) in world.iter_mut().zip(gaussian(&local, 1.35)) {
            w[j] = w[PARENT[j]] * M::from_quat(q.normalize());
        }
    }
    Ok((trunk.iter().map(|t| t.root).collect(), world))
}

pub fn positions(root: V, world: &World) -> Body {
    let mut points = [root; 21];
    let offsets = offsets();
    for i in 1..21 {
        let parent = PARENT[i];
        points[i] = points[parent] + world[parent] * offsets[i];
    }
    points
}
pub(super) fn local(w: &World) -> World {
    from_fn(|i| {
        if i == 0 {
            w[0]
        } else {
            w[PARENT[i]].transpose() * w[i]
        }
    })
}

pub(super) mod output;
pub use output::export_clip;
pub mod bind;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod binding_tests;

pub mod pose;

pub mod library;
