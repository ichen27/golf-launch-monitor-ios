//! Synthetic engine-video replay. A camera profile carries the acquisition
//! parameters and timeline only, and assignments remain disjoint by split.
use super::{scene::number, Camera, Digest, Path, Result, Sha256, Value};
use crate::launch::RADIUS;
use glam::{DMat3, DVec3 as V};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    process::Command,
};

pub(crate) mod render;
pub use render::{generate, render, Recipe, Render};
mod score;
pub use score::{run as run_score, score, score_split};

const CLOCK: f64 = 60000.;
const WIDTH: usize = 1920;
const HEIGHT: usize = 1080;
const LIGHT: [&str; 6] = ["day", "warm", "cool", "dim", "bright", "shade"];
const COLOR: [&str; 6] = ["white", "yellow", "orange", "pink", "red", "lime"];

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn digest(items: &Value) -> String {
    format!("{:x}", Sha256::digest(items.to_string().as_bytes()))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub calibration: Value,
    pub capture: Value,
    pub ticks: Vec<i64>,
    pub source: String,
}

pub fn synthetic_profile() -> Profile {
    Profile {
        calibration: json!({"ball":{"x":525.0,"y":333.0},"target":{"x":636.0,"y":171.0},
            "focal":680.0,"height":0.9,"up":[0.0,0.94,-0.34117444],"tee":0.0,"k1":0.0,"readout":0.0}),
        capture: json!({"width":WIDTH,"height":HEIGHT,"fps":240,"exposure":0.001,"iso":3200}),
        ticks: (0..60000).step_by(250).collect(),
        source: "synthetic".into(),
    }
}

/// Reconstruct a measured, rolled camera from two calibrated floor rays.
pub fn sensor(cal: &Value) -> Result<Camera> {
    let up = V::from_array(serde_json::from_value(cal["up"].clone()).map_err(error)?)
        .try_normalize()
        .ok_or("invalid camera gravity")?;
    let focal = number(cal, "focal")?;
    let height = number(cal, "height")?;
    let floor = |point: &Value, h: f64| -> Result<V> {
        let ray = V::new(
            number(point, "x")? - 479.5,
            269.5 - number(point, "y")?,
            focal,
        );
        let d = up.dot(ray);
        if d >= 0. || h <= 0. || focal <= 0. {
            return Err("expected a floor point below the camera".into());
        }
        Ok(ray * (-h / d))
    };
    let ball = number(cal, "tee")? + RADIUS;
    let center = floor(&cal["ball"], height - ball)?;
    let target = floor(&cal["target"], height)?;
    let delta = target - center + ball * up;
    if delta.length() < 0.01 {
        return Err("aim and ball coincide".into());
    }
    let forward = delta.normalize();
    let matrix = DMat3::from_cols(forward, up.cross(forward), up);
    let eye = V::Z * ball - matrix.transpose() * center;
    Ok(Camera {
        eye,
        matrix,
        focal: 2. * focal,
        width: WIDTH,
        height: HEIGHT,
        readout: number(cal, "readout")?,
    })
}

pub fn read_profile(record: &Value) -> Result<Profile> {
    let raw = &record["calibration"];
    let mut calibration = json!({});
    for key in ["focal", "height", "up", "tee", "k1", "readout"] {
        calibration[key] = raw[key].clone();
    }
    for key in ["ball", "target"] {
        calibration[key] = json!({"x":raw[key]["x"],"y":raw[key]["y"]});
    }
    let c = &record["capture"];
    let mut capture = json!({});
    for key in ["width", "height", "fps", "exposure", "iso"] {
        capture[key] = c[key].clone();
    }
    let seconds: Vec<f64> =
        serde_json::from_value(record["analysis"]["times"].clone()).map_err(error)?;
    let ticks = seconds
        .iter()
        .map(|&v| (v * CLOCK).round_ties_even() as i64)
        .collect::<Vec<_>>();
    let exp = number(c, "exposure")?;
    let iso = number(c, "iso")?;
    if c["demo"] == true
        || c["camera"] != "Back Camera"
        || raw["foam"] == true
        || ["screenEdge", "matStart"]
            .iter()
            .any(|k| !raw[k].is_null() && raw[k] != false && raw[k].as_f64() != Some(0.))
        || c["width"] != WIDTH
        || c["height"] != HEIGHT
        || number(c, "fps")? != 240.
        || exp <= 0.
        || exp > 1. / 240.
        || iso <= 0.
        || iso >= 65536.
        || number(raw, "k1")? != 0.
        || ticks.len() < 120
        || ticks[0] != 0
        || ticks.windows(2).any(|w| w[0] >= w[1])
    {
        return Err("expected a calibrated rear-camera Dimple 1080p240 recording".into());
    }
    sensor(&calibration)?;
    Ok(Profile {
        calibration,
        capture,
        ticks,
        source: "recording".into(),
    })
}

pub fn verify(path: &Path, ticks: &[i64], width: usize, height: usize) -> Result<()> {
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name,width,height,time_base,pix_fmt,profile,has_b_frames:packet=pts",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(error)?;
    if !probe.status.success() {
        return Err("cannot probe engine video".into());
    }
    let v: Value = serde_json::from_slice(&probe.stdout).map_err(error)?;
    let s = &v["streams"][0];
    if s["codec_name"] != "h264"
        || s["profile"] != "High"
        || s["width"] != width
        || s["height"] != height
        || s["time_base"] != "1/60000"
        || s["pix_fmt"] != "yuv420p"
        || s["has_b_frames"] != 0
    {
        return Err("engine video format mismatch".into());
    }
    let packets = v["packets"].as_array().ok_or("missing movie packets")?;
    if !packets
        .iter()
        .map(|p| p["pts"].as_i64())
        .eq(ticks.iter().copied().map(Some))
    {
        return Err("frame timing mismatch".into());
    }
    Ok(())
}

pub fn profiles(root: Option<&Path>, sequences: &[u64]) -> Result<Vec<Profile>> {
    let Some(root) = root else {
        return if sequences.is_empty() {
            Ok(vec![synthetic_profile()])
        } else {
            Err("sequences require a phone directory".into())
        };
    };
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(root.join("phone-shots")).map_err(error)? {
        let path = entry.map_err(error)?.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let record = super::session::read(&path)?;
        let Some(id) = record["sequence"].as_u64() else {
            continue;
        };
        if !sequences.is_empty() && !sequences.contains(&id) {
            continue;
        }
        let profile = read_profile(&record)?;
        verify(
            &root.join("clips").join(format!("{id}.mov")),
            &profile.ticks,
            WIDTH,
            HEIGHT,
        )?;
        if found.insert(id, profile).is_some() {
            return Err("duplicate capture sequence".into());
        }
    }
    if found.is_empty() {
        return Err("missing phone shots".into());
    }
    if sequences.is_empty() {
        return Ok(found.into_values().collect());
    }
    sequences
        .iter()
        .map(|id| {
            found
                .remove(id)
                .ok_or_else(|| "missing or duplicated capture sequence".into())
        })
        .collect()
}

pub fn allocate<'a>(
    cameras: &'a [Profile],
    events: &[Value],
) -> Result<BTreeMap<&'static str, Vec<&'a Profile>>> {
    let splits = ["train", "dev", "test"]
        .into_iter()
        .filter(|s| events.iter().any(|e| e["split"] == *s))
        .collect::<Vec<_>>();
    if splits.is_empty() || cameras.is_empty() {
        return Err("need camera profiles and valid events".into());
    }
    if cameras.iter().all(|c| c.source == "synthetic") {
        return Ok(splits
            .into_iter()
            .map(|s| (s, cameras.iter().collect()))
            .collect());
    }
    let unique = cameras
        .iter()
        .map(|p| digest(&json!([p.calibration, p.capture, p.ticks])))
        .collect::<BTreeSet<_>>();
    let count = splits.len();
    if count > cameras.len() || unique.len() != cameras.len() {
        return Err("use unique recordings and at least one per split".into());
    }
    Ok(splits
        .into_iter()
        .enumerate()
        .map(|(i, s)| (s, cameras.iter().skip(i).step_by(count).collect()))
        .collect())
}

pub fn impact_time(ticks: &[i64], phase: f64) -> Result<f64> {
    if ticks.len() < 57 || !(0.0..1.).contains(&phase) || ticks.windows(2).any(|w| w[1] <= w[0]) {
        return Err("invalid impact clock or phase".into());
    }
    let k = ticks.len() - 57;
    Ok((ticks[k] as f64 + phase * (ticks[k + 1] as f64 - ticks[k] as f64)) / CLOCK)
}

pub fn treatment<'a>(
    code: &str,
    cameras: &[&'a Profile],
    readout_ms: Option<&[f64]>,
    marking: &str,
) -> Result<(&'a Profile, Value)> {
    if cameras.is_empty() {
        return Err("missing cameras".into());
    }
    let pick = |key: &str, n: usize| {
        (u64::from_str_radix(&digest(&json!([code, key]))[..16], 16).unwrap() % n as u64) as usize
    };
    let profile = cameras[pick("camera", cameras.len())];
    let indoor = pick("inside", 2) != 0;
    let (scan, source) = if let Some(v) = readout_ms {
        if v.is_empty() || v.iter().any(|s| !s.is_finite() || s.abs() > 4.17) {
            return Err("expected finite readout hypotheses within 4.17 ms".into());
        }
        (v[pick("scan", v.len())] / 1000., "simulated")
    } else {
        (number(&profile.calibration, "readout")?, "configured")
    };
    let marking = match marking {
        "mixed" => ["plain", "dots"][pick("marking", 2)],
        "dots" | "plain" => marking,
        _ => return Err("unknown ball marking".into()),
    };
    Ok((
        profile,
        json!({"light":LIGHT[pick("light",6)],"color":COLOR[pick("color",6)],"inside":indoor,
        "venue":if indoor{pick("venue",3)}else{[0,3][pick("venue",2)]},"surface":if indoor{0}else{[0,2,3][pick("surface",3)]},
        "clutter":pick("clutter",3),"marking":marking,"readoutSeconds":scan,"readoutSource":source}),
    ))
}

pub fn visible_fraction(alpha: impl IntoIterator<Item = u8>, diameter: f64) -> f64 {
    if diameter <= 0. {
        return 0.;
    }
    let area = std::f64::consts::PI * (diameter * 0.5).powi(2);
    (alpha.into_iter().map(u64::from).sum::<u64>() as f64 / (255. * area)).min(1.)
}

#[cfg(test)]
mod tests;
