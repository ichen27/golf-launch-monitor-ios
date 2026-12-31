//! Archived comparison of the two synthetic camera stations. Model archives
//! contain numerical arrays and hashes of both detector checkpoints.
use super::{Path, Result, Value};
use crate::npz::Reader;
use sha2::{Digest, Sha256};
use std::fs;

const FILES: [&str; 3] = ["delivery.npz", "ball/precision.pt", "ball/dense-15.pt"];

fn station(mode: &str) -> Result<&'static str> {
    match mode {
        "portrait" => Ok("trailArm"),
        "horizontal" => Ok("rear"),
        _ => Err("unknown dual camera mode".into()),
    }
}

pub(super) fn digest(path: &Path) -> Result<String> {
    let mut input = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    std::io::copy(&mut input, &mut hash).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", hash.finalize()))
}

/// Verify orientation and every bound asset before reading model arrays.
pub fn load_frozen(dir: &Path, mode: &str) -> Result<(Reader, [f64; 3], Value)> {
    let expected = station(mode)?;
    let manifest: Value = serde_json::from_reader(
        fs::File::open(dir.join("frozen.json")).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if manifest["mode"] != mode
        || manifest["version"] != 1
        || manifest.get("station").map_or(Some("rear"), Value::as_str) != Some(expected)
    {
        return Err("wrong camera model".into());
    }
    let blend: [f64; 3] =
        serde_json::from_value(manifest["blend"].clone()).map_err(|_| "invalid blend weights")?;
    if blend.iter().any(|x| !(0.0..=1.).contains(x)) {
        return Err("invalid blend weights".into());
    }
    let settings = manifest
        .get("flight")
        .filter(|f| f.is_object())
        .ok_or("missing flight settings")?;
    for name in FILES {
        if manifest["sha256"][name] != digest(&dir.join(name))? {
            return Err("changed camera model or detector".into());
        }
    }
    Ok((
        Reader::open(&dir.join("delivery.npz"))?,
        blend,
        settings.clone(),
    ))
}

pub(crate) mod model;
pub use model::{
    preliminary, spin_input, Features, FlatForest, Heads, Model, Prediction, Targets, SEED,
};
mod features;
pub use features::{candidate_path, extract, tracked_launch, Candidate, Track};

pub const FORMATS: [&str; 2] = ["portrait", "horizontal"];

pub fn identifiers(event: &Value, miss: bool) -> Result<String> {
    let family = event["family"].as_str().ok_or("missing event family")?;
    let id = event["id"].as_str().ok_or("missing event ID")?;
    let source = format!("dual1/{family}/{id}/{}", usize::from(miss));
    Ok(format!("{:x}", Sha256::digest(source.as_bytes()))[..20].to_string())
}

pub(crate) mod study;
pub use study::{
    examples, extract_folder, fit_archived, paired, predict_folder, score, summarize, take,
    verify_rows, Answers, Detections, Predictions, METRICS,
};
mod camera;
pub use camera::Camera;
pub mod calibration;
pub mod capture;
pub mod clip;
pub mod data;
pub mod engine;
pub mod paired_render;
pub mod scene;
pub mod session;
#[cfg(test)]
mod tests;
