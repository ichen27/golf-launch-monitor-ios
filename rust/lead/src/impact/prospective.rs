//! Evaluate a frozen Lead fit on new recording dates before any refit. All
//! three launch models use the same complete shots. A landing is scored only
//! when its normalized launch matches the raw launch on that attempt.

use super::{
    air, clubhead, evidence, response,
    response_study::{coverage, report, Attempt, Plan, Reading, Stage, HEADS},
    run::save,
    study::{join, verified},
    Kernel,
};
use jiff::civil::Date;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SCHEMA: &str = "dimple-lead-fit-v1";
const NAMES: [&str; 3] = ["contact_gear", "speed", "response"];

fn day(value: &Value) -> Result<Date> {
    let text = value.as_str().ok_or("missing recording date")?;
    let date: Date = text.parse()?;
    if date.to_string() != text {
        return Err("expected YYYY-MM-DD recording date".into());
    }
    Ok(date)
}

fn restore(folder: &Path) -> Result<(Value, Value)> {
    let receipt: Value = serde_json::from_slice(&fs::read(folder.join("receipt.json"))?)?;
    let bytes = fs::read(folder.join("fit.json"))?;
    verified(&bytes, &receipt["fit_sha256"], "fit.json")?;
    let state: Value = serde_json::from_slice(&bytes)?;
    if receipt["schema"] != SCHEMA
        || state["schema"] != SCHEMA
        || state["generation_only"] != true
        || state["through"] != receipt["through"]
        || state["choices"] != receipt["choices"]
        || state["flight"]["through"] != state["through"]
    {
        return Err("inconsistent frozen generation model or receipt".into());
    }
    let through = day(&state["through"])?;
    for (model, name) in [
        (&state["control"], NAMES[0]),
        (&state["flight"]["air"], "rbf_ridge"),
    ] {
        if model["variant"] != name || model["state"]["name"] != name {
            return Err("unexpected frozen control".into());
        }
        for date in model["dates"]
            .as_array()
            .filter(|dates| !dates.is_empty())
            .ok_or("missing fitted dates")?
        {
            if day(date)? > through {
                return Err("control includes dates after the training cutoff".into());
            }
        }
    }
    Ok((state, receipt["fit_sha256"].clone()))
}

fn score(state: &Value, rows: &[Value]) -> Result<Value> {
    let through = day(&state["through"])?;
    let mut plan = Plan::new();
    for row in rows {
        let date = day(&row["date"])?;
        if date <= through {
            return Err("only supply new dates after the frozen training cutoff".into());
        }
        plan.insert(date.to_string(), -1);
    }
    if plan.is_empty() {
        return Err("expected observations from new dates".into());
    }
    let data = rows
        .iter()
        .map(|r| Attempt::parse_transfer(r, &plan))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let control = Kernel::deserialize(&state["control"]["state"])?;
    let law = air::Model::deserialize(&state["flight"]["air"]["state"])?;
    let mut result = json!({
        "heads":{}, "coverage":coverage(&data.iter().collect::<Vec<_>>()),
        "choices":state["choices"], "through":state["through"],
        "dates":plan.keys().collect::<Vec<_>>(),
    });
    for key in HEADS {
        let branch = &state["heads"][key];
        let chosen = response::Model::deserialize(branch)?;
        let speed = clubhead::Model::deserialize(&branch["base"])?;
        if speed.key != key || speed.variant != "speed" || state["choices"][key] != chosen.variant {
            return Err(format!("mismatched frozen head or choice for {key}").into());
        }
        let club = clubhead::target(key, "speed")?;
        let attempts: Vec<_> = data.iter().filter(|r| r.raw["club"] == club).collect();
        let head = &mut result["heads"][key];
        *head = json!({"club":club,"attempts":attempts.len(),"coverage":coverage(&attempts)});
        let group: Vec<_> = attempts
            .into_iter()
            .filter(|r| r.impact.is_some())
            .collect();
        if group.is_empty() {
            continue;
        }
        let inputs: Vec<_> = group.iter().map(|r| r.inputs()).collect();
        let speeds = clubhead::predict(&speed, &inputs)?;
        let responses = response::predict(&chosen, &inputs)?;
        let mut impacts = vec![];
        let mut flights = vec![];
        for ((r, input), (speed, response)) in group
            .iter()
            .zip(&inputs)
            .zip(speeds.into_iter().zip(responses))
        {
            let baseline = match clubhead::read(input) {
                Some(row) => row.control(&control)?,
                None => None,
            };
            let predictions = [baseline, speed, response];
            let (raw, date) = (r.raw, r.date);
            impacts.push(Reading {
                raw,
                date,
                target: r.impact.ok_or("missing impact label")?,
                predictions,
            });
            if let Some(target) = r.paired_flight() {
                flights.push(Reading {
                    raw,
                    date,
                    target,
                    predictions,
                });
            }
        }
        head["impact"] = report(Stage::Impact, &impacts, NAMES);
        head["same_launch"] = json!(flights.len());
        if !flights.is_empty() {
            let batch: Vec<_> = flights.iter().flat_map(|r| r.predictions).collect();
            let output = air::predict(&law, &batch)?;
            if output.len() != batch.len() {
                return Err("misaligned flight predictions".into());
            }
            for (r, y) in flights.iter_mut().zip(output.as_chunks::<3>().0) {
                r.predictions = *y;
            }
            head["air"] = report(Stage::Air, &flights, NAMES);
        }
    }
    Ok(result)
}

/// Score an independently verified evidence inventory. Writes one new report
/// and leaves the supplied model and all prior evidence untouched.
pub fn run(fit_dir: &Path, evidence_dir: &Path, out: &Path) -> Result<()> {
    if out.exists() {
        return Err("choose a new prospective score file".into());
    }
    let (state, fit_sha256) = restore(fit_dir)?;
    let summary = evidence::verify(evidence_dir)?;
    let hashes = summary["sources_sha256"]
        .as_array()
        .ok_or("missing source hashes")?;
    let mut seen = BTreeSet::new();
    for hash in hashes {
        if !seen.insert(hash.as_str().ok_or("invalid source digest")?) {
            return Err("repeated source content".into());
        }
    }
    let text = fs::read_to_string(evidence_dir.join("shots.jsonl"))?;
    verified(text.as_bytes(), &summary["shots_sha256"], "shots.jsonl")?;
    let mut rows = text
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<serde_json::Result<Vec<_>>>()?;
    join(
        &mut rows,
        &evidence_dir.join("paths.txt"),
        &summary["sources_sha256"],
    )?;
    let mut result = score(&state, &rows)?;
    result["sources_sha256"] = summary["sources_sha256"].clone();
    result["shots_sha256"] = summary["shots_sha256"].clone();
    result["fit_sha256"] = fit_sha256;
    save(out, &serde_json::to_vec_pretty(&result)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::impact::{clubhead::tests::sample, study::digest};

    fn model() -> Value {
        let center = [0.; 12];
        let control = json!({"name":"contact_gear","heads":[
            {"centers":[center],"coef":[[0.,0.,0.]]},
            {"centers":[center],"coef":[[0.,0.]]}
        ]});
        let mut state = json!({
            "schema":SCHEMA,"generation_only":true,"through":"2026-01-02",
            "control":{"variant":NAMES[0],"state":control,"dates":["2026-01-01","2026-01-02"]},
            "flight":{"through":"2026-01-02","air":{"variant":"rbf_ridge","dates":["2026-01-01","2026-01-02"],
                "state":{"name":"rbf_ridge","profile":[0.21,0.18,0.10,1.6,3.,0.,0.],"weights":vec![[0.,0.];90]}}},
            "choices":{},"heads":{}
        });
        for key in HEADS {
            state["choices"][key] = json!("combined");
            state["heads"][key] = json!({
                "variant":"combined","parameters":[0.75,0.75,1.,1.,0.,0.8,0.,0.,0.,0.,0.,0.,0.,0.],
                "base":{"key":key,"variant":"speed","fractions":[1.,1.],"control":control,"residual":control}
            });
        }
        state
    }

    fn attempt(date: &str, club: &str) -> Value {
        let mut r = sample(club, [81., -4., 0., 0., 25., 0., 0.]);
        r["date"] = json!(date);
        r["impact_full_candidate"] = json!(true);
        r["launch"] = json!({"speed_mph":120.,"elevation_deg":14.,"direction_deg":1.,"spin_rpm":3200.,"axis_deg":2.});
        r["normalized"] = json!([120., 14., 1., 3200., 2., 200., 4., 75., 5., 36., 215.]);
        r
    }

    #[test]
    fn held_out_dates_and_paired_denominators() {
        let state = model();
        let mut rows = vec![
            attempt("2026-01-04", "Driver"),
            attempt("2026-01-03", "7Iron"),
        ];
        let scored = score(&state, &rows).unwrap();
        assert_eq!(scored["coverage"]["attempts"], 2);
        assert_eq!(scored["dates"], json!(["2026-01-03", "2026-01-04"]));
        for key in HEADS {
            let head = &scored["heads"][key];
            for model in NAMES {
                assert_eq!(head["impact"][model]["overall"]["reads"], 1);
                assert_eq!(head["air"][model]["overall"]["reads"], 1);
            }
        }
        rows.push(rows[0].clone());
        rows[2]["hand"] = json!("Left");
        rows[1]["normalized"][0] = json!(119.);
        let scored = score(&state, &rows).unwrap();
        let iron = &scored["heads"]["pro241"];
        assert!(iron.get("air").is_none());
        assert_eq!(iron["same_launch"], 0);
        for key in ["tsi3", "stealth_plus"] {
            let head = &scored["heads"][key];
            assert_eq!(head["same_launch"], 2);
            assert_eq!(head["impact"]["response"]["overall"]["no_reads"], 1);
            assert_eq!(head["air"]["speed"]["landing_delta"]["n"], 1);
        }
        rows[1]["impact_full_candidate"] = json!(false);
        let scored = score(&state, &rows).unwrap();
        assert_eq!(scored["heads"]["pro241"]["attempts"], 1);
        assert!(scored["heads"]["pro241"].get("impact").is_none());
    }

    #[test]
    fn reject_old_mixed_and_malformed_dates_and_wrong_choice() {
        let mut state = model();
        assert!(score(&state, &[]).is_err());
        let valid = attempt("2026-01-03", "Driver");
        for date in [
            "2026-01-01",
            "2026-01-02",
            "2026-02-30",
            "2026-01-04T00:00:00Z",
        ] {
            assert!(score(&state, &[valid.clone(), attempt(date, "7Iron")]).is_err());
        }
        state["choices"]["tsi3"] = json!("load");
        assert!(score(&state, &[valid]).is_err());
    }

    #[test]
    fn verified_inventory_receipt_and_fresh_report() -> Result<()> {
        let tmp = std::env::temp_dir().join(format!(
            "lead-score-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&tmp)?;
        let state = model();
        let bytes = serde_json::to_vec(&state)?;
        let receipt = json!({"schema":SCHEMA,"fit_sha256":digest(&bytes),
            "through":state["through"],"choices":state["choices"]});
        save(&tmp.join("fit.json"), &bytes)?;
        save(&tmp.join("receipt.json"), &serde_json::to_vec(&receipt)?)?;
        let source = json!({"kind":"SIMULATOR","time":"2026-01-04T03:00:00Z",
            "strokes":[{"club":"Driver","measurement":{
                "id":"one","reducedAccuracy":null,"playerDexterity":"Right",
                "clubSpeed":38.,"attackAngle":-2.,"clubPath":0.,"faceAngle":0.,"dynamicLoft":15.,
                "impactOffset":0.,"impactHeight":0.,"ballSpeed":53.6448,"launchAngle":14.,
                "launchDirection":1.,"spinRate":3200.,"spinAxis":2.},
                "normalizedMeasurement":{"kind":"Normalized","reducedAccuracy":null,
                    "ballSpeed":53.6448,"launchAngle":14.,"launchDirection":1.,"spinRate":3200.,
                    "spinAxis":2.,"carry":180.,"carrySide":2.,"maxHeight":20.,"hangTime":5.,
                    "landingAngle":36.,"total":200.}}]});
        let paths = tmp.join("paths.txt");
        save(&tmp.join("sample.json"), &serde_json::to_vec(&source)?)?;
        save(&paths, b"sample.json\n")?;
        let evidence = tmp.join("inventory");
        let summary = evidence::write_inventory(&paths, &evidence, None)?;
        let out = tmp.join("score.json");
        run(&tmp, &evidence, &out)?;
        let result: Value = serde_json::from_slice(&fs::read(&out)?)?;
        assert_eq!(result["fit_sha256"], receipt["fit_sha256"]);
        assert_eq!(result["shots_sha256"], summary["shots_sha256"]);
        assert_eq!(result["sources_sha256"], summary["sources_sha256"]);
        assert_eq!(result["dates"], json!(["2026-01-03"]));
        assert_eq!(result["heads"]["tsi3"]["same_launch"], 1);
        assert!(run(&tmp, &evidence, &out).is_err());
        fs::write(tmp.join("fit.json"), b"{}")?;
        assert!(run(&tmp, &evidence, &tmp.join("second.json")).is_err());
        assert!(!tmp.join("second.json").exists());
        fs::remove_dir_all(tmp)?;
        Ok(())
    }
}
