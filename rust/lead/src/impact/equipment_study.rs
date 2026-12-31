//! Whole-date comparison for the reference equipment assumptions. The control
//! uses the same impulse basis as the prior hybrid run. All variants see the
//! same development rows, and every transfer launch uses the same frozen air law.
pub use super::response_study::Plan;
use super::response_study::{coverage, reference_controls, report, Attempt, Reading, Stage};
use super::{air, clubhead, equipment, kernel, Kernel, Launch};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const CONTROL: &str = "contact_gear";
const COUNT: usize = equipment::VARIANTS.len() + 1;
type Predictions = [Option<Launch>; COUNT];

fn names() -> [&'static str; COUNT] {
    let mut out = [CONTROL; COUNT];
    out[1..].copy_from_slice(&equipment::VARIANTS);
    out
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Control {
    Fitted(Kernel),
    Nominal { name: String },
}

/// The flat map is compatible with the archived equipment study. The nominal
/// control is also useful for synthetic flight checks without a fitted kernel.
#[derive(Serialize, Deserialize)]
pub struct States {
    #[serde(rename = "contact_gear")]
    control: Control,
    #[serde(flatten)]
    variants: BTreeMap<String, equipment::Model>,
}

pub(super) fn fit_control(rows: &[Value], labels: &[Launch]) -> Result<Kernel, String> {
    if rows.len() != labels.len() {
        return Err("mismatched control labels".into());
    }
    let mut features = vec![];
    let mut residual = vec![];
    for (x, &label) in rows.iter().zip(labels) {
        if let Some(r) = clubhead::read(x) {
            features.push((r.shot.delivery, r.family));
            residual.push(r.gear_target(label)?);
        }
    }
    kernel::fit(CONTROL, &features, &residual)
}

fn train(rows: &[Value], labels: &[Launch], control: Option<Kernel>) -> Result<States, String> {
    let control = match control {
        Some(k) if k.name == CONTROL => k,
        Some(_) => return Err("mismatched impact control".into()),
        None => fit_control(rows, labels)?,
    };
    let mut variants = BTreeMap::new();
    for name in equipment::VARIANTS {
        variants.insert(name.into(), equipment::fit(name, rows, labels)?);
    }
    Ok(States {
        control: Control::Fitted(control),
        variants,
    })
}

impl States {
    fn predict(&self, rows: &[Value]) -> Result<Vec<Predictions>, String> {
        let control = match &self.control {
            Control::Fitted(k) if k.name == CONTROL => Some(k),
            Control::Nominal { name } if name == "unfit" => None,
            _ => return Err("unexpected impact control".into()),
        };
        let mut out = vec![[None; COUNT]; rows.len()];
        for (values, x) in out.iter_mut().zip(rows) {
            if let Some(r) = clubhead::read(x) {
                values[0] = match control {
                    Some(k) => r.control(k)?,
                    None => r.nominal().contact([0.; 5]).ok(),
                };
            }
        }
        for (name, model) in &self.variants {
            let index = equipment::VARIANTS
                .iter()
                .position(|&v| v == name && v == model.variant)
                .ok_or("unknown or mismatched equipment variant")?;
            let values = equipment::predict(model, rows)?;
            for (row, y) in out.iter_mut().zip(values) {
                row[index + 1] = y;
            }
        }
        Ok(out)
    }

    fn scores(&self, stage: Stage, rows: &[Reading<'_, COUNT>]) -> Value {
        let mut scores = report(stage, rows, names());
        if let Some(entries) = scores.as_object_mut() {
            entries.retain(|k, _| k == CONTROL || self.variants.contains_key(k));
            // The response study also tracks a separate landing-win statistic.
            for score in entries.values_mut().filter_map(Value::as_object_mut) {
                score.remove("landing_delta");
            }
        }
        scores
    }
}

pub(super) fn examples(train: &[&Attempt<'_>]) -> Result<(Vec<Value>, Vec<Launch>), String> {
    let mut dates = BTreeSet::new();
    let mut inputs = vec![];
    let mut labels = vec![];
    for r in train {
        if let Some(y) = r.impact {
            let x = r.inputs();
            if clubhead::read(&x).is_some() {
                dates.insert(r.date);
            }
            inputs.push(x);
            labels.push(y);
        }
    }
    if dates.len() < 2 {
        return Err("impact needs more supported training dates".into());
    }
    Ok((inputs, labels))
}

/// Fit all eight equipment variants. An optional control is the verified
/// development model from the original hybrid study.
pub fn fit(rows: &[Value], plan: &Plan, control: Option<&Value>) -> Result<States, String> {
    let dev = rows
        .iter()
        .map(|r| Attempt::parse(r, plan))
        .collect::<Result<Vec<_>, _>>()?;
    let (x, y) = examples(&dev.iter().collect::<Vec<_>>())?;
    let prior = control
        .map(Kernel::deserialize)
        .transpose()
        .map_err(|e| e.to_string())?;
    train(&x, &y, prior)
}

/// Use whole development dates. Unsupported hands still count as no reads.
pub fn development(rows: &[Value], plan: &Plan) -> Result<Value, String> {
    development_with(rows, plan, |x, y, valid| train(x, y, None)?.predict(valid))
}

fn development_with(
    rows: &[Value],
    plan: &Plan,
    mut evaluate: impl FnMut(&[Value], &[Launch], &[Value]) -> Result<Vec<Predictions>, String>,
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
    let mut impact = vec![];
    for fold in folds {
        let (valid, train): (Vec<_>, Vec<_>) = test.iter().copied().partition(|r| r.fold == fold);
        let (x, y) = examples(&train)?;
        let inputs: Vec<_> = valid.iter().map(|r| r.inputs()).collect();
        let values = evaluate(&x, &y, &inputs)?;
        if values.len() != valid.len() {
            return Err("misaligned equipment predictions".into());
        }
        for (r, predictions) in valid.into_iter().zip(values) {
            impact.push(Reading {
                raw: r.raw,
                date: r.date,
                target: r.impact.ok_or("missing target")?,
                predictions,
            });
        }
    }
    Ok(
        json!({"coverage":coverage(&data.iter().collect::<Vec<_>>()), "impact":report(Stage::Impact,&impact,names())}),
    )
}

/// Replay frozen impact states and the original air control. Only compare
/// flights whose normalized launch matches the raw impact measurement.
pub fn transfer(
    rows: &[Value],
    plan: &Plan,
    states: &States,
    law: &air::Model,
) -> Result<Value, String> {
    let data = rows
        .iter()
        .map(|r| Attempt::parse_transfer(r, plan))
        .collect::<Result<Vec<_>, _>>()?;
    let test: Vec<_> = data.iter().filter(|r| r.impact.is_some()).collect();
    if test.is_empty() {
        return Err("no complete impact examples on transfer dates".into());
    }
    let inputs: Vec<_> = test.iter().map(|r| r.inputs()).collect();
    let mut impact = vec![];
    let mut joint = vec![];
    for (r, predictions) in test.into_iter().zip(states.predict(&inputs)?) {
        impact.push(Reading {
            raw: r.raw,
            date: r.date,
            target: r.impact.ok_or("missing target")?,
            predictions,
        });
        if let Some(target) = r.paired_flight() {
            joint.push(Reading {
                raw: r.raw,
                date: r.date,
                target,
                predictions,
            });
        }
    }
    let mut result = json!({"coverage":coverage(&data.iter().collect::<Vec<_>>()),
        "impact":states.scores(Stage::Impact,&impact), "same_launch":joint.len()});
    if !joint.is_empty() {
        let batch: Vec<_> = joint.iter().flat_map(|r| r.predictions).collect();
        let flights = air::predict(law, &batch)?;
        if flights.len() != batch.len() {
            return Err("misaligned air predictions".into());
        }
        for (r, flight) in joint.iter_mut().zip(flights.as_chunks::<COUNT>().0) {
            r.predictions.copy_from_slice(flight);
        }
        result["air"] = states.scores(Stage::Air, &joint);
    }
    Ok(result)
}

pub struct Outputs {
    pub development: Value,
    pub frozen: Value,
    pub transfer: Value,
}

/// Compare against verified hybrid frozen.json and impact.json. The caller
/// checks the source and file digests before passing the loaded documents.
pub fn run(
    rows: &[Value],
    plan: &Plan,
    reference: &Value,
    control_score: &Value,
) -> Result<Outputs, String> {
    let mut dev = vec![];
    let mut later = vec![];
    let mut days = BTreeSet::new();
    let mut transfer_days = BTreeSet::new();
    for row in rows {
        let d = row["date"].as_str().ok_or("missing date")?;
        match plan.get(d) {
            Some(-1) => {
                transfer_days.insert(d);
                later.push(row.clone());
            }
            Some(&i) if i >= 0 => {
                days.insert(d);
                dev.push(row.clone());
            }
            _ => return Err("missing date or invalid fold".into()),
        }
    }
    let last = *days.last().ok_or("no development dates")?;
    if reference["last_date"] != last || transfer_days.first().is_none_or(|first| *first <= last) {
        return Err("mismatched development or transfer dates".into());
    }
    let parsed = dev
        .iter()
        .map(|r| Attempt::parse(r, plan))
        .collect::<Result<Vec<_>, _>>()?;
    let history: Vec<_> = parsed.iter().collect();
    let (control, law) = reference_controls(&history, reference)?;
    let development = development(&dev, plan)?;
    let prior = &control_score["scores"][CONTROL];
    let now = &development["impact"][CONTROL];
    let expected = prior["objective"]
        .as_f64()
        .ok_or("missing reference objective")?;
    let measured = now["objective"]
        .as_f64()
        .ok_or("missing development objective")?;
    if prior["overall"]["no_reads"] != now["overall"]["no_reads"]
        || (measured - expected).abs() > 1e-8 + 1e-7 * expected.abs()
    {
        return Err("development control did not reproduce".into());
    }
    let (x, y) = examples(&history)?;
    let models = train(&x, &y, Some(control))?;
    let frozen = serde_json::to_value(models).map_err(|e| e.to_string())?;
    let reread = States::deserialize(&frozen).map_err(|e| e.to_string())?;
    let transfer = transfer(&later, plan, &reread, &law)?;
    Ok(Outputs {
        development,
        frozen,
        transfer,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Vec<Value>, Plan) {
        let mut plan = Plan::new();
        let rows = (1..=6).map(|i|{
            let date = format!("2025-11-{i:02}");
            plan.insert(date.clone(),if i==6 {-1} else {i-1});
            let speed=48./0.44704;
            json!({
                "date":date,"activity":"SIMULATOR","club":"7Iron","hand":"Right",
                "impact_full_candidate":true,"impact_velocity_candidate":true,"velocity_candidate":true,
                "delivery":{"club_mph":(36.+f64::from(i))/0.44704,"attack_deg":-3.,"path_deg":0.,
                    "face_deg":0.,"loft_deg":24.,"toe_mm":0.,"high_mm":2.,"label":91.},
                "launch":{"speed_mph":speed,"elevation_deg":17.,"direction_deg":1.,"spin_rpm":4820.,"axis_deg":3.},
                "normalized":[speed,17.,1.,4820.,3.,139./0.9144,2./0.9144,24./0.3048,5.,39.,154./0.9144],
            })
        }).collect();
        (rows, plan)
    }

    #[test]
    fn date_exclusion_and_complete_denominator() {
        let (mut rows, plan) = fixture();
        assert!(development(&rows, &plan).unwrap_err().contains("transfer"));
        rows[0]["hand"] = Value::Null;
        let later = rows.pop().unwrap();
        let mut folds = 0;
        let result = development_with(&rows, &plan, |x, y, test| {
            folds += 1;
            assert_eq!(x.len(), rows.len() - 1);
            assert_eq!(x.len(), y.len());
            assert_eq!(test.len(), 1);
            for r in x.iter().chain(test) {
                let fields = r.as_object().unwrap();
                assert_eq!(fields.len(), 3);
                assert!(["delivery", "club", "hand"]
                    .iter()
                    .all(|k| fields.contains_key(*k)));
                assert!(r["delivery"].get("label").is_none());
                assert_ne!(r["delivery"]["club_mph"], later["delivery"]["club_mph"]);
            }
            assert!(x
                .iter()
                .all(|r| r["delivery"]["club_mph"] != test[0]["delivery"]["club_mph"]));
            train(x, y, None)?.predict(test)
        })
        .unwrap();
        assert_eq!(folds, 5);
        let scores = &result["impact"];
        assert_eq!(scores[CONTROL]["overall"]["no_reads"], 1);
        for name in equipment::VARIANTS {
            assert_eq!(scores[name]["overall"]["n"], rows.len());
            assert_eq!(scores[name]["paired"]["candidate"]["n"], rows.len() - 1);
        }
    }

    #[test]
    fn transfer_keeps_unsupported_and_excludes_changed_launch_from_air() {
        let (mut rows, plan) = fixture();
        let raw = rows.pop().unwrap();
        let mut test = vec![raw; 3];
        test[1]["hand"] = json!("Left");
        test[2]["normalized"][0] = json!(90);
        let model: States =
            serde_json::from_value(json!({"contact_gear":{"name":"unfit"}})).unwrap();
        let law = air::Model::physics();
        let scores = transfer(&test, &plan, &model, &law).unwrap();
        assert_eq!(scores["impact"][CONTROL]["overall"]["n"], 3);
        assert_eq!(scores["same_launch"], 2);
        let flight = &scores["air"][CONTROL]["overall"];
        assert_eq!(flight["no_reads"], 1);
        assert!(flight["landing_yd"]["mae"].is_number());
        test[0]["normalized"] = Value::Null;
        test[0]["reference_status"] = json!("raw_quality");
        test[1]["normalized"][10] = Value::Null;
        let scores = transfer(&test, &plan, &model, &law).unwrap();
        assert_eq!(scores["coverage"]["normalized"]["raw_quality"], 1);
        assert_eq!(scores["same_launch"], 0);
        assert!(scores.get("air").is_none());
        assert!(transfer(&rows, &plan, &model, &law).is_err());
    }
}
