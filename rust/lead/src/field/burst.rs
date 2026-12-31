//! New iOS StrikeCapture exports. Only setup, resting geometry and the device
//! trigger are decoded. Live trajectories, estimates and detections are ignored.
use super::{Window, AFTER, BEFORE};
use crate::camera_main::{HEIGHT, PROFILE, WIDTH};
use glam::{DMat3, DVec3};
use serde::Deserialize;
use serde_json::json;
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
};

const FRAME: usize = WIDTH * HEIGHT;
const FILE: &str = "frames-1080.gray";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Capture {
    version: usize,
    width: usize,
    height: usize,
    direction: f64,
    #[serde(default)]
    close: bool,
    practice_ball: Option<serde::de::IgnoredAny>,
    times_seconds: Vec<f64>,
    #[serde(default)]
    device_exposure_seconds: Vec<f64>,
    assumed_readout_seconds: f64,
    video_range_luma: bool,
    native_luma: Layout,
    lead_optics: Optics,
    frame_optics: Vec<Optics>,
    #[serde(rename = "live3D")]
    setup: Setup,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Layout {
    file: String,
    width: usize,
    height: usize,
    row_bytes: usize,
    pixel_scale: f64,
    pixel_offset: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Optics {
    is_ultra_wide: bool,
    width: usize,
    height: usize,
    fps: usize,
    fx: f64,
    fy: f64,
    cx: f64,
    cy: f64,
    #[serde(rename = "formatFOV")]
    fov: f64,
    distortion_correction: bool,
    focus_position: Option<f64>,
}

impl Optics {
    fn matches(&self, base: &Self) -> bool {
        !self.is_ultra_wide
            && (self.width, self.height, self.fps) == (WIDTH, HEIGHT, 240)
            && self.distortion_correction == base.distortion_correction
            && (50.0..=85.).contains(&self.fov)
            && (self.fov - base.fov).abs() < 0.01
            && (self.fov - 2. * (480. / self.fx).atan().to_degrees()).abs() <= 6.
            && (self.fy / self.fx - 1.).abs() < 0.025
            && (self.cx - 479.5).abs() < 48.
            && (self.cy - 269.5).abs() < 27.
            && (self.fx / base.fx - 1.).abs() < 0.01
            && (self.fy / base.fy - 1.).abs() < 0.01
            && (self.cx - base.cx).abs() < 4.
            && (self.cy - base.cy).abs() < 4.
    }
}

#[derive(Deserialize)]
struct Setup {
    model: String,
    position: String,
    event: f64,
    readout: f64,
    space: Space,
}

#[derive(Deserialize)]
struct Space {
    fx: f64,
    fy: f64,
    cx: f64,
    cy: f64,
    height: f64,
    radius: f64,
    up: [f64; 3],
    forward: [f64; 3],
    origin: [f64; 3],
    rest: [f64; 3],
}

fn window(c: &Capture) -> Result<(usize, Window), String> {
    let n = &c.native_luma;
    let base = &c.lead_optics;
    let live = &c.setup;
    let pts = &c.times_seconds;
    if c.version != 1
        || c.close
        || c.practice_ball.is_some()
        || (c.width, c.height) != (960, 540)
        || n.file != FILE
        || (n.width, n.height, n.row_bytes) != (WIDTH, HEIGHT, WIDTH)
        || n.pixel_scale != 2.
        || n.pixel_offset != 0.5
        || live.position != "lead"
        || live.model != "lead-main-native-v1"
        || !base.matches(base)
        || c.frame_optics.len() != pts.len()
    {
        return Err("expected one unchanging rear Main 1080p240 Lead burst".into());
    }
    if c.direction != 1. {
        return Err("Main burst replay currently requires target-right placement".into());
    }
    let index = pts
        .iter()
        .position(|&t| t == live.event)
        .ok_or("device trigger is not a captured frame")?;
    let start = index.saturating_sub(BEFORE);
    let stop = pts.len().min(index + AFTER + 1);
    let selected = &pts[start..stop];
    // Match the phone's measurement window. A drop in the extra saved
    // preroll must not discard an otherwise complete impact sequence.
    if !(7..=42).contains(&pts.len())
        || index < 2
        || index + 4 >= pts.len()
        || pts[0] < 0.
        || !pts.windows(2).all(|p| p[0] < p[1])
        || !c.frame_optics[start..stop].iter().all(|o| o.matches(base))
        || live.event - pts[start] < 0.006
        || pts[stop - 1] - live.event < 0.015
        || !selected
            .windows(2)
            .all(|p| (0.003..=0.0054).contains(&(p[1] - p[0])))
        || !(0.0039..=0.0046)
            .contains(&((pts[stop - 1] - pts[start]) / (selected.len() - 1) as f64))
        || live.readout.abs() > 1. / 240.
        || live.readout != c.assumed_readout_seconds
    {
        return Err("invalid device clock, readout or incomplete Main burst".into());
    }
    let s = &live.space;
    let up = DVec3::from_array(s.up);
    let forward = DVec3::from_array(s.forward);
    let rest = DVec3::from_array(s.rest);
    let origin = DVec3::from_array(s.origin);
    let rise = up.dot(rest - origin);
    if (up.length() - 1.).abs() > 1e-5
        || (forward.length() - 1.).abs() > 1e-5
        || up.dot(forward).abs() > 1e-5
        || up.z >= 0.
        || forward.x <= 0.
        || !(0.10..=2.50).contains(&s.height)
        || (up.dot(origin) + s.height).abs() > 1e-5
        || (s.radius - 0.021335).abs() > 1e-6
        || !(-1e-5..=0.10201).contains(&(rise - s.radius))
        || (rest - origin - up * rise).length() > 1e-5
        || !(0.2..12.).contains(&rest.z)
        || (s.fx / base.fx - 1.).abs() > 0.025
        || (s.fy / base.fy - 1.).abs() > 0.025
        || (s.fy / s.fx - 1.).abs() > 0.025
        || (s.cx - 479.5).abs() > 48.
        || (s.cy - 269.5).abs() > 27.
    {
        return Err("inconsistent Main mat, aim, intrinsics or resting geometry".into());
    }
    // SwingSpace stores the floor as origin. The Rust solver uses the ball at
    // rest as origin and sensor pixel centers, including the half-pixel shift.
    let axes = DMat3::from_cols(forward, up.cross(forward), up);
    let eye = -(axes.transpose() * rest);
    let (fx, fy, cx, cy) = (2. * s.fx, 2. * s.fy, 2. * s.cx + 0.5, 2. * s.cy + 0.5);
    let address = [
        cx + fx * rest.x / rest.z,
        cy - fy * rest.y / rest.z,
        2. * s.radius * (fx * fy).sqrt() / rest.z,
    ];
    if !eye.is_finite()
        || eye.y <= 0.
        || eye.z <= 0.
        || !(0.0..WIDTH as f64).contains(&address[0])
        || !(0.0..HEIGHT as f64).contains(&address[1])
        || !(2.0..=80.).contains(&address[2])
    {
        return Err("resting ball outside Main tracking envelope".into());
    }
    let camera = json!({
        "profile":PROFILE,"view":"lead","lens":"main","landscape":true,
        "sensor_size":[WIDTH,HEIGHT],"width":WIDTH,"height":HEIGHT,"clock_hz":240,
        "matrix":axes.transpose().to_cols_array_2d(),"eye":eye.to_array(),
        "focal":fx,"fy":fy,"cx":cx,"cy":cy,"horizontal_fov_deg":base.fov,
        "distortion_correction":base.distortion_correction,"residual_distortion_measured":false,
        "readout_s":live.readout,"readout_measured":false,
    });
    Ok((
        start,
        Window {
            mode: "device".into(),
            frames: vec![],
            times: pts[start..stop].iter().map(|t| t - live.event).collect(),
            address,
            camera,
            trigger_s: live.event,
            trigger_confidence: 1.,
        },
    ))
}

fn metadata(root: &Path) -> Result<Capture, String> {
    let file = File::open(root.join("capture.json")).map_err(|e| format!("capture.json: {e}"))?;
    if file.metadata().map_err(|e| e.to_string())?.len() > 2 * 1024 * 1024 {
        return Err("oversized Lead capture metadata".into());
    }
    serde_json::from_reader(BufReader::new(file))
        .map_err(|e| format!("invalid capture.json or missing Main setup: {e}"))
}

/// Reproduce a mount from a real saved setup. No trajectory, frame pixels,
/// estimated launch or reference outcome can enter the rendered view.
pub fn scene_setup(root: &Path) -> Result<serde_json::Value, String> {
    scene_camera(&metadata(root)?)
}

fn scene_camera(c: &Capture) -> Result<serde_json::Value, String> {
    let (start, w) = window(c)?;
    let s = &c.setup.space;
    let up = DVec3::from_array(s.up);
    let fwd = DVec3::from_array(s.forward);
    let axes = DMat3::from_cols(fwd, up.cross(fwd), up);
    // Flight scenes use the mat, not the center of a teed ball, as z=0.
    let eye = -(axes.transpose() * DVec3::from_array(s.origin));
    let mut cam = w.camera;
    let focal = 2. * c.lead_optics.fx;
    let sensor = &c.lead_optics;
    let focus: Vec<_> = c.frame_optics[start..start + w.times.len()]
        .iter()
        .filter_map(|frame| frame.focus_position)
        .collect();
    if !focus.is_empty() {
        if focus.len() != w.times.len() || focus.iter().any(|p| !(0.0..=1.).contains(p)) {
            return Err("invalid Main focus telemetry".into());
        }
        let lo = focus.iter().copied().fold(1., f64::min);
        let hi = focus.iter().copied().fold(0., f64::max);
        cam["focus_range"] = json!([lo, hi]);
    }
    // The USD camera is centered with square pixels. The native sensor
    // transform, including principal point, runs after the render and mask.
    cam["mount"] = json!("main-setup");
    cam["world_axes"] = json!(["forward_m", "right_m", "up_m"]);
    cam["eye"] = json!(eye.to_array());
    cam["focal"] = json!(focal);
    cam["fy"] = json!(focal);
    cam["cx"] = json!(959.5);
    cam["cy"] = json!(539.5);
    cam["horizontal_fov_deg"] = json!(2. * (960. / focal).atan().to_degrees());
    cam["pitch_deg"] = json!((-up.z).clamp(-1., 1.).asin().to_degrees());
    cam["roll_deg"] = json!(up.x.atan2(up.y).to_degrees());
    cam["sensor"] = json!({"fx":focal,"fy":2.*sensor.fy,"cx":2.*sensor.cx+0.5,
        "cy":2.*sensor.cy+0.5,"format_fov_deg":sensor.fov});
    if c.device_exposure_seconds.len() != c.times_seconds.len() {
        return Err("missing exposure log for device setup".into());
    }
    let mut values = c.device_exposure_seconds[start..start + w.times.len()].to_vec();
    if values.iter().any(|t| !(*t > 0. && *t <= 1. / 240.)) {
        return Err("invalid exposure for Main 240 fps".into());
    }
    values.sort_by(f64::total_cmp);
    cam["exposure_s"] = json!(values[values.len() / 2]);
    crate::camera_main::require(&cam)?;
    Ok(cam)
}

/// Decode a single saved Strike directory. Preserve actual PTS, with at most
/// twelve frames before the trigger and 24 after it. Never pad or upsample.
pub fn main_burst(root: &Path) -> Result<Window, String> {
    let c = metadata(root)?;
    let (start, mut w) = window(&c)?;
    let mut raw = File::open(root.join(FILE)).map_err(|e| format!("{FILE}: {e}"))?;
    if raw.metadata().map_err(|e| e.to_string())?.len() != (FRAME * c.times_seconds.len()) as u64 {
        return Err("native luma size does not match frame timestamps".into());
    }
    w.frames.resize(w.times.len() * FRAME, 0);
    raw.seek(SeekFrom::Start((start * FRAME) as u64))
        .and_then(|_| raw.read_exact(&mut w.frames))
        .map_err(|e| format!("{FILE}: {e}"))?;
    if c.video_range_luma {
        for p in &mut w.frames {
            *p = ((u16::from(p.saturating_sub(16)).min(219) * 255 + 109) / 219) as u8;
        }
    }
    Ok(w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Temp;
    use serde_json::Value;
    use std::{fs, io::Write};

    // Mirror JSONEncoder(SwingSpace): SIMD3 encodes as [x,y,z]. Native
    // cx=959.5, cy=539.5, and drift-free projection includes the 0.5 offset.
    fn example() -> Value {
        let optics = json!({"isUltraWide":false,"width":1920,"height":1080,"fps":240,
            "fx":675,"fy":674,"cx":479.5,"cy":269.5,"formatFOV":70.65,
            "distortionCorrection":false,"focalSource":"frame"});
        let pts: Vec<_> = (0..8).map(|i| 1. + f64::from(i) / 240.).collect();
        json!({"version":1,"width":960,"height":540,"direction":1,"videoRangeLuma":true,
            "assumedReadoutSeconds":0.003,"timesSeconds":pts,"leadOptics":optics,
            "frameOptics":vec![optics.clone();pts.len()],
            "nativeLuma":{"width":1920,"height":1080,"rowBytes":1920,"file":FILE,
                "pixelScale":2,"pixelOffset":0.5},
            "live3D":{"model":"lead-main-native-v1","position":"lead","event":pts[3],
                "readout":0.003,"space":{"fx":675,"fy":674,"cx":479.5,"cy":269.5,
                  "up":[0,0.8,-0.6],"forward":[1,0,0],"radius":0.021335,
                  "height":0.961335,"rest":[-0.3,-0.05,1.5],"origin":[-0.3,-0.067068,1.512801]},
                "airborne":{"ignore":true},"observations":["ignored"]},
            "estimates":"ignored","detections":"ignored"})
    }

    #[test]
    fn setup_uses_floor_pose_and_never_shot_outputs() {
        let mut data = example();
        data["deviceExposureSeconds"] = json!(vec![1. / 6000.; 8]);
        let read = |v: Value| scene_camera(&serde_json::from_value(v).unwrap());
        let cam = read(data.clone()).unwrap();
        assert!((cam["eye"][2].as_f64().unwrap() - 0.961335).abs() < 1e-8);
        assert_eq!(cam["sensor"]["fy"], 1348.);
        let [x, y, _] = crate::camera::Camera::new(&cam)
            .unwrap()
            .project([0., 0., 0.021335]);
        assert!((x - 689.5).abs() < 1e-8 && (y - 584.5).abs() < 1e-8);
        assert!(crate::camera_main::usd(&cam, DVec3::ZERO)
            .unwrap()
            .contains("focalLength = 25.3125"));
        data["estimates"] = json!({"ball_speed_mph": 260.});
        data["live3D"]["launch"] = json!([100., 2.]);
        assert_eq!(read(data.clone()).unwrap(), cam);
        data["frameOptics"][0]["focusPosition"] = json!(0.9);
        assert!(read(data.clone()).is_err());
        for f in data["frameOptics"].as_array_mut().unwrap() {
            f["focusPosition"] = json!(0.8);
        }
        data["frameOptics"][2]["focusPosition"] = json!(0.81);
        assert_eq!(
            read(data.clone()).unwrap()["focus_range"],
            json!([0.8, 0.81])
        );
        data["deviceExposureSeconds"][2] = json!(0.01);
        assert!(read(data).is_err());
    }

    #[test]
    fn native_capture_coordinates_and_range() {
        let t = Temp::new().unwrap();
        fs::write(
            t.0.join("capture.json"),
            serde_json::to_vec(&example()).unwrap(),
        )
        .unwrap();
        let mut file = File::create(t.0.join(FILE)).unwrap();
        file.write_all(&[16, 235]).unwrap();
        assert!(main_burst(&t.0).is_err());
        file.set_len((FRAME * 8) as u64).unwrap();
        let w = main_burst(&t.0).unwrap();
        assert_eq!(w.frames.len(), 8 * FRAME);
        assert_eq!(&w.frames[..2], &[0, 255]);
        assert_eq!(w.times[3], 0.);
        assert_eq!(w.camera["focal"], 1350.);
        assert_eq!(w.camera["fy"], 1348.);
        assert!((w.address[0] - 689.5).abs() < 1e-8);
        assert!((w.address[1] - (539.5 + 1348. / 30.)).abs() < 1e-8);
        assert!((w.camera["eye"][2].as_f64().unwrap() - 0.94).abs() < 1e-8);
    }

    #[test]
    fn checks_drops_only_within_the_measurement_window() {
        let mut c: Capture = serde_json::from_value(example()).unwrap();
        c.setup.event = c.times_seconds[2];
        let (_, short) = window(&c).unwrap();
        assert_eq!(short.times[2], 0.);
        c.times_seconds = (0..40).map(|i| 1. + f64::from(i) / 240.).collect();
        c.frame_optics = (0..40)
            .map(|_| serde_json::from_value(example()["leadOptics"].clone()).unwrap())
            .collect();
        c.setup.event = c.times_seconds[13];
        c.times_seconds[0] -= 1. / 240.;
        let (start, w) = window(&c).unwrap();
        assert_eq!((start, w.times.len()), (1, 37));
        c.times_seconds[1] -= 1. / 240.;
        assert!(window(&c).is_err());
    }

    #[test]
    fn rejects_mismatched_bursts() {
        for (field, value) in [
            ("/leadOptics/isUltraWide", json!(true)),
            ("/frameOptics/2/fps", json!(120)),
            ("/frameOptics/1/fx", json!(720)),
            ("/nativeLuma/file", json!("frames.gray")),
            ("/direction", json!(-1)),
            ("/live3D/event", json!(2.)),
            ("/live3D/space/origin/0", json!(0.1)),
            ("/live3D/space/forward/2", json!(0.5)),
            ("/timesSeconds/7", json!(1.0)),
        ] {
            let mut data = example();
            *data.pointer_mut(field).unwrap() = value;
            assert!(
                window(&serde_json::from_value(data).unwrap()).is_err(),
                "{field}"
            );
        }
    }
}
