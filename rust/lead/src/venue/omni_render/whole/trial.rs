//! Historical paired whole-body movies. Each view has its own displayed
//! frame and readout axis. Only the answers tree may contain projected truth.
use super::*;
use serde_json::json;
use std::collections::BTreeSet;

pub const VIEWS: [&str; 6] = ["side", "control", "hands", "rear", "offset", "ball"];
pub const COLORS: [V; 3] = [
    V::new(0.14, 0.49, 0.62),
    V::new(0.81, 0.32, 0.22),
    V::new(0.27, 0.35, 0.57),
];
pub const NAMES: [&str; 22] = [
    "nose",
    "neck",
    "head",
    "crown",
    "pelvis",
    "chest",
    "grip",
    "club",
    "leftShoulder",
    "leftElbow",
    "leftWrist",
    "leftHip",
    "leftKnee",
    "leftAnkle",
    "leftToe",
    "rightShoulder",
    "rightElbow",
    "rightWrist",
    "rightHip",
    "rightKnee",
    "rightAnkle",
    "rightToe",
];

pub struct Settings {
    pub distance: f64,
    pub height: f64,
    pub tilt: f64,
    pub focal: f64,
    pub readout: f64,
    pub stature: f64,
    pub tempo: f64,
    pub style: usize,
    pub indoor: bool,
    pub marked: bool,
    pub exposure: f64,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            distance: 2.5,
            height: 0.9,
            tilt: -3.,
            focal: 1354.5454,
            readout: 0.,
            stature: 1.78,
            tempo: 1.,
            style: 0,
            indoor: false,
            marked: false,
            exposure: 0.001,
        }
    }
}
impl Settings {
    pub fn placement(&self, view: &str, portrait: bool) -> Result<Camera> {
        let angle = match view {
            "side" => 90.,
            "control" => 18.,
            "offset" => 15.,
            "hands" | "rear" | "ball" => 0.,
            _ => return Err("Unknown camera station".into()),
        };
        let aim_y = if matches!(view, "side" | "ball" | "control") {
            0.
        } else {
            -0.48
        };
        let mut camera = Lens {
            radius: self.distance,
            height: self.height,
            angle,
            tilt: self.tilt,
            focal: self.focal,
            readout: self.readout,
            aim_y,
        }
        .camera(portrait)?;
        if matches!(view, "hands" | "rear") {
            let direction = if view == "hands" { V::X } else { V::Y };
            camera.eye = V::new(0., -0.48, self.height) - self.distance * direction;
            let forward = (direction + self.tilt.to_radians().tan() * V::Z).normalize();
            let right = V::Z.cross(forward).normalize();
            camera.matrix = M::from_cols(right, forward.cross(right), forward).transpose();
        }
        Ok(camera)
    }
}
pub fn projected_ball(camera: &Camera, t: f64, ball: impl Fn(f64) -> V) -> [f64; 3] {
    let mut p = camera.project(ball(t));
    if camera.readout != 0. {
        for _ in 0..5 {
            let dt = if camera.height > camera.width {
                0.5 - (p[0] + 0.5) / camera.width as f64
            } else {
                (p[1] + 0.5) / camera.height as f64 - 0.5
            };
            p = camera.project(ball(t + camera.readout * dt.clamp(-0.5, 0.5)));
        }
    }
    p
}
fn rounded(x: f64, factor: f64) -> f64 {
    (x * factor).round_ties_even() / factor
}
pub fn projected_rig(camera: &Camera, joints: &BTreeMap<String, V>) -> Result<Value> {
    let mut body = true;
    let mut landmarks = BTreeMap::new();
    for (key, &point) in joints {
        let [x, y, _] = camera.project(point);
        if key != "club" {
            body &= in_frame(camera, point);
        }
        if !x.is_finite() || !y.is_finite() {
            return Err("landmark on camera plane".into());
        }
        landmarks.insert(key, [rounded(x, 1e4), rounded(y, 1e4)]);
    }
    let club = in_frame(camera, *joints.get("club").ok_or("missing club")?);
    Ok(json!({"joints":landmarks,"bodyInFrame":body,"clubInFrame":club}))
}

fn derivative(values: &[f64], width: usize) -> Vec<f64> {
    let n = values.len() / width;
    let mut out = Vec::with_capacity(values.len());
    for i in 0..n {
        let a = i.saturating_sub(1);
        let b = (i + 1).min(n - 1);
        out.extend(
            (0..width)
                .map(|k| (values[b * width + k] - values[a * width + k]) * FPS / (b - a) as f64),
        );
    }
    out
}
pub fn kinematics(path: &Path, samples: &[Body], swing: &WholeSwing) -> Result<()> {
    let n = samples.len();
    if n < 2 {
        return Err("need two frames for velocity".into());
    }
    let mut positions = vec![];
    let mut orientations = vec![];
    let mut flex = vec![];
    let mut club = [vec![], vec![], vec![]];
    let mut times = vec![];
    for (i, body) in samples.iter().enumerate() {
        let points = NAMES
            .map(|k| body.joints.get(k).copied())
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or("incomplete body sample")?;
        for offset in [8, 11, 15, 18] {
            let u = points[offset + 1] - points[offset];
            let v = points[offset + 2] - points[offset + 1];
            flex.push(u.cross(v).length().atan2(u.dot(v)));
        }
        positions.extend(points.into_iter().flat_map(|p| p.to_array()));
        orientations.extend(body.axes.into_iter().flat_map(|m| m.to_cols_array()));
        let t = i as f64 / FPS - IMPACT;
        times.push(t);
        let m = swing.motion(t);
        for (row, v) in club.iter_mut().zip(m[9..18].as_chunks::<3>().0) {
            row.extend_from_slice(v);
        }
    }
    let mut w = Writer::create(path)?;
    w.strings("names", &NAMES.map(String::from))?;
    w.float_array("positions", &[n, 22, 3], &positions)?;
    w.float_array("velocities", &[n, 22, 3], &derivative(&positions, 66))?;
    w.float_array("orientations", &[n, 5, 3, 3], &orientations)?;
    w.strings(
        "segments",
        &["waist", "chest", "head", "leftFoot", "rightFoot"].map(String::from),
    )?;
    w.strings(
        "flexionNames",
        &["leftElbow", "leftKnee", "rightElbow", "rightKnee"].map(String::from),
    )?;
    w.float_array("flexion", &[n, 4], &flex)?;
    w.float_array("flexionRate", &[n, 4], &derivative(&flex, 4))?;
    for (name, data) in ["shaft", "faceNormal", "faceUp"].into_iter().zip(&club) {
        w.float_array(name, &[n, 3], data)?;
    }
    w.floats("times", &times)?;
    w.finish()?;
    Ok(())
}
#[cfg(target_os = "macos")]
mod render;
#[cfg(target_os = "macos")]
pub use render::render;

#[cfg(not(target_os = "macos"))]
pub fn render(
    _: &Path,
    _: &Camera,
    _: &WholeSwing,
    _: &[Body],
    _: &Settings,
    _: u32,
) -> Result<Vec<Value>> {
    Err("the archived ray tracer requires macOS CGL".into())
}
pub fn trial(
    root: &Path,
    event: &Value,
    arc: &Path,
    views: &[&str],
    settings: &Settings,
) -> Result<()> {
    if settings.style >= COLORS.len()
        || !(0. < settings.exposure && settings.exposure <= 0.00417)
        || views.is_empty()
        || views.iter().collect::<BTreeSet<_>>().len() != views.len()
    {
        return Err(
            "Use unique stations, a known style and a positive exposure up to 4.17 ms".into(),
        );
    }
    let id = event["id"]
        .as_str()
        .filter(|x| !x.is_empty())
        .ok_or("missing event ID")?;
    let split = event["split"]
        .as_str()
        .filter(|x| matches!(*x, "train" | "dev" | "test"))
        .ok_or("invalid split")?;
    let h = Sha256::digest(id.as_bytes());
    let seed = u32::from_le_bytes([h[0], h[1], h[2], 0]);
    let key = format!("{:x}", Sha256::digest(format!("whole-v1/{id}")));
    let key = &key[..16];
    for view in views {
        settings.placement(view, true)?;
    }
    let swing = WholeSwing::new(event, arc, seed, settings.stature, settings.tempo)?;
    let samples = (0..960)
        .map(|i| swing.body(i as f64 / FPS - IMPACT))
        .collect::<Vec<_>>();
    let make = |path: &Path| -> Result<()> {
        fs::create_dir_all(path.parent().ok_or("root directory required")?)?;
        fs::create_dir(path)?;
        Ok(())
    };
    let lab = root.join("answers").join(split).join(key);
    make(&lab)?;
    kinematics(&lab.join("motion.npz"), &samples, &swing)?;
    let manifest = json!({"event":id,"family":event.get("family").unwrap_or(&event["id"]),"delivery":event["delivery"],"launch":event["launch"],"shape":event["shape"],"events":swing.events,"stature":settings.stature,"tempo":settings.tempo,"style":settings.style,"indoor":settings.indoor,"marked":settings.marked,"exposure":settings.exposure,"seed":seed});
    fs::write(lab.join("event.json"), serde_json::to_vec(&manifest)?)?;
    for view in views {
        for portrait in [true, false] {
            let camera = settings.placement(view, portrait)?;
            let label = format!("{view}-{}", if portrait { "portrait" } else { "landscape" });
            let leaf = root.join("inputs").join(split).join(key).join(&label);
            make(&leaf)?;
            let frames = render(
                &leaf.join("swing.mp4"),
                &camera,
                &swing,
                &samples,
                settings,
                seed,
            )?;
            let forward = camera.matrix.row(2);
            let aim = camera.eye + forward / forward.truncate().length();
            let mut truth = json!({"width":camera.width,"height":camera.height,"fps":FPS as usize,"focal":settings.focal,"eye":camera.eye.to_array(),"aim":aim.to_array(),"scanSeconds":settings.readout,"scanAxis":if portrait{"-x"}else{"+y"}});
            fs::write(leaf.join("camera.json"), serde_json::to_vec(&truth)?)?;
            truth["frames"] = Value::Array(frames);
            truth["event"] = json!(id);
            truth["view"] = json!(label);
            truth["impact"] = json!(IMPACT);
            fs::write(
                lab.join(format!("{label}.json")),
                serde_json::to_vec(&truth)?,
            )?;
        }
    }
    Ok(())
}
