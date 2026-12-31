//! Historical five-coefficient baseline, kept separate from the newer
//! seven-coefficient air study. The published cohort is virtual range only.
pub(crate) use super::contact::forest::estimate_spin;
pub mod prior;
use super::{fit_reference, run::save};
use crate::{
    launch::{self, Air, Shot, OUTPUTS},
    score::Metric,
};
use jiff::civil::Date;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const INPUTS: [&str; 5] = [
    "ball_speed_mph",
    "launch_angle_deg",
    "launch_direction_deg",
    "spin_rate_rpm",
    "spin_axis_deg",
];
const CONTACT: [&str; 7] = [
    "club_speed_mph",
    "attack_angle_deg",
    "club_path_deg",
    "dynamic_loft_deg",
    "face_angle_deg",
    "impact_offset_mm",
    "impact_height_mm",
];
const NAMES: [&str; 4] = ["initial", "calibrated", "estimated_spin", "median_spin"];

#[derive(Clone, Copy, PartialEq)]
enum Cohort {
    Normalized,
    Primary(Date),
    Contact(Date, bool),
}

#[derive(Clone, Copy)]
pub struct Record<const N: usize> {
    pub day: Date,
    pub values: [f64; N],
}

fn read<const N: usize>(file: &Path, cohort: Cohort) -> Result<Vec<Record<N>>> {
    let mut reader = csv::Reader::from_path(file)?;
    let headers = reader.headers()?;
    let normalized = cohort == Cohort::Normalized;
    let contact = matches!(cohort, Cohort::Contact(..));
    let mut keys = vec!["shot_key", "activity_date_et", "reduced_accuracy"];
    if !normalized {
        keys.push("player_dexterity");
    }
    if !contact {
        keys.push("activity");
    }
    let fields: Vec<_> = if contact {
        INPUTS[..3]
            .iter()
            .chain(&CONTACT)
            .chain(&INPUTS[3..])
            .map(|s| s.to_string())
            .collect()
    } else {
        INPUTS
            .iter()
            .chain(&OUTPUTS)
            .map(|s| {
                if normalized {
                    format!("normalized_{s}")
                } else {
                    s.to_string()
                }
            })
            .collect()
    };
    for key in keys.into_iter().chain(fields.iter().map(String::as_str)) {
        if !headers.iter().any(|k| k == key) {
            return Err(format!("missing column {key}").into());
        }
    }
    if headers.iter().collect::<BTreeSet<_>>().len() != headers.len() {
        return Err("duplicate headers".into());
    }
    let (mut shots, mut measurements, mut dates) =
        (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let mut rows = Vec::new();
    for result in reader.deserialize::<BTreeMap<String, String>>() {
        let r = result?;
        let key = r["shot_key"].trim();
        if key.is_empty() || !shots.insert(key.to_owned()) {
            return Err("blank or duplicate shot key".into());
        }
        let usable = matches!(r["reduced_accuracy"].as_str(), "" | "[]");
        let complete = fields.iter().all(|k| !r[k].trim().is_empty());
        if normalized
            && (!usable
                || !complete
                || r["activity"] != "Virtual range"
                || r["activity_date_et"].is_empty())
        {
            continue;
        }
        let day = r["activity_date_et"].parse::<Date>()?;
        let raw = r.get("measurement_kind").is_none_or(|s| s == "Measurement");
        let eligible = match cohort {
            Cohort::Normalized => true,
            Cohort::Primary(before) => {
                day < before
                    && r["activity"] == "Virtual range"
                    && r["player_dexterity"] == "Right"
                    && raw
            }
            Cohort::Contact(before, require) => {
                day < before
                    && matches!(r["player_dexterity"].as_str(), "" | "Right")
                    && (!require || raw)
            }
        };
        if !eligible || !usable || !complete {
            continue;
        }
        if !normalized {
            if let Some(id) = r
                .get("measurement_id")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                if !measurements.insert(id.to_owned()) {
                    return Err("repeated measurement".into());
                }
            }
        }
        let mut values = [0.; N];
        for (x, key) in values.iter_mut().zip(&fields) {
            *x = r[key].trim().parse::<f64>()?;
        }
        if values.iter().any(|v| !v.is_finite()) {
            return Err("nonfinite record".into());
        }
        if contact {
            if [0, 3, 10].into_iter().any(|i| values[i] <= 0.) {
                return Err("invalid primary contact".into());
            }
        } else {
            if !launch::valid_launch(values[..5].try_into()?) {
                return Err("invalid launch".into());
            }
            let [carry, right, peak, hang, angle]: Shot = values[5..].try_into()?;
            if !normalized
                && (carry <= 0.
                    || right.abs() > carry
                    || peak < 0.
                    || hang <= 0.
                    || !(0.0..=90.).contains(&angle))
            {
                return Err("invalid primary flight".into());
            }
        }
        dates.insert(day);
        rows.push(Record { day, values });
    }
    if dates.len() < if contact { 2 } else { 3 } {
        return Err("insufficient eligible dates".into());
    }
    Ok(rows)
}

pub fn contact_history(
    path: &Path,
    before: Date,
    require_measurement: bool,
) -> Result<Vec<Record<12>>> {
    read(path, Cohort::Contact(before, require_measurement))
}
pub fn primary_flight_history(path: &Path, before: Date) -> Result<Vec<Record<10>>> {
    read(path, Cohort::Primary(before))
}
pub fn normalized_history(path: &Path) -> Result<Vec<Record<10>>> {
    read(path, Cohort::Normalized)
}

impl Record<10> {
    pub(crate) fn launch(&self) -> Shot {
        self.values[..5].try_into().unwrap()
    }
    pub(crate) fn target(&self) -> Shot {
        self.values[5..].try_into().unwrap()
    }
}

#[derive(Default)]
struct Metrics([[Metric; 5]; 4]);
impl Metrics {
    fn add(&mut self, index: usize, pred: Shot, target: Shot) {
        for ((metric, x), y) in self.0[index].iter_mut().zip(pred).zip(target) {
            metric.add(Some(x), Some(y));
        }
    }
    fn report(&self) -> Value {
        let mut result = json!({});
        for (name, model) in NAMES.iter().zip(&self.0) {
            for (key, metric) in OUTPUTS.iter().zip(model) {
                let m = metric.report(None);
                result[*name][*key] = json!({"median_abs":m["median"],"mean_abs":m["mae"],"p90_abs":m["p90"],"bias":m["bias"]});
            }
        }
        result
    }
}

fn median(data: &[Shot], i: usize) -> f64 {
    let mut values: Vec<_> = data.iter().map(|x| x[i]).collect();
    values.sort_by(f64::total_cmp);
    (values[values.len() / 2] + values[(values.len() - 1) / 2]) * 0.5
}

fn evaluate(rows: &[Record<10>]) -> Result<Value> {
    let mut pooled = Metrics::default();
    let mut folds = vec![];
    for day in rows.iter().map(|r| r.day).collect::<BTreeSet<_>>() {
        let (test, train): (Vec<&Record<10>>, Vec<&Record<10>>) =
            rows.iter().partition(|r| r.day == day);
        let x: Vec<_> = train.iter().map(|r| r.launch()).collect();
        let y: Vec<_> = train.iter().map(|r| r.target()).collect();
        let params = fit_reference::fit(&x, &y, false)?;
        let v: Vec<[f64; 3]> = test
            .iter()
            .map(|r| r.values[..3].try_into().unwrap())
            .collect();
        let estimates = estimate_spin(&x, &v)?;
        let spin = [median(&x, 3), median(&x, 4)];
        let mut fold = Metrics::default();
        for (r, guess) in test.iter().zip(estimates) {
            let shot = r.launch();
            let mut simple = shot;
            simple[3..].copy_from_slice(&spin);
            for (index, input) in [shot, shot, guess, simple].into_iter().enumerate() {
                let c = if index == 0 { launch::INITIAL } else { params };
                let pred = launch::simulate(input, Air::Regulation(c), 0.01, 0., None)?.landing;
                pooled.add(index, pred, r.target());
                fold.add(index, pred, r.target());
            }
        }
        folds.push(json!({"held_out":day.to_string(),"shots":test.len(),"metrics":fold.report()}));
    }
    let x: Vec<_> = rows.iter().map(Record::launch).collect();
    let y: Vec<_> = rows.iter().map(Record::target).collect();
    let coefficients = fit_reference::fit(&x, &y, false)?;
    Ok(
        json!({"shots":rows.len(),"folds":folds,"pooled":pooled.report(),"coefficients":coefficients}),
    )
}

pub fn run(path: &Path, out: &Path) -> Result<()> {
    if out.try_exists()? {
        return Err("choose a fresh evaluation report".into());
    }
    let report = evaluate(&normalized_history(path)?)?;
    let mut bytes = serde_json::to_vec_pretty(&report)?;
    bytes.push(b'\n');
    save(out, &bytes)?;
    println!("{}", serde_json::to_string_pretty(&report["pooled"])?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    #[ignore = "requires the original six-date export and five-coefficient report"]
    fn archived_evaluation() -> Result<()> {
        fn compare(actual: &Value, reference: &Value) -> usize {
            match (actual, reference) {
                (Value::Object(a), Value::Object(b)) => {
                    assert_eq!(a.len(), b.len());
                    b.iter().map(|(k, v)| compare(&a[k], v)).sum()
                }
                (Value::Array(a), Value::Array(b)) => {
                    assert_eq!(a.len(), b.len());
                    a.iter().zip(b).map(|(x, y)| compare(x, y)).sum()
                }
                (Value::Number(a), Value::Number(b)) => {
                    if b.is_i64() {
                        assert_eq!(a, b);
                    } else {
                        assert!(
                            (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-5,
                            "{a} vs {b}"
                        );
                    }
                    1
                }
                _ => {
                    assert_eq!(actual, reference);
                    0
                }
            }
        }
        let source =
            Path::new(&std::env::var("LEAD_EVIDENCE")?).join("sources-v1/1-Trackman-Shots.csv");
        let reference =
            serde_json::from_slice(&fs::read(std::env::var("LEAD_REFERENCE_REPORT")?)?)?;
        let report = evaluate(&normalized_history(&source)?)?;
        assert_eq!(report["shots"], 274);
        assert_eq!(report["folds"].as_array().unwrap().len(), 6);
        assert_eq!(compare(&report, &reference), 572);
        Ok(())
    }

    #[test]
    fn launch_only_spin_and_axis_wrap() {
        let train = [[125., 15., 0., 3200., 8.]; 20];
        let guess = estimate_spin(&train, &[[125., 15., 0.]]).unwrap()[0];
        for (x, y) in guess.iter().zip(train[0]) {
            assert!((x - y).abs() < 1e-9);
        }
        let shots = [[120., 10., 1., 3000., 179.], [120., 10., 1., 3000., -179.]];
        let g = estimate_spin(&shots, &[[120., 10., 1.]]).unwrap()[0];
        assert!((g[4].abs() - 180.).abs() < 1e-9);
        assert!(g[3] > 2999.);
    }

    #[test]
    fn separate_primary_and_normalized_records() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("dimple-exports-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let file = dir.join("shots.csv");
        let mut fields = INPUTS.to_vec();
        fields.extend(OUTPUTS);
        let headers = fields
            .iter()
            .map(|s| format!("normalized_{s}"))
            .collect::<Vec<_>>()
            .join(",");
        let mut data=format!("\u{feff}shot_key,activity,activity_date_et,reduced_accuracy,player_dexterity,measurement_id,measurement_kind,{headers},{},{}\n",fields.join(","),CONTACT.join(","));
        for i in 1..=6 {
            let activity = if i == 4 {
                "Course play"
            } else {
                "Virtual range"
            };
            let flag = if i == 5 { "SpinRate" } else { "" };
            let kind = if i == 6 { "Estimate" } else { "Measurement" };
            data+=&format!("{i},{activity},2025-03-0{i},{flag},Right,id{i},{kind},125,15,0,3200,8,180,5,50,5,32,118,14,0,3300,7,172,2,45,4,34,90,-2,1,26,2,0,0\n");
        }
        fs::write(&file, &data)?;
        let day = "2025-03-07".parse()?;
        let norm = normalized_history(&file)?;
        assert_eq!(norm.len(), 4);
        assert_eq!(norm[0].values[0], 125.);
        let primary = primary_flight_history(&file, day)?;
        assert_eq!(primary.len(), 3);
        assert_eq!(primary[0].values[0], 118.);
        assert_eq!(contact_history(&file, day, true)?.len(), 4);
        assert_eq!(contact_history(&file, day, false)?.len(), 5);
        assert!(primary_flight_history(&file, "2025-03-03".parse()?).is_err());
        let incomplete = data.replace(
            "2025-03-06,,Right,id6,Estimate,125,",
            "bad-date,,Right,id6,Estimate,,",
        );
        fs::write(&file, incomplete)?;
        assert_eq!(normalized_history(&file)?.len(), 3);
        fs::write(&file, data.replace("id3", "id2"))?;
        assert!(contact_history(&file, day, false).is_err());
        fs::write(&file, data.replace("3,Virtual range", "2,Virtual range"))?;
        assert!(normalized_history(&file).is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
