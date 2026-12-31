//! Frozen comparisons use the complete earlier dates and the development
//! corpus. Crossed measurements are counterfactual controls only.
use super::*;
use crate::{impact::evaluation::contact_history, npz::Writer};
use jiff::civil::Date;
use std::{collections::BTreeSet, fs};

pub struct Study {
    pub report: Value,
    pub id: Vec<i64>,
    pub spin: Predictions,
    pub landing: Predictions,
}

impl Study {
    pub fn save(&self, output: &Path) -> Result<()> {
        let mut dir = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir.mode(0o700);
        }
        dir.create(output).map_err(|e| e.to_string())?;
        for (name, panel) in [("spin", &self.spin), ("landing", &self.landing)] {
            let mut writer = Writer::create(&output.join(format!("{name}.npz")))?;
            writer.integers("id", &self.id)?;
            for (key, pred) in panel {
                writer.rows(key, pred)?;
            }
            writer.finish()?;
        }
        let summary = serde_json::to_string_pretty(&self.report).map_err(|e| e.to_string())?;
        fs::write(output.join("summary.json"), format!("{summary}\n")).map_err(|e| e.to_string())
    }
}

pub(super) fn history(
    path: &Path,
    before: &str,
    require_measurement: bool,
) -> Result<(Vec<Date>, Data)> {
    let rows = contact_history(
        path,
        before.parse().map_err(|_| "invalid evaluation date")?,
        require_measurement,
    )
    .map_err(|e| e.to_string())?;
    let mut dates = Vec::new();
    let mut data = Data::default();
    for row in rows {
        dates.push(row.day);
        data.x.push(std::array::from_fn(|i| row.values[i]));
        data.y.push([row.values[10], row.values[11]]);
    }
    Ok((dates, data))
}

pub fn date_holdout(dates: &[Date], train: &Data) -> Result<Value> {
    let days = dates.iter().copied().collect::<BTreeSet<_>>();
    if dates.len() != train.x.len() || dates.len() != train.y.len() || days.len() < 2 {
        return Err("expected multiple complete contact dates".into());
    }
    let mut scores = json!({});
    for subset in Subset::ALL {
        let mut predictions = vec![[f64::NAN; 2]; dates.len()];
        for day in &days {
            let mut x = vec![];
            let mut y = vec![];
            let mut val = vec![];
            let mut idx = vec![];
            for (i, d) in dates.iter().enumerate() {
                if d == day {
                    idx.push(i);
                    val.push(train.x[i]);
                } else {
                    x.push(train.x[i]);
                    y.push(train.y[i]);
                }
            }
            for (i, p) in idx.into_iter().zip(estimate(&x, &y, subset, &val)?) {
                predictions[i] = p;
            }
        }
        scores[subset.name()] = score(&predictions, &train.y)?;
    }
    Ok(scores)
}

fn panels(
    s: &Session,
    train: &Data,
    sim: &Data,
    check: &Data,
) -> Result<BTreeMap<String, Predictions>> {
    let mut all = vec![];
    let mut cases = vec![];
    let mut push = |name: String, x: &[Inputs]| {
        let start = all.len();
        all.extend_from_slice(x);
        cases.push((name, start..all.len()));
    };
    push("phone".into(), &s.phone);
    push("reference".into(), &s.reference);
    for (name, columns) in [
        ("loft", 6..7),
        ("face", 7..8),
        ("orientation", 6..8),
        ("strike", 8..10),
        ("motion", 3..6),
        ("contact", 3..10),
    ] {
        let mut v = s.phone.clone();
        for (x, b) in v.iter_mut().zip(&s.reference) {
            x[columns.clone()].copy_from_slice(&b[columns.clone()]);
        }
        push(format!("swap_{name}"), &v);
    }
    let mut replay = s.phone.clone();
    for (x, motion) in replay.iter_mut().zip(&s.motion) {
        x[3..6].copy_from_slice(motion);
    }
    push("replay_motion".into(), &replay);
    push("simulated".into(), &check.x);
    let mut panels: BTreeMap<String, Predictions> = BTreeMap::new();
    for subset in Subset::ALL {
        let a = estimate(&train.x, &train.y, subset, &all)?;
        let b = estimate(&sim.x, &sim.y, subset, &all)?;
        let combined = a
            .iter()
            .zip(&b)
            .map(|(&p, &q)| blend(p, q))
            .collect::<Vec<_>>();
        for (source, output) in [("real", a), ("sim", b), ("blend", combined)] {
            for (name, range) in &cases {
                panels.entry(name.clone()).or_default().insert(
                    format!("{source}_{}", subset.name()),
                    output[range.clone()].to_vec(),
                );
            }
        }
    }
    Ok(panels)
}

pub(super) fn selected<T: Copy>(x: &[T], common: &[bool]) -> Vec<T> {
    x.iter()
        .zip(common)
        .filter_map(|(&v, &ok)| ok.then_some(v))
        .collect()
}

fn experiment(
    s: &Session,
    train: &Data,
    sim: &Data,
    check: &Data,
) -> Result<(Value, Predictions, Predictions)> {
    let mut panels = panels(s, train, sim, check)?;
    let mut direct = panels.remove("phone").unwrap();
    direct.insert("replay".into(), s.replay.clone());
    let legacy = panels
        .remove("replay_motion")
        .unwrap()
        .remove("real_motion")
        .unwrap();
    let fallback = legacy
        .iter()
        .zip(&direct["real_launch"])
        .map(|(a, b)| std::array::from_fn(|j| if a[j].is_finite() { a[j] } else { b[j] }))
        .collect();
    direct.insert("legacy_motion".into(), legacy);
    direct.insert("motion_fallback".into(), fallback);
    let mut controls = Predictions::new();
    for (name, p) in &panels {
        if name.starts_with("swap_") {
            controls.insert(name.clone(), p["real_full"].clone());
        }
    }
    controls.insert(
        "measured_rate".into(),
        s.truth
            .iter()
            .zip(&s.replay)
            .map(|(t, r)| [t[0], r[1]])
            .collect(),
    );
    controls.insert(
        "measured_axis".into(),
        s.truth
            .iter()
            .zip(&s.replay)
            .map(|(t, r)| [r[0], t[1]])
            .collect(),
    );
    controls.insert("measured_spin".into(), s.truth.clone());
    let mut report = json!({});
    for (k, p) in &panels["simulated"] {
        report["simulated"][k] = score(p, &check.y)?;
    }
    let mask = complete(s);
    let truth = selected(&s.truth, &mask);
    for (prefix, group) in [
        ("", &controls),
        ("tm_", &panels["reference"]),
        ("phone_", &direct),
    ] {
        for (k, p) in group {
            if k != "legacy_motion" {
                report["complete_contact"][format!("{prefix}{k}")] =
                    score(&selected(p, &mask), &truth)?;
            }
        }
    }
    Ok((report, direct, controls))
}

fn complete(s: &Session) -> Vec<bool> {
    s.phone
        .iter()
        .zip(&s.reference)
        .map(|(a, b)| a.iter().chain(b).all(|v| v.is_finite()))
        .collect()
}

/// An optional historical eight-input benchmark supplies its phone predictions
/// and a separate diagnostic report. It never enters training or the controls.
pub fn evaluate(
    history_path: &Path,
    session: &Session,
    root: &Path,
    split: &str,
    previous: Option<(Vec<Pair>, Value)>,
) -> Result<Study> {
    if !matches!(split, "dev" | "test") {
        return Err("expected dev or test".into());
    }
    session.validate()?;
    let (dates, train) = history(history_path, &session.day, false)?;
    let corpora = pilot(root, &["train", split])?;
    let (mut report, mut direct, controls) =
        experiment(session, &train, &corpora["train"], &corpora[split])?;
    if let Some((predictions, diagnostics)) = previous {
        direct.insert("hybrid".into(), predictions);
        report["hybrid"] = diagnostics;
    }
    for (k, p) in &direct {
        report["phone"][k] = score(p, &session.truth)?;
        report["vs_launch"][k] = paired(p, &direct["real_launch"], &session.truth)?;
        report["vs_replay"][k] = paired(p, &session.replay, &session.truth)?;
    }
    direct.extend(controls);
    let launch = |x: &[Inputs]| x.iter().map(|r| [r[0], r[1], r[2]]).collect::<Vec<_>>();
    let mut landing = spin_flights(&launch(&session.phone), &direct)?;
    let full = Predictions::from([("all_measured".into(), session.truth.clone())]);
    landing.extend(spin_flights(&launch(&session.reference), &full)?);
    let mask = complete(session);
    let common = selected(&session.landing, &mask);
    for (k, p) in &landing {
        report["flight"][k] = landing_scores(p, &session.landing)?;
        if k != "legacy_motion" {
            report["complete_flight"][k] = landing_scores(&selected(p, &mask), &common)?;
        }
    }
    report["attempts"] = json!(session.attempts);
    report["matched"] = json!(session.id.len());
    report["history"] = json!(train.x.len());
    report["days"] = json!(dates.iter().collect::<BTreeSet<_>>().len());
    report["simulation_split"] = json!(split);
    report["by_date"] = date_holdout(&dates, &train)?;
    Ok(Study {
        report,
        id: session.id.clone(),
        spin: direct,
        landing,
    })
}
