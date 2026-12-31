//! Blind paired-camera replay and the later, separate TrackMan crosswalk.
//! Neither detector inference nor ledger processing receives any reference data.
use super::{
    clip, digest, station, take, Detections, Model, Path, Result, Value, FORMATS, METRICS,
};
use crate::spin_evidence::delivery::wrap;
use jiff::civil::Date;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};

pub const FIELDS: [&str; 14] = [
    "ball_speed_mph",
    "launch_angle_deg",
    "launch_direction_deg",
    "club_speed_mph",
    "dynamic_loft_deg",
    "club_path_deg",
    "face_angle_deg",
    "attack_angle_deg",
    "impact_offset_mm",
    "impact_height_mm",
    "spin_rate_rpm",
    "spin_axis_deg",
    "carry_yd",
    "carry_side_yd",
];
type Row = BTreeMap<&'static str, f64>;
type Records = BTreeMap<String, Option<Row>>;

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub fn read(path: &Path) -> Result<Value> {
    crate::impact::evidence::parse(&fs::read(path).map_err(error)?)
}

fn string<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("missing {k}"))
}

fn simultaneous(plan: &Value) -> Result<bool> {
    plan.get("simultaneous")
        .map_or(Some(false), Value::as_bool)
        .ok_or_else(|| "simultaneous must be a boolean".into())
}

pub fn infer(
    root: &Path,
    ledger: &Path,
    mut detect: impl FnMut(&str, &[u8]) -> Result<Detections>,
) -> Result<Value> {
    let mut frozen = json!({});
    for mode in FORMATS {
        let dir = root.join(mode).join("models");
        Model::load(&dir, mode)?;
        frozen[mode] = json!(digest(&dir.join("frozen.json"))?);
    }
    infer_with(ledger, frozen, |folder, cal, impact| {
        let (meta, frames) = clip::read_take(folder, &read(cal)?, impact)?;
        let candidates = detect(string(&meta, "mode")?, &frames)?;
        take(root, &meta, &frames, &candidates)
    })
}

fn infer_with(
    ledger: &Path,
    frozen: Value,
    mut run: impl FnMut(&Path, &Path, f64) -> Result<Value>,
) -> Result<Value> {
    let plan = read(ledger)?;
    let root = ledger.parent().ok_or("missing ledger directory")?;
    let session = string(&plan, "session")?;
    let cutoff = string(&plan, "lastDevelopmentDay")?
        .parse::<Date>()
        .map_err(error)?;
    let synced = simultaneous(&plan)?;
    let attempts = plan["attempts"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("schedule every attempt")?;
    let mut rows = BTreeMap::new();
    let mut used = BTreeSet::new();
    for item in attempts {
        let key = string(item, "id")?;
        let mode = string(item, "mode")?;
        station(mode)?;
        if rows.contains_key(key) {
            return Err("repeated attempt ID".into());
        }
        let row = rows
            .entry(key)
            .or_insert_with(|| json!({"mode":mode,"status":"noClip"}));
        let Some(raw) = item["folder"].as_str().filter(|v| !v.is_empty()) else {
            continue;
        };
        let path = root.join(raw);
        let folder = path.canonicalize().unwrap_or(path);
        if !used.insert(folder.clone()) {
            return Err("each capture can be used only once".into());
        }
        if !folder.join("swing.mov").is_file() {
            continue;
        }
        if item["impact"].is_null() {
            row["status"] = json!("noImpact");
            continue;
        }
        let result = (|| {
            let calibration = root.join(string(item, "calibration")?);
            let impact = item["impact"].as_f64().ok_or("invalid impact time")?;
            let mut result = run(&folder, &calibration, impact)?;
            if result["mode"] != mode {
                return Err("station mismatch".into());
            }
            result["status"] = json!(if result["prediction"].is_null() {
                "abstained"
            } else {
                "read"
            });
            Ok::<Value, String>(result)
        })();
        *row = result.unwrap_or_else(|e| json!({"mode":mode,"status":"invalid","reason":e}));
    }
    Ok(
        json!({"session":session,"simultaneous":synced,"lastDevelopmentDay":cutoff.to_string(),"frozen":frozen,"attempts":rows}),
    )
}

fn references(export: &Path, session: &str, cutoff: Date) -> Result<Records> {
    let mut reader = csv::Reader::from_path(export).map_err(error)?;
    let header = reader.headers().map_err(error)?.clone();
    let mut index = BTreeMap::new();
    for k in [
        "session_id",
        "measurement_id",
        "activity",
        "activity_date_et",
        "reduced_accuracy",
        "player_dexterity",
    ]
    .into_iter()
    .chain(FIELDS)
    {
        let mut matches = header.iter().enumerate().filter(|(_, v)| *v == k);
        let i = matches
            .next()
            .ok_or_else(|| format!("missing primary TrackMan column {k}"))?
            .0;
        if matches.next().is_some() {
            return Err(format!("duplicate primary TrackMan column {k}"));
        }
        index.insert(k, i);
    }
    let mut records = BTreeMap::new();
    for r in reader.records() {
        let row = r.map_err(error)?;
        let field = |key: &str| &row[index[key]];
        if field("session_id") != session || field("activity") != "Virtual range" {
            continue;
        }
        let id = field("measurement_id").trim();
        if id.is_empty() || records.contains_key(id) {
            return Err("blank or repeated measurement ID".into());
        }
        if field("activity_date_et").parse::<Date>().map_err(error)? <= cutoff {
            return Err("field session must follow all development dates".into());
        }
        let mut reference = None;
        if matches!(field("reduced_accuracy"), "" | "[]") && field("player_dexterity") == "Right" {
            let mut values = BTreeMap::new();
            for (name, key) in METRICS.into_iter().zip(FIELDS) {
                if field(key).is_empty() {
                    continue;
                }
                let x = field(key).parse::<f64>().map_err(error)?;
                if !x.is_finite() {
                    return Err("non-finite TrackMan reference".into());
                }
                values.insert(name, x);
            }
            reference = Some(values);
        }
        records.insert(id.to_string(), reference);
    }
    if records.is_empty() {
        return Err("no matching virtual-range session".into());
    }
    Ok(records)
}

fn summarize(rows: &[(&Value, Option<&str>)], records: &Records) -> Result<Value> {
    let mut statuses = BTreeMap::new();
    let mut coverage = BTreeMap::new();
    let mut errors: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let (mut eligible, mut passed, mut unlinked, mut excluded) = (0, 0, 0, 0);
    for &(row, id) in rows {
        let status = string(row, "status")?;
        *statuses.entry(status).or_insert(0usize) += 1;
        let Some(id) = id else {
            unlinked += 1;
            continue;
        };
        let Some(reference) = &records[id] else {
            excluded += 1;
            continue;
        };
        for &name in reference.keys() {
            *coverage.entry(name).or_insert(0usize) += 1;
        }
        let launch = METRICS[..3].iter().all(|k| reference.contains_key(k));
        eligible += usize::from(launch);
        if status != "read" {
            continue;
        }
        let mut good = launch;
        for (&key, &value) in reference {
            let delta = row["prediction"][key]
                .as_f64()
                .ok_or("incomplete prediction")?
                - value;
            let err = if key == "axis" { wrap(delta) } else { delta }.abs();
            match key {
                "speed" => good &= err <= 3.,
                "loft" | "direction" => good &= err <= 1.5,
                _ => (),
            }
            errors.entry(key.into()).or_default().push(err);
        }
        passed += usize::from(good);
        let calibrated: [f64; 2] =
            serde_json::from_value(row["calibratedLanding"].clone()).map_err(error)?;
        for (key, guess) in ["carry", "offline"].into_iter().zip(calibrated) {
            if let Some(&value) = reference.get(key) {
                errors
                    .entry(format!("calibrated_{key}"))
                    .or_default()
                    .push((guess - value).abs());
            }
        }
    }
    let mut stats = json!({});
    for (key, values) in errors {
        let n = values.len();
        let mae = values.iter().sum::<f64>() / n as f64;
        stats[key] = json!({"n":n,"mae":mae,"p90":super::study::percentile(values,0.9)?});
    }
    Ok(
        json!({"attempts":rows.len(),"statuses":statuses,"noReads":rows.len()-statuses.get("read").copied().unwrap_or(0),
        "unlinked":unlinked,"flaggedOrUnsupported":excluded,"launchEligible":eligible,"launchPassed":passed,"referenceCounts":coverage,"errors":stats}),
    )
}

pub fn score(predictions: &Value, links: &Value, export: &Path) -> Result<Value> {
    let rows = predictions["attempts"]
        .as_object()
        .filter(|v| !v.is_empty())
        .ok_or("missing scheduled attempts")?;
    let links = links.as_object().ok_or("missing measurement links")?;
    if !rows.keys().eq(links.keys()) {
        return Err("link every scheduled attempt including no-reads".into());
    }
    let session = string(predictions, "session")?;
    let cutoff = string(predictions, "lastDevelopmentDay")?
        .parse::<Date>()
        .map_err(error)?;
    let records = references(export, session, cutoff)?;
    let synced = simultaneous(predictions)?;
    let mut all = BTreeSet::new();
    let mut per_view = BTreeSet::new();
    let mut by_view: BTreeMap<&str, Vec<_>> = BTreeMap::new();
    for (key, row) in rows {
        let mode = string(row, "mode")?;
        station(mode)?;
        let id = if links[key].is_null() {
            None
        } else {
            let id = links[key]
                .as_str()
                .ok_or("expected measurement ID or null")?;
            if !all.insert(id) && !synced {
                return Err("shared measurement requires simultaneous cameras".into());
            }
            if !per_view.insert((mode, id)) {
                return Err("repeated measurement within one station".into());
            }
            Some(id)
        };
        by_view.entry(mode).or_default().push((row, id));
    }
    if !all.into_iter().eq(records.keys().map(String::as_str)) {
        return Err("account for every virtual-range measurement in this session".into());
    }
    let mut stations = json!({});
    for mode in FORMATS {
        stations[mode] = summarize(by_view.entry(mode).or_default(), &records)?;
    }
    Ok(
        json!({"session":session,"frozen":predictions["frozen"],"measurements":records.len(),"stations":stations}),
    )
}

#[cfg(test)]
mod tests;
