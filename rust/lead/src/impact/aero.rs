//! Launch-conditioned corrections to drag and lift. The fitted output layer
//! uses the shared trajectory sensitivities. Inference always integrates the
//! learned force field, including its interaction with instantaneous speed.
use super::{
    air::{self, Matrix, Profile, Sensitivity},
    contact::random::Rng,
    Launch, MPH,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) mod optimizer;
#[cfg(test)]
mod tests;

pub const ARCH: &[(&str, bool)] = &[
    ("tensor_spline", true),
    ("spline_dynamic", true),
    ("neural_ode", false),
    ("gated_ode", false),
];

type Result<T> = std::result::Result<T, String>;
type Flight = [f64; 6];
const SPLINES: usize = 11;
const TERMS: usize = 10;
const INPUTS: usize = SPLINES + TERMS;
const STATIC: &[f64] = &[6., 6.];
const DYNAMIC: &[f64] = &[6., 6., 36., 36.];

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Variant {
    TensorSpline,
    SplineDynamic,
    NeuralOde,
    GatedOde,
}

impl Variant {
    fn width(self) -> usize {
        match self {
            Self::NeuralOde => 28,
            Self::GatedOde => 6,
            _ => 0,
        }
    }

    fn features(self) -> usize {
        match self {
            Self::NeuralOde => SPLINES + self.width(),
            Self::GatedOde => SPLINES + self.width() * TERMS,
            _ => SPLINES * TERMS,
        }
    }

    fn ridge(self) -> &'static [f64] {
        if self == Self::TensorSpline {
            STATIC
        } else {
            DYNAMIC
        }
    }

    fn prior(self, seed: u64) -> Vec<f64> {
        let mut rng = Rng::new(seed);
        let scale = if self == Self::NeuralOde { 0.42 } else { 0.08 };
        let mut theta: Vec<_> = (0..INPUTS * self.width())
            .map(|_| rng.normal() * scale)
            .collect();
        if self == Self::GatedOde {
            for (i, row) in theta
                .chunks_exact_mut(self.width())
                .take(SPLINES)
                .enumerate()
            {
                for (j, w) in row.iter_mut().enumerate() {
                    *w = -4. * (0.5 * i as f64 - j as f64).powi(2);
                }
            }
        }
        theta
    }
}

#[derive(Serialize, Deserialize)]
struct Model {
    name: Variant,
    profile: Profile,
    weights: Matrix,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hidden: Matrix,
}

impl Model {
    fn validate(&self) -> Result<()> {
        let valid = |matrix: &Matrix, rows, cols| {
            matrix.len() == rows
                && matrix
                    .iter()
                    .all(|r| r.len() == cols && r.iter().all(|x| x.is_finite()))
        };
        let width = self.name.width();
        let rows = if width == 0 { 0 } else { INPUTS };
        if !air::valid_profile(self.profile)
            || !valid(&self.weights, self.name.features(), self.name.ridge().len())
            || !valid(&self.hidden, rows, width)
        {
            return Err("invalid aerodynamic profile or network dimensions".into());
        }
        Ok(())
    }
}

// Cubic B-splines on 8 equal intervals of log spin ratio. Both clamped
// endpoints have knot multiplicity four, including a stationary spin axis.
fn spline(s: f64) -> [f64; SPLINES] {
    let x = (s / 0.35).clamp(0., 8.);
    let knot = |i: usize| i.saturating_sub(3).min(8) as f64;
    let span = (x as usize).min(7) + 3;
    let mut values = [0.; SPLINES];
    values[span] = 1.;
    for order in 1..=3 {
        for i in span - order..=span {
            let left = if i > span - order {
                values[i] * (x - knot(i)) / (knot(i + order) - knot(i))
            } else {
                0.
            };
            let right = if i < span {
                values[i + 1] * (knot(i + order + 1) - x) / (knot(i + order + 1) - knot(i + 1))
            } else {
                0.
            };
            values[i] = left + right;
        }
    }
    values
}

struct Coordinates([f64; INPUTS]);

impl Coordinates {
    fn new(x: Launch) -> Self {
        let [mph, up, _, rpm, axis] = x;
        let u = ((mph * MPH - 40.) / 20.).clamp(-1.5, 1.5);
        let a = (up.to_radians().sin() - 0.25) * 3.;
        let fraction = (rpm / 100.).clamp(0., 1.);
        let weight = fraction * fraction * (3. - 2. * fraction);
        let tilt = axis.to_radians().cos();
        let t = 3. * (1. - tilt).clamp(0., 1.) * weight;
        let w = 2. * (1. - tilt * tilt) * weight;
        let mut v = [0.; INPUTS];
        v[..SPLINES].copy_from_slice(&spline((air::spin_ratio(x) / 0.05).ln_1p()));
        v[SPLINES..].copy_from_slice(&[1., u, a, t, w, u * u, a * a, u * a, u * w, a * w]);
        Self(v)
    }

    fn basis(&self, name: Variant, theta: &[f64]) -> (Vec<f64>, Vec<f64>) {
        let (knots, terms) = self.0.split_at(SPLINES);
        let width = name.width();
        let mut f = Vec::with_capacity(name.features());
        let mut hidden = vec![0.; width];
        if width > 0 {
            for (x, row) in self.0.iter().zip(theta.chunks_exact(width)) {
                for (v, w) in hidden.iter_mut().zip(row) {
                    *v += x * w;
                }
            }
            f.extend_from_slice(knots);
            if name == Variant::NeuralOde {
                for v in &mut hidden {
                    *v = v.tanh();
                }
                f.extend_from_slice(&hidden);
                return (f, hidden);
            }
            let max = hidden.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            for v in &mut hidden {
                *v = (*v - max).exp();
            }
            let z: f64 = hidden.iter().sum();
            for v in &mut hidden {
                *v /= z;
            }
        }
        let scale = if width == 0 { knots } else { &hidden };
        for x in scale {
            f.extend(terms.iter().map(|v| v * x));
        }
        (f, hidden)
    }
}

struct Training {
    name: Variant,
    coordinates: Vec<Coordinates>,
    local: Vec<Sensitivity>,
    prior: Vec<f64>,
    weights: Vec<f64>,
}

impl Training {
    fn output(&self, theta: &[f64]) -> Result<Matrix> {
        let basis: Vec<_> = self
            .coordinates
            .iter()
            .map(|x| x.basis(self.name, theta).0)
            .collect();
        Ok(air::output_layer(&self.local, &basis, &self.weights, self.name.ridge())?.0)
    }

    // Variable projection: the output weights minimize the linear problem at
    // this theta, so the derivative through the optimum itself vanishes.
    fn objective(&self, theta: &[f64]) -> Result<(f64, Vec<f64>)> {
        let (basis, hidden): (Matrix, Matrix) = self
            .coordinates
            .iter()
            .map(|x| x.basis(self.name, theta))
            .unzip();
        let (weights, mut value) =
            air::output_layer(&self.local, &basis, &self.weights, self.name.ridge())?;
        let mut gradient: Vec<_> = theta
            .iter()
            .zip(&self.prior)
            .map(|(v, prior)| {
                let d = v - prior;
                value += 0.1 * d * d;
                0.1 * d
            })
            .collect();
        let width = self.name.width();
        let mut grad = vec![0.; width];
        for (((coord, local), f), h) in self
            .coordinates
            .iter()
            .zip(&self.local)
            .zip(&basis)
            .zip(hidden)
        {
            let e = local.error(air::correction(f, &weights));
            value += e.iter().map(|x| x * x).sum::<f64>();
            let mut adjoint = [0.; 4];
            for (j, r) in local.jac.iter().zip(e) {
                for (a, s) in adjoint.iter_mut().zip(j) {
                    *a += s * r;
                }
            }
            let derivative = |row: &[f64]| row.iter().zip(adjoint).map(|(w, a)| w * a).sum::<f64>();
            let hidden_weights = &weights[SPLINES..];
            if self.name == Variant::NeuralOde {
                for ((g, w), v) in grad.iter_mut().zip(hidden_weights).zip(h) {
                    *g = derivative(w) * (1. - v * v);
                }
            } else {
                let terms = &coord.0[SPLINES..];
                for (g, block) in grad.iter_mut().zip(hidden_weights.as_chunks::<TERMS>().0) {
                    *g = block
                        .iter()
                        .zip(terms)
                        .map(|(w, x)| derivative(w) * x)
                        .sum();
                }
                let mean = grad.iter().zip(&h).map(|(g, v)| g * v).sum::<f64>();
                for (g, v) in grad.iter_mut().zip(h) {
                    *g = v * (*g - mean);
                }
            }
            for (row, x) in gradient.chunks_exact_mut(width).zip(coord.0) {
                for (dw, g) in row.iter_mut().zip(&grad) {
                    *dw += x * g;
                }
            }
        }
        if !value.is_finite() || gradient.iter().any(|g| !g.is_finite()) {
            return Err("nonfinite air network objective".into());
        }
        Ok((0.5 * value, gradient))
    }
}

/// Fit one candidate on supplied launches and landing targets. Dates control
/// the outer split and never enter the coefficient field.
pub fn fit(
    name: &str,
    seed: u64,
    inputs: &[Launch],
    targets: &[Launch],
    _dates: &[String],
) -> Result<Value> {
    if air::NAMES.contains(&name) {
        return serde_json::to_value(air::fit_named(name, inputs, targets)?)
            .map_err(|e| e.to_string());
    }
    let variant: Variant = serde_json::from_value(Value::from(name)).map_err(|e| e.to_string())?;
    if inputs.len() != targets.len() {
        return Err("mismatched launch and landing rows".into());
    }
    let samples: Vec<_> = inputs
        .iter()
        .copied()
        .zip(targets.iter().copied())
        .filter(|(x, y)| air::valid_launch(*x) && y[..2].iter().all(|v| v.is_finite()))
        .collect();
    if samples.is_empty() {
        return Err("no usable launch and landing pairs".into());
    }
    let calibration = air::calibration(&samples)?;
    let fit = Training {
        name: variant,
        coordinates: samples.iter().map(|&(x, _)| Coordinates::new(x)).collect(),
        local: calibration.scaled(name),
        prior: variant.prior(seed),
        weights: vec![1.; samples.len()],
    };
    let theta = if variant.width() > 0 {
        optimizer::minimize(&fit.prior, |x| fit.objective(x))?
    } else {
        vec![]
    };
    let model = Model {
        name: variant,
        profile: calibration.profile,
        weights: fit.output(&theta)?,
        hidden: theta
            .chunks(variant.width().max(1))
            .map(|x| x.to_vec())
            .collect(),
    };
    model.validate()?;
    serde_json::to_value(model).map_err(|e| e.to_string())
}

/// Return carry, side, peak, time, descent and terminal speed in the units of
/// the shared flight study. Preserve one missing slot per unsupported launch.
pub fn predict(state: &Value, inputs: &[Launch]) -> Result<Vec<Option<Flight>>> {
    let as_flight = |r: air::ResultAtGround| {
        let [distance, side, peak, time, angle] = r.landing;
        [distance, side, peak, time, angle, r.speed]
    };
    if state["name"]
        .as_str()
        .is_some_and(|n| air::NAMES.contains(&n))
    {
        let model = air::Model::deserialize(state).map_err(|e| e.to_string())?;
        model.validate()?;
        return inputs
            .iter()
            .map(|&x| Ok(model.evaluate(x)?.map(as_flight)))
            .collect();
    }
    let model = Model::deserialize(state).map_err(|e| e.to_string())?;
    model.validate()?;
    let theta: Vec<_> = model.hidden.into_iter().flatten().collect();
    inputs
        .iter()
        .map(|&x| {
            if !air::valid_launch(x) {
                return Ok(None);
            }
            let (basis, _) = Coordinates::new(x).basis(model.name, &theta);
            let mut logs = air::correction(&basis, &model.weights);
            if logs.iter().any(|v| !v.is_finite()) {
                return Err("invalid air correction".into());
            }
            if model.name == Variant::TensorSpline {
                logs = logs.map(|v| v.clamp(-0.04, 0.04));
            }
            let r = air::simulate(x, model.profile, logs, 0.01)?;
            Ok((r.forward >= 0.).then(|| as_flight(r)))
        })
        .collect()
}
