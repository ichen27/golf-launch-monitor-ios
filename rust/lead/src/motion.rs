//! Retarget the checked right-handed Lead rig. All solves use right-handed,
//! Z-up USD metres. Delivery azimuth and strike toe are positive to the right.
use glam::{DMat4, DQuat, DVec3};
use serde_json::{json, Value};
use std::fmt::Write;

const FPS: f64 = 240.;
const RADIUS: f64 = 0.021335;
const SIGN: DVec3 = DVec3::new(1., -1., 1.);
pub(crate) const WRISTS: [DVec3; 2] = [
    DVec3::new(0.044, -0.066, 0.060),
    DVec3::new(-0.057, -0.046, 0.001),
];

#[derive(Clone, Copy)]
pub(crate) struct Pose {
    pub(crate) p: DVec3,
    pub(crate) q: DQuat,
}

impl Pose {
    pub(crate) fn point(self, v: DVec3) -> DVec3 {
        self.p + self.q * v
    }
}

fn direction(az: f64, el: f64) -> DVec3 {
    let (s, c) = az.to_radians().sin_cos();
    let (z, h) = el.to_radians().sin_cos();
    DVec3::new(c * h, -s * h, z)
}

fn azimuth(v: DVec3) -> f64 {
    (-v.y).atan2(v.x).to_degrees()
}

fn elevation(v: DVec3) -> f64 {
    v.z.atan2(v.x.hypot(v.y)).to_degrees()
}

fn vec3(value: &Value) -> Result<DVec3, String> {
    serde_json::from_value(value.clone())
        .map(DVec3::from_array)
        .map_err(|e| e.to_string())
}

// Same shaft frame as the #197 video_club_assets face and swing_fingers
// grip. These visual proxies do not identify the player's real equipment.
struct Face {
    center: DVec3,
    normal: DVec3,
    toe: DVec3,
    high: DVec3,
    driver: bool,
}

impl Face {
    fn new(center: DVec3, driver: bool) -> Self {
        let (lie, loft) = if driver {
            (58.5_f64, 10.5_f64)
        } else {
            (62.5, 30.)
        };
        let (s, c) = lie.to_radians().sin_cos();
        let up = DVec3::new(0., -c, s);
        let (slope, flat) = loft.to_radians().sin_cos();
        Self {
            center,
            normal: DVec3::X * flat + up * slope,
            toe: DVec3::new(0., -s, -c),
            high: up * flat - DVec3::X * slope,
            driver,
        }
    }

    // Reconstruct the *visual* front ring and profile in the checked
    // Driver_R / 7i_R proxies. Never use this diagnostic to trim raw data.
    fn envelope(&self, target: DVec3) -> (bool, Vec<DVec3>) {
        let mut front = Vec::new();
        let mut shell = Vec::new();
        let count = if self.driver { 48 } else { 40 };
        for i in 0..count {
            let (v, u) = (std::f64::consts::TAU * i as f64 / count as f64).sin_cos();
            let radial = -self.toe * (0.062 * u) + self.high * (0.030 * v);
            if self.driver {
                // The front semi-width is measured from the scaled visual mesh.
                let start = (41.0_f64 / 64.).acos();
                let scale = 0.0481073 / (0.062 * start.sin());
                for j in 0..20 {
                    let t = start + (std::f64::consts::PI - 0.015 - start) * j as f64 / 19.;
                    let p = self.center
                        + scale * (radial * t.sin() + DVec3::X * (0.064 * t.cos() - 0.041));
                    if j == 0 {
                        front.push(p);
                    }
                    shell.push(p);
                }
            } else {
                let u = u.signum() * u.abs().powf(0.51);
                let v = v.signum() * v.abs().powf(0.51);
                let z = (0.0242 - 0.0045 * u) * (v + 1.) - 0.010 + 0.002 * u * u;
                let profile = -self.toe * (0.0428 * u) + self.high * (z - 0.0142);
                let depth = 0.006 + 0.013 * ((1. - v) * 0.5).powf(1.45);
                let (s, c) = 26_f64.to_radians().sin_cos();
                let middle = self.center + self.high * 0.0142;
                front.push(middle + 0.94 * profile);
                for (x, factor) in [
                    (0., 0.94),
                    (-0.001, 1.),
                    (0.0025 - depth, 1.),
                    (-depth, 0.93),
                ] {
                    shell.push(middle + profile * factor + (self.normal * c - self.high * s) * x);
                }
            }
        }
        let inside = front.iter().enumerate().all(|(i, a)| {
            let edge = front[(i + 1) % count] - a;
            edge.cross(target - a).dot(self.normal) >= -1e-10
        });
        (inside, shell)
    }
}

struct Samples(Vec<(f64, Pose)>);

impl Samples {
    // C1 interpolation at the actual rolling-shutter sample times. Normalize
    // the local quaternion spline so interpolation cannot stretch the shaft.
    fn at(&self, t: f64) -> Pose {
        let k = &self.0;
        let i = k.partition_point(|(u, _)| *u < t).clamp(1, k.len() - 1);
        let (l, a) = k[i - 1];
        let (r, b) = k[i];
        let (pl, p) = k[i.saturating_sub(2)];
        let (nr, n) = k[(i + 1).min(k.len() - 1)];
        let u = (t - l) / (r - l);
        // The stage has two guard ticks beyond the rolling-shutter frames.
        // Continue the endpoint tangents there instead of a cubic overshoot.
        if !(0.0..=1.0).contains(&u) {
            return Pose {
                p: a.p.lerp(b.p, u),
                q: (a.q * (1. - u) + b.q * u).normalize(),
            };
        }
        let h = u * u * (3. - 2. * u);
        let lo = u * (1. - u).powi(2) * (r - l) / (r - pl);
        let hi = u * u * (u - 1.) * (r - l) / (nr - l);
        Pose {
            p: a.p.lerp(b.p, h) + (b.p - p.p) * lo + (n.p - a.p) * hi,
            q: (a.q * (1. - h) + b.q * h + (b.q - p.q) * lo + (n.q - a.q) * hi).normalize(),
        }
    }

    fn read(scene: &Value) -> Result<Self, String> {
        let matrices = scene["club"]["club_local_to_usd"]
            .as_array()
            .ok_or("missing club poses")?;
        let frames = scene["frames"].as_array().ok_or("missing clock")?;
        if matrices.len() != 37 || frames.len() != 37 {
            return Err("expected a 37-frame Lead template".into());
        }
        let mut keys: Vec<(f64, Pose)> = Vec::new();
        for (m, f) in matrices.iter().zip(frames) {
            // USD row matrices become glam column matrices by reading rows as columns.
            let m = DMat4::from_cols_array_2d(
                &serde_json::from_value(m.clone()).map_err(|e| e.to_string())?,
            );
            let t = f["club_row_s"].as_f64().ok_or("missing shutter time")?;
            let (scale, mut q, p) = m.to_scale_rotation_translation();
            if !m.is_finite()
                || !scale.abs_diff_eq(DVec3::ONE, 1e-5)
                || !DMat4::from_rotation_translation(q, p).abs_diff_eq(m, 1e-5)
            {
                return Err("expected rigid world poses".into());
            }
            if let Some((last, prev)) = keys.last() {
                if !(0.002..0.006).contains(&(t - last)) {
                    return Err("invalid club row clock".into());
                }
                if q.dot(prev.q) < 0. {
                    q = -q;
                }
            }
            keys.push((
                t,
                Pose {
                    p,
                    q: q.normalize(),
                },
            ));
        }
        if keys[0].0 > -0.045 || keys[36].0 < 0.095 {
            return Err("missing pre/post-contact poses".into());
        }
        Ok(Self(keys))
    }
}

pub struct Motion {
    source: Samples,
    face: Face,
    origin: DVec3,
    ball: DVec3,
    patch: DVec3,
    stance: Pose,
    rate: f64,
    correction: DQuat,
    omega: DVec3,
    slide: DVec3,
    height: f64,
    finite_adjust: DVec3,
}

fn weight(t: f64) -> f64 {
    (1. - (t / 0.042).powi(2)).max(0.).powi(3)
}

impl Motion {
    /// Speed in mph, attack, path, face, loft in degrees, toe and height in mm.
    pub fn new(scene: &Value, delivery: [f64; 7]) -> Result<Self, String> {
        let [mph, attack, path, az, loft, toe, high] = delivery;
        let c = &scene["club"];
        let tee = scene["conditions"]["tee_m"].as_f64().ok_or("missing tee")?;
        let driver = match scene["head"].as_str() {
            Some("tsi3" | "stealth_plus") => true,
            Some("pro241") => false,
            _ => return Err("unknown club geometry".into()),
        };
        let face = Face::new(vec3(&c["landmark_local_m"])?, driver);
        let source = Samples::read(scene)?;
        let old = source.at(0.);
        let old_normal = vec3(&c["face_normal_at_contact"])? * SIGN;
        if !delivery.iter().all(|v| v.is_finite())
            || mph <= 0.
            || !(0.0..=0.102).contains(&tee)
            || !old_normal.abs_diff_eq(old.q * face.normal, 0.01)
            || !(-90.0..90.0).contains(&loft)
            || !(-90.0..90.0).contains(&attack)
        {
            return Err("invalid delivery or template registration".into());
        }
        let origin = vec3(&c["tool_origin_usd_m"])?;
        let ball = origin + DVec3::Z * (RADIUS + tee);
        let patch = face.center + (face.toe * toe + face.high * high) * 0.001;
        let normal = direction(az, loft);
        let velocity = direction(path, attack) * (mph * 0.44704);
        if velocity.dot(normal) <= 0. {
            return Err("receding clubface".into());
        }
        let point = ball - normal * RADIUS;
        let old_v = (source.at(1e-6).point(patch) - source.at(-1e-6).point(patch)) / 2e-6;
        if !old_v.is_finite() || old_v.length() < 1e-6 || patch.length() < 1e-6 {
            return Err("degenerate source motion".into());
        }
        let rate = (velocity.length() / old_v.length()).clamp(0.35, 1.7);
        let yaw = DQuat::from_rotation_z((azimuth(old_v) - path).to_radians());
        let base = yaw * old.q;
        let align = DQuat::from_rotation_arc(base * face.normal, normal) * base;
        // Rotation about the delivered face normal is unobserved. Choose the
        // nearest roll that preserves grip height while keeping both feet grounded.
        let r = align * patch;
        let axial = normal * normal.dot(r);
        let a = (r - axial).z;
        let b = normal.cross(r).z;
        if a.hypot(b) < 1e-8 {
            return Err("degenerate face registration".into());
        }
        let delta = ((point.z - old.p.z - axial.z) / a.hypot(b))
            .clamp(-1., 1.)
            .acos();
        let phase = b.atan2(a);
        let roll = [phase + delta, phase - delta].map(|x| x.sin().atan2(x.cos()));
        let angle = if roll[0].abs() < roll[1].abs() {
            roll[0]
        } else {
            roll[1]
        };
        let target = DQuat::from_axis_angle(normal, angle) * align;
        let offset = point - target * patch - yaw * old.p;
        let mut result = Self {
            source,
            face,
            origin,
            ball,
            patch,
            rate,
            stance: Pose {
                p: DVec3::new(offset.x, offset.y, 0.),
                q: yaw,
            },
            correction: target * base.inverse(),
            height: offset.z,
            omega: DVec3::ZERO,
            slide: DVec3::ZERO,
            finite_adjust: DVec3::ZERO,
        };
        // Supply the tangential velocity with grip rotation. Only the remaining
        // component parallel to the handle-to-strike vector needs translation.
        let dv = velocity - result.velocity(1e-6);
        let arm = target * patch;
        result.omega = arm.cross(dv) / arm.length_squared();
        result.slide = arm * (arm.dot(dv) / arm.length_squared());
        // Also satisfy the legacy symmetric, one-tick material-point convention.
        result.finite_adjust = (velocity - result.velocity(1. / FPS)) / FPS;
        Ok(result)
    }

    fn clock(&self, t: f64) -> f64 {
        // A slower swing never needs to catch up to the source. Fading that
        // correction out made partial swings outrun the original full swing.
        t * (self.rate.min(1.) + (self.rate - 1.).max(0.) * weight(t))
    }

    fn pose(&self, t: f64) -> Pose {
        let src = self.source.at(self.clock(t));
        // Fade orientation and slide in swing time too, so partial shots
        // have proportionally more time for the same change in loft.
        let w = weight(t * self.rate.min(1.));
        let u = t * FPS;
        let correction = if u.abs() < 2. {
            u.powi(3) * ((4. - u * u) / 3.).powi(3)
        } else {
            0.
        };
        Pose {
            p: self.stance.point(src.p)
                + (DVec3::Z * self.height + self.slide * t) * w
                + self.finite_adjust * correction,
            q: DQuat::from_scaled_axis(self.omega * (t * w))
                * DQuat::IDENTITY.slerp(self.correction, w)
                * self.stance.q
                * src.q,
        }
    }

    fn velocity(&self, dt: f64) -> DVec3 {
        (self.pose(dt).point(self.patch) - self.pose(-dt).point(self.patch)) / (2. * dt)
    }

    /// Local equipment to USD world, in row-vector convention.
    pub fn matrix(&self, t: f64) -> [[f64; 4]; 4] {
        let m = self.pose(t);
        DMat4::from_rotation_translation(m.q, m.p).to_cols_array_2d()
    }

    /// Recover all seven values from transformed geometry and motion.
    pub fn audit(&self) -> Value {
        let p = self.pose(0.);
        let normal = p.q * self.face.normal;
        let contact = self.ball - normal * RADIUS;
        let delta = p.q.inverse() * (contact - p.p) - self.face.center;
        let v = self.velocity(1e-6);
        let recovered = [
            v.length() / 0.44704,
            elevation(v),
            azimuth(v),
            azimuth(normal),
            elevation(normal),
            delta.dot(self.face.toe) * 1000.,
            delta.dot(self.face.high) * 1000.,
        ];
        let (inside, shell) = self.face.envelope(self.patch);
        let mut min_z = f64::INFINITY;
        let mut before = f64::INFINITY;
        let mut at_impact = 0.;
        let mut lowest_s = 0.;
        let mut displacement = 0_f64;
        let mut peak = 0_f64;
        for i in -56..=104 {
            let t = i as f64 / (FPS * 4.);
            if (-48..=96).contains(&i) {
                let half = 0.5 / FPS;
                let speed = self
                    .pose(t + half)
                    .point(self.patch)
                    .distance(self.pose(t - half).point(self.patch))
                    * FPS;
                peak = peak.max(speed);
            }
            let m = self.pose(t);
            let z = m.q.inverse() * DVec3::Z;
            let height = m.p.z - self.origin.z;
            let lowest = shell
                .iter()
                .map(|point| height + z.dot(*point))
                .fold(f64::INFINITY, f64::min);
            if lowest < min_z {
                min_z = lowest;
                lowest_s = t;
            }
            if i < 0 {
                before = before.min(lowest);
            }
            if i == 0 {
                at_impact = lowest;
            }
            displacement = displacement.max(m.p.distance(self.source.at(t).p));
        }
        json!({
            "recovered_delivery": recovered,
            "face_normal_at_contact": (normal*SIGN).to_array(),
            "contact_m": ((contact-self.origin)*SIGN).to_array(),
            "strike_local_m": self.patch.to_array(),
            "contact_residual_mm": 1000.*contact.distance(p.point(self.patch)),
            "one_tick_velocity_error_mps": v.distance(self.velocity(1./FPS)),
            "grip_displacement_max_m": displacement,
            "peak_speed_ratio": peak / v.length(),
            "stance_translation_usd_m": self.stance.p.to_array(),
            "visual_face_inside": inside,
            "min_visual_z_m": min_z,
            "min_visual_z_time_s": lowest_s,
            "min_visual_z_before_contact_m": before,
            "visual_z_at_contact_m": at_impact,
        })
    }
}

// Read just the checked rig's two joint channels from native usdcat output.
// Reject missing or re-ordered joints instead of binding a different character.
pub(crate) const PARENT: [usize; 21] = [
    0, 0, 1, 2, 3, 2, 5, 6, 7, 2, 9, 10, 11, 0, 13, 14, 15, 0, 17, 18, 19,
];
pub(crate) type Body = [Pose; 21];

pub(crate) fn read_body(src: &str) -> Result<Vec<Body>, String> {
    read_body_range(src, 310, 41)
}

pub(crate) fn read_body_range(src: &str, first: usize, count: usize) -> Result<Vec<Body>, String> {
    let joints = src
        .lines()
        .find(|line| line.contains("token[] joints = "))
        .ok_or("missing joints")?;
    let names = joints
        .split('"')
        .skip(1)
        .step_by(2)
        .map(|j| j.rsplit('/').next().unwrap())
        .collect::<Vec<_>>();
    if names
        != [
            "Hips",
            "Spine",
            "Chest",
            "Neck",
            "Head",
            "LeftShoulder",
            "LeftArm",
            "LeftForeArm",
            "LeftHand",
            "RightShoulder",
            "RightArm",
            "RightForeArm",
            "RightHand",
            "LeftUpLeg",
            "LeftLeg",
            "LeftFoot",
            "LeftToeBase",
            "RightUpLeg",
            "RightLeg",
            "RightFoot",
            "RightToeBase",
        ]
    {
        return Err("unexpected joint order".into());
    }
    let channel = |key: &str, n: usize| -> Result<Vec<Vec<f64>>, String> {
        let (_, rest) = src.split_once(key).ok_or("missing animation")?;
        let mut out = Vec::new();
        for line in rest.lines().skip(1).skip(first).take(count) {
            let (t, values) = line.trim().split_once(':').ok_or("missing rig sample")?;
            if t.parse::<usize>().ok() != first.checked_add(out.len()) {
                return Err("incorrect rig clock".into());
            }
            let nums = values
                .split([',', '[', ']', '(', ')', ' '])
                .filter(|s| !s.is_empty())
                .map(str::parse::<f64>)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            if nums.len() != n * 21 || nums.iter().any(|v| !v.is_finite()) {
                return Err("bad joint channel".into());
            }
            out.push(nums);
        }
        if out.len() != count {
            return Err("incomplete rig".into());
        }
        Ok(out)
    };
    let xyz = channel("float3[] translations.timeSamples = {", 3)?;
    let rot = channel("quatf[] rotations.timeSamples = {", 4)?;
    xyz.iter()
        .zip(rot)
        .map(|(x, r)| {
            let frame: Body = std::array::from_fn(|i| Pose {
                p: DVec3::from_slice(&x[i * 3..]),
                q: DQuat::from_xyzw(r[4 * i + 1], r[4 * i + 2], r[4 * i + 3], r[4 * i]).normalize(),
            });
            if frame.iter().any(|p| !p.q.is_finite()) {
                return Err("invalid joint rotation".into());
            }
            Ok(frame)
        })
        .collect()
}

pub(crate) fn fk(local: &Body) -> Body {
    let mut world = *local;
    for i in 1..world.len() {
        let parent = world[PARENT[i]];
        world[i] = Pose {
            p: parent.point(local[i].p),
            q: parent.q * local[i].q,
        };
    }
    world
}

// Triangle solution closest to the source bend. Rotate the shoulder girdle
// only when the upper arm and forearm alone cannot reach the new wrist.
fn joint(a: DVec3, b: DVec3, pole: DVec3, l1: f64, l2: f64) -> DVec3 {
    let axis = (b - a).normalize();
    let d = a.distance(b);
    let x = ((d * d + l1 * l1 - l2 * l2) / (2. * d)).clamp(-l1, l1);
    let bend = (pole - axis * pole.dot(axis)).normalize_or(axis.any_orthonormal_vector());
    a + x * axis + (l1 * l1 - x * x).max(0.).sqrt() * bend
}

fn articulate(local: &mut Body, grip: Pose) {
    let old = fk(local);
    for (i, offset) in [5, 9].into_iter().zip(WRISTS) {
        let [anchor, shoulder, elbow, wrist] = [i, i + 1, i + 2, i + 3].map(|j| old[j].p);
        let target = grip.point(offset);
        let upper = shoulder.distance(elbow);
        let lower = elbow.distance(wrist);
        let reach = upper + lower - 0.0003;
        let pivot = if shoulder.distance(target) <= reach {
            shoulder
        } else {
            joint(
                anchor,
                target,
                shoulder - anchor,
                anchor.distance(shoulder),
                reach,
            )
        };
        let axis = (wrist - shoulder).normalize();
        let pole = (elbow - shoulder) - axis * (elbow - shoulder).dot(axis);
        let bend = joint(pivot, target, pole, upper, lower);
        let mut parent = old[2].q;
        for (k, dir) in [pivot - anchor, bend - pivot, target - bend]
            .into_iter()
            .enumerate()
        {
            let j = i + k;
            let before = (old[j + 1].p - old[j].p).normalize();
            let q = DQuat::from_rotation_arc(before, dir.normalize()) * old[j].q;
            local[j].q = (parent.inverse() * q).normalize();
            parent = q;
        }
        local[i + 3].q = (parent.inverse() * grip.q).normalize();
    }
}

fn between(a: &Body, b: &Body, f: f64) -> Body {
    std::array::from_fn(|j| Pose {
        p: a[j].p.lerp(b[j].p, f),
        q: a[j].q.slerp(b[j].q, f),
    })
}

fn wrist_gap(local: &Body, grip: Pose) -> Result<f64, String> {
    let after = fk(local);
    if after.iter().any(|p| !p.p.is_finite() || !p.q.is_finite()) {
        return Err("degenerate arm solve".into());
    }
    Ok([8, 12]
        .into_iter()
        .zip(WRISTS)
        .map(|(i, v)| after[i].p.distance(grip.point(v)))
        .fold(0., f64::max))
}

impl Motion {
    /// Stronger Y-up animation on the pilot golfer. The root follows a single
    /// rigid stance change. The legs retain their original joint animation.
    /// Returns the authored block and maximum wrist error at keys and midpoints.
    pub fn golfer_layer(&self, source_usda: &str) -> Result<(String, f64), String> {
        let actor = read_body(source_usda)?;
        let inverse_mount = DQuat::from_rotation_x(-std::f64::consts::FRAC_PI_2);
        let mut xyz = String::new();
        let mut rot = String::new();
        let mut max_gap = 0_f64;
        let mut prev: Option<Body> = None;
        let grip_at = |t: f64| {
            let club = self.pose(t);
            Pose {
                p: inverse_mount * club.p,
                q: inverse_mount * club.q,
            }
        };
        // Add a knot when interpolating across a fast release or elbow extension
        // would separate the wrist from the club by more than 0.3 mm.
        let mut ticks: Vec<f64> = (0..=80).rev().map(|k| 310. + k as f64 / 2.).collect();
        let mut last_tick = 310.;
        while let Some(tick) = ticks.pop() {
            let t = (tick - 324.) / FPS;
            let index = (14. + self.clock(t) * FPS).clamp(0., 40.);
            let i = (index.floor() as usize).min(39);
            let f = index - i as f64;
            let mut body = between(&actor[i], &actor[i + 1], f);
            body[0].p = inverse_mount * self.stance.point(inverse_mount.inverse() * body[0].p);
            body[0].q = inverse_mount * self.stance.q * inverse_mount.inverse() * body[0].q;
            let grip = grip_at(t);
            articulate(&mut body, grip);
            // Measure the authored float3/quatf precision and interpolated wrists.
            for (j, p) in body.iter_mut().enumerate() {
                if prev.as_ref().is_some_and(|old| p.q.dot(old[j].q) < 0.) {
                    p.q = -p.q;
                }
                p.p = p.p.as_vec3().as_dvec3();
                p.q = p.q.as_quat().as_dquat().normalize();
            }
            max_gap = max_gap.max(wrist_gap(&body, grip)?);
            if let Some(old) = prev.as_ref() {
                let midpoint = (last_tick + tick) * 0.5;
                let gap = wrist_gap(&between(old, &body, 0.5), grip_at((midpoint - 324.) / FPS))?;
                if gap > 0.0003 && tick - last_tick > 1. / 32. {
                    ticks.extend([tick, midpoint]);
                    continue;
                }
                max_gap = max_gap.max(gap);
            }
            prev = Some(body);
            last_tick = tick;
            write!(xyz, "{tick}: [").unwrap();
            write!(rot, "{tick}: [").unwrap();
            for (j, pose) in body.iter().enumerate() {
                let comma = if j == 0 { "" } else { "," };
                let p = pose.p.as_vec3();
                let q = pose.q.as_quat();
                write!(xyz, "{comma}({},{},{})", p.x, p.y, p.z).unwrap();
                write!(rot, "{comma}({},{},{},{})", q.w, q.x, q.y, q.z).unwrap();
            }
            xyz.push_str("],\n");
            rot.push_str("],\n");
        }
        Ok((format!("over \"Golfer\"\n{{\nover \"ClubAnimation\"\n{{\nfloat3[] translations.timeSamples = {{\n{xyz}}}\nquatf[] rotations.timeSamples = {{\n{rot}}}\n}}\n}}\n"),max_gap))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        let face = Face::new(DVec3::new(0., -0.04, -1.), true);
        let mut poses = vec![];
        let mut frames = vec![];
        for i in -12..=24 {
            let t = (i as f64 + 0.21) / FPS;
            frames.push(json!({"club_row_s":t}));
            let q = DQuat::from_rotation_y(-26. * t);
            let p = DVec3::new(10. * t, 0., 0.9);
            poses.push(DMat4::from_rotation_translation(q, p).to_cols_array_2d());
        }
        json!({
            "head":"tsi3", "conditions":{"tee_m":0.04}, "frames":frames,
            "club":{"landmark_local_m":face.center.to_array(), "tool_origin_usd_m":[0.,-0.8,0.],
                "club_local_to_usd":poses, "face_normal_at_contact":(face.normal*SIGN).to_array()}
        })
    }

    fn check_motion(m: &Motion, expected: [f64; 7]) -> Value {
        let audit = m.audit();
        let recovered: [f64; 7] =
            serde_json::from_value(audit["recovered_delivery"].clone()).unwrap();
        for (x, y) in expected.into_iter().zip(recovered) {
            assert!((x - y).abs() < 1e-4, "recovered {y}, expected {x}");
        }
        assert!(audit["contact_residual_mm"].as_f64().unwrap() < 1e-6);
        assert!(audit["one_tick_velocity_error_mps"].as_f64().unwrap() < 1e-4);
        for i in -14..=26 {
            let mat = DMat4::from_cols_array_2d(&m.matrix(i as f64 / FPS));
            assert!((mat.determinant() - 1.).abs() < 1e-8);
            assert!(mat
                .to_scale_rotation_translation()
                .0
                .abs_diff_eq(DVec3::ONE, 1e-8));
        }
        audit
    }

    #[test]
    fn partial_swing_does_not_accelerate_to_catch_up() {
        let m = Motion::new(&fixture(), [32., 0., 1., 0., 18., 0., 0.]).unwrap();
        assert!(m.rate < 0.6);
        for k in -12..24 {
            let s = k as f64 / FPS;
            assert!((m.clock(s + 1. / FPS) - m.clock(s) - m.rate / FPS).abs() < 1e-12);
        }
    }

    #[test]
    fn preserve_signed_strike_and_velocity() {
        let scene = fixture();
        for toe in [-14., 0., 19., -67.] {
            let values = [89., 4., -2., 2.3, 16., toe, 7.];
            let motion = Motion::new(&scene, values).unwrap();
            let audit = check_motion(&motion, values);
            assert_eq!(audit["visual_face_inside"], toe.abs() < 40.);
            assert!(
                ((motion.pose(0.).point(motion.patch) - motion.ball).length() - RADIUS).abs()
                    < 1e-9
            );
        }
    }

    #[test]
    fn refuse_malformed_poses_and_clock() {
        let mut scene = fixture();
        let values = [80., -2., 3., -2., 11., 5., 0.];
        let motion = Motion::new(&scene, values).unwrap();
        assert!(motion.golfer_layer("invalid").is_err());
        scene["frames"][4]["club_row_s"] = json!(0.);
        assert!(Motion::new(&scene, values).is_err());
        let mut scene = fixture();
        scene["club"]["club_local_to_usd"][1][0][0] = json!(-0.5);
        assert!(Motion::new(&scene, values).is_err());
    }

    #[test]
    fn two_bone_reach_preserves_segment_lengths() {
        let anchor = DVec3::ZERO;
        let end = DVec3::new(0.13, -0.44, 0.21);
        let elbow = joint(anchor, end, DVec3::Z, 0.326, 0.273);
        assert!((elbow.distance(anchor) - 0.326).abs() < 1e-10);
        assert!((elbow.distance(end) - 0.273).abs() < 1e-10);
    }

    #[test]
    #[ignore = "requires the private pilot, native usdcat, and checked motion variants"]
    fn private_pilot() {
        use std::{env, fs, path::PathBuf, process::Command};
        let root = PathBuf::from(env::var("LEAD_SCENES").unwrap());
        let variants = PathBuf::from(env::var("LEAD_VARIANTS").unwrap());
        let mut n = 0;
        for entry in fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path().join("scene.json");
            if !path.is_file() {
                continue;
            }
            let mut scene: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            if scene["hit"] != true {
                continue;
            }
            let id = scene["motion_id"].as_str().unwrap().to_owned();
            let src = Command::new("usdcat")
                .arg(variants.join(format!("{id}.usdc")))
                .output()
                .unwrap();
            assert!(src.status.success());
            let usda = String::from_utf8(src.stdout).unwrap();
            let d = serde_json::from_value::<crate::source::Delivery>(
                scene["club"]["delivery"].clone(),
            )
            .unwrap()
            .values();
            let m = Motion::new(&scene, d).unwrap();
            let audit = check_motion(&m, d);
            assert_eq!(audit["visual_face_inside"], true);
            let prior = vec3(&scene["club"]["contact_m"]).unwrap();
            assert!(prior.distance(vec3(&audit["contact_m"]).unwrap()) < 1e-6);
            let (_, baseline_gap) = m.golfer_layer(&usda).unwrap();
            if scene["head"] != "pro241" {
                scene["conditions"]["tee_m"] = json!(0.04);
            }
            let new = if scene["head"] == "pro241" {
                [75., -3., -1., 0., 21., -7., 1.]
            } else {
                [90., 4., -1., -2., 17., -18., 8.]
            };
            let changed = Motion::new(&scene, new).unwrap();
            let diagnostic = check_motion(&changed, new);
            let (text, gap) = changed.golfer_layer(&usda).unwrap();
            assert!(text.contains("quatf[] rotations.timeSamples"));
            assert!(baseline_gap.max(gap) < 0.0004);
            assert!(diagnostic["min_visual_z_m"].as_f64().unwrap() > 0.);
            n += 1;
        }
        assert!(n >= 8);
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires historical v1 delivery inventory and referenced motion variants"]
fn private_delivery_sweep() {
    use std::{env, fs, path::PathBuf, process::Command};
    let root = PathBuf::from(env::var("LEAD_SCENES").unwrap());
    let variants = PathBuf::from(env::var("LEAD_VARIANTS").unwrap());
    let evidence = PathBuf::from(env::var("LEAD_EVIDENCE").unwrap());
    let mut templates = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path().join("scene.json");
        if !path.is_file() {
            continue;
        }
        let mut scene: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        if scene["hit"] != true || (scene["venue"] != "Fairway" && scene["venue"] != "Range") {
            continue;
        }
        let id = scene["motion_id"].as_str().unwrap().to_owned();
        let src = Command::new("usdcat")
            .arg(variants.join(format!("{id}.usdc")))
            .output()
            .unwrap();
        if scene["head"] != "pro241" {
            scene["conditions"]["tee_m"] = json!(0.04);
        }
        templates.push((scene, String::from_utf8(src.stdout).unwrap()));
    }
    let (shots, _) = crate::source::read(
        &fs::read_to_string(evidence.join("evidence-v1/shots.jsonl")).unwrap(),
        &serde_json::from_slice(&fs::read(evidence.join("runs/dec29-04/folds.json")).unwrap())
            .unwrap(),
    )
    .unwrap();
    let mut total = 0;
    let mut max_gap = 0_f64;
    let mut diagnostics = [0; 3];
    let mut accepted_max_gap = 0_f64;
    let mut accepted = 0;
    for shot in shots {
        for (scene, usda) in &templates {
            if scene["split"] != shot.split
                || !shot.heads.contains(&scene["head"].as_str().unwrap())
            {
                continue;
            }
            let d = shot.delivery.values();
            let m = Motion::new(scene, d).unwrap();
            let a = m.audit();
            let (_, gap) = m.golfer_layer(usda).unwrap();
            max_gap = max_gap.max(gap);
            let flags = self::diagnostics(&a, 1., gap).unwrap();
            if flags.is_empty() {
                accepted_max_gap = accepted_max_gap.max(gap);
                accepted += 1;
            }
            if gap > 0.0004 {
                assert!(flags.contains(&"wrist_gap"));
                assert!(
                    flags.contains(&"swing_speed_spike") || flags.contains(&"turf_intersection")
                );
                diagnostics[0] += 1;
            }
            if a["visual_face_inside"] != true {
                diagnostics[1] += 1;
            }
            if a["min_visual_z_m"].as_f64().unwrap() < -0.001 {
                diagnostics[2] += 1;
            }
            let recovered: [f64; 7] =
                serde_json::from_value(a["recovered_delivery"].clone()).unwrap();
            assert!(d
                .into_iter()
                .zip(recovered)
                .all(|(x, y)| (x - y).abs() < 1e-4));
            total += 1;
        }
    }
    eprintln!("{total} max wrist {max_gap:.8} flags for wrist, face, ground {diagnostics:?}");
    assert!(accepted_max_gap < 0.0004);
    assert!(accepted > total / 3);
    assert!(total > 0);
}

/// Synthetic quality screens. These never change an observed strike location.
pub fn diagnostics(
    audit: &Value,
    launch_deg: f64,
    wrist_gap: f64,
) -> Result<Vec<&'static str>, String> {
    use crate::camera::number;
    let mut flags = Vec::new();
    if number(&audit["peak_speed_ratio"])? > 1.5 {
        flags.push("swing_speed_spike")
    }
    if audit["visual_face_inside"] != true {
        flags.push("outside_visual_proxy")
    }
    if launch_deg <= 0. {
        flags.push("downward_launch")
    }
    if wrist_gap > 0.0004 {
        flags.push("wrist_gap")
    }
    if number(&audit["min_visual_z_m"])? < -0.001 {
        flags.push("turf_intersection")
    }
    Ok(flags)
}
