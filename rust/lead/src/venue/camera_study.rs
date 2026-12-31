//! Offline reproduction of the December three-position camera comparison.
//! This module has no training or staging command. All paths refer to the
//! dated 550-event synthetic panels, including the original half-size Lead.
use super::flight_study::splits;
use dimple_ios_tools::{
    data::load,
    measurement::{self, FIELDS, GATES},
    paired::{self, POSITIONS},
    Result,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};
mod calibration;
pub mod geometry;
mod intervals;
#[cfg(test)]
mod tests;
use calibration::{Heads, Row};
const VERSION: &str = "camera-accuracy-v1";
const EVENTS: usize = 550;

struct Frozen {
    rows: Vec<Value>,
    hash: Sha256,
}
impl Frozen {
    fn new() -> Self {
        Self {
            rows: vec![],
            hash: Sha256::new(),
        }
    }
    fn add(&mut self, root: &Path, split: &str) -> Result<()> {
        let roster = load(&root.join("roster.json"))?;
        let cases = roster.as_array().ok_or("missing roster")?;
        if paired::partition(cases)?.1 != split {
            return Err(format!("expected {split} inputs").into());
        }
        for i in 0..EVENTS {
            for v in POSITIONS {
                for name in [
                    format!("data/{i:03}/{v}.json"),
                    format!("results/{i:03}-{v}.json"),
                    format!("geometry/{i:03}-{v}.json"),
                ] {
                    self.hash.update(Sha256::digest(fs::read(root.join(name))?));
                }
            }
        }
        self.rows
            .extend(splits::paired_rows(&roster, Some(&root.join("data")))?);
        Ok(())
    }
    fn audit(&self) -> Result<Value> {
        let opts = splits::Options {
            require_hashes: true,
            ..Default::default()
        };
        let mut audit = splits::check(&self.rows, &opts)?;
        audit["camera_inputs_sha256"] = json!(format!("{:x}", self.hash.clone().finalize()));
        Ok(audit)
    }
}
struct Observation {
    row: Value,
    x: Option<Vec<f64>>,
}
fn observed(
    i: usize,
    view: &str,
    raw: &Value,
    original: &Value,
    meta: &Value,
) -> Result<Observation> {
    if raw.get("id").is_some_and(|s| s != &format!("{i:03}")) {
        return Err("mismatched native response".into());
    }
    let preserved = match view {
        "Behind" => ["track", "station"],
        "Trail" => ["track", "club"],
        "Lead" => ["raw_detections", "clubPoints"],
        _ => return Err("unknown camera".into()),
    };
    if preserved.iter().any(|&k| raw[k] != original[k]) {
        return Err("mismatched camera observations".into());
    }
    let row = paired::prediction(&i.to_string(), view, raw)?;
    let x = calibration::features(
        &view.to_ascii_lowercase(),
        meta["club"].as_str().ok_or("missing selected club")?,
        raw,
        &row["values"],
    )?;
    Ok(Observation { row, x })
}
fn observations(root: &Path) -> Result<Vec<Observation>> {
    let mut rows = Vec::with_capacity(EVENTS * 3);
    for i in 0..EVENTS {
        for view in POSITIONS {
            let file = format!("{i:03}-{view}.json");
            let meta = load(&root.join(format!("data/{i:03}/{view}.json")))?;
            let raw = load(&root.join("geometry").join(&file))?;
            let native = load(&root.join("results").join(&file))?;
            rows.push(observed(i, view, &raw, &native, &meta)?);
        }
    }
    Ok(rows)
}
fn documents(root: &Path, folder: &str, run: &str) -> Result<(Value, Value)> {
    paired::documents(
        &load(&root.join("roster.json"))?,
        run,
        |i, v| load(&root.join(folder).join(format!("{i:03}-{v}.json"))),
        |i| load(&root.join(format!("data/{i:03}/truth.json"))),
    )
}
fn training(root: &Path, split: &str) -> Result<BTreeMap<String, Vec<Row>>> {
    if !matches!(split, "train" | "dev") {
        return Err("reserved labels cannot enter selection".into());
    }
    let (roster, returns) = documents(root, "geometry", "geometry")?;
    if roster["split"] != split {
        return Err("unexpected training panel".into());
    }
    let mut groups = BTreeMap::<String, Vec<Row>>::new();
    for (i, Observation { row, x }) in observations(root)?.into_iter().enumerate() {
        let record = &roster["rows"][i];
        if row["view"] != record["view"] || row["values"] != returns["rows"][i]["values"] {
            return Err("misaligned native returns".into());
        }
        if record["kind"] == "strike" {
            groups
                .entry(row["view"].as_str().ok_or("missing position")?.to_string())
                .or_default()
                .push(Row {
                    x,
                    values: row["values"].clone(),
                    reference: record["reference"].clone(),
                });
        }
    }
    Ok(groups)
}
type Model = BTreeMap<String, Heads>;
fn calibrated(root: &Path, model: &Model) -> Result<Vec<Value>> {
    observations(root)?
        .into_iter()
        .map(|Observation { mut row, x }| {
            let key = row["view"].as_str().ok_or("missing position")?;
            let heads = model.get(key).ok_or("missing camera head")?;
            row["values"] = calibration::correct(heads, x.as_deref(), &row["values"])?;
            Ok(row)
        })
        .collect()
}
fn evaluate(
    root: &Path,
    mut rows: Vec<Value>,
    split: &str,
    audit: Value,
    sha: &str,
) -> Result<Value> {
    let (roster, native) = documents(root, "results", "native")?;
    if !matches!(split, "dev" | "test") || roster["split"] != split {
        return Err("invalid scoring split".into());
    }
    for (i, row) in rows.iter_mut().enumerate() {
        let original = &native["rows"][i];
        let event = (i / 3).to_string();
        if row["event_id"].as_str() != Some(event.as_str()) || row["view"] != original["view"] {
            return Err("mismatched event".into());
        }
        row["event_id"] = original["event_id"].clone();
    }
    let mut candidate = native.clone();
    candidate["run"] = json!("calibrated");
    candidate["rows"] = Value::Array(rows);
    let mut report = measurement::score(&roster, &candidate, Some(&native), &[])?;
    report["intervals"] = intervals::compare(&roster, &native, &candidate)?;
    report["inventory"] = audit;
    report["model_sha256"] = json!(sha);
    let baseline = measurement::score(&roster, &native, None, &[])?;
    Ok(
        json!({"roster":roster,"native":native,"candidate":candidate,"score":report,"baseline":baseline}),
    )
}
/// Recreate the historical calibration, then verify every saved score. This
/// checks existing evidence only. No reports, models or frames are written.
pub fn verify(root: &Path) -> Result<Value> {
    let bytes = fs::read(root.join("model.json"))?;
    let frozen: Value = serde_json::from_slice(&bytes)?;
    if frozen["version"] != VERSION {
        return Err("wrong model version".into());
    }
    let sha = format!("{:x}", Sha256::digest(&bytes));
    let mut inventory = Frozen::new();
    for split in ["train", "dev"] {
        inventory.add(&root.join(split), split)?;
    }
    let audit = inventory.audit()?;
    if frozen["inventory"] != audit {
        return Err("camera input inventory changed after training".into());
    }
    let train = training(&root.join("train"), "train")?;
    let dev = training(&root.join("dev"), "dev")?;
    let mut heads = Model::new();
    for (view, rows) in train {
        let selected = calibration::choose(&rows, dev.get(&view).ok_or("missing dev position")?)?;
        heads.insert(view, selected);
    }
    let saved: Model = serde_json::from_value(frozen["heads"].clone())?;
    // In a tie between equally predictive penalties, compare the field set
    // and actual held-out predictions before accepting a replay.
    let mut report = json!({});
    for (split, archive) in [("dev", "development"), ("test", "reserved")] {
        let panel = root.join(split);
        let rows = calibrated(&panel, &heads)?;
        let baseline = calibrated(&panel, &saved)?;
        compare(&json!(rows), &json!(baseline), "refit")?;
        if split == "test" {
            inventory.add(&panel, split)?;
        }
        let result = evaluate(&panel, baseline, split, inventory.audit()?, &sha)?;
        for key in ["roster", "native", "candidate", "baseline", "score"] {
            let archived = load(&root.join(archive).join(format!("{key}.json")))?;
            compare(&result[key], &archived, key)?;
        }
        report[split] = result["score"].clone();
    }
    Ok(report)
}
pub(super) fn compare(x: &Value, y: &Value, context: &str) -> Result<()> {
    match (x, y) {
        (Value::Object(a), Value::Object(b)) if a.len() == b.len() => {
            for (k, v) in a {
                let t = b.get(k).ok_or_else(|| format!("{context} missing {k}"))?;
                compare(v, t, &format!("{context}.{k}"))?;
            }
            Ok(())
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (v, t)) in a.iter().zip(b).enumerate() {
                compare(v, t, &format!("{context}.{i}"))?;
            }
            Ok(())
        }
        (Value::Number(a), Value::Number(b))
            if (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-7 =>
        {
            Ok(())
        }
        _ if x == y => Ok(()),
        _ => Err(format!("different camera replay at {context}").into()),
    }
}
