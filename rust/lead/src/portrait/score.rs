//! Compare native portrait replay against either an earlier native run or
//! the frozen video baseline, preserving all misses and per-field coverage.
use super::*;
use crate::{
    flight_calibration::chronology::predict,
    impact::contact::random::Rng,
    spin_evidence::dual::{
        study::{errors, keyed, passes, percentile},
        Answers, Targets, METRICS,
    },
};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::BufRead,
};

type Estimates = BTreeMap<String, Option<Targets>>;

fn native(path: &Path, expected: &Answers, profile: &Value) -> Result<(Estimates, Answers)> {
    let mut rows = Answers::new();
    for line in BufReader::new(fs::File::open(path).map_err(err)?).lines() {
        let row: Value = serde_json::from_str(&line.map_err(err)?).map_err(err)?;
        let id = row["id"].as_str().ok_or("missing window id")?.to_owned();
        if !expected.contains_key(&id) || rows.insert(id, row).is_some() {
            return Err("unknown or duplicate window".into());
        }
    }
    if rows.len() != expected.len() {
        return Err("include every whiff and no-read".into());
    }
    let mut readings = Estimates::new();
    let mut shots = vec![];
    for (id, row) in &rows {
        let v = row.get("values").ok_or("missing reading")?;
        let estimate = if v.is_null() {
            None
        } else {
            let x: [f64; 12] = serde_json::from_value(v.clone()).map_err(err)?;
            shots.push([x[0], x[1], x[2], x[10], x[11]]);
            let mut pred = [f64::NAN; 14];
            pred[..12].copy_from_slice(&x);
            Some(pred)
        };
        readings.insert(id.clone(), estimate);
    }
    for (r, landing) in readings
        .values_mut()
        .flatten()
        .zip(predict(&shots, profile)?)
    {
        r[12..].copy_from_slice(&landing);
    }
    Ok((readings, rows))
}

fn prior(path: &Path, truth: &Answers) -> Result<Estimates> {
    let rows: Answers = serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)?;
    if !rows.keys().eq(truth.keys()) {
        return Err("unpaired inputs".into());
    }
    rows.into_iter()
        .map(|(k, v)| {
            let pred = if v.is_null() {
                None
            } else {
                let x = v["values"]
                    .as_array()
                    .filter(|v| v.len() >= 12)
                    .ok_or("missing baseline metrics")?;
                let cal = v["calibrated"]
                    .as_array()
                    .filter(|v| v.len() == 2)
                    .ok_or("missing calibration")?;
                let mut row = [f64::NAN; 14];
                for (r, s) in row.iter_mut().zip(x[..12].iter().chain(cal)) {
                    if !s.is_null() {
                        *r = s.as_f64().ok_or("invalid baseline value")?;
                    }
                }
                Some(row)
            };
            Ok((k, pred))
        })
        .collect()
}

fn panel(pred: &Estimates, truth: &Answers) -> Result<(Value, BTreeSet<String>)> {
    let mut good = BTreeSet::new();
    let (mut n, mut reads, mut landings, mut false_launch) = (0_usize, 0_usize, 0, 0);
    let mut data: [Vec<f64>; 14] = std::array::from_fn(|_| Vec::new());
    for (key, label) in truth {
        let value = pred.get(key).ok_or("missing prediction")?;
        if label["miss"].as_bool().ok_or("missing miss flag")? {
            false_launch += usize::from(value.is_some());
            continue;
        }
        n += 1;
        let Some(x) = value else { continue };
        reads += 1;
        landings += usize::from(x[13].is_finite());
        let y: Targets = serde_json::from_value(label["values"].clone()).map_err(err)?;
        let e = errors(x, &y);
        if passes(&e) {
            good.insert(key.clone());
        }
        for (c, v) in data.iter_mut().zip(e) {
            if v.is_finite() {
                c.push(v);
            }
        }
    }
    let mut means = json!({});
    let mut tail = json!({});
    for (k, c) in METRICS.into_iter().zip(data) {
        if !c.is_empty() {
            means[k] = json!(c.iter().sum::<f64>() / c.len() as f64);
            tail[k] = json!(percentile(c, 0.9)?);
        }
    }
    Ok((
        json!({"attempts":n,"reads":reads,"passed":good.len(),"noReads":n-reads,"whiffs":truth.len()-n,"falseLaunches":false_launch,"landings":landings,"mae":means,"p90":tail}),
        good,
    ))
}

pub fn score(
    dataset: &Path,
    readings: &Path,
    baseline: &Path,
    flight: &Path,
    native_baseline: bool,
) -> Result<Value> {
    let truth = keyed(&dataset.join("answers/test"))?;
    let meta = keyed(&dataset.join("inputs/test"))?;
    if truth.is_empty() || !truth.keys().eq(meta.keys()) {
        return Err("unpaired inputs".into());
    }
    let profile: Value = serde_json::from_slice(&fs::read(flight).map_err(err)?).map_err(err)?;
    let (pred, rows) = native(readings, &truth, &profile)?;
    let control = if native_baseline {
        native(baseline, &truth, &profile)?.0
    } else {
        prior(baseline, &truth)?
    };
    let (previous, old) = panel(&control, &truth)?;
    let (current, new) = panel(&pred, &truth)?;
    let diff: Vec<_> = truth
        .iter()
        .filter(|(_, v)| v["miss"] == false)
        .map(|(k, _)| i64::from(new.contains(k)) - i64::from(old.contains(k)))
        .collect();
    if diff.is_empty() {
        return Err("expected at least one strike".into());
    }
    let mut rng = Rng::new(193);
    let draws = (0..5000)
        .map(|_| {
            (0..diff.len())
                .map(|_| diff[rng.index(diff.len())])
                .sum::<i64>() as f64
                / diff.len() as f64
        })
        .collect::<Vec<_>>();
    let mut latency = Vec::new();
    let mut setup = 0;
    for r in rows.values() {
        setup += usize::from(r["setupAccepted"].as_bool().ok_or("missing setup flag")?);
        latency.push(r["seconds"].as_f64().ok_or("missing duration")? * 1000.);
    }
    let mut result = json!({"previous":previous,"current":current,"gains":new.difference(&old).count(),"losses":old.difference(&new).count(),
        "interval":[percentile(draws.clone(),0.025)?,percentile(draws,0.975)?],
        "setup":setup,"latencyMs":[percentile(latency.clone(),0.5)?,percentile(latency,0.95)?]});
    for (key, labels) in [("club", &meta), ("indoor", &truth), ("shape", &truth)] {
        let mut groups: BTreeMap<String, Answers> = BTreeMap::new();
        for (k, label) in labels {
            let group = match &label[key] {
                Value::String(s) => s.clone(),
                Value::Bool(b) => if *b { "True" } else { "False" }.into(),
                _ => return Err("missing group".into()),
            };
            groups
                .entry(group)
                .or_default()
                .insert(k.clone(), truth[k].clone());
        }
        for (group, part) in groups {
            result[key][group] = panel(&pred, &part)?.0;
        }
    }
    Ok(result)
}

pub fn run(args: &[String]) -> Result<()> {
    let [dataset, out, readings, baseline, flight, flags @ ..] = args else {
        return Err(
            "portrait-score DATASET OUTPUT NATIVE BASELINE PROFILE [--native-baseline]".into(),
        );
    };
    if !(flags.is_empty() || flags == ["--native-baseline"]) {
        return Err("invalid score flag".into());
    }
    let mut report = score(
        dataset.as_ref(),
        readings.as_ref(),
        baseline.as_ref(),
        flight.as_ref(),
        !flags.is_empty(),
    )?;
    serde_json::to_writer(fs::File::create_new(out).map_err(err)?, &report).map_err(err)?;
    for key in ["club", "indoor", "shape"] {
        report.as_object_mut().unwrap().remove(key);
    }
    println!("{report}");
    Ok(())
}

#[test]
fn complete_ledger_and_axis_wrap() -> Result<()> {
    let mut x = [0.; 14];
    x[11..].copy_from_slice(&[-179., 12., 3.]);
    let mut y = x;
    y[11..].copy_from_slice(&[179., 10., 1.]);
    let pred = Estimates::from([
        ("ok".into(), Some(x)),
        ("skipped".into(), None),
        ("miss".into(), Some(x)),
    ]);
    let truth = Answers::from([
        ("ok".into(), json!({"miss":false,"values":y})),
        ("skipped".into(), json!({"miss":false})),
        ("miss".into(), json!({"miss":true})),
    ]);
    let (report, passed) = panel(&pred, &truth)?;
    assert_eq!(passed, BTreeSet::from(["ok".into()]));
    assert_eq!(report["attempts"], 2);
    assert_eq!(report["noReads"], 1);
    assert_eq!(report["falseLaunches"], 1);
    for col in ["axis", "carry", "offline"] {
        assert_eq!(report["mae"][col], 2.);
    }
    let tmp = tempfile::tempdir().map_err(err)?;
    let file = tmp.path().join("rows.jsonl");
    for count in 1..=2 {
        fs::write(&file, "{\"id\":\"ok\",\"values\":null}\n".repeat(count)).map_err(err)?;
        assert!(native(&file, &truth, &json!({})).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "requires frozen v2 portrait replay"]
fn archived_replay_and_all_subgroups() -> Result<()> {
    let dir = archive_root()?.join("../../models/dimple-portrait-v2");
    let result = score(
        &dir.join("fresh"),
        &dir.join("native-test.jsonl"),
        &dir.join("baseline/portrait/test-predictions.json"),
        &dir.join("app/Flight.json"),
        false,
    )?;
    let expected: Value =
        serde_json::from_slice(&fs::read(dir.join("final-test.json")).map_err(err)?)
            .map_err(err)?;
    fn equivalent(a: &Value, b: &Value, path: &str) {
        match b {
            Value::Object(obj) => {
                assert_eq!(a.as_object().unwrap().len(), obj.len(), "{path}");
                for (k, v) in obj {
                    equivalent(&a[k], v, &format!("{path}/{k}"));
                }
            }
            Value::Array(items) => {
                assert_eq!(a.as_array().unwrap().len(), items.len());
                for (i, v) in items.iter().enumerate() {
                    equivalent(&a[i], v, path);
                }
            }
            Value::Number(_) => assert!(
                (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-8,
                "{path}: {a} vs {b}"
            ),
            _ => assert_eq!(a, b, "{path}"),
        }
    }
    equivalent(&result, &expected, "");
    Ok(())
}
