//! Main at 1080p240 uses main_ids/main_load. The historical ids/load functions
//! read Dec 22 Lead Ultra Wide inputs without opening results or labels.
//! The three lanes share the field calibration. Only marked and native receive
//! an event from the old replay. None is a continuous-session false positive test.
mod burst;
mod main_camera;
pub use burst::{main_burst, scene_setup};
use glam::{DMat3, DVec3};
pub use main_camera::{main_ids, main_load};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

const WIDTH: usize = 960;
const HEIGHT: usize = 540;
const SIZE: usize = WIDTH * HEIGHT;
const BEFORE: usize = 12;
const AFTER: usize = 24;

// Only immutable input artifacts are permitted here. In particular, the
// realclock/*.json files also contain old predictions and must not be read.
const INPUT: &str = "0f84aaca37c9943ba4eff3927ae88d12847c905ae0ea16be66abd06c5f3509c5";
const NATIVE: &str = "a846463278bb98ac7885d06069e5abcd581fd0830bfd02a55aa4f0b344553119";
const MOVIES: &str = "105b1a4e7dfb3199ce5a235abc706e111bae54494a9ae522e0b5896d8a6f04a6";

pub struct Window {
    pub mode: String,
    /// Up to 37 full-range luma frames in display order at the camera's width and height.
    pub frames: Vec<u8>,
    pub times: Vec<f64>,
    pub address: [f64; 3],
    pub camera: Value,
    /// PTS in the original take, for evaluation only.
    pub trigger_s: f64,
    /// Normalized disappearance evidence for auto. Supplied events use 1.
    /// This is not a calibrated probability of impact.
    pub trigger_confidence: f64,
}

#[derive(Deserialize)]
struct Calibration {
    id: String,
    rest: [f64; 3],
    setup: Pose,
}

#[derive(Deserialize)]
struct Pose {
    up: [f64; 3],
    forward: [f64; 3],
    focal: f64,
    rest: [f64; 3],
}

#[derive(Deserialize)]
struct Marker {
    id: String,
    time: f64,
}

#[derive(Deserialize)]
struct Native {
    bursts: usize,
    before: Option<usize>,
    after: Option<usize>,
    departure_tick: Option<isize>,
    rest: Option<[f64; 3]>,
}

fn checked(path: &Path, sha: &str) -> Result<Vec<u8>, String> {
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if format!("{:x}", Sha256::digest(&data)) != sha {
        return Err(format!("{}: replay input digest mismatch", path.display()));
    }
    Ok(data)
}

fn manifest(root: &Path) -> Result<BTreeMap<String, String>, String> {
    let text = String::from_utf8(checked(&root.join("window-sha256.txt"), MOVIES)?)
        .map_err(|e| e.to_string())?;
    let mut files = BTreeMap::new();
    for row in text.lines() {
        let (sha, path) = row
            .split_once("  windows/")
            .ok_or("invalid movie manifest")?;
        let id = path.strip_suffix(".mov").ok_or("invalid extension")?;
        if !id.bytes().all(|b| b.is_ascii_alphanumeric())
            || files.insert(id.to_string(), sha.to_string()).is_some()
        {
            return Err("invalid or duplicate movie key".into());
        }
    }
    if files.len() != 80 {
        return Err("incomplete replay manifest".into());
    }
    Ok(files)
}

pub fn ids(root: &Path) -> Result<Vec<String>, String> {
    Ok(manifest(root)?.into_keys().collect())
}

fn run(command: &mut Command) -> Result<Vec<u8>, String> {
    let result = command.output().map_err(|e| format!("{command:?}: {e}"))?;
    if !result.status.success() {
        return Err(format!(
            "{command:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    Ok(result.stdout)
}

fn movie_pts(path: &Path) -> Result<Vec<f64>, String> {
    // Preserve actual edit-list time. FFmpeg's advanced edit handling shifts
    // the first complete frame to zero, which can move the marker by one frame.
    // These H.264 streams have one display-ordered packet per frame.
    let bytes = run(Command::new("ffprobe")
        .args([
            "-loglevel",
            "error",
            "-advanced_editlist",
            "0",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,time_base,color_range,has_b_frames:packet=pts",
            "-of",
            "json",
        ])
        .arg(path))?;
    let data: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let stream = &data["streams"][0];
    if stream["width"] != 1920
        || stream["height"] != 1080
        || stream["has_b_frames"] != 0
        || stream["time_base"] != "1/60000"
        || stream["color_range"] != "pc"
    {
        return Err("unexpected field camera format".into());
    }
    let mut pts = data["packets"]
        .as_array()
        .ok_or("missing packets")?
        .iter()
        .map(|frame| {
            frame["pts"]
                .as_i64()
                .map(|t| t as f64 / 60000.)
                .ok_or("missing frame timestamp")
        })
        .collect::<Result<Vec<_>, _>>()?;
    pts.retain(|t| (0.0..0.8).contains(t));
    if !(170..=200).contains(&pts.len()) || pts.windows(2).any(|p| p[0] >= p[1]) {
        return Err("invalid movie timeline".into());
    }
    Ok(pts)
}

fn decode(path: &Path, n: usize) -> Result<Vec<u8>, String> {
    let filter =
        "trim=start=0:end=0.8,scale=960:540:flags=area:in_range=full:out_range=full,format=gray";
    let frames = run(Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-xerror",
            "-nostdin",
            "-noautorotate",
            "-copyts",
        ])
        .args(["-advanced_editlist", "0", "-threads", "2", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-filter_threads", "1", "-vf", filter])
        .args([
            "-fps_mode",
            "passthrough",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ]))?;
    if frames.len() != n * SIZE {
        return Err("missing or duplicated decode frame".into());
    }
    Ok(frames)
}

// Recover original double-precision camera timestamps after event detection.
// The pinned, one-dimensional, little-endian NPY 1.0 sidecars are data only.
// The private archive's windows symlink points at a directory adjacent to them.
fn clock(root: &Path, id: &str, movie: &[f64], marker_s: f64) -> Result<(Vec<f64>, usize), String> {
    let (name, sha) = match id.as_bytes().first() {
        Some(b'A') => (
            "Apts.npy",
            "516cbde28b9046ca8f7e53b3cc01ac81b25f3b4691804f9dd984d63bff8ff866",
        ),
        Some(b'B') => (
            "Bpts.npy",
            "d79788b6ffda1a7f1edfcb19303200d7b1ed5405558964b4e14b874cce7325df",
        ),
        Some(b'C') => (
            "Cpts.npy",
            "c6a578c4bd0f528ad86130dc71d0134a366ae9afcfcdc3d3ebe3c379ee5e589c",
        ),
        _ => return Err("unknown take".into()),
    };
    let bytes = checked(&root.join("windows").join("..").join(name), sha)?;
    if !bytes.starts_with(b"\x93NUMPY\x01\x00") {
        return Err("unexpected time sidecar".into());
    }
    let offset = 10 + usize::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    let (samples, remainder) = bytes[offset..].as_chunks::<8>();
    if !remainder.is_empty() {
        return Err("incomplete time sidecar".into());
    }
    let source: Vec<_> = samples.iter().map(|x| f64::from_le_bytes(*x)).collect();
    let mark = source
        .binary_search_by(|t| t.total_cmp(&marker_s))
        .map_err(|_| "unknown source PTS")?;
    // Archived passthrough edit lists start 400ms before the marker. Match
    // the nearest decoded sample, then validate each original timestamp.
    let j = movie
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (*a - 0.4).abs().total_cmp(&(*b - 0.4).abs()))
        .ok_or("empty video")?
        .0;
    let start = mark.checked_sub(j).ok_or("invalid movie offset")?;
    let times = source
        .get(start..start + movie.len())
        .ok_or("video outside take")?;
    if movie
        .iter()
        .zip(times)
        .any(|(p, t)| ((p - 0.4) - (t - marker_s)).abs() > 0.00015)
    {
        return Err(format!("{id}: MOV and original PTS disagree"));
    }
    Ok((times.to_vec(), j))
}

impl Pose {
    fn camera(&self, x: f64, y: f64) -> Result<(Value, [f64; 3]), String> {
        // Initial gravity, measured FOV, estimated mat direction and camera
        // height/tee assumptions all come from the archived offline setup.
        // Preserve the height above ball center if the native lock moved.
        let up = DVec3::from_array(self.up).normalize();
        let raw = DVec3::from_array(self.forward);
        let forward = (raw - up * up.dot(raw)).normalize();
        let right = up.cross(forward);
        let axes = DMat3::from_cols(forward, right, up);
        let f = self.focal;
        let ray = DVec3::new((x - 479.5) / f, (269.5 - y) / f, 1.);
        let depth = up.dot(DVec3::from_array(self.rest)) / up.dot(ray);
        let eye = -(axes.transpose() * (ray * depth));
        let address = [x, y, 0.04267 * f / depth];
        // Forward offset may be slightly negative when the ball moves
        // forward on the mat relative to a fixed phone.
        if !(f > 0. && depth > 0.) || !eye.is_finite() || eye.y <= 0. || eye.z <= 0. {
            return Err("invalid Lead field geometry".into());
        }
        let camera = json!({
            "matrix":axes.transpose().to_cols_array_2d(),"eye":eye.to_array(),
            "focal":f,"cx":479.5,"cy":269.5,"readout_s":0.003,
            "view":"lead","lens":"ultraWide","landscape":true,"sensor_size":[1920,1080],
            "width":WIDTH,"height":HEIGHT,"clock_hz":240,
        });
        Ok((camera, address))
    }
}

/// Detect sustained disappearance at a pre-observed resting ball. The
/// detector is deliberately given neither a timestamp nor a capture ID.
/// A half-ball transition gates a candidate. A ~50 ms window on each
/// side rejects brief club occlusion and ambiguous repeated crossings.
fn automatic(frames: &[u8], [x, y, d]: [f64; 3]) -> Option<(usize, f64)> {
    let (frames, remainder) = frames.as_chunks::<SIZE>();
    let n = frames.len();
    if !remainder.is_empty()
        || n <= BEFORE + AFTER
        || !(4.0..=64.0).contains(&d)
        || x < d
        || x + d >= WIDTH as f64
        || y < d
        || y + d >= HEIGHT as f64
    {
        return None;
    }
    let mut center = Vec::new();
    let mut ring = Vec::new();
    for v in (y - d) as usize..=(y + d) as usize {
        for u in (x - d) as usize..=(x + d) as usize {
            let r = (u as f64 - x).hypot(v as f64 - y) / d;
            if r < 0.32 {
                center.push(v * WIDTH + u);
            } else if (0.7..1.0).contains(&r) {
                ring.push(v * WIDTH + u);
            }
        }
    }
    let baseline = |indices: &[usize]| {
        let mut values = Vec::with_capacity(indices.len() * BEFORE);
        for f in frames.iter().take(BEFORE) {
            values.extend(indices.iter().map(|&i| f[i]));
        }
        let mid = values.len() / 2;
        *values.select_nth_unstable(mid).1 as f64
    };
    let ball = baseline(&center);
    let background = baseline(&ring);
    // Reject insufficient contrast before testing for motion.
    if ball - background < 16. {
        return None;
    }
    let cutoff = (ball + background) * 0.5;
    let occupied: Vec<f64> = frames
        .iter()
        .map(|f| {
            center.iter().filter(|&&i| f[i] as f64 >= cutoff).count() as f64 / center.len() as f64
        })
        .collect();
    let mut trigger = None;
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    for t in BEFORE..n - AFTER {
        if occupied[t - 1] < 0.5 || occupied[t] >= 0.5 {
            continue;
        }
        let before = mean(&occupied[t - BEFORE..t]);
        let after = mean(&occupied[t..t + BEFORE]);
        if before >= 0.7 && after <= 0.3 {
            if trigger.is_some() {
                return None;
            }
            trigger = Some((t, before - after));
        }
    }
    trigger
}

/// A missing lane is a no-read. A corrupt or incomplete input is a hard
/// error so that broken captures cannot silently disappear from coverage.
pub fn load(root: &Path, id: &str) -> Result<Vec<Window>, String> {
    let files = manifest(root)?;
    let hash = files.get(id).ok_or("movie not in replay manifest")?;
    let path = root.join(format!("windows/{id}.mov"));
    checked(&path, hash)?;
    let pts = movie_pts(&path)?;
    let frames = decode(&path, pts.len())?;
    let data = checked(&root.join("methods/input.json"), INPUT)?;
    let calibration: Vec<Calibration> = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    let c = calibration
        .into_iter()
        .find(|r| r.id == id)
        .ok_or("missing calibration")?;
    let event = automatic(&frames, c.rest);

    // Only after scanning the whole movie, resolve source PTS for every
    // sample and load the two assisted triggers.
    let marked: Vec<Marker> = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    let mark = marked
        .into_iter()
        .find(|r| r.id == id)
        .ok_or("missing marker")?;
    let (times, j) = clock(root, id, &pts, mark.time)?;
    let native: BTreeMap<String, Native> =
        serde_json::from_slice(&checked(&root.join("long-trigger.json"), NATIVE)?)
            .map_err(|e| e.to_string())?;
    let hit = native.get(id).ok_or("missing native record")?;
    let mut windows = Vec::new();
    let mut emit =
        |mode: &str, frame: usize, [x, y, _]: [f64; 3], confidence: f64| -> Result<(), String> {
            if frame < BEFORE || frame + AFTER >= times.len() {
                return Err(format!("{id} {mode}: incomplete burst"));
            }
            let range = frame - BEFORE..frame + AFTER + 1;
            let samples = &times[range.clone()];
            // Retain irregular source PTS, including dropped frames. The
            // old solver's downstream clock gate is not part of its trigger.
            let trigger_s = times[frame];
            let (camera, address) = c.setup.camera(x, y)?;
            windows.push(Window {
                mode: mode.to_string(),
                frames: frames[range.start * SIZE..range.end * SIZE].to_vec(),
                times: samples.iter().map(|t| t - trigger_s).collect(),
                address,
                camera,
                trigger_s,
                trigger_confidence: confidence,
            });
            Ok(())
        };
    if let Some((frame, confidence)) = event {
        emit("auto", frame, c.rest, confidence)?;
    }
    if hit.bursts == 1 {
        if hit.before.unwrap_or(0) < BEFORE || hit.after.unwrap_or(0) < AFTER {
            return Err("incomplete native burst".into());
        }
        let frame = j
            .checked_add_signed(hit.departure_tick.ok_or("missing native event")?)
            .ok_or("native event outside movie")?;
        // As in the archived solver, use the native lock coordinates and
        // infer diameter from camera depth instead of raw detector size.
        emit("native", frame, hit.rest.ok_or("missing native lock")?, 1.)?;
    }
    emit("marked", j, c.rest, 1.)?;
    Ok(windows)
}

#[test]
fn different_departures_and_temporary_occlusion() {
    let address = [150., 240., 14.];
    let mut frames = vec![32; 70 * SIZE];
    let visible = |frames: &mut [u8], range: std::ops::Range<usize>| {
        for t in range {
            for y in 235..=245 {
                let offset = t * SIZE + y * WIDTH + 145;
                frames[offset..offset + 11].fill(225);
            }
        }
    };
    assert_eq!(automatic(&frames, address), None);
    visible(&mut frames, 0..15);
    assert_eq!(automatic(&frames, address), Some((15, 1.)));
    visible(&mut frames, 28..43);
    assert_eq!(automatic(&frames, address), None);
    visible(&mut frames, 17..43);
    assert_eq!(automatic(&frames, address), Some((43, 1.)));
    visible(&mut frames, 43..70);
    assert_eq!(automatic(&frames, address), None);
}

#[test]
fn projected_rest_matches_address() {
    let pose = Pose {
        up: [0., 0.8, -0.6],
        forward: [1., 0., 0.],
        rest: [0.05, -0.2, 1.],
        focal: 360.,
    };
    let (cam, location) = pose.camera(497.5, 341.5).unwrap();
    let matrix: [[f64; 3]; 3] = serde_json::from_value(cam["matrix"].clone()).unwrap();
    let eye: [f64; 3] = serde_json::from_value(cam["eye"].clone()).unwrap();
    let rest = DMat3::from_cols_array_2d(&matrix).transpose() * -DVec3::from_array(eye);
    assert!(rest.abs_diff_eq(DVec3::from_array(pose.rest), 1e-8));
    assert!((location[2] - 0.04267 * 360.).abs() < 1e-8);
}

#[test]
#[ignore = "private field archive, ffprobe and ffmpeg required"]
fn field_manifest_and_clocks() -> Result<(), String> {
    let root =
        std::path::PathBuf::from(std::env::var("LEAD_FIELD_ROOT").map_err(|e| e.to_string())?);
    let data = checked(&root.join("methods/input.json"), INPUT)?;
    let calibration: Vec<Calibration> = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    let marked: Vec<Marker> = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    let native: BTreeMap<String, Native> =
        serde_json::from_slice(&checked(&root.join("long-trigger.json"), NATIVE)?)
            .map_err(|e| e.to_string())?;
    assert_eq!(native.values().filter(|n| n.bursts == 1).count(), 34);
    for (index, (id, sha)) in manifest(&root)?.into_iter().enumerate() {
        let mov = root.join(format!("windows/{id}.mov"));
        checked(&mov, &sha)?;
        let pts = movie_pts(&mov)?;
        if index == 0 {
            // Smoke-test the full luma decode without running inference.
            decode(&mov, pts.len())?;
        }
        let m = marked.iter().find(|m| m.id == id).unwrap();
        let c = calibration.iter().find(|c| c.id == id).unwrap();
        let (times, j) = clock(&root, &id, &pts, m.time)?;
        assert!(j >= BEFORE && j + AFTER < times.len() && times[j] == m.time);
        assert!(times.windows(2).all(|w| w[1] > w[0]));
        for (mode, i) in [
            ("marked", Some(j)),
            (
                "native",
                native[&id]
                    .departure_tick
                    .and_then(|o| j.checked_add_signed(o)),
            ),
        ] {
            if let Some(i) = i {
                for w in times[i - BEFORE..=i + AFTER].windows(2) {
                    if !(0.003..=0.0054).contains(&(w[1] - w[0])) {
                        eprintln!(
                            "{id} {mode}: actual PTS gap {:.3}ms ending at {:+.3}ms",
                            (w[1] - w[0]) * 1000.,
                            (w[1] - times[i]) * 1000.
                        );
                    }
                }
            }
        }
        let (_, address) = c.setup.camera(c.rest[0], c.rest[1])?;
        assert!((c.rest[2] - address[2]).abs() < 1e-6);
        if let Some([x, y, _]) = native[&id].rest {
            c.setup.camera(x, y)?;
        }
    }
    Ok(())
}
