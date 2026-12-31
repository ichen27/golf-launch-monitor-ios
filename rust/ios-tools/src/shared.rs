//! Compare the two neural networks with Swift's saved Codable result. The
//! course event generator and native contact law remain independent oracles.
use super::*;
use crate::validation::VIEWS;
use serde::Deserialize;
use std::process::Command;
#[cfg(any(test, feature = "archived-fixtures"))]
pub(crate) mod archived;
mod measurements;
#[cfg(feature = "archived-fixtures")]
pub(crate) mod paired;
pub mod study;
pub(crate) mod swift;
#[cfg(test)]
mod tests;

const CLUBS: [&str; 13] = [
    "7 iron", "Driver", "3 wood", "5 wood", "4 iron", "5 iron", "6 iron", "8 iron", "9 iron", "PW",
    "GW", "SW", "LW",
];
const FIELDS: [&str; 10] = [
    "mph",
    "elevation",
    "direction",
    "speed",
    "path",
    "attack",
    "face",
    "loft",
    "lateralMM",
    "heightMM",
];
const CENTER: [f64; 10] = [110., 20., 0., 82., 0., 0., 0., 25., 0., 0.];
const SCALE: [f64; 10] = [40., 12., 8., 25., 6., 5., 8., 12., 14., 8.];
const LOW: [f64; 10] = [25., 1., -30., 25., -20., -15., -30., 3., -55., -20.];
const HIGH: [f64; 10] = [200., 52., 30., 145., 20., 12., 30., 70., 55., 20.];
const UNCERTAINTY: [f64; 10] = [3., 2., 2., 5., 3., 3., 3., 4., 8., 5.];
const DELTA: [f64; 7] = [8., 4., 3., 3., 5., 10., 6.];

pub(crate) fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
}

#[derive(Clone, Copy)]
struct Case {
    view: usize,
    club: usize,
    values: [f64; 10],
    sigma: [f64; 10],
    source: [&'static str; 10],
    weights: [f64; 10],
    quality: Option<[f64; 10]>,
}
#[derive(Deserialize)]
struct Net {
    version: u8,
    delivery: Vec<Layer>,
    correction: Vec<Layer>,
}
#[derive(Deserialize)]
struct Layer {
    weights: Vec<Vec<f64>>,
    bias: Vec<f64>,
}

fn run(layers: &[Layer], x: &[f64]) -> Vec<f64> {
    let mut current = x.to_vec();
    for (i, layer) in layers.iter().enumerate() {
        current = layer
            .bias
            .iter()
            .zip(&layer.weights)
            .map(|(&b, w)| {
                let v = b + w.iter().zip(&current).map(|(w, x)| w * x).sum::<f64>();
                if i + 1 < layers.len() {
                    v.max(0.)
                } else {
                    v
                }
            })
            .collect();
    }
    current
}
impl Case {
    fn present(&self, i: usize) -> bool {
        self.source[i] != "missing" && self.values[i].is_finite()
    }
    fn accepted(&self, i: usize) -> bool {
        matches!(self.source[i], "estimated" | "tracked" | "projected")
    }
    fn weight(&self, i: usize) -> Option<f64> {
        (self.present(i) && self.accepted(i) && (0.0..=1.).contains(&self.weights[i]))
            .then_some(self.weights[i])
    }
    fn encoded(&self) -> Value {
        let mut row = json!({"view":VIEWS[self.view],"club":CLUBS[self.club],"readings":{}});
        if self.quality.is_some() {
            row["quality"] = json!({});
        }
        for (i, key) in FIELDS.iter().enumerate() {
            if let Some(q) = self.quality.filter(|v| v[i].is_finite()) {
                row["quality"][key] = json!(q[i]);
            }
            if !self.present(i) {
                continue;
            }
            let mut item = json!({"value":self.values[i],"source":self.source[i]});
            if self.sigma[i].is_finite() {
                item["errorScale"] = json!(self.sigma[i]);
            }
            if self.quality.is_none() && self.weights[i].is_finite() {
                item["confidence"] = json!(self.weights[i]);
            }
            row["readings"][key] = item;
        }
        row
    }
    fn features(&self, version: u8) -> Option<Vec<f64>> {
        let mut x = vec![0.; if version == 2 { 67 } else { 57 }];
        x[20..30].fill(-1.);
        x[57..].fill(-1.);
        for i in 0..10 {
            if self.accepted(i) && (LOW[i]..=HIGH[i]).contains(&self.values[i]) {
                x[i] = (self.values[i] - CENTER[i]) / SCALE[i];
                x[10 + i] = 1.;
                if self.sigma[i].is_finite() && self.sigma[i] > 0. {
                    x[20 + i] = (self.sigma[i] / UNCERTAINTY[i]).min(3.);
                }
                if self.source[i] == "projected" {
                    x[30 + i] = 1.;
                }
                if version == 2 {
                    x[57 + i] = self.weight(i).unwrap_or(-1.);
                }
            }
        }
        if x[10..13].contains(&0.)
            || self.view >= VIEWS.len()
            || self.club >= CLUBS.len()
            || self.view == 3 && (self.club >= 2 || !x[13..20].contains(&1.))
        {
            return None;
        }
        x[40 + self.view] = 1.;
        x[44 + self.club] = 1.;
        Some(x)
    }
    fn initial(&self, x: &[f64]) -> [f64; 7] {
        let right = self.values[2];
        let fallback = [
            self.values[0] / 1.4,
            right,
            0.,
            right,
            1.22 * self.values[1],
            0.,
            0.,
        ];
        std::array::from_fn(|i| {
            if x[13 + i] == 1. {
                self.values[3 + i]
            } else {
                fallback[i]
            }
        })
    }
    fn delivery(&self, net: &Net) -> Option<(Vec<f64>, [f64; 7])> {
        let x = self.features(net.version)?;
        let base = self.initial(&x);
        let residual = run(&net.delivery, &x);
        let head = std::array::from_fn(|i| {
            let gain = if net.version == 2 {
                1. - x[i + 60].max(0.)
            } else {
                1.
            };
            base[i] + residual[i] * DELTA[i] * gain
        });
        Some((x, head))
    }

    fn contact(&self, x: &mut Vec<f64>, head: [f64; 7], ball: [f64; 5]) -> Option<[f64; 2]> {
        let diff = [0, 1, 2].map(|i| ball[i] - self.values[i]);
        if !ball.iter().all(|v| v.is_finite())
            || diff
                .iter()
                .zip([18., 8., 8.])
                .any(|(v, limit)| v.abs() > limit)
        {
            return None;
        }
        let (s, c) = ball[4].to_radians().sin_cos();
        let (back, side) = (ball[3] * c, ball[3] * s);
        x.extend(
            head.iter()
                .enumerate()
                .map(|(i, v)| (v - CENTER[3 + i]) / SCALE[3 + i]),
        );
        x.extend([
            diff[0] / 6.,
            diff[1] / 3.,
            diff[2] / 3.,
            back / 5000.,
            side / 1500.,
        ]);
        Some([back, side])
    }
    fn predict(
        &self,
        net: &Net,
        mut x: Vec<f64>,
        head: [f64; 7],
        ball: [f64; 5],
    ) -> Option<[f64; 9]> {
        let [back, side] = self.contact(&mut x, head, ball)?;
        let adjust = run(&net.correction, &x);
        let (b, s) = (back + 1000. * adjust[0], side + 1000. * adjust[1]);
        let (rpm, axis) = (b.hypot(s), s.atan2(b).to_degrees());
        if !(250.0..=16000.).contains(&rpm) || axis.abs() > 65. {
            return None;
        }
        let mut result = [0.; 9];
        result[..7].copy_from_slice(&head);
        result[7] = rpm;
        result[8] = axis;
        Some(result)
    }
}

#[derive(Default)]
struct Audit {
    predictions: usize,
    confidence: usize,
    peak: f64,
}
impl Audit {
    fn compare(
        &mut self,
        row: &Case,
        model: &Value,
        expected: Option<[f64; 9]>,
        shot: &Value,
    ) -> Result<()> {
        let complete = (0..3).all(|i| row.present(i));
        if shot.is_null() == complete {
            return Err("incorrect saved launch state".into());
        }
        if !complete {
            return Ok(());
        }
        if shot["modelID"] != model["modelID"]
            || shot["view"] != VIEWS[row.view]
            || shot["club"] != CLUBS[row.club]
        {
            return Err("incorrect saved metadata".into());
        }
        for (i, key) in FIELDS.iter().enumerate() {
            let actual = &shot["readings"][key]["confidence"];
            match (row.weight(i), actual.as_f64()) {
                (None, None) if actual.is_null() => (),
                (Some(a), Some(b)) if (a - b).abs() <= 1e-12 => self.confidence += 1,
                _ => return Err(format!("incorrect saved confidence for {key}").into()),
            }
        }
        let candidate = &shot["candidate"];
        if expected.is_none() != candidate.is_null() {
            return Err("Swift and Rust disagree on abstention".into());
        }
        if let Some(values) = expected {
            self.predictions += 1;
            for (i, expected) in values.iter().enumerate() {
                let actual = match i {
                    7 => &candidate["rpm"],
                    8 => &candidate["axis"],
                    _ => &candidate["delivery"][FIELDS[3 + i]],
                };
                let error = (expected - actual.as_f64().ok_or("missing candidate field")?).abs();
                if !error.is_finite() || error > 1e-7 {
                    return Err(format!("prediction differs in field {i} by {error}").into());
                }
                self.peak = self.peak.max(error);
            }
        }
        Ok(())
    }
}

pub fn check(path: &Path, count: usize) -> Result<Value> {
    let model = data::load(path)?;
    schema::shared(&model)?;
    if !(1..=100_000).contains(&count) {
        return Err("expected 1 through 100000 events".into());
    }
    compare(path, count, &model, &swift::Tools::build()?)
}

fn compare(path: &Path, count: usize, model: &Value, tools: &swift::Tools) -> Result<Value> {
    let net: Net = serde_json::from_value(model.clone())?;
    let mut rows = measurements::cases(net.version, count)?;
    rows.extend(measurements::probes());
    let mut audit = Audit::default();
    for (k, chunk) in rows.chunks(1024).enumerate() {
        let inputs = chunk.iter().map(|r| r.delivery(&net)).collect::<Vec<_>>();
        let deliveries = chunk
            .iter()
            .zip(&inputs)
            .map(|(r, x)| (r.club, x.as_ref().map_or([f64::NAN; 7], |v| v.1)))
            .collect::<Vec<_>>();
        let contact = tools.forward(&deliveries)?;
        let saved = tools.saved(path, chunk)?;
        for (i, ((x, ball), shot)) in inputs.into_iter().zip(contact).zip(saved).enumerate() {
            let expected = x.and_then(|(v, head)| chunk[i].predict(&net, v, head, ball));
            audit
                .compare(&chunk[i], model, expected, &shot)
                .map_err(|e| format!("row {}: {e}", k * 1024 + i))?;
        }
    }
    Ok(
        json!({"version":net.version,"rows":rows.len(),"confidence":audit.confidence,
        "predictions":audit.predictions,"maximum_difference":audit.peak}),
    )
}
