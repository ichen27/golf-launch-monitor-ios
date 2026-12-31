//! Aggregate movement bands measured from the historical development cohort.
//! These controls adjust the approach only. None of the measured joint tracks
//! participates in a synthesized impact or changes the engine delivery.
use super::{M, V};
use crate::venue::omni_render::whole::{bend, ease, Body, Motion};
use dimple_ios_tools::Result;
use serde::{Deserialize, Serialize};
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub lead_ms: i32,
    pub hands: [i32; 17],
    pub shift: [i32; 17],
    pub rise: [i32; 17],
    pub sway: [i32; 17],
}
pub const NAMES: [&str; 3] = ["quick", "measured", "extended"];
pub const PROFILES: [Profile; 3] = [
    Profile {
        lead_ms: 277,
        hands: [
            -113, -94, -19, 91, 223, 366, 527, 618, 666, 658, 637, 587, 505, 381, 246, 114, 12,
        ],
        shift: [
            -27, -41, -53, -63, -64, -65, -65, -65, -53, -45, -34, -24, -15, -8, -4, -2, 0,
        ],
        rise: [16, 13, 10, 7, 4, 2, 3, 2, 2, 2, 4, 6, 10, 11, 9, 5, 0],
        sway: [
            33, 22, 10, -1, -16, -32, -35, -29, -21, -20, -21, -23, -23, -19, -14, -10, 0,
        ],
    },
    Profile {
        lead_ms: 345,
        hands: [
            -48, -3, 107, 236, 352, 491, 546, 624, 647, 636, 613, 549, 459, 299, 153, 24, -10,
        ],
        shift: [
            -52, -61, -66, -80, -90, -94, -100, -100, -94, -89, -77, -59, -43, -29, -18, -10, 0,
        ],
        rise: [14, 10, 6, 3, 1, -2, -1, -1, -2, -1, 1, 5, 9, 11, 8, 3, 0],
        sway: [22, 20, 7, 6, 1, -5, -1, 6, 13, 15, 16, 18, 23, 15, -5, 2, 0],
    },
    Profile {
        lead_ms: 424,
        hands: [
            88, 177, 269, 357, 433, 496, 561, 614, 626, 621, 594, 525, 411, 272, 64, -37, 3,
        ],
        shift: [
            -76, -81, -86, -91, -96, -100, -104, -106, -108, -107, -103, -84, -71, -52, -32, -14, 0,
        ],
        rise: [5, 2, 2, -2, -5, -4, 0, 1, 1, 4, 6, 7, 7, 6, 4, 1, 0],
        sway: [
            27, 32, 34, 34, 29, 24, 21, 20, 31, 40, 40, 29, 15, -9, -17, -2, 0,
        ],
    },
];
pub fn clock(t: f64, lead: f64, native: f64) -> f64 {
    let x = ((-t - 0.045) / (lead - 0.045)).clamp(0., 1.);
    let b = if x < 0.15 {
        x * x / 0.30
    } else if x < 0.85 {
        x - 0.075
    } else {
        0.85 - (1. - x).powi(2) / 0.30
    };
    t + (lead - native) * b / 0.85
}
pub(super) fn invert(target: f64, f: impl Fn(f64) -> f64) -> Result<f64> {
    let (mut lo, mut hi) = (-2., 2.);
    if !target.is_finite() || f(lo) > target || f(hi) < target {
        return Err("event outside the retimed swing".into());
    }
    for _ in 0..56 {
        let mid = (lo + hi) / 2.;
        if f(mid) < target {
            lo = mid
        } else {
            hi = mid
        }
    }
    Ok((lo + hi) / 2.)
}
fn weight(t: f64) -> f64 {
    ease(t, -1., -0.85) * ease(-t, 0.045, 0.175)
}
pub(super) fn knots(lead: f64) -> [f64; 17] {
    std::array::from_fn(|k| {
        if k <= 8 {
            -1. + k as f64 * (1. - lead) / 8.
        } else {
            -lead + (k - 8) as f64 * lead / 8.
        }
    })
}
/// Shape-preserving cubic Hermite interpolation. Interior derivatives vanish
/// at changes of sign and otherwise use the weighted harmonic mean.
pub(super) fn pchip(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    let n = xs.len();
    let width = |i: usize| xs[i + 1] - xs[i];
    let slope = |i: usize| (ys[i + 1] - ys[i]) / width(i);
    let edge = |i: usize, j: usize| {
        let (a, b) = (width(i), width(j));
        let (u, v) = (slope(i), slope(j));
        let d = ((2. * a + b) * u - a * v) / (a + b);
        if d * u <= 0. {
            0.
        } else if u * v < 0. && d.abs() > 3. * u.abs() {
            3. * u
        } else {
            d
        }
    };
    let derivative = |k: usize| {
        if k == 0 {
            return edge(0, 1);
        }
        if k + 1 == n {
            return edge(n - 2, n - 3);
        }
        let (a, b) = (width(k - 1), width(k));
        let (u, v) = (slope(k - 1), slope(k));
        if u * v <= 0. {
            0.
        } else {
            3. * (a + b) / ((2. * b + a) / u + (b + 2. * a) / v)
        }
    };
    let i = xs.partition_point(|&v| v < x).saturating_sub(1).min(n - 2);
    let u = (x - xs[i]) / width(i);
    let v = 1. - u;
    ys[i] * v * v * (1. + 2. * u)
        + ys[i + 1] * u * u * (1. + 2. * v)
        + width(i) * u * v * (v * derivative(i) - u * derivative(i + 1))
}
pub struct Driver {
    profile: Profile,
    pub lead: f64,
    pub native: f64,
    at_hit: Motion,
}
impl Driver {
    pub fn new(key: &str, source: impl Fn(f64) -> Motion) -> Result<Self> {
        let p = PROFILES[NAMES
            .iter()
            .position(|&s| s == key)
            .ok_or("unknown motion profile")?];
        let lead = p.lead_ms as f64 / 1000.;
        let mut peak = f64::NEG_INFINITY;
        let mut native = 0.;
        for i in 0..150 {
            let t = super::geometry::line(i, 150, -0.7, -0.08);
            let m = source(t);
            let v = m[2] - 0.38 * m[21];
            if v > peak {
                native = -t;
                peak = v
            }
        }
        if lead - native >= 0.85 * (lead - 0.045) {
            return Err("retiming would reverse motion".into());
        }
        Ok(Self {
            profile: p,
            lead,
            native,
            at_hit: source(0.),
        })
    }
    pub fn source_time(&self, t: f64) -> f64 {
        clock(t, self.lead, self.native)
    }
    fn controls(&self, t: f64) -> [f64; 4] {
        let xs = knots(self.lead);
        let p = self.profile;
        [p.hands, p.shift, p.rise, p.sway].map(|v| pchip(&xs, &v.map(|q| q as f64 / 1000.), t))
    }
    pub fn adjust(&self, t: f64, m: &mut Motion, scale: f64, lift: V) {
        let w = weight(t);
        if w <= 0. {
            return;
        }
        let [height, shift, rise, _] = self.controls(t);
        m[20] += 0.65 * w * (self.at_hit[20] + shift - m[20]).clamp(-0.06, 0.06);
        m[21] += 0.55 * w * (self.at_hit[21] + rise / 0.38 - m[21]).clamp(-0.035, 0.035);
        let target = 0.916 * scale + 0.38 * m[21] + height - lift.z;
        let z = w * ease(m[5], 0.12, 0.45) * 0.19 * ((target - m[2]) / 0.22).tanh();
        for j in [2, 5, 8] {
            m[j] += z
        }
    }
    pub fn body(&self, t: f64, b: &mut Body, scale: f64) {
        let w = weight(t);
        if w <= 0. {
            return;
        }
        let tilt = M::from_rotation_y(w * (self.controls(t)[3] / 0.64).clamp(-0.09, 0.09));
        let j = &mut b.joints;
        let hips = j["pelvis"];
        for key in [
            "chest",
            "neck",
            "head",
            "nose",
            "crown",
            "leftShoulder",
            "rightShoulder",
        ] {
            j.insert(key.into(), hips + tilt * (j[key] - hips));
        }
        for (side, sign) in [("left", 1.), ("right", -1.)] {
            let key = format!("{side}Shoulder");
            let wrist = j[&format!("{side}Wrist")];
            let delta = wrist - j[&key];
            let slide = (delta.length() - 0.684 * scale).clamp(0., 0.05 * w);
            let shoulder = j[&key] + delta.normalize_or_zero() * slide;
            j.insert(key, shoulder);
            j.insert(
                format!("{side}Elbow"),
                bend(
                    shoulder,
                    wrist,
                    V::new(sign * 0.54, -0.46, -0.86),
                    0.342 * scale,
                ),
            );
        }
        b.axes[1] = tilt * b.axes[1];
        b.axes[2] = tilt * b.axes[2];
    }
}
pub fn fit_reach(b: &mut Body, t: f64, scale: f64, chip: bool) -> Result<()> {
    let j = &mut b.joints;
    let (hips, chest, upper) = (j["pelvis"], j["chest"], b.axes[1]);
    let center = chest + 0.026 * scale * upper.y_axis;
    let length = 0.684 * scale;
    let shoulders = [1., -1.].map(|a| center + a * 0.181 * scale * upper.x_axis);
    let wrists = [j["leftWrist"], j["rightWrist"]];
    let delta: [V; 2] = std::array::from_fn(|i| wrists[i] - shoulders[i]);
    if delta.iter().any(|v| !v.is_finite() || v.length() <= 1e-8) {
        return Err("invalid shoulder-to-wrist direction".into());
    }
    let soft = |x: f64| x.max(0.) + (-x.abs()).exp().ln_1p();
    let need = delta.map(|v| soft((v.length() - length + 0.004) / 0.004) * 0.004);
    let mut turn = V::ZERO;
    for k in 0..2 {
        let arm = (shoulders[k] - hips).cross(delta[k].normalize());
        let gain = need[k].powi(2) / (need[0] + need[1] + 0.001) / (arm.length_squared() + 0.082);
        turn += gain * arm;
    }
    let tilt = M::from_quat(glam::DQuat::from_scaled_axis(turn.clamp_length_max(0.155)));
    let top = hips + tilt * (chest - hips);
    j.insert("chest".into(), top);
    j.insert("neck".into(), top + 0.075 * scale * (tilt * upper.z_axis));
    let pivot = ease(t, 0.08, 0.46) * if chip { 0.28 } else { 1. };
    for (i, side) in ["left", "right"].into_iter().enumerate() {
        let mut p = hips + tilt * (shoulders[i] - hips);
        let v = wrists[i] - p;
        let reach = v.length();
        let glide = (0.003 * soft((reach - length + 0.003) / 0.003)).min(0.045 * scale);
        if !(reach - glide > 1e-8 && reach - glide <= length) {
            return Err("grip outside bounded arm reach".into());
        }
        p += v * (glide / reach);
        let pole = V::new(if i == 0 { 0.54 } else { -0.54 }, -0.46, -0.86)
            + pivot * V::new(0.68, if i == 0 { 0.2 } else { 1.03 }, -0.1);
        j.insert(format!("{side}Shoulder"), p);
        j.insert(
            format!("{side}Elbow"),
            bend(p, wrists[i], pole, length / 2.),
        );
    }
    b.axes[1] = tilt * upper;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_profiles_preserve_the_clock_at_impact() {
        for p in PROFILES {
            let lead = p.lead_ms as f64 / 1000.;
            for native in [0.20, 0.26, 0.39, 0.44] {
                let mut prev = f64::NEG_INFINITY;
                for i in -1800..=1200 {
                    let t = i as f64 / 1000.;
                    let u = clock(t, lead, native);
                    assert!(u > prev);
                    if t >= -0.045 {
                        assert_eq!(u, t)
                    }
                    prev = u;
                }
                assert!((clock(-lead, lead, native) + native).abs() < 1e-12);
                assert!(
                    (invert(-native, |t| clock(t, lead, native)).unwrap() + lead).abs() < 1e-12
                );
            }
        }
    }
    #[test]
    fn only_aggregate_controls() {
        assert!(Driver::new("custom", |_| [0.; 22]).is_err());
        let profile = Driver::new("measured", |t| {
            let mut m = [0.; 22];
            m[2] = 1.2 - (t + 0.32).powi(2);
            m
        })
        .unwrap();
        assert_eq!(profile.controls(0.), [-0.01, 0., 0., 0.]);
        assert_eq!(
            profile.controls(-profile.lead),
            [0.647, -0.094, -0.002, 0.013]
        );
    }
}
