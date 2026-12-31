//! Retrospective Dec 20 Main replay. One physical 1080p240 take, 32 reviewed
//! ball locations and departure markers. This is an assisted, single-mount
//! diagnostic, never an autonomous detection or cross-session evaluation.
use super::{checked, Window, AFTER, BEFORE};
use crate::camera_main::{main_focal, require, HEIGHT, MAIN_FOV, PROFILE, WIDTH};
use glam::{DMat3, DVec3};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::SystemTime,
};

const MOVIE: &str = "7589410a527cb1d651acbde3efae2919ae7373f11b231dff6dc4cfbf7663aba6";
const CAPTURE: &str = "67ec3c9a207a1fc3ddfccb41705d5864252b09dedcdf1bf6de925c9d1e15bf58";
const MARKERS: &str = "19c42080f4bfa1a4a67ba99a757fc7a17e3acaeabadf1976cd0732c9d7f0440e";
const GEOMETRY: &str = "45e2d304ce04b6529e3de99516c01162e4c0bb82c0a99aabe3c6939e9b39e9b1";
const CLOCKS: &str = "50c025b1c7d35f34933184d1ac0d2cc370d51bd6adf2997094e2a359ef8878b8";
const PIXELS: usize = WIDTH * HEIGHT;
const BURST: usize = BEFORE + AFTER + 1;
const GATHER: usize = 48;
const HZ: f64 = 60000.;

// Stream the 13.8 GB immutable source once per replay process. A symlink
// replacement, length or modification-time change invalidates the cached check.
fn movie(root: &Path) -> Result<PathBuf, String> {
    static VERIFIED: Mutex<Option<(PathBuf, u64, SystemTime)>> = Mutex::new(None);
    let path = root
        .join("swing.mov")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let stat = path.metadata().map_err(|e| e.to_string())?;
    let key = (
        path.clone(),
        stat.len(),
        stat.modified().map_err(|e| e.to_string())?,
    );
    let mut last = VERIFIED
        .lock()
        .map_err(|_| "Main verification interrupted")?;
    if last.as_ref() != Some(&key) {
        let mut file = fs::File::open(&path).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        io::copy(&mut file, &mut hash).map_err(|e| e.to_string())?;
        if format!("{:x}", hash.finalize()) != MOVIE {
            return Err("unexpected Main source recording".into());
        }
        *last = Some(key);
    }
    Ok(path)
}

#[derive(Deserialize)]
struct Marker {
    id: u32,
    marker: f64,
    x: f64,
    y: f64,
}

#[derive(Deserialize)]
struct Reviewed {
    fov: f64,
    cases: Vec<Marker>,
}

// Whitelist the pre-impact mat and ball-drop calibration only. Ignore the
// archived detector's tracks, its refined address and its sampling variants.
#[derive(Deserialize)]
struct Setup {
    id: String,
    height: f64,
    forward: [f64; 3],
    up: [f64; 3],
    focal: f64,
}

fn markers(root: &Path) -> Result<Vec<Marker>, String> {
    let meta: Value = serde_json::from_slice(&checked(&root.join("capture.json"), CAPTURE)?)
        .map_err(|e| e.to_string())?;
    let data: Reviewed = serde_json::from_slice(&checked(&root.join("markers.json"), MARKERS)?)
        .map_err(|e| e.to_string())?;
    if meta["viewpoint"] != "lead"
        || meta["mount"] != "landscape"
        || meta["capture"]["width"] != WIDTH
        || meta["capture"]["height"] != HEIGHT
        || meta["capture"]["fps"] != 240
        || meta["teeMM"] != 0
        || !meta["focalPixels"]
            .as_f64()
            .is_some_and(|f| (f - main_focal()).abs() < 1e-8)
        || data.fov != MAIN_FOV
        || !data.cases.iter().map(|r| r.id).eq(20..=51)
    {
        return Err("unexpected Main camera or event inventory".into());
    }
    Ok(data.cases)
}

fn calibration(setup: &Setup, mark: &Marker) -> Result<(Value, [f64; 3]), String> {
    // Transform pixel *centers*, not just coordinates. Frames are never resized.
    let x = 2. * mark.x + 0.5;
    let y = 2. * mark.y + 0.5;
    let focal = 2. * setup.focal;
    let up = DVec3::from_array(setup.up).normalize();
    let forward = DVec3::from_array(setup.forward)
        .reject_from_normalized(up)
        .normalize();
    let axes = DMat3::from_cols(forward, up.cross(forward), up);
    let ray = DVec3::new((x - 959.5) / focal, (539.5 - y) / focal, 1.);
    let depth = (setup.height - 0.021335) / -up.dot(ray);
    if setup.id != mark.id.to_string()
        || !(0.2..15.).contains(&depth)
        || !(0.0..WIDTH as f64).contains(&x)
        || !(0.0..HEIGHT as f64).contains(&y)
    {
        return Err("invalid Main address or geometry".into());
    }
    let eye = -(axes.transpose() * (depth * ray));
    // Readout was not measured. Match the historical zero-sweep comparator.
    let camera = json!({
        "profile":PROFILE,"view":"lead","lens":"main","landscape":true,
        "sensor_size":[WIDTH,HEIGHT],"width":WIDTH,"height":HEIGHT,"clock_hz":240,
        "matrix":axes.transpose().to_cols_array_2d(),"eye":eye.to_array(),
        "focal":focal,"horizontal_fov_deg":MAIN_FOV,"cx":959.5,"cy":539.5,
        "readout_s":0.0,"readout_measured":false,"residual_distortion_measured":false,
        "mount_changed_warning":true,
    });
    require(&camera)?;
    Ok((camera, [x, y, 0.04267 * focal / depth]))
}

fn clock(log: &str, marker: f64, expected: &[i64]) -> Result<(usize, Vec<f64>, f64), String> {
    if !log.contains("time_base: 1/60000,") || expected.len() != 30 {
        return Err("unexpected Main time base or packet count".into());
    }
    let ticks: Vec<i64> = log
        .lines()
        .filter(|line| line.contains("showinfo"))
        .filter_map(|line| line.split_once(" pts:"))
        .map(|(_, s)| {
            s.split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .ok_or("invalid decoded PTS")
        })
        .take(GATHER)
        .collect::<Result<_, _>>()?;
    let j = ticks
        .iter()
        .position(|&p| (p as f64 - marker * HZ).abs() <= 1.)
        .ok_or("missing reviewed departure PTS")?;
    if ticks.len() != GATHER
        || j < BEFORE
        || j + AFTER >= GATHER
        || ticks.windows(2).any(|pair| pair[1] <= pair[0])
        || !ticks[j - 5..=j + AFTER]
            .iter()
            .map(|p| p - ticks[j])
            .eq(expected.iter().copied())
    {
        return Err("incomplete or misaligned Main window".into());
    }
    let start = j - BEFORE;
    let times = ticks[start..start + BURST]
        .iter()
        .map(|p| (p - ticks[j]) as f64 / HZ)
        .collect();
    Ok((start, times, ticks[j] as f64 / HZ))
}

fn expand(y: u8) -> u8 {
    // Original yuv420p limited-range luma. Preserve one sample per sensor pixel.
    ((u16::from(y.saturating_sub(16)).min(219) * 255 + 109) / 219) as u8
}

pub fn main_ids(root: &Path) -> Result<Vec<String>, String> {
    let cases = markers(root)?;
    movie(root)?;
    Ok(cases.into_iter().map(|r| r.id.to_string()).collect())
}

pub fn main_load(root: &Path, id: &str) -> Result<Vec<Window>, String> {
    let cases = markers(root)?;
    let index = cases
        .iter()
        .position(|r| r.id.to_string() == id)
        .ok_or("unknown Main event")?;
    let mark = &cases[index];
    let geometry: Vec<Setup> =
        serde_json::from_slice(&checked(&root.join("geometry.json"), GEOMETRY)?)
            .map_err(|e| e.to_string())?;
    let clocks: Vec<Vec<i64>> =
        serde_json::from_slice(&checked(&root.join("clocks.json"), CLOCKS)?)
            .map_err(|e| e.to_string())?;
    // The original panel has 13 sampling variants per event, with 240 Hz first.
    let setup = geometry.get(index * 13).ok_or("missing Main setup")?;
    let (camera, address) = calibration(setup, mark)?;
    let expected = clocks.get(index).ok_or("missing Main packet clock")?;
    let result = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-hide_banner",
            "-nostats",
            "-loglevel",
            "info",
            "-xerror",
            "-copyts",
            "-noautorotate",
            "-threads",
            "1",
            "-filter_threads",
            "1",
            "-ss",
        ])
        .arg(format!("{:.6}", mark.marker - 0.070))
        .arg("-i")
        .arg(movie(root)?)
        .args([
            "-map",
            "0:v:0",
            "-vf",
            "showinfo=checksum=0,extractplanes=y",
            "-frames:v",
        ])
        .arg(GATHER.to_string())
        .args([
            "-fps_mode",
            "passthrough",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "gray",
            "pipe:1",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    let log = String::from_utf8_lossy(&result.stderr);
    let mut frames = result.stdout;
    if !result.status.success()
        || frames.len() != PIXELS * GATHER
        || !log.contains("color_range:tv")
    {
        return Err(format!("{id}: invalid Main native luma decode"));
    }
    let (start, times, trigger_s) = clock(&log, mark.marker, expected)?;
    frames.copy_within(start * PIXELS..(start + BURST) * PIXELS, 0);
    frames.truncate(BURST * PIXELS);
    let table: [u8; 256] = std::array::from_fn(|i| expand(i as u8));
    for y in &mut frames {
        *y = table[*y as usize];
    }
    Ok(vec![Window {
        mode: "marked".to_string(),
        frames,
        times,
        address,
        camera,
        trigger_s,
        trigger_confidence: 1.,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_center_projection_and_profile() {
        let mut setup = Setup {
            id: "20".into(),
            height: 1.0,
            up: [0., 0.8, -0.6],
            forward: [1., 0., 0.],
            focal: main_focal() / 2.,
        };
        let mark = Marker {
            id: 20,
            marker: 1.,
            x: 340.,
            y: 275.,
        };
        let (camera, rest) = calibration(&setup, &mark).unwrap();
        assert_eq!(&rest[..2], &[680.5, 550.5]);
        let projected = crate::camera::Camera::new(&camera)
            .unwrap()
            .project([0.; 3]);
        assert!(DVec3::from_array(projected).abs_diff_eq(DVec3::from_array(rest), 1e-8));
        setup.focal = 360.38961669234845;
        assert!(calibration(&setup, &mark).is_err());
        setup.focal = main_focal() / 2.;
        setup.id = "21".into();
        assert!(calibration(&setup, &mark).is_err());
        assert_eq!([0, 16, 235, 255].map(expand), [0, 0, 255, 255]);
    }

    #[test]
    fn timestamps_follow_real_intervals_and_reject_wrong_mark() {
        let mut log = "config in time_base: 1/60000,\n".to_string();
        for i in 0..GATHER {
            let pts = 60000 + (i as i64 - 15) * 250 + i64::from(i > 15);
            log.push_str(&format!(
                "[Parsed_showinfo_0] n: {i} pts: {pts} pts_time:1\n"
            ));
        }
        let expected: Vec<_> = (-5..=24).map(|t| t * 250 + i64::from(t > 0)).collect();
        let (start, times, trigger) = clock(&log, 1., &expected).unwrap();
        assert_eq!((start, trigger, times.len()), (3, 1., 37));
        assert_eq!(times[12], 0.);
        assert_eq!(times[13], 251. / 60000.);
        assert!(clock(&log, 1.001, &expected).is_err());
        assert!(clock(&log, 1., &[0; 30]).is_err());
        assert!(clock(&log.replace("60000,", "90000,"), 1., &expected).is_err());
    }

    #[test]
    #[ignore = "Dec 20 private Main source, sidecars and FFmpeg required. Use --release."]
    fn all_main_windows() -> Result<(), String> {
        let root = PathBuf::from(std::env::var("LEAD_MAIN_FIELD_ROOT").map_err(|e| e.to_string())?);
        let ids = main_ids(&root)?;
        assert_eq!(ids.len(), 32);
        assert!(main_load(&root, "A01").is_err());
        for id in ids {
            let mut windows = main_load(&root, &id)?;
            assert_eq!(windows.len(), 1);
            let w = windows.pop().unwrap();
            assert_eq!(w.mode, "marked");
            assert_eq!(w.frames.len(), BURST * PIXELS);
            assert_eq!(w.times[BEFORE], 0.);
            assert!(w.frames.iter().take(PIXELS).any(|&v| v > 128));
        }
        Ok(())
    }
}
