//! Full-body control using the same Arc replay trajectory as the Unity study.
//! The joint limits and bend planes are kinematic modeling assumptions.
use super::*;
use crate::spin_evidence::{
    dual::{
        capture::club_name,
        scene::{event_tee, Pose, Swing},
        Camera,
    },
    simulation::direction,
};
use std::{
    array::from_fn,
    io::Write,
    process::{Command, Stdio},
};
pub mod player;
pub mod pose;
pub mod trial;
const HZ: usize = 960;
pub const FPS: f64 = 240.;
pub const IMPACT: f64 = 2.;
pub type Motion = [f64; 22];
pub struct Body {
    pub joints: BTreeMap<String, V>,
    /// Columns are the local left, forward and up directions.
    pub axes: [M; 5],
}
impl Body {
    pub fn metadata(&self) -> Value {
        let joints = self
            .joints
            .iter()
            .map(|(k, v)| (k, v.to_array()))
            .collect::<BTreeMap<_, _>>();
        serde_json::json!({"axes":self.axes.map(|r|r.to_cols_array_2d()),"joints":joints})
    }
}
pub struct WholeSwing {
    pub scale: f64,
    pub tempo: f64,
    pub chip: bool,
    pub wood: bool,
    pub events: BTreeMap<String, f64>,
    pub engine: Swing,
    pub lift: V,
    pub grip_length: f64,
    pub velocity: V,
    pub tee: f64,
    values: Vec<Motion>,
    curvature: Vec<Motion>,
    correction: V,
}

pub fn ease(t: f64, lo: f64, hi: f64) -> f64 {
    let u = ((t - lo) / (hi - lo)).clamp(0., 1.);
    u * u * (3. - 2. * u)
}
fn facing(angle: f64, up: V) -> M {
    let (s, c) = angle.sin_cos();
    let left = V::new(s, c, 0.).cross(up).normalize();
    M::from_cols(left, up.cross(left), up)
}
pub(crate) fn bend(a: V, b: V, pole: V, length: f64) -> V {
    let span = b - a;
    let line = span.normalize();
    let offset = pole - line * pole.dot(line);
    (a + b) / 2.
        + offset.normalize()
            * (length * length - span.length_squared() / 4.)
                .max(0.)
                .sqrt()
}
pub struct Lens {
    pub radius: f64,
    pub angle: f64,
    pub height: f64,
    pub tilt: f64,
    pub focal: f64,
    pub readout: f64,
    pub aim_y: f64,
}
impl Default for Lens {
    fn default() -> Self {
        Self {
            radius: 2.5,
            angle: 15.,
            height: 0.90,
            tilt: 2.,
            focal: 1354.5454,
            readout: 0.,
            aim_y: -0.48,
        }
    }
}
impl Lens {
    pub fn camera(&self, portrait: bool) -> Result<Camera> {
        let Self {
            radius,
            angle,
            height,
            tilt,
            focal,
            readout,
            aim_y,
        } = *self;
        if !(1.6..=5.).contains(&radius)
            || !(0.0..=90.).contains(&angle)
            || !(0.35..=1.6).contains(&height)
            || !(-20.0..=20.).contains(&tilt)
            || !(600.0..=2500.).contains(&focal)
            || !(-0.00417..=0.00417).contains(&readout)
            || !aim_y.is_finite()
        {
            return Err("check lens position, focal length and readout".into());
        }
        let (s, c) = angle.to_radians().sin_cos();
        let eye = V::new(-radius * c, radius * s, height);
        let forward = ((V::new(0., aim_y, height) - eye).normalize()
            + tilt.to_radians().tan() * V::Z)
            .normalize();
        let right = V::Z.cross(forward).normalize();
        if !right.is_finite() {
            return Err("degenerate camera".into());
        }
        Ok(Camera {
            eye,
            matrix: M::from_cols(right, forward.cross(right), forward).transpose(),
            focal,
            width: if portrait { 1080 } else { 1920 },
            height: if portrait { 1920 } else { 1080 },
            readout,
        })
    }
}
pub fn in_frame(camera: &Camera, point: V) -> bool {
    let [x, y, _] = camera.project(point);
    camera.matrix.row(2).dot(point - camera.eye) > 0.
        && x >= 0.
        && y >= 0.
        && x < camera.width as f64
        && y < camera.height as f64
}

// Uniform knots, with matching third derivatives at the first and last
// internal knots. Store second derivatives scaled by the squared interval.
fn spline(y: &[Motion]) -> Vec<Motion> {
    let n = y.len();
    let mut rhs = vec![[0.; 22]; n];
    let mut upper = vec![0.; n];
    for i in 1..n - 1 {
        let end = i == 1 || i + 2 == n;
        let diagonal = if end { 6. } else { 4. - upper[i - 1] };
        upper[i] = if end { 0. } else { 1. / diagonal };
        rhs[i] = from_fn(|k| {
            (6. * (y[i - 1][k] - 2. * y[i][k] + y[i + 1][k]) - if end { 0. } else { rhs[i - 1][k] })
                / diagonal
        });
    }
    for i in (1..n - 2).rev() {
        rhs[i] = from_fn(|k| rhs[i][k] - upper[i] * rhs[i + 1][k]);
    }
    rhs[0] = from_fn(|k| 2. * rhs[1][k] - rhs[2][k]);
    rhs[n - 1] = from_fn(|k| 2. * rhs[n - 2][k] - rhs[n - 3][k]);
    rhs
}

impl WholeSwing {
    pub fn new(event: &Value, arc: &Path, seed: u32, stature: f64, tempo: f64) -> Result<Self> {
        if !(1.60..=1.94).contains(&stature) || !(0.82..=1.16).contains(&tempo) {
            return Err("stature or tempo outside rig limits".into());
        }
        let club = club_name(event["club"].as_str().ok_or("missing club")?)?;
        let wood = club == "Driver"
            || club.ends_with('W') && club.starts_with(|c: char| c.is_ascii_digit());
        let tee =
            event_tee(event)?.unwrap_or(crate::venue::omni_stage::tee_height(&club, &Value::Null)?);
        let engine = Swing::engine(event, seed, tee, false)?;
        if engine.last_time() < 2.01 {
            return Err("expected two seconds of flight and ground motion".into());
        }
        let d = &event["delivery"];
        let velocity = direction(number(&d["path"])?, number(&d["attack"])?)
            * number(&d["clubSpeed"])?
            * 0.44704;
        let payload = serde_json::json!({"delivery":d,"shape":event["shape"],"hz":HZ});
        let bridge = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vision/whole_motion.mjs");
        let mut child = Command::new("node")
            .arg(bridge)
            .arg(arc.canonicalize()?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or("missing Arc bridge input")?
            .write_all(&serde_json::to_vec(&payload)?)?;
        let result = child.wait_with_output()?;
        if !result.status.success() {
            return Err("Arc motion bridge failed".into());
        }
        let response: Value = serde_json::from_slice(&result.stdout)?;
        let rows: Vec<[f64; 24]> = serde_json::from_value(response["samples"].clone())?;
        if rows.len() != 4 * HZ + 1
            || rows.iter().enumerate().any(|(i, row)| {
                row.iter().any(|v| !v.is_finite())
                    || (row[23] - (i as f64 / HZ as f64 - 2.)).abs() > 1e-8
            })
        {
            return Err("incompatible Arc motion clock".into());
        }
        let values = rows
            .iter()
            .map(|row| from_fn(|j| row[j]))
            .collect::<Vec<Motion>>();
        let curvature = spline(&values);
        let hit = 2 * HZ;
        let derivative = V::from_array(from_fn(|j| {
            let k = j + 3;
            (values[hit + 1][k]
                - values[hit][k]
                - (2. * curvature[hit][k] + curvature[hit + 1][k]) / 6.)
                * HZ as f64
        }));
        let mut events =
            serde_json::from_value::<BTreeMap<String, f64>>(response["events"].clone())?;
        for t in events.values_mut() {
            *t /= tempo;
        }
        let origin = engine.origin;
        let lift = V::Z * (origin.z - engine.radius);
        let grip_length =
            V::from_slice(&values[hit]).distance(V::from_slice(&values[hit][6..])) + 0.10;
        Ok(Self {
            scale: stature / 1.78,
            tempo,
            chip: event["shape"] == "Chip",
            wood,
            events,
            engine,
            lift,
            grip_length,
            velocity,
            tee,
            values,
            curvature,
            correction: velocity - derivative,
        })
    }
    pub fn motion(&self, t: f64) -> Motion {
        let u = t * (1. + (self.tempo - 1.) * ease(t.abs(), 0.025, 0.18));
        let coord = (u.clamp(-2., 2.) + 2.) * HZ as f64;
        let i = (coord as usize).min(self.values.len() - 2);
        let b = coord - i as f64;
        let a = 1. - b;
        let adjust = self.correction * u * (1. - u.abs() * HZ as f64).max(0.).powi(2);
        from_fn(|k| {
            a * self.values[i][k]
                + b * self.values[i + 1][k]
                + ((a * a * a - a) * self.curvature[i][k]
                    + (b * b * b - b) * self.curvature[i + 1][k])
                    / 6.
                + if k < 9 { adjust[k % 3] } else { 0. }
        })
    }
    pub fn pose(&self, t: f64) -> Pose {
        self.pose_from_motion(t, self.motion(t))
    }
    pub(crate) fn pose_from_motion(&self, t: f64, row: Motion) -> Pose {
        let normal = V::from_slice(&row[12..]).normalize();
        let toe = V::from_slice(&row[15..]).cross(normal).normalize();
        let pose = self.engine.pose(t);
        Pose {
            ball: pose.ball,
            turn: pose.turn,
            head: V::from_slice(&row[3..]) + self.lift,
            face: M::from_cols(normal, toe, normal.cross(toe)),
            shaft: V::from_slice(&row[9..]).normalize(),
        }
    }
    pub fn body(&self, t: f64) -> Body {
        body(
            t,
            &self.motion(t),
            self.scale,
            self.chip,
            self.wood,
            self.lift,
        )
    }
}

pub fn body(t: f64, m: &Motion, s: f64, chip: bool, wood: bool, lift: V) -> Body {
    let grip = V::from_slice(m) + lift;
    let shaft = V::from_slice(&m[9..]).normalize();
    let [hips, chest, shift, rise] = [m[18], m[19], m[20], m[21]];
    let step = ease(t, 0.04, 0.4);
    let pivot = ease(t, 0.08, 0.46) * if chip { 0.28 } else { 1. };
    let watch = ease(t, 0.045, 0.42);
    let depth = if wood {
        1.105
    } else if chip {
        0.91
    } else {
        0.985
    };
    let pelvis = V::new(
        shift - if wood { 0.074 } else { 0. },
        -depth,
        0.916 * s + 0.38 * rise,
    );
    let lean = V::new(
        -0.024 - 0.047 * chest.sin() * (1. - pivot),
        0.255 - rise * 1.51,
        0.436 + rise * 0.52,
    )
    .normalize();
    let top = pelvis + 0.513 * s * lean;
    let waist = facing(hips, lean);
    let upper = facing(chest, lean);
    let mut face = facing(1.38 * watch + 0.09 * chest, V::Z);
    face = M::from_axis_angle(face.x_axis, -0.64 * (1. - watch) - 0.06) * face;
    let head = top + V::new(0.083 * watch, 0.108 - 0.078 * watch, 0.191 + 0.026 * step) * s;
    let mut joints = BTreeMap::from([
        ("nose".to_string(), head + 0.104 * s * face.y_axis),
        ("neck".to_string(), top + 0.075 * s * lean),
        ("head".to_string(), head),
        ("crown".to_string(), head + 0.157 * s * face.z_axis),
        ("pelvis".to_string(), pelvis),
        ("chest".to_string(), top),
        ("grip".to_string(), grip),
        ("club".to_string(), V::from_slice(&m[3..]) + lift),
    ]);
    let mut axes = [waist, upper, face, M::IDENTITY, M::IDENTITY];
    for (i, side) in ["left", "right"].into_iter().enumerate() {
        let lead = i == 0;
        let sign = if lead { 1. } else { -1. };
        let heel = if lead { 0. } else { pivot };
        let coord = if chip {
            0.225
        } else if wood {
            0.285
        } else {
            0.25
        };
        let toe = V::new(
            sign * coord * s - if wood { 0.07 } else { 0. },
            -depth + 0.188,
            0.029,
        );
        let mut foot = facing(if lead { 0.30 } else { -0.11 + heel * 0.91 }, V::Z);
        foot = M::from_axis_angle(foot.x_axis, -heel * 0.9) * foot;
        let ankle = toe + s * (-0.155 * foot.y_axis + 0.053 * foot.z_axis);
        axes[i + 3] = foot;
        let hip = pelvis + sign * 0.094 * s * waist.x_axis;
        let knee = bend(
            hip,
            ankle,
            V::Y + V::X * if lead { 0.1 } else { 0.28 + 1.12 * pivot },
            0.449 * s,
        );
        let shoulder = top + s * (sign * 0.181 * upper.x_axis + 0.026 * upper.y_axis);
        let wrist = grip + sign * 0.041 * shaft;
        let pole = V::new(sign * 0.54, -0.46, -0.86)
            + pivot * V::new(0.68, if lead { 0.2 } else { 1.03 }, -0.1);
        let elbow = bend(shoulder, wrist, pole, 0.342 * s);
        for (joint, p) in [
            ("Shoulder", shoulder),
            ("Elbow", elbow),
            ("Wrist", wrist),
            ("Hip", hip),
            ("Knee", knee),
            ("Ankle", ankle),
            ("Toe", toe),
        ] {
            joints.insert(format!("{side}{joint}"), p);
        }
    }
    Body { joints, axes }
}

#[cfg(test)]
mod tests;
