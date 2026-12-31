//! Dated 0.5× Lead camera experiments. This inventory, the 960 × 540
//! luma bursts and the model receipts are independent of the Main lens.
use super::{
    check,
    flight_study::{
        digest,
        movie::acquire::sweep::native::Bridge,
        optics::{Camera, MID, NPIXELS, REST},
        splits, write,
    },
    point, read, V,
};
use crate::{
    impact::{contact::random::Rng, evidence::V1Format},
    npz::{Reader, Writer},
};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub mod audit;
pub mod club;
pub mod field;
pub mod samples;
pub mod score;
pub mod trigger;
pub mod video;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const N: usize = 37;
pub const SOURCE: &str = "dimple-lead-ultrawide-v1";
const SPLITS: [&str; 4] = ["train", "train", "dev", "test"];
pub fn ticks() -> [i32; N] {
    std::array::from_fn(|i| i as i32 - 12)
}
fn number(value: &Value) -> Result<f64> {
    value
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| "expected finite capture scalar".into())
}
fn text(value: &Value) -> Result<&str> {
    value.as_str().ok_or_else(|| "expected capture text".into())
}
fn list(value: &Value) -> Result<&[Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected capture array".into())
}
fn sha(raw: &[u8]) -> String {
    format!("{:x}", Sha256::digest(raw))
}
fn canonical(v: &Value) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    v.serialize(&mut serde_json::Serializer::with_formatter(
        &mut bytes, V1Format,
    ))?;
    Ok(bytes)
}

pub struct Entry {
    pub token: String,
    pub path: PathBuf,
    pub clip: Value,
}
pub struct Inventory {
    pub entries: Vec<Entry>,
    pub rows: Vec<Value>,
    pub receipt: Value,
}

pub fn split(clip: &Value) -> Result<&'static str> {
    let id = text(&clip["id"])?;
    let (family, phase) = id
        .strip_prefix('s')
        .and_then(|s| s.split_once('_'))
        .ok_or("invalid motion id")?;
    if family.is_empty() || !family.bytes().all(|c| c.is_ascii_digit()) || phase.len() != 1 {
        return Err("invalid motion family".into());
    }
    let expected = *SPLITS
        .get(phase.parse::<usize>()?)
        .ok_or("invalid source phase")?;
    if clip.get("split").is_some_and(|v| v != expected) {
        return Err("source motion crossed splits".into());
    }
    Ok(expected)
}

fn manifests(dir: &Path, items: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            manifests(&entry.path(), items)?;
        } else if entry.file_name() == "manifest.json" {
            if !kind.is_file() {
                return Err("indirect Lead manifest".into());
            }
            items.push(entry.path());
        }
    }
    Ok(())
}
pub fn inventory(root: &Path, home: bool) -> Result<Inventory> {
    let mut paths = Vec::new();
    manifests(root, &mut paths)?;
    paths.sort();
    let mut entries = Vec::new();
    let mut rows = Vec::new();
    let mut plans = BTreeSet::new();
    let mut hasher = Sha256::new();
    let clock = json!(ticks().as_slice());
    for path in paths {
        let batch = read(&path)?;
        if batch["schema"] != SOURCE {
            return Err("unexpected Lead capture source".into());
        }
        check::require_receipt(&batch["scene"])?;
        let plan = text(&batch["expansion_sha256"])?;
        if batch["probe"] != false
            || batch["renderer"] != "PathTracing"
            || batch["face_sha256"] != check::LEAD_FACE_HASH
            || check::Collection::Lead.offset(plan).is_none()
        {
            return Err("expected checked full-scene Lead renders and club landmarks".into());
        }
        let clips = list(&batch["clips"])?;
        let venue = text(&clips.first().ok_or("empty Lead batch")?["venue"])?;
        if !super::VENUES.contains(&venue) || clips.iter().any(|c| c["venue"] != venue) {
            return Err("a batch must have one known venue".into());
        }
        if (venue == "Home") != home {
            continue;
        }
        plans.insert(plan.to_owned());
        hasher.update(canonical(&batch)?);
        if batch["clock_hz"] != 240 {
            return Err("wrong frame clock".into());
        }
        for clip in clips {
            let name = text(&clip["file"])?;
            if clip["view"] != "lead"
                || Path::new(name).file_name().and_then(|x| x.to_str()) != Some(name)
                || !(name.ends_with(".npz") || name.ends_with(".mp4"))
                || clip["ticks"] != clock
            {
                return Err("expected an unmarked 240 Hz Lead burst".into());
            }
            let id = text(&clip["id"])?;
            let seed = clip["seed"].as_u64().ok_or("invalid seed")?;
            let token = format!("{id}-{venue}-{seed}");
            rows.push(json!({"event_id":token,"family_id":id,"dataset":SOURCE,"version":"1","modality":"rendered","seed":seed,"split":split(clip)?,"view":"lead","asset_sha256":clip["sha256"]}));
            entries.push(Entry {
                token,
                path: path.with_file_name(name),
                clip: clip.clone(),
            });
        }
    }
    let mut receipt = splits::check(
        &rows,
        &splits::Options {
            require_hashes: true,
            ..Default::default()
        },
    )?;
    receipt["plans"] = json!(plans);
    receipt["render_sha256"] = json!(format!("{:x}", hasher.finalize()));
    Ok(Inventory {
        entries,
        rows,
        receipt,
    })
}
fn training_inventory(root: &Path) -> Result<Inventory> {
    let data = inventory(root, false)?;
    audit::check_entries(&data, false, false)?;
    Ok(data)
}
pub fn luma(path: &Path) -> Result<Vec<u8>> {
    let pixels = match path.extension().and_then(|ext| ext.to_str()) {
        Some("npz") => {
            let (shape, bytes) = Reader::open(path)?.bytes("frames")?;
            if shape != [N, 540, 960] {
                return Err("invalid Lead image dimensions".into());
            }
            bytes
        }
        Some("mp4") => {
            let result = video::ffmpeg()
                .args(["-v", "error", "-threads", "2", "-i"])
                .arg(path)
                .args([
                    "-vsync",
                    "0",
                    "-vf",
                    "extractplanes=y",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "gray",
                    "-",
                ])
                .output()?;
            if !result.status.success() {
                return Err(format!(
                    "FFmpeg decoding failed: {}",
                    String::from_utf8_lossy(&result.stderr)
                )
                .into());
            }
            result.stdout
        }
        _ => return Err("expected Lead luma archive".into()),
    };
    if pixels.len() != N * NPIXELS {
        return Err("invalid Lead movie dimensions".into());
    }
    Ok(pixels)
}
impl Entry {
    pub fn verify(&self) -> Result<()> {
        if self.path.is_symlink() || digest(&self.path)? != self.clip["sha256"] {
            return Err("changed Lead input".into());
        }
        Ok(())
    }
    pub fn read(&self) -> Result<Vec<u8>> {
        self.verify()?;
        let pixels = luma(&self.path)?;
        if self.path.extension().is_some_and(|s| s == "mp4")
            && sha(&pixels) != self.clip["decoded_luma_sha256"]
        {
            return Err("decoded luma differs from worker".into());
        }
        Ok(pixels)
    }
}

pub fn address(clip: &Value) -> Result<V> {
    let c = &clip["camera"];
    let tee = number(&clip["tee_m"])?;
    let offset = |k: &str, target: f64| {
        c.get(k)
            .map(|v| {
                v.as_f64()
                    .is_some_and(|a| (a - target).abs() <= 1e-8 + target * 1e-5)
            })
            .unwrap_or(true)
    };
    if c["width"] != 960
        || c["height"] != 540
        || !offset("cx", MID.x)
        || !offset("cy", MID.y)
        || !(300.0..=430.).contains(&number(&c["focal"])?)
        || !(0.0..=0.102).contains(&tee)
        || number(&clip["readout_s"])?.abs() > 1. / 240.
    {
        return Err("invalid Ultra Wide mount".into());
    }
    Ok(REST + tee * V::Z)
}
fn project(c: &Camera, p: V) -> [f64; 3] {
    let proj = c.project(p);
    [proj.pixel.x, proj.pixel.y, 2. * proj.radius]
}
pub fn rest(clip: &Value) -> Result<[f64; 3]> {
    Ok(project(&Camera::read(&clip["camera"])?, address(clip)?))
}
pub struct Targets {
    pub ball: Vec<[f64; 3]>,
    pub club: Vec<[f64; 2]>,
    pub moving: [bool; N],
    pub approach: [bool; N],
}
pub fn targets(clip: &Value) -> Result<Targets> {
    let ball: Vec<[f64; 3]> = serde_json::from_value(clip["ball_px"].clone())?;
    let club: Vec<[f64; 2]> = serde_json::from_value(clip["club_px"].clone())?;
    if ball.len() != N
        || club.len() != N
        || !ball
            .iter()
            .flatten()
            .chain(club.iter().flatten())
            .all(|v| v.is_finite())
    {
        return Err("invalid projection labels".into());
    }
    if ball[0]
        .into_iter()
        .zip(rest(clip)?)
        .any(|(a, b)| (a - b).abs() > 0.15 + 1e-5 * b.abs())
    {
        return Err("inconsistent projected address".into());
    }
    let impact = number(&clip["impact_tick"])?;
    let half = number(&clip["exposure_s"])? * 120.;
    if impact.abs() > 0.5 || half <= 0. || half > 0.5 {
        return Err("unexpected impact time or shutter".into());
    }
    let readout = number(&clip["readout_s"])?;
    let stationary = clip["stationary"]
        .as_bool()
        .ok_or("missing practice flag")?;
    let wall = if clip["first_contact_tick"].is_null() {
        None
    } else {
        Some(number(&clip["first_contact_tick"])?)
    };
    let inside = |x: f64, y: f64| (-0.5..=959.5).contains(&x) && (-0.5..=539.5).contains(&y);
    let when = |i: usize, y: f64| i as f64 - 12. + 240. * readout * ((y + 0.5) / 540. - 0.5);
    let moving = std::array::from_fn(|i| {
        let [x, y, d] = ball[i];
        let t = when(i, y);
        !stationary
            && inside(x, y)
            && t - half > impact
            && d >= 2.
            && wall.is_none_or(|w| t + half < w)
    });
    let approach = std::array::from_fn(|i| {
        let [x, y] = club[i];
        i > 0 && inside(x, y) && when(i, y) + half < impact
    });
    Ok(Targets {
        ball,
        club,
        moving,
        approach,
    })
}
#[cfg(test)]
mod tests;
