//! Whole-date contact comparison on normalized, quality-checked TrackMan rows.
//! The air control is fitted once per held-out fold and shared by every head.
//! A landing is paired only when the raw and normalized launches agree.

use super::{air, clubhead, response, Kernel, Launch, Response};
use crate::score::Metric;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub type Plan = BTreeMap<String, i32>;
pub(super) const HEADS: [&str; 3] = ["tsi3", "stealth_plus", "pro241"];
const CONTROL: &str = "contact_gear";
const COUNT: usize = 2 + response::VARIANTS.len();
type Predictions = [Option<Launch>; COUNT];
const IMPACT: [&str; 5] = [
    "speed_mph",
    "elevation_deg",
    "direction_deg",
    "spin_rpm",
    "axis_deg",
];
fn names() -> [&'static str; COUNT] {
    std::array::from_fn(|i| match i {
        0 => CONTROL,
        1 => "speed",
        _ => response::VARIANTS[i - 2],
    })
}

pub(super) struct Attempt<'a> {
    pub(super) raw: &'a Value,
    pub(super) date: &'a str,
    pub(super) fold: i32,
    pub(super) impact: Option<Launch>,
    pub(super) air: Option<(Launch, Launch)>,
    pub(super) ground: bool,
}

impl<'a> Attempt<'a> {
    pub(super) fn parse(raw: &'a Value, plan: &Plan) -> Result<Self, String> {
        Self::parse_split(raw, plan, false)
    }
    pub(super) fn parse_transfer(raw: &'a Value, plan: &Plan) -> Result<Self, String> {
        Self::parse_split(raw, plan, true)
    }
    fn parse_split(raw: &'a Value, plan: &Plan, transfer: bool) -> Result<Self, String> {
        let date = raw["date"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("missing date")?;
        let fold = *plan
            .get(date)
            .ok_or_else(|| format!("unmapped date {date}"))?;
        if transfer && fold != -1 {
            return Err("expected transfer dates only".into());
        }
        if !transfer && fold < 0 {
            return Err("remove transfer dates before fitting".into());
        }
        let mut impact = None;
        if raw["impact_full_candidate"] == true {
            let mut labels = [0.; 5];
            for (field, value) in IMPACT.into_iter().zip(&mut labels) {
                *value = raw["launch"][field]
                    .as_f64()
                    .ok_or_else(|| format!("missing launch field {field}"))?;
            }
            impact = Some(labels);
        }
        let mut air = None;
        let mut ground = false;
        if !raw["normalized"].is_null() {
            let a = raw["normalized"]
                .as_array()
                .filter(|v| v.len() == 11)
                .ok_or("expected 11 normalized fields, possibly a null total")?;
            let mut inputs = [0.; 5];
            let mut labels = [0.; 5];
            for (v, field) in inputs.iter_mut().chain(&mut labels).zip(a) {
                *v = field
                    .as_f64()
                    .ok_or("incomplete normalized launch or flight")?;
            }
            if !a[10].is_null() && !a[10].is_number() {
                return Err("invalid normalized total".into());
            }
            ground = a[10].is_number();
            air = Some((inputs, labels));
        }
        Ok(Self {
            raw,
            date,
            fold,
            impact,
            air,
            ground,
        })
    }

    pub(super) fn paired_flight(&self) -> Option<Launch> {
        let (normalized, target) = self.air?;
        (self.ground
            && self
                .impact?
                .iter()
                .zip(normalized)
                .all(|(a, b)| (a - b).abs() <= 1e-5))
        .then_some(target)
    }

    pub(super) fn inputs(&self) -> Value {
        let delivery =
            serde_json::from_value::<crate::source::Delivery>(self.raw["delivery"].clone()).ok();
        json!({"club": self.raw["club"], "hand": self.raw["hand"], "delivery": delivery})
    }
}

pub(super) fn coverage(rows: &[&Attempt<'_>]) -> Value {
    let mut hands = BTreeMap::new();
    let mut status = BTreeMap::new();
    for r in rows {
        if r.impact.is_some() {
            *hands
                .entry(r.raw["hand"].as_str().unwrap_or("None"))
                .or_insert(0usize) += 1;
        }
        let inferred = match (r.air, r.ground) {
            (None, _) => "absent",
            (Some(_), true) => "complete",
            (Some(_), false) => "missing_total",
        };
        *status
            .entry(r.raw["reference_status"].as_str().unwrap_or(inferred))
            .or_insert(0usize) += 1;
    }
    json!({
        "attempts": rows.len(),
        "velocity": rows.iter().filter(|r| r.raw["velocity_candidate"] == true).count(),
        "impact_velocity": rows.iter().filter(|r| r.raw["impact_velocity_candidate"] == true).count(),
        "impact_hands": hands, "normalized": status,
        "impact": rows.iter().filter(|r| r.impact.is_some()).count(),
        "air": rows.iter().filter(|r| r.air.is_some()).count(),
        "ground": rows.iter().filter(|r| r.ground).count()
    })
}

pub(super) fn fit_air(train: &[&Attempt<'_>]) -> Result<air::Model, String> {
    let mut launches = vec![];
    let mut labels = vec![];
    let mut days = BTreeSet::new();
    for row in train {
        if let Some((launch, target)) = row.air.filter(|(launch, _)| air::valid_launch(*launch)) {
            days.insert(row.date);
            launches.push(launch);
            labels.push(target);
        }
    }
    if days.len() < 2 {
        return Err("air needs more supported training dates".into());
    }
    air::fit(&launches, &labels)
}

fn fit_head(key: &str, train: &[&Attempt<'_>]) -> Result<Vec<Response>, String> {
    let (inputs, labels): (Vec<_>, Vec<_>) = train
        .iter()
        .filter_map(|r| r.impact.map(|y| (r.inputs(), y)))
        .unzip();
    response::fit_all(key, &inputs, &labels)
}

struct Comparison {
    launches: Vec<Predictions>,
    flights: Vec<Predictions>,
}

fn compare(
    states: &[Response],
    law: Option<&air::Model>,
    control: Option<&Kernel>,
    inputs: &[Value],
    joint: &[usize],
) -> Result<Comparison, String> {
    if !states
        .iter()
        .map(|s| s.variant.as_str())
        .eq(response::VARIANTS)
    {
        return Err("expected all response variants in order".into());
    }
    let base = &states[0].base;
    let speed = clubhead::Model {
        key: base.key.clone(),
        variant: base.variant.clone(),
        fractions: base.fractions,
        control: Some(base.control.clone()),
        residual: base.residual.clone(),
    };
    let mut launches = vec![[None; COUNT]; inputs.len()];
    let speeds = clubhead::predict(&speed, inputs)?;
    for ((row, raw), y) in launches.iter_mut().zip(inputs).zip(speeds) {
        if let Some(r) = clubhead::read(raw) {
            row[0] = r.control(control.unwrap_or(&base.control))?;
        }
        row[1] = y;
    }
    for (i, state) in states.iter().enumerate() {
        let results = response::predict(state, inputs)?;
        for (row, y) in launches.iter_mut().zip(results) {
            row[i + 2] = y;
        }
    }
    let mut flights = vec![];
    if !joint.is_empty() {
        let batch: Vec<_> = joint.iter().flat_map(|&i| launches[i]).collect();
        let predicted = air::predict(law.ok_or("missing fold air model")?, &batch)?;
        if predicted.len() != batch.len() {
            return Err("misaligned air predictions".into());
        }
        flights.extend_from_slice(predicted.as_chunks::<COUNT>().0);
    }
    Ok(Comparison { launches, flights })
}

pub(super) struct Reading<'a, const N: usize> {
    pub(super) raw: &'a Value,
    pub(super) date: &'a str,
    pub(super) target: Launch,
    pub(super) predictions: [Option<Launch>; N],
}

#[derive(Default)]
struct Trials<'a> {
    impact: Vec<Reading<'a, COUNT>>,
    air: Vec<Reading<'a, COUNT>>,
}

impl<'a> Trials<'a> {
    fn add(&mut self, test: &[&Attempt<'a>], comparison: Comparison) -> Result<(), String> {
        if comparison.launches.len() != test.len() {
            return Err("misaligned impact predictions".into());
        }
        let mut flights = comparison.flights.into_iter();
        for (r, predictions) in test.iter().zip(comparison.launches) {
            let (raw, date) = (r.raw, r.date);
            self.impact.push(Reading {
                raw,
                date,
                target: r.impact.ok_or("missing impact target")?,
                predictions,
            });
            if let Some(target) = r.paired_flight() {
                let predictions = flights.next().ok_or("missing paired flight")?;
                self.air.push(Reading {
                    raw,
                    date,
                    target,
                    predictions,
                });
            }
        }
        if flights.next().is_some() {
            return Err("unexpected extra flight".into());
        }
        Ok(())
    }
}

/// Score every development impact once out of fold. Rows use the joined evidence
/// schema: raw launch and delivery plus normalized launch, flight and optional total.
/// All rows for a date must share the same nonnegative fold. Never pass transfer rows.
pub fn development(rows: &[Value], plan: &Plan) -> Result<Value, String> {
    development_with(
        rows,
        plan,
        fit_air,
        fit_head,
        |models, law, inputs, joint| compare(models, law, None, inputs, joint),
    )
}

fn development_with<A, H>(
    rows: &[Value],
    plan: &Plan,
    mut fit_law: impl FnMut(&[&Attempt<'_>]) -> Result<A, String>,
    mut fit_models: impl FnMut(&str, &[&Attempt<'_>]) -> Result<H, String>,
    mut evaluate: impl FnMut(&H, Option<&A>, &[Value], &[usize]) -> Result<Comparison, String>,
) -> Result<Value, String> {
    let data = rows
        .iter()
        .map(|r| Attempt::parse(r, plan))
        .collect::<Result<Vec<_>, _>>()?;
    let folds: BTreeSet<_> = data
        .iter()
        .filter(|r| r.impact.is_some())
        .map(|r| r.fold)
        .collect();
    if folds.len() < 3 {
        return Err("need at least three development folds".into());
    }
    let mut scores: [Trials; HEADS.len()] = std::array::from_fn(|_| Trials::default());
    for fold in folds {
        let (test, train): (Vec<_>, Vec<_>) = data.iter().partition(|r| r.fold == fold);
        let mut law = None;
        for (key, trials) in HEADS.into_iter().zip(&mut scores) {
            let club = clubhead::target(key, "speed")?;
            let valid: Vec<_> = test
                .iter()
                .copied()
                .filter(|r| r.raw["club"] == club && r.impact.is_some())
                .collect();
            if valid.is_empty() {
                continue;
            }
            let joint: Vec<_> = valid
                .iter()
                .enumerate()
                .filter_map(|(i, r)| r.paired_flight().map(|_| i))
                .collect();
            if law.is_none() && !joint.is_empty() {
                law = Some(fit_law(&train)?);
            }
            let fitted = fit_models(key, &train)?;
            let inputs: Vec<_> = valid.iter().map(|r| r.inputs()).collect();
            let compared = evaluate(&fitted, law.as_ref(), &inputs, &joint)?;
            trials.add(&valid, compared)?;
        }
    }
    summarize(&data, scores)
}

/// The Rust-trained controls and responses are recorded together. A transfer
/// replay must use this snapshot without fitting on any of the later dates.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Frozen {
    last_date: String,
    air: air::Model,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    control: Option<Kernel>,
    heads: BTreeMap<String, Vec<Response>>,
}

impl Frozen {
    fn models(&self, key: &str) -> Result<&[Response], String> {
        let states = self.heads.get(key).ok_or("missing frozen head")?;
        if states.iter().any(|s| {
            s.base.key != key || s.base.variant != "speed" || s.base.control.name != CONTROL
        }) {
            return Err("mismatched frozen response".into());
        }
        Ok(states)
    }

    /// Obtain the standalone development fit for the selected response variant.
    pub fn state_for(&self, key: &str, variant: &str) -> Result<&Response, String> {
        let model = self
            .models(key)?
            .iter()
            .find(|s| s.variant == variant)
            .ok_or("unknown response variant")?;
        response::predict(model, &[])?;
        Ok(model)
    }
}

/// Refit on development dates after model selection. The full variant family
/// is retained for paired transfer diagnostics, as in the original study.
pub fn freeze(dev: &[Value], plan: &Plan) -> Result<Frozen, String> {
    freeze_inner(dev, plan, None)
}

/// Refit the responses, keeping the archived control and air model fixed for
/// transfer. The caller must verify the reference file digest before loading.
pub fn freeze_with_reference(
    dev: &[Value],
    plan: &Plan,
    reference: &Value,
) -> Result<Frozen, String> {
    freeze_inner(dev, plan, Some(reference))
}

pub(super) fn reference_controls(
    train: &[&Attempt<'_>],
    reference: &Value,
) -> Result<(Kernel, air::Model), String> {
    let days: BTreeSet<_> = train.iter().map(|r| r.date).collect();
    let last = *days.last().ok_or("no development dates")?;
    if reference["last_date"] != last || train.iter().any(|r| r.fold < 0) {
        return Err("mismatched development dates".into());
    }
    let controls = &reference["models"];
    for (stage, name) in [("impact", CONTROL), ("air", "rbf_ridge")] {
        let model = &controls[stage];
        let dates = model["dates"].as_array().ok_or("missing control dates")?;
        if model["variant"] != name
            || model["state"]["name"] != name
            || dates.is_empty()
            || dates
                .iter()
                .any(|d| d.as_str().is_none_or(|date| !days.contains(date)))
        {
            return Err("mismatch in frozen controls or training dates".into());
        }
    }
    let control = Kernel::deserialize(&controls["impact"]["state"]).map_err(|e| e.to_string())?;
    let law = air::Model::deserialize(&controls["air"]["state"]).map_err(|e| e.to_string())?;
    Ok((control, law))
}

fn freeze_inner(dev: &[Value], plan: &Plan, reference: Option<&Value>) -> Result<Frozen, String> {
    let data = dev
        .iter()
        .map(|r| Attempt::parse(r, plan))
        .collect::<Result<Vec<_>, _>>()?;
    let train: Vec<_> = data.iter().collect();
    let last_date = train
        .iter()
        .map(|r| r.date)
        .max()
        .ok_or("empty development set")?
        .to_owned();
    let (control, air) = if let Some(reference) = reference {
        let (kernel, air) = reference_controls(&train, reference)?;
        (Some(kernel), air)
    } else {
        (None, fit_air(&train)?)
    };
    let mut heads = BTreeMap::new();
    for key in HEADS {
        heads.insert(key.to_owned(), fit_head(key, &train)?);
    }
    Ok(Frozen {
        last_date,
        air,
        control,
        heads,
    })
}

/// Replay a frozen development fit on strictly later dates marked -1.
/// Pass ISO calendar dates so the training cutoff is unambiguous.
pub fn transfer(later: &[Value], plan: &Plan, model: &Frozen) -> Result<Value, String> {
    let data = later
        .iter()
        .map(|r| Attempt::parse_transfer(r, plan))
        .collect::<Result<Vec<_>, _>>()?;
    if data.is_empty() || data.iter().any(|r| r.date <= model.last_date.as_str()) {
        return Err("expected transfer rows after the last training date".into());
    }
    if model.air.name != "rbf_ridge" {
        return Err("unexpected frozen air control".into());
    }
    let mut scores: [Trials; HEADS.len()] = std::array::from_fn(|_| Trials::default());
    for (key, trials) in HEADS.into_iter().zip(&mut scores) {
        let states = model.models(key)?;
        let club = clubhead::target(key, "speed")?;
        let test: Vec<_> = data
            .iter()
            .filter(|r| r.raw["club"] == club && r.impact.is_some())
            .collect();
        let joint: Vec<_> = test
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.paired_flight().map(|_| i))
            .collect();
        let inputs: Vec<_> = test.iter().map(|r| r.inputs()).collect();
        trials.add(
            &test,
            compare(
                states,
                Some(&model.air),
                model.control.as_ref(),
                &inputs,
                &joint,
            )?,
        )?;
    }
    summarize(&data, scores)
}

fn summarize(data: &[Attempt<'_>], scores: [Trials<'_>; HEADS.len()]) -> Result<Value, String> {
    let mut result = json!({"coverage":coverage(&data.iter().collect::<Vec<_>>()), "heads":{}});
    for (key, trials) in HEADS.into_iter().zip(scores) {
        let club = clubhead::target(key, "speed")?;
        let rows: Vec<_> = data.iter().filter(|r| r.raw["club"] == club).collect();
        if trials.impact.len() != rows.iter().filter(|r| r.impact.is_some()).count() {
            return Err("each shot must be evaluated exactly once".into());
        }
        let mut summary = json!({"club": club, "attempts": rows.len(), "coverage":coverage(&rows),
            "same_launch": trials.air.len()});
        if !trials.impact.is_empty() {
            summary["impact"] = report(Stage::Impact, &trials.impact, names());
        }
        if !trials.air.is_empty() {
            summary["air"] = report(Stage::Air, &trials.air, names());
        }
        result["heads"][key] = summary;
    }
    Ok(result)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Stage {
    Velocity,
    Ground,
    Total,
    Impact,
    Air,
}

impl Stage {
    pub(super) fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Impact => &IMPACT,
            Self::Velocity => &IMPACT[..3],
            Self::Ground => &["rollout_yd"],
            Self::Total => &["total_yd"],
            Self::Air => &[
                "carry_yd",
                "carry_side_yd",
                "max_height_ft",
                "hang_time_s",
                "landing_angle_deg",
                "landing_yd",
            ],
        }
    }

    fn errors(self, prediction: Launch, target: Launch) -> [f64; 6] {
        let mut e = [0.; 6];
        for i in 0..5 {
            e[i] = prediction[i] - target[i];
        }
        if matches!(self, Self::Impact | Self::Velocity) {
            for i in [2, 4] {
                e[i] = (e[i] + 180.).rem_euclid(360.) - 180.;
            }
        } else if self == Self::Air {
            // Carry is radial. Reconstruct the downrange coordinate before
            // combining forward and lateral errors into a first-landing miss.
            let forward = |z: Launch| (z[0].powi(2) - z[1].powi(2)).max(0.).sqrt();
            e[5] = (forward(prediction) - forward(target)).hypot(e[1]);
        }
        e
    }

    fn loss(self, errors: [f64; 6]) -> f64 {
        let scales = match self {
            Self::Impact => [3., 1., 1., 600., 4.],
            Self::Ground | Self::Total => return errors[0].abs() / 3.,
            Self::Velocity => {
                return (errors[0].abs() / 3. + errors[1].abs() + errors[2].abs()) / 3.
            }
            Self::Air => [1., 1., 4., 0.2, 3.],
        };
        let mean = errors
            .iter()
            .zip(scales)
            .map(|(v, s)| v.abs() / s)
            .sum::<f64>()
            / 5.;
        if matches!(self, Self::Impact | Self::Velocity) {
            mean
        } else {
            0.5 * (mean + errors[5])
        }
    }
}

pub(super) fn metrics<const N: usize>(stage: Stage, rows: &[&Reading<'_, N>], i: usize) -> Value {
    let mut columns: [Metric; 6] = Default::default();
    let mut reads = 0;
    for r in rows {
        if let Some(pred) = r.predictions[i] {
            reads += 1;
            for (column, error) in columns.iter_mut().zip(stage.errors(pred, r.target)) {
                column.add(Some(error), Some(0.));
            }
        }
    }
    let mut summary = json!({"n":rows.len(), "reads":reads, "no_reads":rows.len()-reads});
    if reads > 0 {
        for (&name, column) in stage.fields().iter().zip(columns) {
            let mut stats = column.report(None);
            stats.as_object_mut().unwrap().retain(|k, _| {
                matches!(k.as_str(), "mae" | "median" | "p90")
                    || (k == "bias" && name != "landing_yd")
            });
            summary[name] = stats;
        }
    }
    summary
}

pub(super) fn objective<const N: usize>(
    stage: Stage,
    rows: &[Reading<'_, N>],
    i: usize,
) -> Option<f64> {
    let mut days = BTreeMap::<_, (f64, usize)>::new();
    let mut losses = Metric::default();
    for r in rows {
        if let Some(pred) = r.predictions[i] {
            let value = stage.loss(stage.errors(pred, r.target));
            let (sum, n) = days.entry(r.date).or_default();
            *sum += value;
            *n += 1;
            losses.add(Some(value), Some(0.));
        }
    }
    if days.is_empty() {
        return None;
    }
    let date_mean = days.values().map(|(s, n)| *s / *n as f64).sum::<f64>() / days.len() as f64;
    let stats = losses.report(None);
    Some(0.5 * stats["mae"].as_f64()? + 0.35 * date_mean + 0.15 * stats["p90"].as_f64()?)
}

fn counts(delta: &[f64]) -> Value {
    let wins = delta.iter().filter(|&&x| x < 0.).count();
    let losses = delta.iter().filter(|&&x| x > 0.).count();
    let mean = (!delta.is_empty()).then(|| delta.iter().sum::<f64>() / delta.len() as f64);
    json!({"n":delta.len(),"wins":wins,"losses":losses,"ties":delta.len()-wins-losses,"mean_yd":mean})
}

pub(super) fn paired<const N: usize>(stage: Stage, rows: &[Reading<'_, N>], i: usize) -> Value {
    let mut common = vec![];
    let mut days = BTreeMap::<_, [f64; 6]>::new();
    let mut changes = vec![];
    let mut by_date = BTreeMap::<_, Vec<f64>>::new();
    for r in rows {
        let (Some(control), Some(candidate)) = (r.predictions[0], r.predictions[i]) else {
            continue;
        };
        common.push(r);
        let a = stage.errors(control, r.target);
        let b = stage.errors(candidate, r.target);
        let day = days.entry(r.date).or_default();
        for j in 0..day.len() {
            day[j] += b[j].abs() - a[j].abs();
        }
        if stage == Stage::Air {
            let delta = b[5] - a[5];
            changes.push(delta);
            by_date.entry(r.date).or_default().push(delta);
        }
    }
    let mut pair =
        json!({"control": metrics(stage,&common,0),"candidate":metrics(stage,&common,i)});
    if !common.is_empty() {
        pair["dates"] = json!(days.len());
        for (j, &field) in stage.fields().iter().enumerate() {
            pair["dates_better"][field] = json!(days.values().filter(|d| d[j] < 0.).count());
        }
    }
    let mut result = json!({"paired":pair});
    if stage == Stage::Air {
        let mut delta = counts(&changes);
        delta["dates"] = json!(by_date
            .iter()
            .map(|(&d, values)| (d, counts(values)))
            .collect::<BTreeMap<_, _>>());
        result["landing_delta"] = delta;
    }
    result
}

fn region(row: &Value) -> String {
    let d = &row["delivery"];
    let (Some(x), Some(y)) = (d["toe_mm"].as_f64(), d["high_mm"].as_f64()) else {
        return "unknown".into();
    };
    let side = if x < -10. {
        "heel"
    } else if x > 10. {
        "toe"
    } else {
        "mid"
    };
    let height = if y < -8. {
        "low"
    } else if y > 8. {
        "high"
    } else {
        "mid"
    };
    format!("{side}/{height}")
}

pub(super) fn report<const N: usize>(
    stage: Stage,
    rows: &[Reading<'_, N>],
    names: [&str; N],
) -> Value {
    let all: Vec<_> = rows.iter().collect();
    let mut groups = BTreeMap::<String, Vec<_>>::new();
    for row in rows {
        for (key, label) in [
            ("date", row.date),
            (
                "activity",
                row.raw["activity"].as_str().unwrap_or("unknown"),
            ),
            ("club", row.raw["club"].as_str().unwrap_or("unknown")),
            ("offset", &region(row.raw)),
        ] {
            groups
                .entry(format!("{key}/{label}"))
                .or_default()
                .push(row);
        }
    }
    let mut result = json!({});
    for (i, name) in names.into_iter().enumerate() {
        let mut trial = paired(stage, rows, i);
        trial["overall"] = metrics(stage, &all, i);
        trial["objective"] = json!(objective(stage, rows, i));
        for (key, subset) in &groups {
            trial["groups"][key] = metrics(stage, subset, i);
        }
        result[name] = trial;
    }
    result
}

/// Select a response variant for one head using development metrics only.
/// Missing reads take priority over retaining speed, then combined loss.
/// The ranking preserves the original variant order as the final tie breaker.
pub fn select(summary: &Value) -> Result<(String, Value), String> {
    if !summary["air"].is_object() {
        return Err("no paired first landings".into());
    }
    let metric = |v: &Value| v.as_f64().ok_or("missing selection metric");
    let impact = &summary["impact"];
    let ceiling = metric(&impact["speed"]["overall"]["speed_mph"]["mae"])? + 0.10;
    let mut ranking = json!({});
    let mut best = None;
    for name in response::VARIANTS {
        let launch = &impact[name];
        let i = &launch["overall"];
        let f = &summary["air"][name]["overall"];
        if i["reads"].as_u64().unwrap_or(0) == 0 || f["reads"].as_u64().unwrap_or(0) == 0 {
            continue;
        }
        let speed = metric(&i["speed_mph"]["mae"])?;
        let loss = (metric(&launch["objective"])?
            + metric(&i["axis_deg"]["mae"])? / 4.
            + speed / 3.
            + metric(&f["landing_yd"]["mae"])? / 10.)
            / 4.;
        let missing = i["no_reads"]
            .as_u64()
            .ok_or("missing impact no-reads")?
            .checked_add(f["no_reads"].as_u64().ok_or("missing air no-reads")?)
            .ok_or("invalid no-read counts")?;
        let score = (missing, u8::from(speed > ceiling), loss);
        ranking[name] = json!(score);
        if best.is_none_or(|(_, v)| score < v) {
            best = Some((name, score));
        }
    }
    let (name, _) = best.ok_or("no scored candidates")?;
    Ok((name.into(), ranking))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::impact::clubhead::tests::sample;

    const LAUNCH: Launch = [120., 14., 1., 3200., 2.];
    const LANDING: Launch = [200., 4., 75., 5., 36.];

    fn examples() -> (Vec<Value>, Plan) {
        let mut plan = Plan::new();
        let rows = (0..6)
            .map(|i| {
                let club = if i % 2 == 0 { "Driver" } else { "7Iron" };
                let mut r = sample(club, [80. + f64::from(i), -4., 0., 0., 20., 0., 0.]);
                let date = format!("2026-01-0{}", i + 1);
                plan.insert(date.clone(), i / 2);
                r["date"] = json!(date);
                r["delivery"]["label"] = json!(500);
                r["impact_full_candidate"] = json!(true);
                r["launch"] = json!(IMPACT.into_iter().zip(LAUNCH).collect::<BTreeMap<_, _>>());
                r["normalized"] = json!([120., 14., 1., 3200., 2., 200., 4., 75., 5., 36., 215.]);
                r
            })
            .collect();
        (rows, plan)
    }

    #[test]
    fn grouped_date_isolation_for_both_impact_and_air() {
        let (rows, plan) = examples();
        let training = |train: &[&Attempt<'_>]| {
            train
                .iter()
                .map(|r| r.date.to_owned())
                .collect::<BTreeSet<_>>()
        };
        let mut air_fits = 0;
        let mut evaluations = 0;
        let mut result = development_with(
            &rows,
            &plan,
            |train| {
                air_fits += 1;
                Ok(training(train))
            },
            |_, train| Ok(training(train)),
            |head, air, inputs, joint| {
                evaluations += 1;
                assert_eq!(Some(head), air);
                assert_eq!(head.len(), 4);
                assert_eq!(inputs.len(), 1);
                assert_eq!(joint, [0]);
                let input = &inputs[0];
                assert!(input.get("date").is_none() && input.get("launch").is_none());
                assert!(input["delivery"].get("label").is_none());
                let index = input["delivery"]["club_mph"].as_f64().unwrap() as usize - 80;
                let fold = plan[rows[index]["date"].as_str().unwrap()];
                assert!(head.iter().all(|d| plan[d] != fold));
                Ok(Comparison {
                    launches: vec![[Some(LAUNCH); COUNT]],
                    flights: vec![[Some(LANDING); COUNT]],
                })
            },
        )
        .unwrap();
        assert_eq!(air_fits, 3);
        assert_eq!(evaluations, 9);
        for key in HEADS {
            let summary = &mut result["heads"][key];
            assert_eq!(summary["same_launch"], 3);
            assert_eq!(summary["air"]["combined"]["landing_delta"]["ties"], 3);
            assert_eq!(summary["impact"]["combined"]["paired"]["dates"], 3);
            assert_eq!(select(summary).unwrap().0, "combined");
            for name in response::VARIANTS {
                match name {
                    "joint" => summary["impact"][name]["objective"] = json!(0.1),
                    "axis" => summary["impact"][name]["overall"]["speed_mph"]["mae"] = json!(0.11),
                    _ => summary["air"][name]["overall"]["no_reads"] = json!(1),
                }
            }
            let (name, ranking) = select(summary).unwrap();
            assert_eq!(name, "joint");
            assert_eq!(ranking["axis"][1], 1);
            assert_eq!(ranking["joint"], json!([0, 0, 0.025]));
        }
    }

    #[test]
    fn forbid_transfer_fit() {
        let (mut rows, mut plan) = examples();
        rows.push(json!({"date":"later"}));
        plan.insert("later".into(), -1);
        let error = development_with::<(), ()>(
            &rows,
            &plan,
            |_| panic!("air fitted"),
            |_, _| panic!("head fitted"),
            |_, _, _, _| panic!("scored"),
        )
        .unwrap_err();
        assert!(error.contains("transfer"));
        assert!(freeze(&rows, &plan).err().unwrap().contains("transfer"));
        assert!(Attempt::parse_transfer(&rows[0], &plan).is_err());
        plan.remove("later");
        assert!(development(&rows, &plan).unwrap_err().contains("unmapped"));
    }

    #[test]
    fn paired_launch_masks_and_miss_geometry() {
        let (mut rows, plan) = examples();
        rows[1]["normalized"][10] = Value::Null;
        rows[2]["normalized"][4] = json!(2.00002);
        rows[3]["normalized"][1] = json!(14.000001);
        let paired: Vec<_> = rows
            .iter()
            .map(|r| Attempt::parse(r, &plan).unwrap().paired_flight().is_some())
            .collect();
        assert_eq!(paired, [true, false, false, true, true, true]);
        let raw = &rows[0];
        let side = [5., 3., 0., 0., 0.];
        let straight = [5., 0., 0., 0., 0.];
        let cases = [
            Reading {
                raw,
                date: "day1",
                target: straight,
                predictions: [Some(side), Some(straight)],
            },
            Reading {
                raw,
                date: "day2",
                target: side,
                predictions: [Some(side), None],
            },
        ];
        let scored = report(Stage::Air, &cases, ["control", "trial"]);
        let trial = &scored["trial"];
        assert_eq!(trial["overall"]["no_reads"], 1);
        assert_eq!(trial["paired"]["control"]["reads"], 1);
        assert_eq!(trial["landing_delta"]["wins"], 1);
        assert_eq!(trial["paired"]["dates_better"]["landing_yd"], 1);
        assert!(
            (trial["landing_delta"]["mean_yd"].as_f64().unwrap() + 10_f64.sqrt()).abs() < 1e-10
        );
        let error = Stage::Impact.errors([0., 0., 179., 0., -179.], [0., 0., -179., 0., 179.]);
        assert_eq!((error[2], error[4]), (-2., 2.));
    }

    #[test]
    fn native_fit_and_frozen_replay() {
        let (mut rows, mut plan) = examples();
        let physics = air::fit_named("physics", &[], &[]).unwrap();
        for r in &mut rows {
            let launch = clubhead::read(r)
                .unwrap()
                .nominal()
                .contact([0.; 5])
                .unwrap();
            let landing = air::predict(&physics, &[Some(launch)]).unwrap()[0].unwrap();
            r["launch"] = json!(IMPACT.into_iter().zip(launch).collect::<BTreeMap<_, _>>());
            r["normalized"] = json!(launch
                .into_iter()
                .chain(landing)
                .chain([landing[0] + 5.])
                .collect::<Vec<_>>());
        }
        let report = development(&rows, &plan).unwrap();
        for key in HEADS {
            let summary = &report["heads"][key];
            assert_eq!(summary["same_launch"], 3);
            assert_eq!(summary["impact"][CONTROL]["overall"]["reads"], 3);
            assert_eq!(summary["air"]["combined"]["overall"]["reads"], 3);
            assert!(select(summary).is_ok());
        }
        let model = freeze(&rows, &plan).unwrap();
        let frozen: Frozen = serde_json::from_slice(&serde_json::to_vec(&model).unwrap()).unwrap();
        let driver = frozen.state_for("tsi3", "combined").unwrap();
        assert!(response::predict(driver, &rows[..1]).unwrap()[0].is_some());
        assert!(frozen.state_for("tsi3", "missing").is_err());
        assert!(frozen.state_for("unknown", "combined").is_err());
        assert!(transfer(&rows, &plan, &frozen).is_err());
        for r in &mut rows {
            r["date"] = json!("2026-02-01");
        }
        plan.insert("2026-02-01".into(), -1);
        let later = transfer(&rows, &plan, &frozen).unwrap();
        assert_eq!(
            later["heads"]["tsi3"]["impact"]["combined"]["overall"]["reads"],
            3
        );
        assert_eq!(
            later["heads"]["pro241"]["air"]["speed"]["overall"]["reads"],
            3
        );
        plan.insert("2026-02-01".into(), 0);
        assert!(transfer(&rows, &plan, &frozen).is_err());
    }
}
