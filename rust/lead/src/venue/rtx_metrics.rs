//! Historical RGB arm of the aligned RTX crop study. Every output is a
//! conditional estimate, including estimates on controls. The calibration
//! never reads an action, pose, fractional impact phase, or reference field.
pub use super::flight_study::VIEWS;
use super::flight_study::{digest, movie::rtx};
use crate::{
    impact::contact::{forest::ForestSpec, random::Rng},
    npz::Reader,
};
use dimple_ios_tools::{data::load, measurement, Result};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

mod forest;
mod pixels;
mod scoring;
#[cfg(test)]
mod tests;
pub use forest::control;
pub use forest::export as measurement_export;
use forest::Model;
pub use scoring::{summarize, summary};

pub const FIELDS: [&str; 14] = [
    "ball_mph",
    "elevation_deg",
    "direction_deg",
    "spin_rpm",
    "axis_deg",
    "club_mph",
    "path_deg",
    "attack_deg",
    "face_deg",
    "loft_deg",
    "lateral_mm",
    "height_mm",
    "carry_yd",
    "offline_yd",
];
pub const SCOPE:&str="Conditional on an aligned simulated pass and the user-selected club and tee gap. All targets are inferred. Control windows also receive conditional outputs. These are not trigger predictions or live iPhone measurements.";
const DEPTH: usize = 11;
const TREES: usize = 48;
const SEED: u32 = 191248;
const WIDTH: usize = 108;
const DESIGN: usize = 1 + 2 * WIDTH;
type Vector = [f64; WIDTH];
type Target = [f64; 14];
pub type Truth = BTreeMap<String, Value>;
pub type Folds = BTreeMap<String, usize>;
type Pixels = BTreeMap<String, Option<Vector>>;
type Cameras = BTreeMap<String, Pixels>;
fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| "expected a text setting".into())
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64().ok_or_else(|| "expected a finite metric".into())
}
fn list(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected record list".into())
}
fn percentile(mut x: Vec<f64>, p: f64) -> f64 {
    x.sort_unstable_by(f64::total_cmp);
    let at = (x.len() - 1) as f64 * p;
    let i = at as usize;
    x[i] + (x[at.ceil() as usize] - x[i]) * at.fract()
}
fn median(x: Vec<f64>) -> f64 {
    percentile(x, 0.5)
}
pub fn targets(row: &Value) -> Result<Target> {
    let e = &row["event"];
    let launch = &e["launch"];
    let d = &e["delivery"];
    if row["kind"] != "strike" || !row["club"].is_string() || d["club"] != row["club"] {
        return Err("need an aligned strike label".into());
    }
    let mut out = [0.; 14];
    for (i, k) in ["speed", "loft", "direction", "spin", "axis"]
        .into_iter()
        .enumerate()
    {
        out[i] = number(&launch[k])?;
    }
    for (i, k) in [
        "clubSpeed",
        "path",
        "attack",
        "face",
        "dynamicLoft",
        "side",
        "height",
    ]
    .into_iter()
    .enumerate()
    {
        out[5 + i] = number(&d[k])?;
    }
    out[12] = number(&e["carry"])?;
    out[13] = number(&e["offline"])?;
    Ok(out)
}
pub fn values(x: Target) -> Value {
    Value::Object(
        FIELDS
            .into_iter()
            .zip(x)
            .map(|(k, v)| (k.to_owned(), json!(v)))
            .collect(),
    )
}
fn observations(root: &Path, split: &str) -> Result<(Value, Cameras)> {
    let params = rtx::settings(root, split)?;
    let settings = params.as_object().ok_or("missing test settings")?;
    let mut cameras = Cameras::from(VIEWS.map(|v| (v.into(), Pixels::new())));
    rtx::clips(root, split, |k, view, frames| {
        let pixel = cameras.get_mut(view).ok_or("unknown camera")?;
        if !settings.contains_key(k) || pixel.insert(k.into(), pixels::features(frames)?).is_some()
        {
            return Err("unexpected or duplicate clip".into());
        }
        Ok(())
    })?;
    if settings.is_empty() || cameras.values().any(|m| m.len() != settings.len()) {
        return Err("missing view or attempt".into());
    }
    Ok((params, cameras))
}
fn validate(params: &Value, truth: &Truth) -> Result<()> {
    let settings = params.as_object().ok_or("missing settings")?;
    if settings.len() != truth.len()
        || truth
            .iter()
            .any(|(k, r)| params[k] != json!({"club":r["club"],"teeMM":r["teeMM"]}))
    {
        return Err("mismatched training settings".into());
    }
    Ok(())
}
fn verify_models(dir: &Path) -> Result<()> {
    let training = load(&dir.join("training.json"))?;
    let views = training["views"].as_object().ok_or("missing model list")?;
    if training["fields"] != json!(FIELDS)
        || views.len() != 3
        || VIEWS.iter().any(|v| !views.contains_key(*v))
    {
        return Err("metric model schema changed".into());
    }
    for v in VIEWS {
        let file = format!("{v}.npz");
        if training["files"][&file] != digest(&dir.join(&file))? {
            return Err("metric model changed".into());
        }
    }
    Ok(())
}
/// Blind pass over saved test crops. The training receipt is checked first.
pub fn replay(root: &Path) -> Result<Vec<Value>> {
    let dest = root.join("metrics");
    verify_models(&dest)?;
    let (params, cameras) = observations(root, "test")?;
    let mut out = vec![];
    for view in VIEWS {
        let model = Model::load(&dest.join(format!("{view}.npz")))?;
        for (id, r) in params.as_object().ok_or("missing test settings")? {
            out.push(model.predict(id, view, r, cameras[view][id], true)?);
        }
    }
    Ok(out)
}
/// Rescore the frozen record, opening the labels after all checksums pass.
pub fn score(root: &Path) -> Result<Value> {
    let dir = root.join("metrics");
    verify_models(&dir)?;
    let receipt = load(&dir.join("receipt.json"))?;
    for k in ["training.json", "predictions.json"] {
        if receipt[k] != digest(&dir.join(k))? {
            return Err("changed metric predictions or training record".into());
        }
    }
    let predictions = load(&dir.join("predictions.json"))?;
    summarize(&rtx::labels(root, "test")?, list(&predictions)?, &VIEWS)
}
/// Whole-family folds for the independent delivery and correction probes.
pub fn partition(truth: &Truth, profiles: &[&str]) -> Result<Folds> {
    let mut grouped = BTreeMap::<_, BTreeSet<_>>::new();
    let mut owner = BTreeMap::new();
    for r in truth.values() {
        let (club, family) = (text(&r["club"])?, text(&r["family"])?);
        if owner.insert(family, club).is_some_and(|c| c != club) {
            return Err("family shared between clubs".into());
        }
        grouped.entry(club).or_default().insert(family);
    }
    if grouped.len() != 39
        || profiles.len() != 13
        || profiles.iter().any(|c| !grouped.contains_key(c))
    {
        return Err("expected the full bag with exact profiles".into());
    }
    let mut folds = BTreeMap::new();
    for families in grouped.values() {
        if families.len() != 15 {
            return Err("expected fifteen training families per club".into());
        }
        for (j, &family) in families.iter().enumerate() {
            folds.insert(family, (j + 3) % 4);
        }
    }
    truth
        .iter()
        .map(|(k, v)| Ok((k.clone(), folds[text(&v["family"])?])))
        .collect()
}
/// Regenerate four independent camera fits. No correction-family target
/// enters either arm of the delivery fit, including feature centering.
pub fn cross_fit(root: &Path, profiles: &[&str]) -> Result<(Vec<Value>, Value)> {
    let truth = rtx::labels(root, "train")?;
    let folds = partition(&truth, profiles)?;
    let (params, pixels) = observations(root, "train")?;
    validate(&params, &truth)?;
    let strikes: Vec<_> = truth
        .iter()
        .filter(|(_, r)| r["kind"] == "strike")
        .map(|(id, _)| id.as_str())
        .collect();
    let mut records = vec![];
    let mut report = vec![];
    for fold in 0..4 {
        let train: Vec<_> = strikes
            .iter()
            .copied()
            .filter(|id| folds[*id] != 3 && folds[*id] != fold)
            .collect();
        let held: Vec<_> = strikes
            .iter()
            .copied()
            .filter(|id| folds[*id] == fold)
            .collect();
        let mut views = json!({});
        for view in VIEWS {
            let data = &pixels[view];
            let model = Model::fit(&truth, data, &train, false)?;
            let reads = |ids: &[&str]| ids.iter().filter(|&&k| data[k].is_some()).count();
            views[view] = json!({"fit_reads":reads(&train),"held_reads":reads(&held)});
            for &id in &held {
                records.push(model.predict(id, view, &params[id], data[id], false)?);
            }
        }
        report.push(
            json!({"fold":fold,"fit_strikes":train.len(),"held_strikes":held.len(),"views":views}),
        );
    }
    Ok((records, Value::Array(report)))
}
/// Archive-only training check. Return aggregate support, with no model
/// promotion or output path, so the saved evaluation remains immutable.
pub fn training_support(root: &Path) -> Result<Value> {
    let truth = rtx::labels(root, "train")?;
    let (params, pixels) = observations(root, "train")?;
    validate(&params, &truth)?;
    let strikes: Vec<_> = truth
        .iter()
        .filter(|(_, r)| r["kind"] == "strike")
        .map(|(id, _)| id.as_str())
        .collect();
    let mut info = json!({});
    for view in VIEWS {
        let model = Model::fit(&truth, &pixels[view], &strikes, true)?;
        let mut counts = BTreeMap::new();
        for &id in &strikes {
            let p = model.predict(id, view, &params[id], pixels[view][id], true)?;
            if !p["values"].is_null() {
                *counts.entry(text(&params[id]["club"])?).or_insert(0usize) += 1;
            }
        }
        info[view] = json!({"reads":counts.values().sum::<usize>(),"by_club":counts});
    }
    Ok(info)
}
