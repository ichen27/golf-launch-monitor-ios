//! Reproduction of the retired bag-v3 foam transfer study. Keep these
//! simulation-derived weights separate from the active measurement models.
use crate::Result;
use lead::{
    impact::contact::random::Rng,
    launch::{self, Air, Coefficients, Shot},
    spin_evidence::simulation::curriculum::{
        generate, Options, Trial, MATERIALS, MIN_PAIRS, PAIRS, VERSION,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tch::{
    nn::{AdamW, Init, OptimizerConfig, VarStore},
    Device, Kind, Reduction, Tensor,
};

#[derive(Serialize, Deserialize)]
pub struct Layer {
    pub weights: Vec<Vec<f64>>,
    pub bias: Vec<f64>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curriculum: Option<String>,
    pub version: u8,
    pub layers: Vec<Layer>,
    pub materials: [String; 4],
    pub mean: [f64; 12],
    pub scale: [f64; 12],
    pub output_mean: Shot,
    pub output_scale: Shot,
    pub coefficients: Coefficients,
    pub lower: [f64; 3],
    pub upper: [f64; 3],
}
pub fn features(
    foam: Shot,
    grams: f64,
    diameter: f64,
    material: usize,
    visible: bool,
) -> Result<[f64; 12]> {
    if material >= 4 || ![grams, diameter].iter().all(|x| x.is_finite() && *x > 0.) {
        return Err("Invalid foam profile".into());
    }
    let mut x = [0.; 12];
    x[..3].copy_from_slice(&foam[..3]);
    x[3] = grams;
    x[4] = diameter;
    x[5 + material] = 1.;
    if visible {
        x[9] = 1.;
        x[10..].copy_from_slice(&foam[3..]);
    }
    if !x.iter().all(|v| v.is_finite()) {
        return Err("Invalid visible launch input".into());
    }
    Ok(x)
}
pub(crate) fn inputs(row: &Trial, visible: bool) -> Result<[f64; 12]> {
    features(
        row.observation,
        row.grams,
        row.diameter,
        row.assignment.material,
        visible,
    )
}
fn check_count(n: usize) -> Result<()> {
    if n < MIN_PAIRS {
        return Err(
            format!("Need at least {MIN_PAIRS} rows for complete club and shot coverage").into(),
        );
    }
    Ok(())
}
pub(crate) fn statistics<const N: usize>(rows: &[[f64; N]]) -> Result<([f64; N], [f64; N])> {
    let n = rows.len() as f64;
    let mean = std::array::from_fn(|j| rows.iter().map(|r| r[j]).sum::<f64>() / n);
    let sd = std::array::from_fn(|j| {
        (rows.iter().map(|r| (r[j] - mean[j]).powi(2)).sum::<f64>() / n).sqrt()
    });
    if sd.iter().any(|s| !s.is_finite() || *s <= 0.) {
        return Err("Invalid or constant training column".into());
    }
    Ok((mean, sd))
}
pub(crate) fn normalize<const N: usize>(
    rows: &[[f64; N]],
    mean: [f64; N],
    scale: [f64; N],
) -> Tensor {
    let values: Vec<_> = rows
        .iter()
        .flat_map(|r| (0..N).map(move |j| ((r[j] - mean[j]) / scale[j]) as f32))
        .collect();
    Tensor::from_slice(&values).view([rows.len() as i64, N as i64])
}
/// Preserve initialization order (weight then bias) and the exact historical
/// permutation stream on the native CPU tensor backend.
fn train(x: Tensor, y: Tensor, epochs: usize) -> Result<Vec<Layer>> {
    tch::manual_seed(2026);
    tch::set_num_threads(2);
    let store = VarStore::new(Device::Cpu);
    let mut layers = Vec::new();
    for (i, [input, output]) in [[12, 48], [48, 32], [32, 5]].into_iter().enumerate() {
        let edge = 1. / (input as f64).sqrt();
        let init = Init::Uniform {
            lo: -edge,
            up: edge,
        };
        let path = store.root() / i;
        layers.push((
            path.var("weight", &[output, input], init),
            path.var("bias", &[output], init),
        ));
    }
    let mut opt = AdamW::default().build(&store, 0.004)?;
    for _ in 0..epochs {
        for ids in Tensor::randperm(x.size()[0], (Kind::Int64, Device::Cpu)).split(512, 0) {
            let mut pred = x.index_select(0, &ids);
            for (i, (w, b)) in layers.iter().enumerate() {
                pred = pred.linear(w, Some(b));
                if i < 2 {
                    pred = pred.silu()
                }
            }
            let loss = pred.smooth_l1_loss(&y.index_select(0, &ids), Reduction::Mean, 0.4);
            if !f64::try_from(&loss)?.is_finite() {
                return Err("Non-finite transfer loss".into());
            }
            opt.backward_step(&loss);
        }
    }
    layers
        .into_iter()
        .map(|(w, b)| {
            Ok(Layer {
                weights: Vec::try_from(w.to_kind(Kind::Double))?,
                bias: Vec::try_from(b.to_kind(Kind::Double))?,
            })
        })
        .collect()
}

pub fn fit_archived(n: usize, coefficients: Coefficients, extended: bool) -> Result<Model> {
    check_count(n)?;
    let rows = generate(
        n,
        PAIRS[if extended { 2 } else { 0 }].2,
        Options {
            extended,
            ..Options::default()
        },
    )?;
    let mut mask = Rng::new(54);
    let x = rows
        .iter()
        .map(|r| inputs(r, mask.uniform() < 0.5))
        .collect::<Result<Vec<_>>>()?;
    let y: Vec<_> = rows
        .iter()
        .map(|r| {
            std::array::from_fn(|i| r.regulation[i] - if i < 3 { r.observation[i] } else { 0. })
        })
        .collect();
    let (mean, scale) = statistics(&x)?;
    let (output_mean, output_scale) = statistics(&y)?;
    let layers = train(
        normalize(&x, mean, scale),
        normalize(&y, output_mean, output_scale),
        45,
    )?;
    let lower = std::array::from_fn(|j| x.iter().map(|r| r[j]).fold(f64::INFINITY, f64::min));
    let upper = std::array::from_fn(|j| x.iter().map(|r| r[j]).fold(f64::NEG_INFINITY, f64::max));
    let model = Model {
        curriculum: Some(VERSION.into()),
        version: if extended { 2 } else { 1 },
        layers,
        materials: MATERIALS.map(str::to_owned),
        mean,
        scale,
        output_mean,
        output_scale,
        coefficients,
        lower,
        upper,
    };
    model.check()?;
    Ok(model)
}
impl Model {
    pub fn check(&self) -> Result<()> {
        if !matches!(self.version, 1 | 2)
            || self.layers.len() != 3
            || self
                .scale
                .iter()
                .chain(&self.output_scale)
                .any(|v| !v.is_finite() || *v <= 0.)
            || self
                .mean
                .iter()
                .chain(&self.output_mean)
                .chain(&self.coefficients)
                .chain(&self.upper)
                .chain(&self.lower)
                .any(|v| !v.is_finite())
            || (0..3).any(|i| self.upper[i] < self.lower[i])
        {
            return Err("Invalid foam model metadata".into());
        }
        for (layer, [input, output]) in self.layers.iter().zip([[12, 48], [48, 32], [32, 5]]) {
            if layer.weights.len() != output
                || layer.bias.len() != output
                || layer.weights.iter().any(|r| r.len() != input)
                || layer
                    .weights
                    .iter()
                    .flatten()
                    .chain(&layer.bias)
                    .any(|v| !v.is_finite())
            {
                return Err("Invalid foam network layer".into());
            }
        }
        Ok(())
    }
    fn forward(&self, x: [f64; 12]) -> Shot {
        let mut z: Vec<_> = (0..12)
            .map(|j| (x[j] - self.mean[j]) / self.scale[j])
            .collect();
        for (i, layer) in self.layers.iter().enumerate() {
            z = layer
                .weights
                .iter()
                .zip(&layer.bias)
                .map(|(w, b)| {
                    let a = w.iter().zip(&z).map(|(w, v)| w * v).sum::<f64>() + b;
                    if i == 2 {
                        a
                    } else {
                        a / (1. + (-a).exp())
                    }
                })
                .collect();
        }
        std::array::from_fn(|i| {
            z[i] * self.output_scale[i] + self.output_mean[i] + if i < 3 { x[i] } else { 0. }
        })
    }
    pub fn predict(&self, x: [f64; 12]) -> Result<Shot> {
        self.check()?;
        if x.iter().any(|v| !v.is_finite()) {
            return Err("Invalid foam features".into());
        }
        Ok(self.forward(x))
    }
    pub fn estimate(&self, rows: &[Trial], optical: bool) -> Result<Vec<(Shot, bool)>> {
        self.check()?;
        rows.iter()
            .map(|r| {
                let x = inputs(r, optical)?;
                let y = self.forward(x);
                let valid = (0..3).all(|j| (self.lower[j]..=self.upper[j]).contains(&x[j]))
                    && y.iter()
                        .zip([
                            (10., 210.),
                            (0.1, 65.),
                            (-45., 45.),
                            (100., 16000.),
                            (-65., 65.),
                        ])
                        .all(|(v, (lo, hi))| (lo..=hi).contains(v))
                    && (!optical || ((600.0..=10000.0).contains(&x[10]) && x[11].abs() <= 45.));
                Ok((y, valid))
            })
            .collect()
    }
    pub fn audit(&self, n: usize) -> Result<Value> {
        check_count(n)?;
        self.check()?;
        let extended = self.version == 2;
        let flight = |s| {
            launch::simulate(s, Air::Regulation(self.coefficients), 0.025, 0., None)
                .map(|f| f.landing)
        };
        let mut report = json!({});
        for shift in [0., 0.15] {
            let rows = generate(
                n,
                PAIRS[if extended { 3 } else { 1 }].2,
                Options {
                    extended,
                    rebound_shift: shift,
                    ..Options::default()
                },
            )?;
            for optical in [false, true] {
                let mut errors = Vec::new();
                let mut baseline = 0.;
                for (r, (est, accept)) in rows.iter().zip(self.estimate(&rows, optical)?) {
                    if !accept {
                        continue;
                    }
                    let pred = flight(est)?;
                    let actual = flight(r.regulation)?;
                    let e: [f64; 7] = std::array::from_fn(|j| {
                        if j < 5 {
                            (est[j] - r.regulation[j]).abs()
                        } else {
                            (pred[j - 5] - actual[j - 5]).abs()
                        }
                    });
                    errors.push(e);
                    baseline += (r.observation[0] - r.regulation[0]).abs();
                }
                let key = format!(
                    "{}_rebound_shift_{shift}",
                    if optical { "optical" } else { "plain" }
                );
                if errors.is_empty() {
                    return Err(format!("No valid returns for {key}").into());
                }
                let returned = errors.len();
                let round = |x: f64| (100. * x).round_ties_even() / 100.;
                let mae: [_; 7] = std::array::from_fn(|j| {
                    round(errors.iter().map(|r| r[j]).sum::<f64>() / returned as f64)
                });
                let p90: [_; 7] = std::array::from_fn(|j| {
                    let mut col: Vec<_> = errors.iter().map(|r| r[j]).collect();
                    col.sort_by(f64::total_cmp);
                    let k = 0.9 * (returned - 1) as f64;
                    let i = k as usize;
                    round(col[i] + (col[k.ceil() as usize] - col[i]) * k.fract())
                });
                report[key] = json!({"attempts":n,"returned":returned,"mae":mae,"p90":p90,"carry_within_10yd":errors.iter().filter(|r|r[5]<=10.).count(),"same_speed_baseline_mae":round(baseline/returned as f64)});
            }
        }
        Ok(report)
    }
}
pub fn reproduce_archived(
    extended: bool,
    n: Option<usize>,
    coefficients: Coefficients,
) -> Result<(Model, Value)> {
    let count = n.unwrap_or(PAIRS[if extended { 2 } else { 0 }].1);
    let model = fit_archived(count, coefficients, extended)?;
    let report = json!({"training_pairs":count,"error_order":["mph","elevation_deg","direction_deg","rpm","axis_deg","carry_yd","side_yd"],"tests":model.audit(PAIRS[1].1)?});
    Ok((model, report))
}

#[cfg(test)]
mod tests;
pub mod transfer;
