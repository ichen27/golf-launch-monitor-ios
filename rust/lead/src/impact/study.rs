//! Join simulator targets from the same source and attempt as each raw
//! observation. A quality warning disables the normalized reference only.
//! Raw launch and normalized flight stay separate even on matching dates.
use super::response_study::{self, Plan};
use crate::source::Folds;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const NATIVE: [(&str, f64); 11] = [
    ("ballSpeed", 0.44704),
    ("launchAngle", 1.),
    ("launchDirection", 1.),
    ("spinRate", 1.),
    ("spinAxis", 1.),
    ("carry", 0.9144),
    ("carrySide", 0.9144),
    ("maxHeight", 0.3048),
    ("hangTime", 1.),
    ("landingAngle", 1.),
    ("total", 0.9144),
];
const CSV: [&str; 11] = [
    "ball_speed_mph",
    "launch_angle_deg",
    "launch_direction_deg",
    "spin_rate_rpm",
    "spin_axis_deg",
    "carry_yd",
    "carry_side_yd",
    "max_height_ft",
    "hang_time_s",
    "landing_angle_deg",
    "total_yd",
];

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(super) fn verified(bytes: &[u8], expected: &Value, name: &str) -> Result<()> {
    if digest(bytes) != *expected {
        return Err(format!("changed reference file {name}").into());
    }
    Ok(())
}

fn normalized(row: &Value, native: bool) -> Result<(Value, &'static str)> {
    let mut values = [None; 11];
    if native {
        let m = &row["normalizedMeasurement"];
        if m.is_null() || m.as_object().is_some_and(|o| o.is_empty()) {
            return Ok((Value::Null, "absent"));
        }
        if m["kind"] != "Normalized" {
            return Ok((Value::Null, "unknown_kind"));
        }
        if m.get("reducedAccuracy")
            .is_none_or(|a| !a.is_null() && a != &json!([]))
        {
            return Ok((Value::Null, "quality"));
        }
        for ((key, scale), v) in NATIVE.into_iter().zip(&mut values) {
            if !m[key].is_null() {
                *v = Some(m[key].as_f64().ok_or("nonnumeric normalized value")? / scale)
            }
        }
    } else {
        if row["normalized_measurement_kind"] != "Normalized" {
            return Ok((Value::Null, "absent"));
        }
        if !matches!(row["normalized_reduced_accuracy"].as_str(), Some("" | "[]")) {
            return Ok((Value::Null, "quality"));
        }
        for (key, v) in CSV.into_iter().zip(&mut values) {
            if let Some(s) = row[format!("normalized_{key}")]
                .as_str()
                .filter(|s| !s.is_empty())
            {
                *v = Some(s.trim().parse::<f64>()?);
            }
        }
    }
    if values.iter().flatten().any(|v| !v.is_finite()) {
        return Err("nonfinite normalized value".into());
    }
    if values[..10].iter().any(Option::is_none) {
        return Ok((Value::Null, "incomplete"));
    }
    Ok((
        json!(values),
        if values[10].is_none() {
            "missing_total"
        } else {
            "complete"
        },
    ))
}

pub(super) fn join(rows: &mut [Value], paths: &Path, hashes: &Value) -> Result<()> {
    let files = fs::read_to_string(paths)?;
    let paths_in_order: Vec<_> = files.lines().filter(|p| !p.is_empty()).collect();
    let hashes = hashes
        .as_array()
        .filter(|h| h.len() == paths_in_order.len())
        .ok_or("source count mismatch")?;
    let mut attempts = rows.iter_mut();
    for (i, (file, hash)) in paths_in_order.into_iter().zip(hashes).enumerate() {
        let p = paths.parent().ok_or("missing directory")?.join(file);
        let bytes = fs::read(&p)?;
        verified(&bytes, hash, "source")?;
        let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
        let native = p
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("json"));
        let mut attach = |j: usize, record: &Value| -> Result<()> {
            let r = attempts.next().ok_or("unexpected source attempt")?;
            if r["source"] != i + 1 || r["row"] != j + 1 {
                return Err("mismatched source alignment".into());
            }
            let (mut value, mut status) = normalized(record, native)?;
            if r["flags"] != json!([]) {
                (value, status) = (Value::Null, "raw_quality")
            }
            r["normalized"] = value;
            r["reference_status"] = json!(status);
            Ok(())
        };
        if native {
            let root: Value = serde_json::from_slice(bytes)?;
            for (j, row) in root["strokes"]
                .as_array()
                .ok_or("missing native strokes")?
                .iter()
                .enumerate()
            {
                attach(j, row)?;
            }
        } else {
            let mut csv = csv::Reader::from_reader(bytes);
            for (j, row) in csv.deserialize::<BTreeMap<String, String>>().enumerate() {
                attach(j, &serde_json::to_value(row?)?)?;
            }
        }
    }
    if attempts.next().is_some() {
        return Err("missing source attempts".into());
    }
    Ok(())
}

struct Study {
    rows: Vec<Value>,
    plan: Plan,
    reference: String,
    files: BTreeMap<String, Value>,
}

fn load(evidence: &Path, paths: &Path, reference: &Path, pin: &str) -> Result<Study> {
    let manifest = fs::read(reference.join("manifest.json"))?;
    if digest(&manifest) != pin {
        return Err("unexpected reference manifest".into());
    }
    let m: Value = serde_json::from_slice(&manifest)?;
    let mut files = BTreeMap::new();
    for (name, hash) in m["outputs"].as_object().ok_or("unversioned reference")? {
        if Path::new(name).file_name().and_then(|n| n.to_str()) != Some(name) {
            return Err("unsafe reference name".into());
        }
        let bytes = fs::read(reference.join(name))?;
        verified(&bytes, hash, name)?;
        if [
            "choices.json",
            "split.json",
            "folds.json",
            "frozen.json",
            "impact.json",
        ]
        .contains(&name.as_str())
        {
            files.insert(name.clone(), serde_json::from_slice::<Value>(&bytes)?);
        }
    }
    if files.len() != 5
        || files["choices.json"]
            != json!({"air":"rbf_ridge","ground":"conditioned_turf_soft","impact":"contact_gear"})
    {
        return Err("missing or incompatible control files".into());
    }
    let split = &files["split.json"];
    let plan: Plan = serde_json::from_value(split["dates"].clone())?;
    let cutoff = split["transfer_from"].as_str().ok_or("missing cutoff")?;
    let folds: Folds = serde_json::from_value(files["folds.json"].clone())?;
    if split["folds_sha256"] != m["outputs"]["folds.json"]
        || plan
            .iter()
            .any(|(d, &f)| f < -1 || (d.as_str() >= cutoff) != (f == -1))
    {
        return Err("inconsistent transfer partition".into());
    }
    let shots = fs::read_to_string(evidence)?;
    verified(shots.as_bytes(), &m["shots_sha256"], "evidence")?;
    let mut rows = shots
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<serde_json::Result<Vec<_>>>()?;
    let mut seen = HashSet::new();
    for row in &rows {
        let key = row["key"].as_str().ok_or("missing key")?;
        let (date, fold) = folds.get(key).ok_or("absent shot")?;
        if !seen.insert(key) || row["date"] != *date || plan.get(date) != Some(fold) {
            return Err("inconsistent attempt or date".into());
        }
    }
    if seen.len() != folds.len() {
        return Err("incomplete evidence snapshot".into());
    }
    join(&mut rows, paths, &m["sources_sha256"])?;
    Ok(Study {
        rows,
        plan,
        files,
        reference: pin.into(),
    })
}

pub fn run(
    family: &str,
    evidence: &Path,
    paths: &Path,
    reference: &Path,
    pin: &str,
    out: &Path,
) -> Result<()> {
    if out.exists() {
        return Err("choose a new output directory".into());
    }
    let Study {
        rows,
        plan,
        files,
        reference,
    } = load(evidence, paths, reference, pin)?;
    let mut outputs = BTreeMap::new();
    match family {
        "response" => {
            let (dev, later): (Vec<_>, Vec<_>) = rows
                .into_iter()
                .partition(|r| plan[r["date"].as_str().unwrap()] >= 0);
            let mut scores = response_study::development(&dev, &plan)?;
            let mut choices = json!({});
            for (key, summary) in scores["heads"].as_object_mut().ok_or("missing heads")? {
                let (name, ranks) = response_study::select(summary)?;
                summary["ranking"] = ranks;
                choices[key] = json!(name);
            }
            let snapshot =
                response_study::freeze_with_reference(&dev, &plan, &files["frozen.json"])?;
            let frozen = serde_json::to_value(&snapshot)?;
            let replay =
                response_study::transfer(&later, &plan, &serde_json::from_value(frozen.clone())?)?;
            outputs.insert("development.json", scores);
            outputs.insert("choices.json", choices);
            outputs.insert("frozen.json", frozen);
            outputs.insert("transfer.json", replay);
        }
        "equipment" | "clubhead" => {
            let evaluate = if family == "equipment" {
                super::equipment_study::run
            } else {
                super::clubhead_study::run
            };
            let trial = evaluate(&rows, &plan, &files["frozen.json"], &files["impact.json"])?;
            outputs.insert("development.json", trial.development);
            outputs.insert("frozen.json", trial.frozen);
            outputs.insert("transfer.json", trial.transfer);
        }
        _ => return Err("unknown impact study".into()),
    }
    outputs.insert("folds.json", files["folds.json"].clone());
    fs::create_dir(out)?;
    let mut manifest = json!({"schema":"dimple.impact-study.v1","family":family,"reference_sha256":reference,"outputs":{}});
    for (name, data) in outputs {
        let bytes = serde_json::to_vec_pretty(&data)?;
        manifest["outputs"][name] = json!(digest(&bytes));
        super::run::save(&out.join(name), &bytes)?;
    }
    super::run::save(
        &out.join("manifest.json"),
        &serde_json::to_vec_pretty(&manifest)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_frozen_model_fails_before_fit() {
        let expected = json!(digest(br#"{"test":1}"#));
        let e = verified(b"{}", &expected, "frozen.json").unwrap_err();
        assert!(e.to_string().contains("changed reference file frozen.json"));
    }

    #[test]
    fn strict_measurement_kind_and_units() {
        let mut row = json!({"normalizedMeasurement":{"kind":"Actual","reducedAccuracy":null}});
        for (key, scale) in NATIVE {
            row["normalizedMeasurement"][key] = json!(scale * 2.)
        }
        assert_eq!(normalized(&row, true).unwrap().1, "unknown_kind");
        row["normalizedMeasurement"]["kind"] = json!("Normalized");
        assert_eq!(
            normalized(&row, true).unwrap(),
            (json!(vec![2.; 11]), "complete")
        );
        row["normalizedMeasurement"]["total"] = Value::Null;
        assert_eq!(normalized(&row, true).unwrap().1, "missing_total");
        row["normalizedMeasurement"]["reducedAccuracy"] = json!(["SpinAxis"]);
        assert_eq!(normalized(&row, true).unwrap().1, "quality");
    }

    #[test]
    fn export_uses_only_normalized_values() {
        let mut row = json!({"normalized_measurement_kind":"Normalized","normalized_reduced_accuracy":"[]","carry_yd":999});
        for key in CSV {
            row[format!("normalized_{key}")] = json!("2.5")
        }
        assert_eq!(normalized(&row, false).unwrap().0[5], 2.5);
        row["normalized_carry_yd"] = json!("");
        assert_eq!(normalized(&row, false).unwrap().1, "incomplete");
        row["normalized_carry_yd"] = json!("NaN");
        assert!(normalized(&row, false).is_err());
    }

    #[test]
    #[ignore = "requires pinned private hybrid run and evidence"]
    fn reference_coverage() {
        let root = std::path::PathBuf::from(std::env::var_os("LEAD_EVIDENCE").unwrap());
        let study = load(
            &root.join("evidence-v1/shots.jsonl"),
            &root.join("evidence-v1/paths.txt"),
            &root.join("runs/dec29-04"),
            "6c00192854a26f871ecaed902903c8ac2486f60942af8d1d38a6a11495e3f850",
        )
        .unwrap();
        for (stage, transfer) in [("development", false), ("transfer", true)] {
            let rows: Vec<_> = study
                .rows
                .iter()
                .filter(|r| (study.plan[r["date"].as_str().unwrap()] < 0) == transfer)
                .collect();
            let expected = &study.files["split.json"][stage];
            assert_eq!(rows.len(), expected["attempts"]);
            let mut statuses = json!({});
            for r in rows {
                let k = r["reference_status"].as_str().unwrap();
                statuses[k] = json!(statuses[k].as_u64().unwrap_or(0) + 1);
            }
            assert_eq!(statuses, expected["normalized"]);
        }
    }
}
