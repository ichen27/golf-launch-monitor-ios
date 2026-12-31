//! Generation-only training. This command deliberately uses all eligible
//! measurements through a recorded date. Never score it as a held-out model.
use super::{
    air, clubhead, equipment_study, ground, response,
    response_study::{self, Attempt, Plan},
    run::save,
    study::{digest, join, verified},
    Launch,
};
use jiff::civil::Date;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SCHEMA: &str = "dimple-lead-fit-v1";
const HEADS: [&str; 3] = ["tsi3", "stealth_plus", "pro241"];

pub(super) fn partial(r: &Value) -> Result<Launch> {
    let mut y = [f64::NAN; 5];
    for (k, v) in ["speed_mph", "elevation_deg", "direction_deg"]
        .into_iter()
        .zip(&mut y)
    {
        *v = r["launch"][k].as_f64().ok_or("missing velocity label")?;
    }
    Ok(y)
}

fn control(rows: &[Attempt<'_>], with_partial: bool) -> Result<Value> {
    let (mut x, mut y, mut days) = (vec![], vec![], BTreeSet::new());
    for row in rows {
        let input = row.inputs();
        if clubhead::read(&input).is_none() {
            continue;
        }
        let label = match row.impact {
            Some(label) => label,
            None if with_partial && row.raw["impact_velocity_candidate"] == true => {
                partial(row.raw)?
            }
            None => continue,
        };
        x.push(input);
        y.push(label);
        days.insert(row.date);
    }
    if days.len() < 2 {
        return Err("impact requires two dates".into());
    }
    let state = equipment_study::fit_control(&x, &y)?;
    Ok(
        json!({"variant":if with_partial {"contact_gear+velocity"} else {"contact_gear"},"state":state,"rows":x.len(),"dates":days}),
    )
}

fn subset(rows: &mut Vec<Value>, through: &str) -> Result<Plan> {
    let end: Date = through.parse()?;
    let mut plan = Plan::new();
    for r in rows.iter() {
        let day = r["date"].as_str().ok_or("missing recording date")?;
        let date: Date = day.parse()?;
        if date <= end {
            plan.insert(day.to_owned(), 0);
        }
    }
    if !plan.contains_key(through) {
        return Err("the cutoff must be a recording date".into());
    }
    rows.retain(|r| plan.contains_key(r["date"].as_str().unwrap()));
    Ok(plan)
}

/// Refit only the airborne and ground maps for a standalone trajectory.
/// A missing total excludes a shot from ground fitting only. Select recording
/// dates before reading labels, including when the cutoff falls between dates.
pub fn fit_flight(rows: &[Value], through: &str) -> Result<Value> {
    let end: Date = through.parse()?;
    let mut plan = Plan::new();
    let mut history = vec![];
    for row in rows {
        let day = row["date"].as_str().ok_or("missing recording date")?;
        if day.parse::<Date>()? <= end {
            plan.insert(day.to_owned(), 0);
            history.push(json!({"date":day,"normalized":row["normalized"]}));
        }
    }
    let samples = history
        .iter()
        .map(|r| Attempt::parse(r, &plan))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    flight_models(&history, &samples, through)
}

fn flight_models(history: &[Value], rows: &[Attempt<'_>], through: &str) -> Result<Value> {
    let law = response_study::fit_air(&rows.iter().collect::<Vec<_>>())?;
    let air_days: Vec<_> = rows
        .iter()
        .filter(|r| r.air.is_some_and(|(launch, _)| air::valid_launch(launch)))
        .map(|r| r.date)
        .collect();
    let turf = ground::fit(history, &law)?;
    let airborne = json!({"variant":"rbf_ridge","state":law,"rows":air_days.len(),"dates":air_days.into_iter().collect::<BTreeSet<_>>()});
    Ok(json!({"air":airborne,"ground":turf,"through":through}))
}

fn train(history: &[Value], plan: &Plan, through: &str, choices: &Value) -> Result<Value> {
    if choices.as_object().is_none_or(|m| m.len() != HEADS.len()) {
        return Err("expected three head choices".into());
    }
    let rows = history
        .iter()
        .map(|r| Attempt::parse(r, plan))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let all: Vec<_> = rows.iter().collect();
    let (x, y) = equipment_study::examples(&all)?;
    let mut counts = BTreeMap::new();
    for r in x.iter().filter_map(clubhead::read) {
        *counts.entry(r.club).or_insert(0usize) += 1
    }
    let mut heads = json!({});
    for key in HEADS {
        let name = choices[key].as_str().ok_or("missing head choice")?;
        heads[key] = serde_json::to_value(response::fit(key, name, &x, &y)?)?;
    }
    let flight = flight_models(history, &rows, through)?;
    Ok(
        json!({"schema":SCHEMA,"through":through,"generation_only":true,"coverage":response_study::coverage(&all),
        "supported_by_club":counts,"choices":choices,"heads":heads,
        "control":control(&rows,false)?,"partial":control(&rows,true)?,
        "flight":flight}),
    )
}

pub fn fit(folder: &Path, paths: &Path, through: &str, choices: &Path, out: &Path) -> Result<()> {
    if out.exists() {
        return Err("choose a new fit directory".into());
    }
    let summary: Value = serde_json::from_slice(&fs::read(folder.join("summary.json"))?)?;
    let shots = fs::read_to_string(folder.join("shots.jsonl"))?;
    verified(shots.as_bytes(), &summary["shots_sha256"], "shots.jsonl")?;
    let mut rows = shots
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<serde_json::Result<Vec<_>>>()?;
    let mut seen = BTreeSet::new();
    for r in &rows {
        if !seen.insert(r["key"].as_str().ok_or("missing shot id")?) {
            return Err("duplicate shot id".into());
        }
    }
    let total = rows.len();
    if total != summary["total"] {
        return Err("unexpected evidence count".into());
    }
    join(&mut rows, paths, &summary["sources_sha256"])?;
    let plan = subset(&mut rows, through)?;
    let choices: Value = serde_json::from_slice(&fs::read(choices)?)?;
    let model = train(&rows, &plan, through, &choices)?;
    let bytes = serde_json::to_vec(&model)?;
    let receipt = json!({"schema":SCHEMA,"trainer":"lead-rust-v1","through":through,"fit_sha256":digest(&bytes),
        "shots_sha256":summary["shots_sha256"],"sources_sha256":summary["sources_sha256"],
        "included":rows.len(),"excluded_after_cutoff":total-rows.len(),
        "complete":model["control"]["rows"],"velocity_including_partial":model["partial"]["rows"],
        "air":model["flight"]["air"]["rows"],"ground":model["flight"]["ground"]["rows"],
        "choices":choices,"supported_by_club":model["supported_by_club"]});
    fs::create_dir(out)?;
    save(&out.join("fit.json"), &bytes)?;
    save(
        &out.join("receipt.json"),
        &serde_json::to_vec_pretty(&receipt)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cutoff_and_partial_spin() {
        let mut rows = vec![
            json!({"date":"2026-01-01","launch":{"speed_mph":90.,"elevation_deg":11.,"direction_deg":0.,"spin_rpm":9000.}}),
            json!({"date":"2026-01-03"}),
        ];
        assert!(subset(&mut rows, "2026-01-02").is_err());
        let plan = subset(&mut rows, "2026-01-01").unwrap();
        assert_eq!(rows.len(), 1);
        assert!(!plan.contains_key("2026-01-03"));
        let y = partial(&rows[0]).unwrap();
        assert_eq!(y[..3], [90., 11., 0.]);
        assert!(y[3..].iter().all(|v| v.is_nan()));
    }
}
