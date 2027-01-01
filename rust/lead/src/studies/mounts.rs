//! Reuse the same Lead deliveries across camera poses. No labels are detector inputs.
mod mesh;

use super::Result;
use crate::generate::{checked, string};
use glam::DVec3;
use lead::{
    camera::{number, xyz, Camera},
    camera_main::{self, HEIGHT, WIDTH},
    package,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    io::{BufWriter, Write},
    path::Path,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Mount {
    tilt: i32,
    roll: i32,
    distance: i32,
    x: i32,
    y: i32,
}

impl Mount {
    const fn new(tilt: i32, roll: i32, distance: i32) -> Self {
        Self {
            tilt,
            roll,
            distance,
            x: 37,
            y: 61,
        }
    }
    fn id(self) -> String {
        format!(
            "t{}-r{}-d{}-x{}-y{}",
            self.tilt, self.roll, self.distance, self.x, self.y
        )
    }

    // Choose a physical stand by tracing the requested address ray backwards.
    // Positive world Y points toward the stand. The target is world +X.
    fn camera(self) -> Result<Value> {
        let (s, c) = (self.tilt as f64).to_radians().sin_cos();
        let (sr, cr) = (self.roll as f64).to_radians().sin_cos();
        let up = c * DVec3::Z - s * DVec3::Y;
        let right = cr * DVec3::X + sr * up;
        let vertical = cr * up - sr * DVec3::X;
        let forward = -c * DVec3::Y - s * DVec3::Z;
        let f = camera_main::main_focal();
        let ray = forward + right * ((self.x as f64 / 100. - 0.5) * WIDTH as f64 / f)
            - vertical * ((self.y as f64 / 100. - 0.5) * HEIGHT as f64 / f);
        let eye = 0.021335 * DVec3::Z - ray.normalize() * (self.distance as f64 / 100.);
        let value = json!({
            "view": "lead", "landscape": true, "lens": "main", "profile": camera_main::PROFILE,
            "sensor_size": [WIDTH, HEIGHT], "width": WIDTH, "height": HEIGHT, "clock_hz": 240,
            "cx": 959.5, "cy": 539.5, "focal": f, "horizontal_fov_deg": camera_main::MAIN_FOV,
            "eye": eye.to_array(), "matrix": [right.to_array(), vertical.to_array(), forward.to_array()],
            "pitch_deg": self.tilt, "roll_deg": self.roll, "mount": self.id(),
            "world_axes": ["forward_m", "right_m", "up_m"], "projection": "rectilinear",
            "residual_distortion_measured": false
        });
        camera_main::require(&value)?;
        Ok(value)
    }
}

const REFERENCE: Mount = Mount::new(47, 0, 155);
// Paired pixel subset, fixed before looking at the reconstructions.
const VIEWS: [Mount; 10] = [
    REFERENCE,
    Mount::new(39, 5, 135),
    Mount::new(38, -6, 155),
    Mount::new(38, 6, 125),
    Mount::new(42, 3, 155),
    Mount::new(47, -6, 155),
    Mount::new(55, 6, 170),
    Mount::new(30, 10, 155),
    Mount::new(47, 0, 110),
    Mount::new(47, 0, 225),
];

fn mounts(dev: bool) -> BTreeSet<Mount> {
    let mut list = BTreeSet::from(VIEWS);
    for t in [38, 42, 47, 55] {
        for r in [-6, 0, 6] {
            for d in [125, 155, 170] {
                list.insert(Mount::new(t, r, d));
                for x in [30, 44] {
                    for y in [40, 68] {
                        list.insert(Mount {
                            x,
                            y,
                            ..Mount::new(t, r, d)
                        });
                    }
                }
            }
        }
    }
    if dev {
        for t in [25, 30, 35, 38, 39, 40, 42, 45, 47, 50, 55, 60, 65, 70, 75] {
            for r in [-10, -6, -3, 0, 3, 6, 10] {
                for d in [110, 125, 140, 155, 170, 200, 225] {
                    list.insert(Mount::new(t, r, d));
                }
            }
        }
    }
    list
}

fn framing_grid() -> BTreeSet<Mount> {
    let mut set = BTreeSet::new();
    // Approximate the old off-center setup independently of the field gate.
    set.insert(Mount {
        x: 35,
        y: 45,
        ..Mount::new(39, 5, 130)
    });
    for tilt in [38, 42, 47, 55] {
        for roll in [-6, -3, 0, 3, 6] {
            for distance in [135, 145, 155, 165, 175] {
                for x in [30, 34, 37, 40] {
                    for y in [50, 55, 61, 66] {
                        set.insert(Mount {
                            tilt,
                            roll,
                            distance,
                            x,
                            y,
                        });
                    }
                }
            }
        }
    }
    set
}

fn inside(p: [f64; 3]) -> bool {
    (-0.5..WIDTH as f64 - 0.5).contains(&p[0]) && (-0.5..HEIGHT as f64 - 0.5).contains(&p[1])
}

struct Source<'a> {
    id: &'a str,
    info: &'a Value,
    scene: Value,
    instant: Value,
    trace: Value,
}

impl<'a> Source<'a> {
    fn read(root: &Path, info: &'a Value) -> Result<Self> {
        let id = string(&info["id"])?;
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err("invalid clip ID".into());
        }
        let source = root.join("scenes").join(id);
        let data = |name: &str, hash: &Value| -> Result<Value> {
            Ok(serde_json::from_slice(&checked(&source.join(name), hash)?)?)
        };
        let scene = data("scene.json", &info["sha256"])?;
        let instant = data("instant.json", &info["instant_sha256"])?;
        let trace = data("trajectory.json", &scene["trajectory_sha256"])?;
        checked(&source.join("scene.usda"), &scene["stage_sha256"])?;
        camera_main::require(&scene["camera"])?;
        if scene["clip_id"] != id
            || scene["diagnostic"] != false
            || scene["hit"] != true
            || scene["split"] != info["split"]
            || scene["head"] != info["head"]
            || scene["review_only"] != true
            || !matches!(string(&scene["split"])?, "dev" | "train")
            || instant["frames"].as_array().is_none_or(|f| f.len() != 37)
            || trace["fps"] != 240
            || !(-0.5..=0.5).contains(&number(&scene["phase"])?)
        {
            return Err(format!("wrong source or clock for {id}").into());
        }
        Ok(Self {
            id,
            info,
            scene,
            instant,
            trace,
        })
    }
    fn record(&self, mount: Mount) -> Result<Value> {
        Ok(json!({
            "id": mount.id(), "clip_id": self.id, "camera": mount.camera()?,
            "velocity": xyz(&self.trace["velocities_mps"][0])?.to_array(),
            "source_group": string(&self.info["source_group"])?, "split": self.info["split"]
        }))
    }
    fn stage(&self, root: &Path, out: &Path, mount: Mount) -> Result<Value> {
        let mut row = self.record(mount)?;
        let cam = Camera::new(&row["camera"])?;
        let origin = xyz(&self.scene["club"]["tool_origin_usd_m"])?;
        let layer = camera_main::usd(&row["camera"], origin)?;
        let base = package::relative(out, &root.join("scenes").join(self.id).join("scene.usda"))?;
        if base.contains(['@', '\n', '\r']) {
            return Err("invalid USD path".into());
        }
        let path = out.join(format!("{}-{}.usda", self.id, mount.id()));
        let stage = format!(
            r#"#usda 1.0
(
    startTimeCode = 312
    endTimeCode = 348
    framesPerSecond = 240
    timeCodesPerSecond = 240
    metersPerUnit = 1
    upAxis = "Z"
    subLayers = [@{base}@]
)
over "World" {{
{layer}}}
"#
        );
        fs::write(&path, stage)?;
        let mut frames = vec![];
        for (i, f) in self.instant["frames"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            let tick = i as i32 - 12;
            if f["tick"] != tick
                || (number(&f["time_s"])? - tick as f64 / 240.).abs() > 1e-9
                || number(&f["readout_s"])? != 0.
            {
                return Err("not an instantaneous frame".into());
            }
            let p = cam.project(xyz(&f["ball_m"])?.to_array());
            let c = cam.project(xyz(&f["club_m"])?.to_array());
            frames.push(json!({
                "tick": tick, "ball_px": p, "ball_in_frame": inside(p),
                "club_px": &c[..2], "club_in_frame": inside(c)
            }));
        }
        row["frames"] = json!(frames);
        row["usd"] = json!(path);
        row["readout_s"] = json!(0.);
        Ok(row)
    }
    fn sample(&self, mount: Mount) -> Result<Value> {
        let mut row = self.record(mount)?;
        let cam = Camera::new(&row["camera"])?;
        let mut frames = Vec::with_capacity(27);
        let phase = number(&self.scene["phase"])?;
        let readout = 0.003;
        for tick in -2..=24 {
            let time = (tick as f64 - phase) / 240.;
            let (p, px, mid) = rolling_sample(&cam, &self.trace, time, readout)?;
            frames.push(json!({
                "tick": tick, "time_s": time, "ball_row_s": mid,
                "ball_px": px, "ball_in_frame": inside(px), "ball_m": p
            }));
        }
        row["frames"] = Value::Array(frames);
        row["readout_s"] = json!(readout);
        Ok(row)
    }
}

// A fast shot near the edge can move faster in y than the scanning row.
// Keep the production label clock whenever it converges. Otherwise bracket
// the exposure inside the sensor readout, rejecting discontinuities behind
// the camera instead of inventing a visible point.
fn rolling_sample(
    cam: &Camera,
    trace: &Value,
    t: f64,
    scan: f64,
) -> Result<([f64; 3], [f64; 3], f64)> {
    match cam.delivery_ball(trace, t, scan) {
        Ok(sample) => return Ok(sample),
        Err(s) if s == "row clock did not converge" => {}
        Err(s) => return Err(s.into()),
    }
    let (mut a, mut b) = (t - scan.abs() * 0.5, t + scan.abs() * 0.5);
    for _ in 0..42 {
        let mid = (a + b) * 0.5;
        let p = lead::flight::position(trace, mid.max(0.))?;
        let px = cam.project(p);
        let dt = mid - t - scan * (((px[1] + 0.5) / HEIGHT as f64).clamp(0., 1.) - 0.5);
        if dt.abs() < 1e-11 {
            return Ok((p, px, mid));
        }
        if dt < 0. {
            a = mid
        } else {
            b = mid
        }
    }
    let p = lead::flight::position(trace, t.max(0.))?;
    let px = cam.project(p);
    if inside(px) {
        return Err("unresolved in-frame scanline".into());
    }
    Ok((p, px, t))
}

// The overlay keeps the approved animation, material and camera. Only the
// tessellation of the rendered ball changes. Never replace the source layer.
fn calibration_panel(out: &Path) -> Result<()> {
    let mesh = mesh::calibration_mesh();
    let mut panel = BufWriter::new(fs::File::create(out.join("mesh.jsonl"))?);
    for line in fs::read_to_string(out.join("validation.jsonl"))?.lines() {
        let mut frame: Value = serde_json::from_str(line)?;
        let path = Path::new(string(&frame["usd"])?);
        let original = fs::read_to_string(path)?;
        let base = original.strip_suffix("}\n").ok_or("invalid view layer")?;
        let dst = path.with_extension("mesh.usda");
        fs::write(&dst, format!("{base}{mesh}}}\n"))?;
        frame["usd"] = json!(dst);
        writeln!(panel, "{frame}")?;
    }
    panel.flush()?;
    Ok(())
}

pub(super) fn run(name: &str, args: &[String]) -> Result<()> {
    let (collection, output) = match (name, args) {
        ("mount-study", [root, out]) => (root, Some(out)),
        ("mount-framing", [root]) => (root, None),
        _ => {
            return Err(concat!(
                "usage: lead mount-study MAIN_COLLECTION NEW_DIRECTORY",
                " or lead mount-framing MAIN_COLLECTION"
            )
            .into())
        }
    };
    let root = fs::canonicalize(collection)?;
    let index: Value = serde_json::from_slice(&fs::read(root.join("collection.json"))?)?;
    if index["schema"] != camera_main::SET
        || index["review_only"] != true
        || index["camera_profile"] != camera_main::PROFILE
    {
        return Err("reviewed Main collection required".into());
    }
    let cases = index["cases"].as_array().ok_or("missing cases")?;
    let Some(output) = output else {
        let grid = framing_grid();
        return stream(&root, cases, Some(&grid), std::io::stdout().lock());
    };
    fs::create_dir(output)?;
    let out = fs::canonicalize(output)?;
    let mut groups = BTreeSet::new();
    let mut heads = BTreeSet::new();
    let mut stages = BufWriter::new(fs::File::create(out.join("stages.jsonl"))?);
    let mut interior = BufWriter::new(fs::File::create(out.join("validation.jsonl"))?);
    for info in cases
        .iter()
        .filter(|v| v["diagnostic"] == false && v["split"] == "dev")
    {
        let head = string(&info["head"])?;
        let group = string(&info["source_group"])?;
        if heads.contains(head) || groups.contains(group) {
            continue;
        }
        let src = Source::read(&root, info)?;
        for m in VIEWS {
            let frame = src.stage(&root, &out, m)?;
            writeln!(stages, "{frame}")?;
            if m == REFERENCE {
                writeln!(interior, "{frame}")?;
            }
        }
        // Repeat the comparison with room for a regulation ball to exit right.
        for m in [
            Mount::new(38, -6, 165),
            Mount::new(42, 3, 155),
            Mount::new(47, -6, 165),
        ] {
            let frame = src.stage(&root, &out, Mount { x: 34, ..m })?;
            writeln!(interior, "{frame}")?;
            if heads.is_empty() && m == Mount::new(42, 3, 155) {
                fs::write(out.join("guide.json"), serde_json::to_vec(&frame)?)?;
            }
        }
        heads.insert(head);
        groups.insert(group);
    }
    if heads.is_empty() {
        return Err("no development shots".into());
    }
    stages.flush()?;
    interior.flush()?;
    calibration_panel(&out)?;
    eprintln!(
        "{} paired Storm views plus a framing panel and guide check",
        heads.len() * VIEWS.len()
    );
    stream(
        &root,
        cases,
        None,
        fs::File::create(out.join("observations.jsonl"))?,
    )
}

fn stream(
    root: &Path,
    cases: &[Value],
    grid: Option<&BTreeSet<Mount>>,
    out: impl Write,
) -> Result<()> {
    let mut samples = BufWriter::new(out);
    let mut clips = BTreeSet::new();
    let (train, dev) = (mounts(false), mounts(true));
    let mut n = 0;
    for info in cases.iter().filter(|v| v["diagnostic"] == false) {
        let src = Source::read(root, info)?;
        if !clips.insert(src.id) {
            return Err("duplicate clip".into());
        }
        let placements = grid.unwrap_or(if info["split"] == "dev" { &dev } else { &train });
        for &m in placements {
            writeln!(samples, "{}", src.sample(m)?)?;
            n += 1;
        }
    }
    samples.flush()?;
    if clips.is_empty() {
        return Err("empty projection inventory".into());
    }
    eprintln!("{} clips, {n} projection cases", clips.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stand_rotation_preserves_aim_and_physical_range() {
        for m in mounts(true).union(&mounts(false)) {
            let cam = m.camera().unwrap();
            let eye = xyz(&cam["eye"]).unwrap();
            let (right, up, axis) = (
                xyz(&cam["matrix"][0]).unwrap(),
                xyz(&cam["matrix"][1]).unwrap(),
                xyz(&cam["matrix"][2]).unwrap(),
            );
            assert!((right.z.atan2(up.z).to_degrees() - m.roll as f64).abs() < 1e-8);
            assert!(((-axis.z).asin().to_degrees() - m.tilt as f64).abs() < 1e-8);
            let ball = 0.021335 * DVec3::Z;
            assert!(((ball - eye).length() * 100. - m.distance as f64).abs() < 1e-8);
            let c = Camera::new(&cam).unwrap();
            let [x, y, d] = c.project(ball.to_array());
            assert!((x + 0.5 - m.x as f64 * 19.2).abs() < 1e-8);
            assert!((y + 0.5 - m.y as f64 * 10.8).abs() < 1e-8);
            assert!((25.0..57.).contains(&d));
            assert!(c.project([0.1, 0., ball.z])[0] > x);
        }
    }
    #[test]
    fn projections_keep_sensor_clocks_separate() {
        let c = Camera::new(&REFERENCE.camera().unwrap()).unwrap();
        let trace = json!({"times_s":[0.,0.02],"positions_m":[[0.,0.,0.021335],[0.7,0.02,0.25]],"events":[]});
        for time in [-0.004, 0.005, 0.012] {
            let (_, px, t) = c.delivery_ball(&trace, time, 0.003).unwrap();
            assert!((t - time - 0.003 * ((px[1] + 0.5) / 1080. - 0.5)).abs() < 1e-10);
            let (world, _, instant) = c.delivery_ball(&trace, time, 0.).unwrap();
            assert_eq!(instant, time);
            if time < 0. {
                assert_eq!(world, [0., 0., 0.021335]);
            } else {
                assert_ne!(t, instant)
            }
        }
        assert!(c.delivery_ball(&trace, 0., 0.005).is_err());
        assert!(c.delivery_ball(&trace, f64::NAN, 0.).is_err());
    }
    #[test]
    fn development_views_reuse_the_control_and_training_grid() {
        assert_eq!(framing_grid().len(), 1601);
        assert!(framing_grid().contains(&REFERENCE));
        assert!(mounts(false).is_subset(&mounts(true)));
        for dev in [true, false] {
            let ids = mounts(dev).iter().map(|m| m.id()).collect::<BTreeSet<_>>();
            assert_eq!(ids.len(), mounts(dev).len());
            assert!(ids.contains(&REFERENCE.id()));
            for v in VIEWS {
                assert!(ids.contains(&v.id()));
            }
        }
    }
}
