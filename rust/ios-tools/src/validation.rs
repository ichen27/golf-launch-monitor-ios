//! One CSV row per attempted swing. Keep reads, paired references and passes
//! distinct, including absent shots and partial delivery references.
use super::*;
use serde::Serialize;
use std::collections::{BTreeMap as Map, BTreeSet as Set};

pub const VIEWS: [&str; 4] = ["behind", "trail", "lead", "close"];
pub const DELIVERY: [(&str, &str); 7] = [
    ("club_mph", "speed"),
    ("path_deg", "path"),
    ("attack_deg", "attack"),
    ("face_deg", "face"),
    ("loft_deg", "loft"),
    ("lateral_mm", "lateralMM"),
    ("height_mm", "heightMM"),
];
const SPIN: [&str; 2] = ["spin_rpm", "axis_deg"];
type Fields = Map<&'static str, f64>;

pub fn number(name: &str, x: f64) -> Result<f64> {
    if !x.is_finite()
        || matches!(name, "spin_rpm" | "club_mph") && x < 0.
        || name.ends_with("_deg") && x.abs() > 180.
    {
        return Err(format!("invalid {name}").into());
    }
    Ok(x)
}
fn numeric(name: &str, value: &Value) -> Result<f64> {
    let x = value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .ok_or_else(|| format!("missing {name}"))?;
    number(name, x)
}

fn same(a: &Value, b: &Value) -> bool {
    a.as_f64().zip(b.as_f64()).is_some_and(|(x, y)| x == y)
}
pub fn camera(view: &str) -> Result<&'static str> {
    let index = VIEWS
        .iter()
        .position(|&v| v == view)
        .ok_or("unknown view")?;
    Ok(["swing", "horizontal", "lead", "closeTrail"][index])
}

pub fn impact(shot: &Value, id: &str, view: &str, flight: bool) -> Result<(Value, &'static str)> {
    if id.is_empty() {
        return Ok((json!({}), "no_shot"));
    }
    if shot["id"] != id || shot["capture"]["demo"] != false {
        return Err("shot ID mismatch or demo recording".into());
    }
    let portrait = shot["portraitClipID"]
        .as_str()
        .is_some_and(|s| !s.is_empty());
    let default = if portrait { "swing" } else { "horizontal" };
    let saved = match shot.get("impactCamera") {
        Some(v) => v.as_str().ok_or("invalid camera")?,
        None => default,
    };
    if saved != camera(view)? || portrait && view != "behind" {
        return Err("camera does not match saved shot".into());
    }
    let mut comparison = shot["sharedImpact"].clone();
    if comparison.is_null() {
        return Ok((json!({}), "no_shared_impact"));
    }
    if comparison["view"] != view {
        return Err("camera does not match shared impact".into());
    }
    if !flight {
        return Ok((comparison, "saved"));
    }
    let projection = &shot["rangeFlight"];
    let launch = &projection["launch"];
    let selected = &comparison["selected"];
    if launch.is_null() || launch.as_object().is_some_and(|m| m.is_empty()) {
        if !selected.is_null() {
            return Err("shared selection without a flight".into());
        }
        comparison["candidate"] = Value::Null;
        return Ok((comparison, "no_flight"));
    }
    if !selected.is_null() {
        let proposal = &selected["prediction"];
        if !same(&proposal["rpm"], &launch["rpm"])
            || !same(&proposal["axis"], &launch["axis"])
            || projection["usedOpticalSpin"] != false
            || comparison["spin"]["source"] != "estimated"
            || ["mph", "elevation", "direction"]
                .iter()
                .any(|k| !same(&launch[k], &comparison["readings"][k]["value"]))
        {
            return Err("shared selection does not match flight".into());
        }
        comparison["candidate"] = proposal.clone();
        return Ok((comparison, "shared_flight"));
    }
    if !same(&comparison["spin"]["rpm"], &launch["rpm"])
        || !same(&comparison["spin"]["axisDegrees"], &launch["axis"])
    {
        return Err("original spin does not match flight".into());
    }
    let mut delivery = json!({});
    for (_, key) in DELIVERY {
        if let Some(item) = comparison["readings"].get(key) {
            if item["source"] != "projected" {
                delivery[key] = item["value"].clone();
            }
        }
    }
    comparison["candidate"] =
        json!({"rpm":launch["rpm"],"axis":launch["axis"],"delivery":delivery});
    Ok((comparison, "camera_flight"))
}

fn predictions(v: &Value, fallback: bool) -> Result<(Fields, Fields, String)> {
    let spin = &v["spin"];
    let source = spin["source"].as_str().unwrap_or("unavailable");
    let mut recorded = Fields::new();
    match source {
        "estimated" | "optical" => {
            recorded.insert("spin_rpm", numeric("spin_rpm", &spin["rpm"])?);
            recorded.insert("axis_deg", numeric("axis_deg", &spin["axisDegrees"])?);
        }
        "unavailable" => (),
        _ => return Err("unknown recorded spin source".into()),
    }
    let mut candidate = Fields::new();
    let c = &v["candidate"];
    if !c.is_null() {
        if !fallback && v["modelID"].as_str().is_none_or(|s| s.trim().is_empty()) {
            return Err("candidate missing modelID".into());
        }
        candidate.insert("spin_rpm", numeric("spin_rpm", &c["rpm"])?);
        candidate.insert("axis_deg", numeric("axis_deg", &c["axis"])?);
        let delivery = c["delivery"]
            .as_object()
            .ok_or("expected keyed delivery fields")?;
        for (name, key) in DELIVERY {
            if let Some(x) = delivery.get(key) {
                candidate.insert(name, numeric(name, x)?);
            }
        }
    }
    Ok((candidate, recorded, source.into()))
}

#[derive(Serialize)]
struct Evidence {
    weight: f64,
    error: f64,
}
#[derive(Serialize)]
struct Row {
    attempt_id: String,
    outcome: String,
    status: &'static str,
    source: String,
    spin_reference: bool,
    candidate_read: bool,
    recorded_read: bool,
    evidence: Map<&'static str, Evidence>,
    candidate: Fields,
    recorded: Fields,
}

fn residuals(model: Fields, truth: &Fields) -> Fields {
    model
        .into_iter()
        .filter_map(|(key, x)| {
            let d = x - truth.get(key)?;
            Some((
                key,
                if key == "axis_deg" {
                    (d + 180.).rem_euclid(360.) - 180.
                } else {
                    d
                },
            ))
        })
        .collect()
}

fn stats(iter: impl Iterator<Item = f64>) -> Value {
    let mut values = iter.collect::<Vec<_>>();
    let n = values.len();
    if n == 0 {
        return json!({"pairs":0,"bias":null,"mae":null,"p90_abs":null});
    }
    let bias = values.iter().sum::<f64>() / n as f64;
    for x in &mut values {
        *x = x.abs();
    }
    let mae = values.iter().sum::<f64>() / n as f64;
    values.sort_unstable_by(f64::total_cmp);
    let digit = 9 * (n - 1);
    let lo = digit / 10;
    let hi = (lo + 1).min(n - 1);
    let w = (digit % 10) as f64;
    let p90 = (values[lo] * (10. - w) + values[hi] * w) / 10.;
    json!({"pairs":n,"mae":mae,"bias":bias,"p90_abs":p90})
}

fn passes(f: &Fields) -> bool {
    f["spin_rpm"].abs() <= 300. && f["axis_deg"].abs() <= 5.
}
fn score(rows: &[&Row], candidate: bool) -> Value {
    let reads = rows
        .iter()
        .filter(|r| {
            if candidate {
                r.candidate_read
            } else {
                r.recorded_read
            }
        })
        .count();
    let residuals = rows
        .iter()
        .map(|r| if candidate { &r.candidate } else { &r.recorded })
        .collect::<Vec<_>>();
    let pairs = residuals
        .iter()
        .copied()
        .filter(|f| SPIN.iter().all(|key| f.contains_key(key)))
        .collect::<Vec<_>>();
    let passed = pairs.iter().filter(|f| passes(f)).count();
    let strict = pairs
        .iter()
        .filter(|f| f["spin_rpm"].abs() < 100. && f["axis_deg"].abs() < 1.)
        .count();
    let rate = |x: usize| (!rows.is_empty()).then(|| x as f64 / rows.len() as f64);
    let mut out = json!({"reads":reads,"no_reads":rows.len()-reads,"return_rate":rate(reads),"pairs":pairs.len(),
        "joint_passes":passed,"passes_per_strike":rate(passed),"strict_passes":strict});
    for key in SPIN {
        out[key] = stats(residuals.iter().filter_map(|f| f.get(key).copied()));
    }
    out
}
fn counts<'a>(keys: impl Iterator<Item = &'a str>) -> Map<&'a str, usize> {
    let mut counts = Map::new();
    for k in keys {
        *counts.entry(k).or_default() += 1;
    }
    counts
}
fn summarize(attempts: &[Row], fields: &[&str]) -> Value {
    let rows = attempts
        .iter()
        .filter(|a| a.outcome == "strike")
        .collect::<Vec<_>>();
    let whiffs = attempts
        .iter()
        .filter(|a| a.outcome == "whiff")
        .collect::<Vec<_>>();
    let common = rows
        .iter()
        .copied()
        .filter(|r| r.spin_reference && r.candidate_read && r.recorded_read)
        .collect::<Vec<_>>();
    let changed = |gain: bool| {
        common
            .iter()
            .filter(|r| passes(&r.candidate) == gain && passes(&r.recorded) != gain)
            .count()
    };
    let contact = rows
        .iter()
        .filter_map(|r| {
            r.candidate
                .get("lateral_mm")
                .zip(r.candidate.get("height_mm"))
        })
        .collect::<Vec<_>>();
    let mut groups = json!({});
    let mut delivery = json!({});
    for &key in fields {
        delivery[key] = stats(rows.iter().filter_map(|r| r.candidate.get(key).copied()));
        groups[key] = json!({});
        for (name, high) in [("below0.75", false), ("atLeast0.75", true)] {
            let eligible = rows
                .iter()
                .filter_map(|r| {
                    let e = r.evidence.get(key)?;
                    ((e.weight >= 0.75) == high).then_some((e.error, r.candidate.get(key).copied()))
                })
                .collect::<Vec<_>>();
            if !eligible.is_empty() {
                groups[key][name] = json!({
                    "observed":stats(eligible.iter().map(|x|x.0)),
                    "paired_observed":stats(eligible.iter().filter_map(|x|x.1.map(|_|x.0))),
                    "paired_candidate":stats(eligible.iter().filter_map(|x|x.1))
                });
            }
        }
    }
    json!({
        "attempts":attempts.len(),"status":counts(attempts.iter().map(|r|r.status)),
        "strikes":rows.len(),"spin_references":rows.iter().filter(|r|r.spin_reference).count(),
        "recorded_sources":counts(rows.iter().map(|r|r.source.as_str())),
        "whiffs":{"count":whiffs.len(),"candidate_reads":whiffs.iter().filter(|r|r.candidate_read).count(),
            "recorded_reads":whiffs.iter().filter(|r|r.recorded_read).count()},
        "candidate":score(&rows,true),"recorded":score(&rows,false),
        "common":{"candidate":score(&common,true),"recorded":score(&common,false),"gained":changed(true),"lost":changed(false)},
        "contact":{"pairs":contact.len(),"passes_5mm":contact.iter().filter(|(x,y)|x.abs()<=5.&&y.abs()<=5.).count()},
        "delivery":delivery,"confidence_by_field":groups
    })
}

fn unique(saved: &mut Option<String>, value: &Value, label: &str) -> Result<()> {
    if value.is_null() || value == "" {
        return Ok(());
    }
    let id = value
        .as_str()
        .ok_or("expected a textual model identifier")?;
    if saved.as_ref().is_some_and(|s| s != id) {
        return Err(format!("mixed {label}").into());
    }
    *saved = Some(id.into());
    Ok(())
}

pub fn evaluate(root: &Path, roster: &Path, details: bool, flight: bool) -> Result<Value> {
    let mut csv = csv::ReaderBuilder::new().from_path(roster)?;
    let header = csv.headers()?.clone();
    let names = header.iter().collect::<Set<_>>();
    let required = ["attempt_id", "view", "shot_id", "spin_rpm", "axis_deg"];
    let fields = DELIVERY
        .into_iter()
        .map(|x| x.0)
        .filter(|k| names.contains(k))
        .collect::<Vec<_>>();
    if names.len() != header.len()
        || !required.iter().all(|k| names.contains(k))
        || names.len() != required.len() + fields.len() + usize::from(names.contains("outcome"))
    {
        return Err("check CSV headers against docs/SHARED-VALIDATION.md".into());
    }
    let mut models = None;
    let mut calibration = None;
    let mut attempts = Set::new();
    let mut shots = Set::new();
    let mut views = Map::<String, Vec<Row>>::new();
    for result in csv.records() {
        let row = result?;
        let line = row.position().map_or(0, |p| p.line());
        let mut parse = || -> Result<()> {
            let fields_by_name = header
                .iter()
                .zip(row.iter().map(str::trim))
                .collect::<Map<_, _>>();
            let view = fields_by_name["view"];
            camera(view)?;
            let attempt = fields_by_name["attempt_id"];
            let id = data::uuid(fields_by_name["shot_id"], false)?;
            if attempt.is_empty() || !attempts.insert((view.to_owned(), attempt.to_owned())) {
                return Err("missing or duplicate attempt ID".into());
            }
            if !id.is_empty() && !shots.insert(id.clone()) {
                return Err("duplicate shot ID".into());
            }
            let outcome = fields_by_name.get("outcome").copied().unwrap_or("strike");
            let mut truth = Fields::new();
            for key in SPIN.into_iter().chain(fields.iter().copied()) {
                if !fields_by_name[key].is_empty() {
                    truth.insert(key, number(key, fields_by_name[key].parse()?)?);
                }
            }
            if !matches!(outcome, "strike" | "whiff") || outcome == "whiff" && !truth.is_empty() {
                return Err("expected strike or whiff with blank references".into());
            }
            let shot = if id.is_empty() {
                Value::Null
            } else {
                data::load(&root.join(&id).join("shot.json"))?
            };
            let (record, status) = impact(&shot, &id, view, flight)?;
            if flight {
                unique(
                    &mut calibration,
                    &record["selected"]["calibrationID"],
                    "flight calibrations",
                )?;
            }
            unique(&mut models, &record["modelID"], "modelID values")?;
            let (candidate, recorded, source) = predictions(&record, status == "camera_flight")?;
            let mut evidence = Map::new();
            for (name, key) in DELIVERY {
                let Some(label) = truth.get(name) else {
                    continue;
                };
                let item = &record["readings"][key];
                if !matches!(item["source"].as_str(), Some("tracked" | "estimated"))
                    || item["confidence"].is_null()
                {
                    continue;
                }
                let weight = item["confidence"]
                    .as_f64()
                    .filter(|x| (0.0..=1.0).contains(x))
                    .ok_or("invalid confidence weight")?;
                evidence.insert(
                    name,
                    Evidence {
                        weight,
                        error: numeric(name, &item["value"])? - label,
                    },
                );
            }
            views.entry(view.into()).or_default().push(Row {
                attempt_id: attempt.into(),
                outcome: outcome.into(),
                status,
                source,
                spin_reference: SPIN.iter().all(|k| truth.contains_key(k)),
                candidate_read: !candidate.is_empty(),
                recorded_read: !recorded.is_empty(),
                evidence,
                candidate: residuals(candidate, &truth),
                recorded: residuals(recorded, &truth),
            });
            Ok(())
        };
        parse().map_err(|e| format!("CSV line {line}: {e}"))?;
    }
    if views.is_empty() {
        return Err("empty attempt roster".into());
    }
    let mut report = json!({"model_id":models,"views":{}});
    for (view, rows) in views {
        let mut summary = summarize(&rows, &fields);
        if details {
            summary["residuals"] = serde_json::to_value(&rows)?;
        }
        report["views"][view] = summary;
    }
    if flight {
        report["comparison"] = json!("saved_flight");
        report["calibration_id"] = json!(calibration);
    }
    Ok(report)
}
