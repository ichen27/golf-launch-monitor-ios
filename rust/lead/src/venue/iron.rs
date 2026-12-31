//! Offline seven-iron reconstruction. Inference is restricted to original
//! delivery, launch, timing and camera cues. Evaluator labels stay separate.
use super::flight_study::splits;
use crate::impact::trust::Bounded;
use dimple_ios_tools::{data, schema, Result};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
pub mod bag;
mod history;
mod inverse;
#[cfg(test)]
mod tests;

const FIELDS: [&str; 4] = ["clubSpeed", "dynamicLoft", "side", "height"];
const LOW: [f64; 4] = [15., 4., -32., -17.];
const HIGH: [f64; 4] = [135., 67., 32., 17.];
const DELIVERY: [&str; 8] = [
    "club",
    "clubSpeed",
    "dynamicLoft",
    "path",
    "face",
    "attack",
    "side",
    "height",
];

fn rows(root: &Path, name: &str) -> Result<Vec<Value>> {
    let value = data::load(&root.join(format!("{name}.json")))?;
    if let Value::Array(rows) = value {
        Ok(rows)
    } else {
        Err(format!("expected {name} rows").into())
    }
}

fn id(row: &Value) -> Result<&str> {
    row["id"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "missing event ID".into())
}
fn day(row: &Value) -> Result<&str> {
    let s = row["day"].as_str().ok_or("missing event day")?;
    let date = s.parse::<jiff::civil::Date>()?;
    if date.year() < 1 || date.year() > 9999 || date.to_string() != s {
        return Err("invalid recording day".into());
    }
    Ok(s)
}
fn view<'a>(row: &'a Value, through: &str, ids: &BTreeSet<String>) -> Result<&'a str> {
    if day(row)? <= through || ids.contains(id(row)?) {
        return Err("observations overlap calibration".into());
    }
    match row["view"].as_str() {
        Some(s @ ("behind" | "trail")) => Ok(s),
        _ => Err("unsupported camera".into()),
    }
}
fn only(row: &Value, fields: &[&str]) -> bool {
    row.as_object()
        .is_some_and(|v| v.keys().all(|k| fields.contains(&k.as_str())))
}
fn launch(row: &Value) -> Result<Option<[f64; 2]>> {
    if !only(row, &["delivery", "launch", "id", "day", "view", "trace"])
        || !row
            .get("delivery")
            .is_some_and(|d| d.is_null() || only(d, &DELIVERY))
    {
        return Err("unexpected label or delivery field".into());
    }
    let ball = row.get("launch").ok_or("missing launch")?;
    if ball.is_null() {
        return Ok(None);
    }
    if !only(ball, &["speed", "loft", "direction"]) {
        return Err("expected ball launch only".into());
    }
    let v = ball["speed"].as_f64().filter(|&x| x > 0. && x <= 200.);
    let e = ball["loft"].as_f64().filter(|x| (-10.0..80.).contains(x));
    Ok(v.zip(e).map(|(v, e)| [v, e]))
}

fn inside(x: [f64; 4]) -> bool {
    (x[2] / 32.).hypot(x[3] / 17.) <= 1.04
}
fn original(d: &Value) -> Option<[f64; 4]> {
    let [p, l, s, h] = FIELDS.map(|k| d[k].as_f64());
    let x = [p?, l?, s?, h?];
    (d["club"] == "7 Iron"
        && only(d, &DELIVERY)
        && inside(x)
        && (0..4).all(|i| (LOW[i]..=HIGH[i]).contains(&x[i]))
        && (-15.0..=12.).contains(&d["attack"].as_f64()?)
        && d["face"].as_f64()?.abs() <= 20.
        && d["path"].as_f64()?.abs() <= 20.)
        .then_some(x)
}
fn bounded(base: [f64; 4], attempt: [f64; 4]) -> [f64; 4] {
    if inside(attempt) {
        return attempt;
    }
    // Stop at the face boundary without rotating the direction of change.
    let point = |t: f64| std::array::from_fn(|i| base[i] + t * (attempt[i] - base[i]));
    let (mut a, mut b) = (0., 1.);
    for _ in 0..40 {
        let mid = (a + b) * 0.5;
        if inside(point(mid)) {
            a = mid;
        } else {
            b = mid;
        }
    }
    point(a)
}
fn delivery(d: &Value, point: [f64; 4]) -> Result<Value> {
    let mut out = d.clone();
    for (k, v) in FIELDS.into_iter().zip(point) {
        out[k] = json!(v);
    }
    original(&out).ok_or("invalid correction")?;
    Ok(out)
}
pub fn run(command: &str, args: &[String]) -> Result<()> {
    let [root, out] = args else {
        return Err(format!("expected {command} INPUT NEW_JSON").into());
    };
    let root = Path::new(root);
    let result = match command {
        "iron-calibration" => history::calibration(root)?,
        "iron-history" => history::replay(root)?,
        "iron-reconstruction" => inverse::replay(root)?,
        _ => return Err("unknown seven-iron command".into()),
    };
    data::write_new(Path::new(out), &result)?;
    if command == "iron-calibration" {
        println!(
            "Exported {} calibration rows, {}",
            result["samples"].as_array().unwrap().len(),
            result["modelID"].as_str().unwrap()
        );
    }
    Ok(())
}
