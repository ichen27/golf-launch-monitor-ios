//! Independent projection check for the physical Main high-speed video mode.
//! No launch estimates, ball observations or TrackMan records are inputs.
use crate::camera_main::{HEIGHT, PROFILE, WIDTH};
use glam::DVec2;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

mod detect;
mod fit;
#[cfg(test)]
mod tests;

const COLS: usize = 9;
const ROWS: usize = 7;
const CENTER: DVec2 = DVec2::new(959.5, 539.5);
type Dots = [DVec2; COLS * ROWS];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    fit: Vec<Selection>,
    holdout: Vec<Selection>,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Selection {
    Middle(PathBuf),
    At { take: PathBuf, frame: usize },
}

#[derive(PartialEq)]
struct Mode {
    fov: f64,
    correction: bool,
}

struct Take {
    mode: Mode,
    movie: PathBuf,
    sha: String,
    frames: usize,
    fps: f64,
    focus: Option<f64>,
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn metadata(dir: &Path, file: &str) -> Result<Value, String> {
    serde_json::from_slice(&read(&dir.join(file))?).map_err(|e| format!("{file}: {e}"))
}

fn check_camera(take: &Value, meta: &Value) -> Result<Mode, String> {
    let a = &meta["streams"][0];
    let s = &a["stream"];
    if take["position"] != "lead"
        || take["primary"] != "main"
        || take["configuration"]["lenses"] != json!(["main"])
        || !take["interruption"].is_null()
        || meta["portrait"] != false
        || !meta["failure"].is_null()
        || meta["streams"].as_array().map(Vec::len) != Some(1)
        || !a["failure"].is_null()
        || a["movie"] != "main.mov"
        || s["lens"] != "main"
        || s["zoomFactor"].as_f64() != Some(1.)
        || [s, &take["configuration"]]
            .iter()
            .any(|v| v["width"] != WIDTH || v["height"] != HEIGHT || v["fps"] != 240)
    {
        return Err(
            "expected a complete landscape Camera Lab Lead Main 1× 1080p240 recording".into(),
        );
    }
    let fov = s["fieldOfView"]
        .as_f64()
        .filter(|f| (50.0..=82.).contains(f))
        .ok_or("unexpected Main field of view")?;
    let correction = s["distortionCorrection"]
        .as_bool()
        .ok_or("missing geometric correction state")?;
    Ok(Mode { fov, correction })
}

impl Take {
    fn open(dir: &Path) -> Result<Self, String> {
        let capture = metadata(dir, "capture.json")?;
        let mode = check_camera(&metadata(dir, "take.json")?, &capture)?;
        let movie = dir.join("main.mov");
        let stream = &capture["streams"][0];
        let frames = stream["frames"]
            .as_u64()
            .filter(|n| (8..=14400).contains(n))
            .ok_or("use a short take under 60 seconds")? as usize;
        let fps = stream["fps"]
            .as_f64()
            .filter(|v| (230.0..=241.).contains(v))
            .ok_or("inconsistent capture cadence")?;
        let focus = stream["stream"]["focusPositionAtOpen"].as_f64();
        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height,avg_frame_rate,nb_frames",
                "-of",
                "json",
            ])
            .arg(&movie)
            .output()
            .map_err(|e| format!("ffprobe: {e}"))?;
        if !probe.status.success() {
            return Err("cannot probe main.mov".into());
        }
        let data: Value = serde_json::from_slice(&probe.stdout).map_err(|e| e.to_string())?;
        let track = &data["streams"][0];
        let (num, den) = track["avg_frame_rate"]
            .as_str()
            .and_then(|s| s.split_once('/'))
            .ok_or("missing movie clock")?;
        let rate = num.parse::<f64>().map_err(|e| e.to_string())?
            / den.parse::<f64>().map_err(|e| e.to_string())?;
        if track["width"] != WIDTH
            || track["height"] != HEIGHT
            || !(230.0..=241.).contains(&rate)
            || (rate - fps).abs() > 2.
            || track["nb_frames"]
                .as_str()
                .is_some_and(|s| s != frames.to_string())
        {
            return Err("movie does not match its native Main capture settings".into());
        }
        let mut file = fs::File::open(&movie).map_err(|e| e.to_string())?;
        let mut digest = Sha256::new();
        let size = std::io::copy(&mut file, &mut digest).map_err(|e| e.to_string())?;
        if stream["bytes"].as_u64() != Some(size) {
            return Err("movie size does not match capture".into());
        }
        Ok(Self {
            mode,
            movie,
            frames,
            fps,
            focus,
            sha: format!("{:x}", digest.finalize()),
        })
    }

    fn frame(&self, index: usize) -> Result<Vec<u8>, String> {
        if index >= self.frames {
            return Err("selected frame outside the recorded take".into());
        }
        let out = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-xerror",
                "-noautorotate",
                "-threads",
                "2",
                "-i",
            ])
            .arg(&self.movie)
            .args(["-map", "0:v:0", "-filter_threads", "1", "-vf"])
            .arg(format!("select=eq(n\\,{index}),extractplanes=y"))
            .args([
                "-frames:v",
                "1",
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
            .map_err(|e| format!("ffmpeg: {e}"))?;
        if !out.status.success() || out.stdout.len() != WIDTH * HEIGHT {
            return Err("failed to extract one original 1080p luma plane".into());
        }
        Ok(out.stdout)
    }
}

#[derive(Default)]
struct Inventory {
    takes: BTreeMap<PathBuf, Take>,
    fit_sources: BTreeSet<String>,
    frames: BTreeSet<String>,
    receipts: Vec<Value>,
}

impl Inventory {
    fn load(&mut self, dir: &Path, selection: &Selection, split: &str) -> Result<Dots, String> {
        let (path, frame) = match selection {
            Selection::Middle(take) => (take, None),
            Selection::At { take, frame } => (take, Some(*frame)),
        };
        let location = dir
            .join(path)
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if !self.takes.contains_key(&location) {
            let take = Take::open(&location)?;
            if self.takes.values().any(|a| a.mode != take.mode) {
                return Err("changed field of view or geometric correction setting".into());
            }
            self.takes.insert(location.clone(), take);
        }
        let t = &self.takes[&location];
        if split == "fit" {
            self.fit_sources.insert(t.sha.clone());
        } else if self.fit_sources.contains(&t.sha) {
            return Err("use independent recordings for the holdout".into());
        }
        let index = frame.unwrap_or(t.frames / 2);
        let pixels = t.frame(index)?;
        let hash = format!("{:x}", Sha256::digest(&pixels));
        if !self.frames.insert(hash.clone()) {
            return Err("duplicate calibration image".into());
        }
        let dots = detect::detect(&pixels)?;
        self.receipts.push(json!({
            "split":split,"movie_sha256":t.sha,"frame":index,"luma_sha256":hash,
            "capture_fps":t.fps,"focus_at_open":t.focus,
            "dots_px":dots.map(|p|p.to_array()).as_slice(),
        }));
        Ok(dots)
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    let [plan, out] = args else {
        return Err("expected grid PLAN.json NEW_REPORT.json".into());
    };
    let path = Path::new(plan);
    let plan: Plan =
        serde_json::from_slice(&read(path)?).map_err(|e| format!("invalid grid plan: {e}"))?;
    let dir = path.parent().ok_or("missing plan directory")?;
    let mut inventory = Inventory::default();
    let mut load = |split: &str, selections: &[Selection]| -> Result<Vec<Dots>, String> {
        if !(5..=40).contains(&selections.len()) {
            return Err(format!("expected 5–40 {split} frames"));
        }
        selections
            .iter()
            .enumerate()
            .map(|(i, selection)| {
                inventory
                    .load(dir, selection, split)
                    .map_err(|e| format!("{split} view {}: {e}", i + 1))
            })
            .collect()
    };
    let training = load("fit", &plan.fit)?;
    let testing = load("holdout", &plan.holdout)?;
    let mode = &inventory
        .takes
        .values()
        .next()
        .ok_or("missing camera settings")?
        .mode;
    let focal = WIDTH as f64 * 0.5 / (mode.fov.to_radians() * 0.5).tan();
    let mut report = fit::evaluate(&training, &testing, focal)?;
    let mut data = json!({
        "schema":"lead-main-grid-v1","camera_profile":PROFILE,"width":WIDTH,"height":HEIGHT,
        "clock_hz":240,"focal_px":focal,"cx":CENTER.x,"cy":CENTER.y,
        "distortion_correction":mode.correction,"pitch_mm":25.,"receipts":inventory.receipts,
    });
    data.as_object_mut()
        .unwrap()
        .append(report.as_object_mut().unwrap());
    let bytes = serde_json::to_vec_pretty(&data).map_err(|e| e.to_string())?;
    fs::File::create_new(out)
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|e| format!("{out}: {e}"))?;
    println!(
        "Main grid holdout RMS {:.3} → {:.3} px, candidate k1 {:.5}, accepted {}",
        data["holdout"]["baseline_rms_px"].as_f64().unwrap(),
        data["holdout"]["rms_px"].as_f64().unwrap(),
        data["k1"].as_f64().unwrap(),
        data["accepted"]
    );
    Ok(())
}

/// Reproduce acceptance from the detected dots before importing a coefficient.
/// Requiring the full receipt prevents stale summaries or a changed acceptance
/// flag from silently enabling a rejected lens model.
pub fn validated_k1(report: &Value) -> Result<f64, String> {
    if report["schema"] != "lead-main-grid-v1"
        || report["camera_profile"] != PROFILE
        || report["accepted"] != true
        || report["width"] != WIDTH
        || report["height"] != HEIGHT
        || report["cx"] != CENTER.x
        || report["cy"] != CENTER.y
        || report["clock_hz"] != 240
        || !report["distortion_correction"].is_boolean()
        || report["pitch_mm"] != 25.
    {
        return Err("incompatible or rejected grid".into());
    }
    let f = report["focal_px"]
        .as_f64()
        .filter(|f| (1050.0..=2100.).contains(f))
        .ok_or("invalid grid focal")?;
    let mut dots: [Vec<Dots>; 2] = Default::default();
    let mut movies = BTreeMap::new();
    let mut unique = BTreeSet::new();
    for item in report["receipts"]
        .as_array()
        .ok_or("missing grid receipts")?
    {
        let split = match item["split"].as_str() {
            Some("fit") => 0,
            Some("holdout") => 1,
            _ => return Err("bad grid split".into()),
        };
        let hash = |key: &str| {
            item[key]
                .as_str()
                .filter(|s| {
                    s.len() == 64
                        && s.bytes()
                            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                })
                .ok_or("bad grid hash")
        };
        if movies
            .insert(hash("movie_sha256")?, split)
            .is_some_and(|s| s != split)
            || !unique.insert(hash("luma_sha256")?)
            || dots[split].len() >= 40
        {
            return Err("invalid grid split or repeated view".into());
        }
        let points: Vec<[f64; 2]> =
            serde_json::from_value(item["dots_px"].clone()).map_err(|_| "missing observed dots")?;
        let a: [[f64; 2]; COLS * ROWS] = points.try_into().map_err(|_| "wrong grid size")?;
        if a.iter()
            .any(|[x, y]| !(0.0..WIDTH as f64).contains(x) || !(0.0..HEIGHT as f64).contains(y))
        {
            return Err("grid dot outside image".into());
        }
        dots[split].push(a.map(DVec2::from_array));
    }
    let check = fit::evaluate(&dots[0], &dots[1], f)?;
    let k = report["k1"].as_f64().ok_or("missing k1")?;
    if check["accepted"] != true
        || (check["k1"].as_f64().ok_or("invalid grid fit")? - k).abs() > 1e-8
    {
        return Err("grid acceptance did not reproduce".into());
    }
    Ok(k)
}
