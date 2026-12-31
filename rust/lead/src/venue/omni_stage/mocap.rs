//! Private, one-track joint transfer. Translation and rotation are fitted to
//! the modelled rig in memory. No raw tracks appear in the rendering request.
use super::{
    motion::invert,
    reference::{self, median, smooth},
    scenes::SceneSwing,
    M, V,
};
use crate::venue::omni_render::whole::{bend, ease, Body, Motion};
use dimple_ios_tools::Result;
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};
mod track;
pub use track::{prepare, Positions, Rotations, Track};
mod timing;
pub use timing::{match_timing, phase_clock, reference_arc, Clock};
pub fn load_track(path: &Path) -> Result<Track> {
    use reference::{field, local, manifest, Capture, QUATS, STREAM};
    let (root, rows) = manifest(path)?;
    let mut selected = None;
    for row in &rows {
        if field(row, "club")? != "7-iron"
            || field(row, "license")? != "CC0-1.0"
            || field(row, "clock_or_track_flags")? != "none"
            || field(row, "imc_delta_max_ms")?.parse::<f64>()? > 22.
        {
            continue;
        }
        let f = Capture::open(&local(&root, row, "imc_file")?)?;
        if f.values(STREAM, "time_s")? != f.values(QUATS, "time_s")? {
            continue;
        }
        let (t, mut p) = f.positions(field(row, "front_impact_unix_s")?.parse()?)?;
        for v in p.iter_mut().flatten() {
            *v /= 100.
        }
        let (shape, raw) = f.values(QUATS, "data")?;
        if shape != [t.len(), 84] {
            continue;
        }
        let q = raw
            .as_chunks::<84>()
            .0
            .iter()
            .map(|part| std::array::from_fn(|k| std::array::from_fn(|j| part[4 * k + j])))
            .collect::<Vec<Rotations>>();
        if let Ok(track) = prepare(&t, &p, &q) {
            if selected.replace(track).is_some() {
                return Err("expected exactly one qualifying 7-iron track".into());
            }
        }
    }
    selected.ok_or_else(|| "expected exactly one qualifying 7-iron track".into())
}
pub(crate) struct Transfer {
    track: Track,
    scale: f64,
    stature: f64,
    origin: V,
    stance: [V; 2],
    toe: [V; 2],
    offset: V,
}
struct Landmarks {
    b: Body,
    raw: Positions,
}
fn frame(left: V, vertical: V) -> M {
    let side = left.normalize();
    let front = vertical.cross(side).normalize();
    M::from_cols(side, front, side.cross(front))
}
fn softplus(x: f64) -> f64 {
    x.max(0.) + (-x.abs()).exp().ln_1p()
}
fn facing(angle: f64) -> M {
    M::from_rotation_z(-angle)
}
fn solve([u, v]: [V; 2], [a, b]: [f64; 2], [x, y]: [f64; 2]) -> V {
    let (s, c, t) = (u.length_squared() + a, u.dot(v), v.length_squared() + b);
    ((x * t - y * c) * u + (y * s - x * c) * v) / (s * t - c * c)
}
fn goal(p: &Landmarks, miss: bool) -> V {
    let r = &p.raw;
    p.b.joints["chest"] + 0.57 * (r[16] + r[20] - r[14] - r[18])
        - if miss { 0.16 * V::Y } else { V::ZERO }
}
pub fn retarget(mut swing: SceneSwing, track: Track) -> Result<SceneSwing> {
    if !swing.equipped || swing.club != "7i" || swing.transfer.is_some() || swing.clock.is_some() {
        return Err("retargeting requires an equipped 7 iron".into());
    }
    let s = swing.base.scale;
    let (r, _) = track.sample(-1.45)?;
    let leg = r[1].distance(r[2]) + r[2].distance(r[3]);
    if leg < 1e-6 {
        return Err("invalid leg length".into());
    }
    let scale = 0.898 * s / leg;
    let origin = V::new(0.025, -0.88, 0.082 * s);
    let stance = [6, 3].map(|j| r[j] * scale + origin);
    let toe = std::array::from_fn(|i| {
        (stance[i] + 0.155 * s * facing([0.24, -0.16][i]).y_axis).with_z(0.029)
    });
    let mut tr = Transfer {
        track,
        scale,
        stature: s,
        origin,
        stance,
        toe,
        offset: V::ZERO,
    };
    tr.offset = V::from_slice(&swing.motion(-1.45)) + swing.base.lift
        - goal(&tr.landmarks(-1.45), swing.miss);
    for t in swing.events.values_mut() {
        *t = invert(*t, Transfer::time)?
    }
    swing.transfer = Some(Box::new(tr));
    Ok(swing)
}
impl Transfer {
    fn time(t: f64) -> f64 {
        t + 0.24 * ease(-t, 0.37, 1.22)
    }
    fn landmarks(&self, t: f64) -> Landmarks {
        let (p, rot) = self.track.at(t);
        let s = self.stature;
        let raw = p.map(|v| v * self.scale + self.origin);
        let mut j = BTreeMap::<String, V>::new();
        let mut feet = [M::IDENTITY; 2];
        for (i, (side, ankle, yaw)) in [("left", 6, 0.24), ("right", 3, -0.16)]
            .into_iter()
            .enumerate()
        {
            let forward = rot[1 + i] * facing(yaw).y_axis;
            let heel = ((raw[ankle].z - self.stance[i].z) / (0.155 * s))
                .clamp(0., 0.9)
                .asin();
            let foot = facing(forward.x.atan2(forward.y)) * M::from_rotation_x(-heel);
            feet[i] = foot;
            j.insert(format!("{side}Toe"), self.toe[i]);
            j.insert(
                format!("{side}Ankle"),
                self.toe[i] + s * (-0.155 * foot.y_axis + 0.053 * foot.z_axis),
            );
        }
        let waist = frame(raw[4] - raw[1], raw[8] - raw[0]);
        let mut pelvis = raw[0];
        for (side, sign) in [("left", 1.), ("right", -1.)] {
            let span = pelvis + sign * 0.094 * s * waist.x_axis - j[&format!("{side}Ankle")];
            let limit = ((0.896 * s).powi(2) - span.truncate().length_squared()).sqrt();
            pelvis.z -= 0.003 * softplus((span.z - limit) / 0.003);
        }
        j.insert("pelvis".into(), pelvis);
        let mid = (raw[14] + raw[18]) / 2.;
        let trunk = (mid - raw[0]).normalize();
        let upper = frame(raw[18] - raw[14], trunk);
        let chest = pelvis + 0.513 * s * trunk;
        j.insert("chest".into(), chest);
        j.insert("neck".into(), chest + 0.075 * s * upper.z_axis);
        let face = rot[0] * M::from_rotation_x(-0.76) * facing(0.03);
        let head = chest + 0.204 * s * (raw[12] - mid + 0.036 * V::Z).normalize();
        j.insert("head".into(), head);
        j.insert("nose".into(), head + 0.104 * s * face.y_axis);
        j.insert("crown".into(), head + 0.157 * s * face.z_axis);
        for (i, (side, sign, knee)) in [("left", 1., 5), ("right", -1., 2)].into_iter().enumerate()
        {
            let hip = pelvis + sign * 0.094 * s * waist.x_axis;
            let ankle = j[&format!("{side}Ankle")];
            let pole = raw[knee] - (raw[knee - 1] + raw[knee + 1]) / 2.;
            j.insert(format!("{side}Hip"), hip);
            j.insert(
                format!("{side}Knee"),
                bend(hip, ankle, pole + 0.025 * feet[i].y_axis, 0.449 * s),
            );
        }
        Landmarks {
            b: Body {
                joints: j,
                axes: [waist, upper, face, feet[0], feet[1]],
            },
            raw,
        }
    }
    fn constraints(&self, p: &Landmarks, grip: V, shaft: V) -> ([V; 2], [V; 2], [f64; 2]) {
        let s = self.stature;
        let r = &p.raw;
        let axes = p.b.axes[1];
        let shoulders = [1., -1.].map(|sign| {
            p.b.joints["chest"] + s * (sign * 0.181 * axes.x_axis + 0.026 * axes.y_axis)
        });
        let delta: [V; 2] =
            std::array::from_fn(|i| grip + [0.041, -0.041][i] * shaft - shoulders[i]);
        let residual = std::array::from_fn(|i| {
            let k = [19, 15][i];
            let length = r[k].distance(r[k - 1]) + r[k].distance(r[k + 1]);
            let fraction = r[k + 1].distance(r[k - 1]) / length;
            0.684 * s * fraction.min(0.98) - delta[i].length()
        });
        (shoulders, delta.map(V::normalize), residual)
    }
    pub(crate) fn motion(&self, s: &SceneSwing, t: f64) -> Motion {
        let mut m = s.source_motion(Self::time(t));
        let w = 0.87 * ease(t.abs(), 0.08, 0.235) * ease(t, -1.32, -1.04);
        if w == 0. {
            return m;
        }
        let p = self.landmarks(t);
        let target = goal(&p, s.miss) + self.offset * (1. - ease(t, -1.2, -0.74));
        let grip = V::from_slice(&m) + s.base.lift;
        let mut shift = w * (target - grip);
        let centre = grip + shift + if s.miss { 0.16 * V::Y } else { V::ZERO };
        let (_, dir, residual) = self.constraints(&p, centre, V::from_slice(&m[9..]).normalize());
        let adjust = solve(dir, [0.11, 0.33], residual);
        shift += adjust.clamp_length_max(0.115) * w * ease(t, -1.20, -0.85);
        if shift.z < 0. {
            shift.z *= ease(m[5], 0.025, 0.25)
        }
        for v in m[..9].as_chunks_mut::<3>().0 {
            let p = V::from_slice(v) + shift;
            v.copy_from_slice(&p.to_array());
        }
        m
    }
    pub(crate) fn body(&self, swing: &SceneSwing, t: f64) -> Result<Body> {
        if !(-1.8000001..=1.2000001).contains(&t) {
            return Err("outside the recorded motion".into());
        }
        let p = self.landmarks(t);
        let m = self.motion(swing, t);
        let s = self.stature;
        let grip = V::from_slice(&m) + swing.base.lift;
        let shaft = V::from_slice(&m[9..]).normalize();
        let (shoulders, dir, residual) = self.constraints(&p, grip, shaft);
        let mut b = p.b;
        let j = &mut b.joints;
        j.insert("grip".into(), grip);
        j.insert("club".into(), V::from_slice(&m[3..]) + swing.base.lift);
        let pelvis = j["pelvis"];
        let lever = std::array::from_fn(|i| (shoulders[i] - pelvis).cross(dir[i]));
        let turn = -solve(lever, [0.042, 0.10], residual).clamp_length_max(0.165);
        let tilt = M::from_quat(glam::DQuat::from_scaled_axis(turn));
        b.axes[1] = tilt * b.axes[1];
        for key in ["chest", "neck", "head"] {
            j.insert(key.into(), pelvis + tilt * (j[key] - pelvis));
        }
        j.insert("nose".into(), j["head"] + 0.104 * s * b.axes[2].y_axis);
        j.insert("crown".into(), j["head"] + 0.157 * s * b.axes[2].z_axis);
        let upper = b.axes[1];
        let raw = p.raw;
        for (side, sign, k) in [("left", 1., 19), ("right", -1., 15)] {
            let wrist = grip + sign * 0.041 * shaft;
            let mut shoulder =
                j["chest"] + s * (sign * 0.181 * upper.x_axis + 0.026 * upper.y_axis);
            let delta = wrist - shoulder;
            let shift = 0.006 * softplus((delta.length() - 0.684 * s + 0.005) / 0.006);
            if !shift.is_finite() || shift > 0.045 * s {
                return Err("retarget exceeds shoulder correction limit".into());
            }
            shoulder += delta.normalize() * shift;
            let pole = raw[k] - (raw[k - 1] + raw[k + 1]) / 2.;
            let bias = sign * 0.032 * upper.x_axis - 0.02 * upper.y_axis - 0.025 * V::Z;
            j.insert(format!("{side}Shoulder"), shoulder);
            j.insert(format!("{side}Wrist"), wrist);
            j.insert(
                format!("{side}Elbow"),
                bend(shoulder, wrist, pole + bias, 0.342 * s),
            );
        }
        Ok(b)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{contact, lie, scenes};
    use super::*;
    #[test]
    fn recorded_rig_preserves_impact_and_the_practice_offset() -> Result<()> {
        let (Some(manifest), Some(arc)) = (
            std::env::var_os("IMC_MANIFEST"),
            std::env::var_os("ARC_LAB_ROOT"),
        ) else {
            return Ok(());
        };
        let events = scenes::events()?;
        let rows = scenes::assignments(&events)?;
        let mut paths = Vec::new();
        for k in [71, 72] {
            let row = &rows[k];
            let event = events
                .iter()
                .find(|r| r["id"] == row["event"])
                .ok_or("missing 7 iron")?;
            let (mut s, _) = scenes::setup(event, row, Path::new(&arc))?;
            s.equip()?;
            s.drive("measured")?;
            let (_, before) = lie::fit(row, None, |t| {
                let p = s.pose(t);
                (p.head, p.face)
            })?;
            let t = (-16..=16).map(|k| k as f64 / 200.).collect::<Vec<_>>();
            let original = t.iter().map(|&x| s.motion(x)).collect::<Vec<_>>();
            let track = load_track(Path::new(&manifest))?;
            let driven = retarget(s, track)?;
            let after = contact::interaction(row, None, true, |t| {
                let p = driven.pose(t);
                (p.head, p.face)
            })?;
            assert_eq!(before, after);
            for (time, m) in t.into_iter().zip(original) {
                assert_eq!(m, driven.motion(time))
            }
            let mut path = Vec::new();
            for i in 0..=180 {
                let t = i as f64 / 60. - 1.8;
                let b = driven.body(t)?;
                assert!(b.axes.iter().all(|m| (m.determinant() - 1.).abs() < 1e-8));
                let j = b.joints;
                let m = driven.motion(t);
                let shaft = V::from_slice(&m[9..]);
                assert!(j["club"].abs_diff_eq(driven.pose(t).head, 1e-10));
                assert!(j["grip"].abs_diff_eq(
                    V::from_slice(&m[6..])
                        + driven.base.lift
                        + (driven.base.grip_length - 0.1) * shaft,
                    1e-10
                ));
                for (side, sign) in [("left", 1.), ("right", -1.)] {
                    assert!(j[&format!("{side}Wrist")]
                        .abs_diff_eq(j["grip"] + sign * 0.041 * shaft.normalize(), 1e-10));
                    for (a, b, length) in [
                        ("Hip", "Knee", 0.449),
                        ("Knee", "Ankle", 0.449),
                        ("Shoulder", "Elbow", 0.342),
                        ("Elbow", "Wrist", 0.342),
                    ] {
                        let actual = j[&format!("{side}{a}")].distance(j[&format!("{side}{b}")]);
                        assert!(
                            (actual - length * driven.base.scale).abs() < 1e-7,
                            "{i} {side} {a} {b}"
                        );
                    }
                }
                if driven.miss {
                    assert_eq!(driven.pose(t).ball, driven.pose(0.).ball)
                }
                path.push(j["club"])
            }
            paths.push(path)
        }
        for (&a, &b) in paths[0].iter().zip(&paths[1]) {
            assert!((a - 0.16 * V::Y).abs_diff_eq(b, 1e-9))
        }
        Ok(())
    }
}
