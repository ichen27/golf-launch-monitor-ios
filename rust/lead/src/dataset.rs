//! Lead review corpus. Pixels are the only detector input. Targets and
//! timing are independently authenticated, with held-out labels available
//! only to the corpus integrity audit (never to the review adapters).
use crate::{
    archive::{self, COUNT, HZ, SCHEMA},
    compact,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

pub fn write_clip(root: &Path, scene: &Value, luma: &[u8], renderer: &str) -> Result<(), String> {
    archive::write_review(root, scene, luma, renderer, archive::review_frames(scene)?)
}

fn clip(root: &Path, id: &str) -> Result<PathBuf, String> {
    archive::identifier(&json!(id))?;
    Ok(root.join(id))
}

pub(crate) fn manifest(dir: &Path) -> Result<Value, String> {
    fn checked(dir: &Path) -> Result<Value, Box<dyn std::error::Error>> {
        if !dir.symlink_metadata()?.is_dir() {
            return Err("expected a regular Lead clip directory".into());
        }
        for entry in fs::read_dir(dir)? {
            if !entry?.file_type()?.is_file() {
                return Err("unexpected link or non-file inside Lead capture".into());
            }
        }
        let record: Value = serde_json::from_slice(&fs::read(dir.join("manifest.json"))?)?;
        let id = archive::identifier(&record["clip_id"])?;
        let motion = archive::identifier(&record["motion_id"])?;
        archive::check_split(motion, &record["split"])?;
        if dir.file_name().and_then(|s| s.to_str()) != Some(id)
            || record["schema"] != SCHEMA
            || record["review_only"] != true
            || record["clock_hz"].as_f64() != Some(HZ)
            || !record["diagnostic"].is_boolean()
            || (id.contains("-Home-") && record["diagnostic"] != true)
        {
            return Err("expected a Lead physics review capture".into());
        }
        Ok(record)
    }
    checked(dir).map_err(|e| e.to_string())
}

fn image(dir: &Path, record: &Value) -> Result<Vec<u8>, String> {
    let hash = record["pixels_sha256"]
        .as_str()
        .ok_or("missing pixels digest")?;
    compact::read(dir, hash).map_err(|e| format!("invalid or substituted Lead pixels: {e}"))
}

/// No target file or camera metadata is required to obtain the luma frames.
pub fn pixels(root: &Path, id: &str) -> Result<Vec<u8>, String> {
    let dir = clip(root, id)?;
    image(&dir, &manifest(&dir)?)
}

fn frames(dir: &Path, record: &Value) -> Result<Vec<Value>, String> {
    let data = fs::read(dir.join("targets.json")).map_err(|e| e.to_string())?;
    if record["targets_sha256"] != format!("{:x}", Sha256::digest(&data)) {
        return Err("substituted Lead targets".into());
    }
    let mut scene: Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    let (hit, tick) = archive::review_frames(&scene)?;
    if record.get("impact_s") != Some(&json!(hit.then_some(0.)))
        || record.get("impact_tick") != Some(&json!(hit.then_some(tick)))
    {
        return Err("inconsistent contact tick".into());
    }
    let Value::Array(items) = scene["frames"].take() else {
        return Err("missing frames".into());
    };
    Ok(items)
}

pub(crate) fn review_frames(dir: &Path, record: &Value) -> Result<Vec<Value>, String> {
    if record["diagnostic"] != false {
        return Err("obstruction diagnostic excluded from target adapter".into());
    }
    if record["split"] == "test" {
        return Err("held-out labels excluded".into());
    }
    frames(dir, record)
}

#[derive(Serialize)]
pub struct Targets {
    pub ball_px: Vec<[f64; 3]>,
    pub club_px: Vec<[f64; 2]>,
    pub ball_target: Vec<bool>,
    pub club_target: Vec<bool>,
}

pub fn review_targets(root: &Path, id: &str) -> Result<Targets, String> {
    let dir = clip(root, id)?;
    let labels = review_frames(&dir, &manifest(&dir)?)?;
    fn positions<const N: usize>(labels: &[Value], key: &str) -> Result<Vec<[f64; N]>, String> {
        labels
            .iter()
            .map(|f| {
                let values = f[key].as_array().ok_or("missing projected positions")?;
                let mut p = [0.; N];
                for (a, x) in p.iter_mut().zip(values) {
                    *a = crate::camera::number(x)?;
                }
                Ok(p)
            })
            .collect()
    }
    Ok(Targets {
        ball_px: positions(&labels, "ball_px")?,
        club_px: positions(&labels, "club_px")?,
        ball_target: labels.iter().map(|f| f["ball_target"] == true).collect(),
        club_target: labels.iter().map(|f| f["club_target"] == true).collect(),
    })
}

#[derive(Default, Serialize)]
struct Coverage {
    strikes: usize,
    ball_targets: usize,
    ball_unknown: usize,
    club_targets: usize,
    club_unknown: usize,
}

pub fn audit(root: &Path) -> Result<Value, String> {
    let mut counts = BTreeMap::from([("train", 0usize), ("dev", 0), ("test", 0)]);
    let mut coverage = BTreeMap::<String, Coverage>::new();
    let mut sources = BTreeMap::new();
    let mut hashes = BTreeSet::new();
    let mut diagnostic = None;
    let mut dirs = fs::read_dir(root)
        .map_err(|e| e.to_string())?
        .map(|entry| entry.map(|d| d.path()))
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    dirs.sort();
    for dir in &dirs {
        let record = manifest(dir)?;
        let flag = record["diagnostic"] == true;
        if diagnostic.replace(flag).is_some_and(|old| old != flag) {
            return Err("keep obstruction diagnostics in a separate folder".into());
        }
        let motion = archive::identifier(&record["motion_id"])?;
        let split = record["split"].as_str().ok_or("missing split")?;
        if sources
            .insert(motion.to_owned(), split.to_owned())
            .is_some_and(|old| old != split)
        {
            return Err("the same source motion crossed splits".into());
        }
        if !hashes.insert(Sha256::digest(image(dir, &record)?)) {
            return Err("repeated pixel sequence".into());
        }
        let labels = frames(dir, &record)?;
        *counts.get_mut(split).ok_or("unknown split")? += 1;
        let stats = coverage.entry(split.to_owned()).or_default();
        stats.strikes += usize::from(labels[0]["hit"] == true);
        for f in &labels {
            stats.ball_targets += usize::from(f["ball_target"] == true);
            stats.club_targets += usize::from(f["club_target"] == true);
            stats.ball_unknown += usize::from(f["ball_visible"].is_null());
            stats.club_unknown += usize::from(f["club_visible"].is_null());
        }
    }
    if sources.is_empty() {
        return Err("empty Lead corpus".into());
    }
    let mut summary = json!(coverage);
    for &key in counts.keys() {
        if summary[key].is_null() {
            summary[key] = json!({});
        }
    }
    Ok(
        json!({"schema":SCHEMA,"review_only":true,"diagnostic":diagnostic,"clips":dirs.len(),
        "motions":sources.len(),"splits":counts,"coverage":summary}),
    )
}

fn score(track: &[[f64; 2]], frames: &[Value], name: &str) -> Result<Value, String> {
    if track.len() != COUNT
        || track
            .iter()
            .any(|[x, y]| x.is_infinite() || y.is_infinite() || x.is_nan() != y.is_nan())
    {
        return Err("expected one pixel pair or missing pair per frame".into());
    }
    let mut targets = 0;
    let mut position = Vec::new();
    let mut velocity = Vec::new();
    let mut previous: Option<(f64, f64, f64)> = None;
    for (&[x, y], f) in track.iter().zip(frames) {
        let usable = f[format!("{name}_target")] == true;
        targets += usize::from(usable);
        if !usable || x.is_nan() {
            previous = None;
            continue;
        }
        let xy = &f[format!("{name}_px")];
        let dx = x - crate::camera::number(&xy[0])?;
        let dy = y - crate::camera::number(&xy[1])?;
        let time = crate::camera::number(&f[format!("{name}_row_s")])?;
        position.push(dx.hypot(dy));
        if let Some((last_x, last_y, last_t)) = previous.replace((dx, dy, time)) {
            if time <= last_t {
                return Err("non-increasing landmark clock".into());
            }
            velocity.push((dx - last_x).hypot(dy - last_y) / (time - last_t));
        }
    }
    let mean =
        |rows: &[f64]| (!rows.is_empty()).then(|| rows.iter().sum::<f64>() / rows.len() as f64);
    let mean_error = mean(&position);
    let p90 = (!position.is_empty()).then(|| {
        position.sort_by(f64::total_cmp);
        let i = 0.90 * (position.len() - 1) as f64;
        let a = position[i.floor() as usize];
        let b = position[i.ceil() as usize];
        a + (b - a) * i.fract()
    });
    Ok(
        json!({"targets":targets,"reads":position.len(),"misses":targets-position.len(),
        "mean_error_px":mean_error,"p90_error_px":p90,"pairs":velocity.len(),
        "mean_velocity_error_px_s":mean(&velocity)}),
    )
}

/// The two tracks are in pixels. Missing pairs are [NaN,NaN]. Only
/// consecutive, usable observations contribute a velocity error.
pub fn review_score(
    root: &Path,
    id: &str,
    ball_px: &[[f64; 2]],
    club_px: &[[f64; 2]],
) -> Result<Value, String> {
    let dir = clip(root, id)?;
    let record = manifest(&dir)?;
    if record["split"] == "test" {
        return Err("test clips require a separately frozen evaluation".into());
    }
    let labels = frames(&dir, &record)?;
    Ok(json!({"ball":score(ball_px,&labels,"ball")?,"club":score(club_px,&labels,"club")?}))
}

#[derive(Deserialize)]
struct Observations {
    ball_px: Vec<Option<[f64; 2]>>,
    club_px: Vec<Option<[f64; 2]>>,
}

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let result=match args{
        [op,dir] if op=="audit"=>audit(dir.as_ref())?,
        [op,dir,id] if op=="review-targets"=>serde_json::to_value(review_targets(dir.as_ref(),id)?)?,
        [op,dir,id,file] if op=="review-score"=>{
            let data:Observations=serde_json::from_slice(&fs::read(file)?)?;
            let unpack=|v:Vec<Option<[f64;2]>>|v.into_iter().map(|p|p.unwrap_or([f64::NAN;2])).collect::<Vec<_>>();
            review_score(dir.as_ref(),id,&unpack(data.ball_px),&unpack(data.club_px))?
        }
        _=>return Err("expected dataset audit ROOT | review-targets ROOT CLIP | review-score ROOT CLIP TRACKS_JSON".into())
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
