//! Whole-date comparisons of launch, airborne motion and rollout. The same
//! fitted models serve isolated tests and connected, delivery-only inference.
use super::{
    aero, air, clubhead, contact, evidence,
    response_study::{self as stats, Attempt, Plan, Reading, Stage},
    run::{project, save},
    scene_fit,
    study::{digest, join, verified},
    turf, Launch,
};
use crate::source::Folds;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

mod archive;
mod compare;
mod evaluation;
#[cfg(test)]
mod tests;
pub use archive::run;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Rows<'a> = [&'a Attempt<'a>];
type Prediction = Option<Launch>;
type Flight = [f64; 6];
type Surface = [f64; 11];

const STAGES: [Stage; 3] = [Stage::Impact, Stage::Air, Stage::Ground];
const SEEDS: [u64; 3] = [11, 29, 47];
const ARCH: &str = "dimple-architecture-v1";
const HYBRID: &str = "dimple-hybrid-v1";

impl Stage {
    fn key(self) -> &'static str {
        match self {
            Self::Impact => "impact",
            Self::Air => "air",
            Self::Ground => "ground",
            Self::Velocity => "velocity_only",
            Self::Total => "total",
        }
    }

    fn control(self) -> &'static str {
        match self {
            Self::Impact => "contact_gear",
            Self::Air => "rbf_ridge",
            Self::Ground => "conditioned_turf_soft",
            _ => unreachable!(),
        }
    }

    fn variants(self, architecture: bool) -> Vec<(String, u64)> {
        if architecture {
            let models = match self {
                Self::Impact => contact::ARCH,
                Self::Air => aero::ARCH,
                Self::Ground => turf::ARCH,
                _ => unreachable!(),
            };
            let mut out = vec![(self.control().into(), SEEDS[0])];
            for &(name, deterministic) in models {
                for &seed in &SEEDS[..if deterministic { 1 } else { SEEDS.len() }] {
                    out.push((name.into(), seed));
                }
            }
            out
        } else {
            let models = match self {
                Self::Impact => contact::HYBRID,
                Self::Air => &air::NAMES,
                Self::Ground => turf::HYBRID,
                _ => unreachable!(),
            };
            let mut out: Vec<_> = models.iter().map(|n| (n.to_string(), SEEDS[0])).collect();
            if self == Self::Impact {
                for &name in models {
                    if !matches!(name, "physics" | "unfit") {
                        out.push((format!("{name}+velocity"), SEEDS[0]));
                    }
                }
            }
            out
        }
    }

    fn pool<'a>(self, rows: &Rows<'a>) -> Vec<&'a Attempt<'a>> {
        rows.iter()
            .copied()
            .filter(|r| match self {
                Self::Impact => r.impact.is_some(),
                Self::Air => r.air.is_some(),
                Self::Ground | Self::Total => r.ground,
                Self::Velocity => r.impact.is_none() && r.raw["impact_velocity_candidate"] == true,
            })
            .collect()
    }

    fn target(self, r: &Attempt<'_>) -> Result<Launch> {
        Ok(match self {
            Self::Impact => r.impact.ok_or("missing launch label")?,
            Self::Velocity => scene_fit::partial(r.raw)?,
            Self::Air => r.air.ok_or("missing flight label")?.1,
            Self::Ground | Self::Total => {
                let total = r.raw["normalized"][10].as_f64().ok_or("missing total")?;
                scalar(if self == Self::Ground {
                    total - r.air.ok_or("missing carry")?.1[0]
                } else {
                    total
                })
            }
        })
    }
}

fn scalar(x: f64) -> Launch {
    [x, 0., 0., 0., 0.]
}
fn first(v: Flight) -> Launch {
    [v[0], v[1], v[2], v[3], v[4]]
}
fn surface(x: Launch, y: Launch, speed: f64) -> Surface {
    [
        x[0], x[1], x[2], x[3], x[4], y[0], y[1], y[2], y[3], y[4], speed,
    ]
}

fn base_choices() -> Value {
    json!({"impact":Stage::Impact.control(),"air":Stage::Air.control(),"ground":Stage::Ground.control()})
}

fn physics() -> Value {
    json!({"models":{
        "impact":{"variant":"physics","state":{"name":"physics"}},
        "air":{"variant":"physics","state":air::Model::physics()},
        "ground":{"variant":"fairway","state":{"name":"fairway","weights":([0.;4])}}
    }})
}

// Only valid rows reach a model. Scatter its results into the original
// positions, including unsupported launches and failed upstream predictions.
fn scatter<X, Y>(
    inputs: impl Iterator<Item = Option<X>>,
    predict: impl FnOnce(&[X]) -> std::result::Result<Vec<Option<Y>>, String>,
) -> Result<Vec<Option<Y>>> {
    let mut data = Vec::new();
    let mut indices = Vec::new();
    let mut result = Vec::new();
    for (i, x) in inputs.enumerate() {
        result.push(None);
        if let Some(x) = x {
            data.push(x);
            indices.push(i);
        }
    }
    if !data.is_empty() {
        let preds = predict(&data)?;
        if preds.len() != indices.len() {
            return Err("prediction count mismatch".into());
        }
        for (i, y) in indices.into_iter().zip(preds) {
            result[i] = y;
        }
    }
    Ok(result)
}

fn fly(state: &Value, launch: &[Prediction]) -> Result<Vec<Option<Flight>>> {
    scatter(
        launch.iter().map(|p| p.filter(|x| air::valid_launch(*x))),
        |xs| aero::predict(state, xs),
    )
}

/// Isolated ground trials use supplied geometry. Only terminal speed is
/// inferred from launch, using an air law trained outside the held-out fold.
fn landings(rows: &Rows<'_>, law: &Value) -> Result<Vec<Option<Surface>>> {
    let launches: Vec<_> = rows.iter().map(|r| r.air.map(|p| p.0)).collect();
    let flights = fly(&law["state"], &launches)?;
    Ok(rows
        .iter()
        .zip(flights)
        .map(|(r, f)| {
            let (x, y) = r.air?;
            Some(surface(x, y, f?[5])).filter(turf::supported)
        })
        .collect())
}

fn fit(stage: Stage, name: &str, seed: u64, rows: &Rows<'_>, law: Option<&Value>) -> Result<Value> {
    let mut pool = stage.pool(rows);
    let partial = name.ends_with("+velocity");
    if partial {
        // Preserve the original ordering for the bounded kernel dictionary.
        pool = rows
            .iter()
            .copied()
            .filter(|r| r.raw["impact_velocity_candidate"] == true)
            .collect();
    }
    let mut ground = vec![];
    match stage {
        Stage::Impact => pool.retain(|r| clubhead::read(r.raw).is_some()),
        Stage::Air => pool.retain(|r| air::valid_launch(r.air.unwrap().0)),
        Stage::Ground => {
            let values = landings(&pool, law.ok_or("missing terminal speed law")?)?;
            let mut positions = values.into_iter();
            pool.retain(|_| {
                if let Some(Some(value)) = positions.next() {
                    ground.push(value);
                    true
                } else {
                    false
                }
            });
        }
        _ => unreachable!(),
    }
    let days: Vec<_> = pool.iter().map(|r| r.date.to_owned()).collect();
    let dates: BTreeSet<_> = days.iter().collect();
    if dates.len() < 2 {
        return Err(format!("{} requires two supported training dates", stage.key()).into());
    }
    let y = pool
        .iter()
        .map(|r| {
            if partial && r.impact.is_none() {
                Stage::Velocity.target(r)
            } else {
                stage.target(r)
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let state = match stage {
        Stage::Impact => contact::fit(
            name.trim_end_matches("+velocity"),
            seed,
            &inputs(&pool),
            &y,
            &days,
        )?,
        Stage::Air => aero::fit(
            name,
            seed,
            &pool.iter().map(|r| r.air.unwrap().0).collect::<Vec<_>>(),
            &y,
            &days,
        )?,
        Stage::Ground => turf::fit(
            name,
            seed,
            &ground,
            &y.iter().map(|x| x[0]).collect::<Vec<_>>(),
            &days,
        )?,
        _ => unreachable!(),
    };
    Ok(json!({"variant":name,"seed":seed,"rows":pool.len(),"dates":dates,"state":state}))
}

fn inputs(rows: &Rows<'_>) -> Vec<Value> {
    rows.iter().map(|r| r.inputs()).collect()
}

fn predict(
    stage: Stage,
    model: &Value,
    rows: &Rows<'_>,
    law: Option<&Value>,
) -> Result<Vec<Prediction>> {
    let state = &model["state"];
    Ok(match stage {
        Stage::Impact | Stage::Velocity => contact::predict(state, &inputs(rows))?,
        Stage::Air => fly(
            state,
            &rows.iter().map(|r| r.air.map(|p| p.0)).collect::<Vec<_>>(),
        )?
        .into_iter()
        .map(|x| x.map(first))
        .collect(),
        Stage::Ground => {
            let x = landings(rows, law.ok_or("missing ground calibration")?)?;
            scatter(x.into_iter(), |xs| turf::predict(state, xs, false))?
                .into_iter()
                .map(|x| x.map(scalar))
                .collect()
        }
        _ => unreachable!(),
    })
}

struct Shot {
    launch: Prediction,
    flight: Prediction,
    rollout: Option<f64>,
}
impl Shot {
    fn total(&self) -> Option<f64> {
        Some(self.flight?[0] + self.rollout?)
    }
    fn record(self) -> Value {
        let mut out = json!({"rollout_yd":self.rollout,"total_yd":self.total()});
        for (stage, values) in [(Stage::Impact, self.launch), (Stage::Air, self.flight)] {
            for (i, &k) in stage.fields()[..5].iter().enumerate() {
                out[k] = json!(values.map(|x| x[i]));
            }
        }
        out
    }
}

fn pipeline(bundle: &Value, deliveries: &[Value]) -> Result<Vec<Shot>> {
    let m = &bundle["models"];
    let launch = contact::predict(&m["impact"]["state"], deliveries)?;
    if launch.len() != deliveries.len() {
        return Err("impact prediction count mismatch".into());
    }
    let flights = fly(&m["air"]["state"], &launch)?;
    let ground = &m["ground"];
    let smooth = bundle["schema"] == ARCH && ground["variant"] == Stage::Ground.control();
    let surfaces = launch.iter().zip(&flights).map(|(x, f)| {
        let y = (*f)?;
        Some(surface((*x)?, first(y), y[5])).filter(turf::supported)
    });
    let rolls = scatter(surfaces, |xs| turf::predict(&ground["state"], xs, smooth))?;
    Ok(launch
        .into_iter()
        .zip(flights)
        .zip(rolls)
        .map(|((launch, f), rollout)| Shot {
            launch,
            flight: f.map(first),
            rollout,
        })
        .collect())
}

fn readings<'a>(
    stage: Stage,
    rows: &Rows<'a>,
    base: &[Prediction],
    trial: &[Prediction],
) -> Result<Vec<Reading<'a, 2>>> {
    if base.len() != rows.len() || trial.len() != rows.len() {
        return Err("inconsistent prediction coverage".into());
    }
    rows.iter()
        .zip(base)
        .zip(trial)
        .map(|((r, &a), &b)| {
            Ok(Reading {
                raw: r.raw,
                date: r.date,
                target: stage.target(r)?,
                predictions: [a, b],
            })
        })
        .collect()
}

fn report(
    stage: Stage,
    rows: &Rows<'_>,
    base: &[Prediction],
    trial: &[Prediction],
) -> Result<Value> {
    let r = readings(stage, rows, base, trial)?;
    let mut reports = stats::report(stage, &r, ["control", "selected"]);
    let mut result = json!({"paired":reports["selected"]["paired"].take()});
    for k in ["control", "selected"] {
        result[k] =
            json!({"overall":reports[k]["overall"].take(),"groups":reports[k]["groups"].take()});
    }
    Ok(result)
}
