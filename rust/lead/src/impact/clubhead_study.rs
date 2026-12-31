//! Counterfactual head comparison on identical, held-out deliveries. Both
//! driver scenarios use the same driver shots. The control is scored once
//! over all complete impacts, including unsupported hands as no-reads.

use super::equipment_study::{examples, fit_control, Outputs, CONTROL};
use super::response_study::{
    coverage, metrics, objective, reference_controls, report, Attempt, Plan, Reading, Stage, HEADS,
};
use super::{air, clubhead, Kernel, Launch};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const VARIANTS: usize = clubhead::VARIANTS.len();
const DEV: usize = VARIANTS + 1;
const REPLAY: usize = VARIANTS + 2;
type Models = BTreeMap<String, clubhead::Model>;
type Predictions = [Option<Launch>; VARIANTS];
type Replay = [Option<Launch>; REPLAY];

fn fit(key: &str, inputs: &[Value], labels: &[Launch]) -> Result<Models, String> {
    let mut models = Models::new();
    for name in clubhead::VARIANTS {
        models.insert(name.into(), clubhead::fit(key, name, inputs, labels)?);
    }
    Ok(models)
}

fn predict(key: &str, models: &Models, inputs: &[Value]) -> Result<Vec<Predictions>, String> {
    let mut batch = vec![[None; VARIANTS]; inputs.len()];
    for (j, variant) in clubhead::VARIANTS.into_iter().enumerate() {
        let state = models.get(variant).ok_or("missing frozen head variant")?;
        if state.key != key || state.variant != variant {
            return Err("mismatched clubhead model".into());
        }
        for (out, y) in batch.iter_mut().zip(clubhead::predict(state, inputs)?) {
            out[j] = y;
        }
    }
    Ok(batch)
}

fn control_prediction(control: &Kernel, input: &Value) -> Result<Option<Launch>, String> {
    match clubhead::read(input) {
        Some(row) => row.control(control),
        None => Ok(None),
    }
}

fn summary(data: &[Attempt<'_>], key: &str) -> Result<Value, String> {
    let club = clubhead::target(key, "profile")?;
    let attempts: Vec<_> = data.iter().filter(|r| r.raw["club"] == club).collect();
    Ok(json!({"club":club,"attempts":attempts.len(),"coverage":coverage(&attempts)}))
}

/// Refit on all remaining clubs and days for each fold. Score only the
/// matching club under each candidate head, retaining unsupported attempts.
pub fn development(rows: &[Value], plan: &Plan) -> Result<Value, String> {
    development_with(rows, plan, |key, inputs, labels, valid| {
        predict(key, &fit(key, inputs, labels)?, valid)
    })
}

fn development_with(
    rows: &[Value],
    plan: &Plan,
    mut evaluate: impl FnMut(&str, &[Value], &[Launch], &[Value]) -> Result<Vec<Predictions>, String>,
) -> Result<Value, String> {
    let data = rows
        .iter()
        .map(|r| Attempt::parse(r, plan))
        .collect::<Result<Vec<_>, _>>()?;
    let test: Vec<_> = data.iter().filter(|r| r.impact.is_some()).collect();
    let folds: BTreeSet<_> = test.iter().map(|r| r.fold).collect();
    if folds.len() < 3 {
        return Err("need at least three development folds".into());
    }
    let mut baseline = vec![];
    let mut scores: [Vec<Reading<'_, DEV>>; HEADS.len()] = std::array::from_fn(|_| vec![]);
    for fold in folds {
        let (valid, train): (Vec<_>, Vec<_>) = test.iter().copied().partition(|r| r.fold == fold);
        let (x, y) = examples(&train)?;
        let control = fit_control(&x, &y)?;
        let mut held = Vec::new();
        for r in valid {
            let input = r.inputs();
            let predicted = control_prediction(&control, &input)?;
            let target = r.impact.ok_or("missing impact target")?;
            baseline.push(Reading {
                raw: r.raw,
                date: r.date,
                target,
                predictions: [predicted],
            });
            held.push((r, input, predicted, target));
        }
        for (key, readings) in HEADS.into_iter().zip(&mut scores) {
            let club = clubhead::target(key, "profile")?;
            let selected: Vec<_> = held
                .iter()
                .filter(|(r, _, _, _)| r.raw["club"] == club)
                .collect();
            if selected.is_empty() {
                continue;
            }
            let inputs: Vec<_> = selected
                .iter()
                .map(|(_, input, _, _)| input.clone())
                .collect();
            let batch = evaluate(key, &x, &y, &inputs)?;
            if batch.len() != selected.len() {
                return Err("misaligned head predictions".into());
            }
            for ((r, _, base, target), trial) in selected.into_iter().zip(batch) {
                let mut predictions = [None; DEV];
                predictions[0] = *base;
                predictions[1..].copy_from_slice(&trial);
                readings.push(Reading {
                    raw: r.raw,
                    date: r.date,
                    target: *target,
                    predictions,
                });
            }
        }
    }
    let mut names = [CONTROL; DEV];
    names[1..].copy_from_slice(&clubhead::VARIANTS);
    let mut result = json!({
        "coverage":coverage(&data.iter().collect::<Vec<_>>()),
        "control":metrics(Stage::Impact,&baseline.iter().collect::<Vec<_>>(),0),
        "objective":objective(Stage::Impact,&baseline,0),
        "heads":{}
    });
    for (key, samples) in HEADS.into_iter().zip(scores) {
        let mut head = summary(&data, key)?;
        if !samples.is_empty() {
            head["impact"] = report(Stage::Impact, &samples, names);
        }
        result["heads"][key] = head;
    }
    Ok(result)
}

fn transfer_with(
    data: &[Attempt<'_>],
    law: &air::Model,
    mut evaluate: impl FnMut(&str, &[Value]) -> Result<Vec<Replay>, String>,
) -> Result<Value, String> {
    let mut names = [CONTROL; REPLAY];
    names[1] = "swap";
    names[2..].copy_from_slice(&clubhead::VARIANTS);
    let mut result = json!({"coverage":coverage(&data.iter().collect::<Vec<_>>()),"heads":{}});
    for key in HEADS {
        let club = clubhead::target(key, "profile")?;
        let mut head = summary(data, key)?;
        let selected: Vec<_> = data
            .iter()
            .filter(|r| r.raw["club"] == club && r.impact.is_some())
            .collect();
        let inputs: Vec<_> = selected.iter().map(|r| r.inputs()).collect();
        let batch = evaluate(key, &inputs)?;
        if batch.len() != selected.len() {
            return Err("misaligned transfer predictions".into());
        }
        let mut impacts = vec![];
        let mut joint = vec![];
        for (r, predictions) in selected.into_iter().zip(batch) {
            let (raw, date) = (r.raw, r.date);
            let target = r.impact.ok_or("missing impact target")?;
            impacts.push(Reading {
                raw,
                date,
                target,
                predictions,
            });
            if let Some(target) = r.paired_flight() {
                joint.push(Reading {
                    raw,
                    date,
                    target,
                    predictions,
                });
            }
        }
        head["same_launch"] = json!(joint.len());
        if !impacts.is_empty() {
            head["impact"] = report(Stage::Impact, &impacts, names);
        }
        if !joint.is_empty() {
            let launches: Vec<_> = joint.iter().flat_map(|r| r.predictions).collect();
            let flights = air::predict(law, &launches)?;
            if flights.len() != launches.len() {
                return Err("misaligned air predictions".into());
            }
            for (reading, row) in joint.iter_mut().zip(flights.as_chunks::<REPLAY>().0) {
                reading.predictions = *row;
            }
            head["air"] = report(Stage::Air, &joint, names);
        }
        result["heads"][key] = head;
    }
    Ok(result)
}

/// Use the caller's digest-verified hybrid frozen.json and impact.json.
/// The development control must reproduce before refitting and transfer.
pub fn run(
    rows: &[Value],
    plan: &Plan,
    reference: &Value,
    control_score: &Value,
) -> Result<Outputs, String> {
    let mut dev = vec![];
    let mut later = vec![];
    for r in rows {
        let date = r["date"].as_str().ok_or("missing date")?;
        match plan.get(date) {
            Some(-1) => later.push(Attempt::parse_transfer(r, plan)?),
            Some(&n) if n >= 0 => dev.push(r.clone()),
            _ => return Err("missing date or invalid fold".into()),
        }
    }
    let data = dev
        .iter()
        .map(|r| Attempt::parse(r, plan))
        .collect::<Result<Vec<_>, _>>()?;
    let train: Vec<_> = data.iter().collect();
    let (control, law) = reference_controls(&train, reference)?;
    let last = reference["last_date"]
        .as_str()
        .ok_or("missing reference cutoff")?;
    if later.is_empty() || later.iter().any(|r| r.date <= last) {
        return Err("expected later transfer dates".into());
    }
    let development = development(&dev, plan)?;
    let expected = &control_score["scores"][CONTROL];
    let target = expected["objective"]
        .as_f64()
        .ok_or("missing reference objective")?;
    let score = development["objective"]
        .as_f64()
        .ok_or("unscored control")?;
    if expected["overall"]["no_reads"] != development["control"]["no_reads"]
        || (score - target).abs() > 1e-8 + 1e-7 * target.abs()
    {
        return Err("development control did not reproduce".into());
    }
    let (inputs, labels) = examples(&train)?;
    let mut frozen = json!({});
    for key in HEADS {
        frozen[key] =
            serde_json::to_value(fit(key, &inputs, &labels)?).map_err(|e| e.to_string())?;
    }
    let transfer = transfer_with(&later, &law, |key, inputs| {
        let models = Models::deserialize(&frozen[key]).map_err(|e| e.to_string())?;
        let trials = predict(key, &models, inputs)?;
        let swap = clubhead::swap(key, &reference["models"]["impact"]["state"], inputs)?;
        let mut batch = vec![];
        for ((input, swapped), trial) in inputs.iter().zip(swap).zip(trials) {
            let mut out = [None; REPLAY];
            out[0] = control_prediction(&control, input)?;
            out[1] = swapped;
            out[2..].copy_from_slice(&trial);
            batch.push(out);
        }
        Ok(batch)
    })?;
    Ok(Outputs {
        development,
        frozen,
        transfer,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::impact::clubhead::tests::sample;

    fn examples_and_plan() -> (Vec<Value>, Plan) {
        let mut plan = Plan::new();
        let rows=(1..=7).map(|i|{
            let date=format!("2026-01-{i:02}");
            plan.insert(date.clone(),if i==7 {-1} else {i-1});
            let club=if i%2==0 {"Driver"} else {"7Iron"};
            let mut r=sample(club,[80.+f64::from(i),-4.,0.,0.,20.,0.,0.]);
            r["date"]=json!(date);
            r["impact_full_candidate"]=json!(true);
            r["launch"]=json!({"speed_mph":120.,"elevation_deg":14.,"direction_deg":1.,"spin_rpm":3200.,"axis_deg":2.});
            r["normalized"]=json!([120.,14.,1.,3200.,2.,200.,4.,75.,5.,36.,215.]);
            r
        }).collect();
        (rows, plan)
    }

    #[test]
    fn training_uses_all_clubs_and_excludes_entire_validation_date() {
        let (mut rows, plan) = examples_and_plan();
        assert!(development(&rows, &plan).unwrap_err().contains("transfer"));
        rows.pop();
        rows[0]["hand"] = Value::Null;
        rows[0]["date"] = rows[1]["date"].clone();
        let speed = |r: &Value| r["delivery"]["club_mph"].as_f64().unwrap() as usize;
        let report = development_with(&rows, &plan, |key, train, labels, test| {
            assert_eq!(labels.len(), train.len());
            for r in train {
                assert_eq!(r.as_object().unwrap().len(), 3);
                assert!(
                    r.get("delivery").is_some()
                        && r.get("club").is_some()
                        && r.get("hand").is_some()
                );
            }
            let clubs: BTreeSet<_> = train.iter().map(|r| r["club"].as_str().unwrap()).collect();
            assert_eq!(clubs, BTreeSet::from(["Driver", "7Iron"]));
            let speeds: BTreeSet<_> = train.iter().map(speed).collect();
            for r in test {
                assert_eq!(r["club"], clubhead::target(key, "profile")?);
                let day = &rows[speed(r) - 81]["date"];
                let expected: BTreeSet<_> = rows
                    .iter()
                    .filter(|r| r["date"] != *day)
                    .map(speed)
                    .collect();
                assert_eq!(speeds, expected);
            }
            Ok(vec![[Some([1.; 5]); VARIANTS]; test.len()])
        })
        .unwrap();
        assert_eq!(report["control"]["no_reads"], 1);
        for key in HEADS {
            let summary = &report["heads"][key];
            assert_eq!(summary["attempts"], 3);
            for name in clubhead::VARIANTS {
                let trial = &summary["impact"][name];
                assert_eq!(trial["overall"]["n"], 3);
                assert_eq!(
                    trial["paired"]["candidate"]["n"],
                    if summary["club"] == "7Iron" { 2 } else { 3 }
                );
            }
        }
    }

    #[test]
    fn transfer_shared_drivers_and_untouched_control() {
        let (rows, mut plan) = examples_and_plan();
        plan.insert("2026-01-06".into(), -1);
        let mut later = [
            rows[6].clone(),
            rows[5].clone(),
            rows[6].clone(),
            rows[6].clone(),
        ];
        later[2]["hand"] = json!("Left");
        later[3]["normalized"][0] = json!(90.);
        let data: Vec<_> = later
            .iter()
            .map(|r| Attempt::parse_transfer(r, &plan).unwrap())
            .collect();
        let air = air::fit_named("physics", &[], &[]).unwrap();
        let report = transfer_with(&data, &air, |_, inputs| {
            Ok(inputs
                .iter()
                .map(|x| {
                    let prediction =
                        clubhead::read(x).and_then(|r| r.nominal().contact([0.; 5]).ok());
                    [prediction; REPLAY]
                })
                .collect())
        })
        .unwrap();
        for key in ["tsi3", "stealth_plus"] {
            assert_eq!(report["heads"][key]["attempts"], 1);
            assert_eq!(
                report["heads"][key]["air"]["swap"]["landing_delta"]["ties"],
                1
            );
        }
        let iron = &report["heads"]["pro241"];
        assert_eq!(iron["same_launch"], 2);
        assert_eq!(iron["impact"]["profile"]["overall"]["n"], 3);
        assert_eq!(iron["air"]["swap"]["overall"]["no_reads"], 1);
        assert_eq!(iron["air"]["profile"]["landing_delta"]["n"], 1);
    }

    #[test]
    fn paired_delta_keeps_sign_and_no_reads() {
        let (rows, _) = examples_and_plan();
        let landing = |yards| [yards, 0., 2., 1., 40.];
        let changes = [Some(101.), Some(103.), Some(106.), Some(105.), None];
        let trials: Vec<_> = rows
            .iter()
            .zip(changes)
            .map(|(raw, carry)| Reading {
                raw,
                date: raw["date"].as_str().unwrap(),
                target: landing(100.),
                predictions: [Some(landing(105.)), carry.map(landing), None],
            })
            .collect();
        let scores = report(Stage::Air, &trials, ["control", "trial", "missing"]);
        let delta = &scores["trial"]["landing_delta"];
        assert_eq!(delta["wins"], 2);
        assert_eq!(delta["losses"], 1);
        assert_eq!(delta["ties"], 1);
        assert_eq!(delta["mean_yd"], -1.25);
        assert_eq!(delta["dates"].as_object().unwrap().len(), 4);
        assert!(scores["missing"]["landing_delta"]["mean_yd"].is_null());
    }

    #[test]
    fn reject_transfer_dates_in_frozen_control_before_fitting() {
        let (rows, plan) = examples_and_plan();
        let changed = json!({"last_date":"2026-01-06","models":{
            "impact":{"variant":CONTROL,"state":{"name":CONTROL},"dates":["2026-01-07"]},
            "air":{"variant":"rbf_ridge","state":{"name":"rbf_ridge"},"dates":["2026-01-01"]},
        }});
        let error = run(&rows, &plan, &changed, &Value::Null).err().unwrap();
        assert!(error.contains("training dates"), "{error}");
    }
}
