//! Shared contact models for the hybrid and architecture studies. A model
//! estimates a local impulse residual, then the existing mechanical projection
//! enforces the same velocity, spin, recoil and work constraints on every fit.
//! The direct regression is an intentionally unconstrained comparison.
use super::{
    clubhead::{self, Row},
    kernel, Kernel, Launch,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::array::from_fn;

pub(super) mod forest;
mod gaussian;
mod hybrid;
mod network;
pub(crate) mod random;
#[cfg(test)]
mod tests;

pub const ARCH: &[(&str, bool)] = &[
    ("impulse_mlp", false),
    ("impulse_resnet", false),
    ("impulse_experts", false),
    ("impulse_forest", false),
    ("impulse_multiscale", true),
    ("impulse_gp", true),
];
pub const HYBRID: &[&str] = &[
    "physics",
    "unfit",
    "direct",
    "contact_ridge",
    "contact_huber",
    "contact_nonlinear",
    "contact_spectral",
    "contact_stack",
    "contact_local",
    "contact_smooth",
    "contact_robust",
    "contact_gear",
];
const SCALE: Launch = [0.08, 0.008, 0.02, 0.025, 0.012];
type Matrix = Vec<Vec<f64>>;
type Result<T> = std::result::Result<T, String>;
type Coords = [f64; 12];
type Features = [f64; 18];

fn decode<'a, T: Deserialize<'a>>(v: &'a Value) -> Result<T> {
    T::deserialize(v).map_err(|e| format!("invalid contact model: {e}"))
}

fn median(values: impl Iterator<Item = f64>) -> f64 {
    let mut x: Vec<_> = values.collect();
    x.sort_unstable_by(f64::total_cmp);
    (x[(x.len() - 1) / 2] + x[x.len() / 2]) * 0.5
}

fn coords(r: &Row) -> Coords {
    let [speed, attack, path, face, loft, toe, high] = r.shot.delivery;
    let mut x = [0.; 12];
    x[..7].copy_from_slice(&[
        (speed - 70.) / 20.,
        attack / 8.,
        (face - path) / 10.,
        (loft - attack) / 25.,
        toe / 20.,
        high / 15.,
        (loft - 25.) / 18.,
    ]);
    x[7 + r.family] = 1.;
    x
}
fn features(r: &Row) -> Features {
    let z = coords(r);
    let mut f = [0.; 18];
    f[..12].copy_from_slice(&z);
    f[12..].copy_from_slice(&[
        z[4] * z[4],
        z[5] * z[5],
        z[4] * z[7],
        z[5] * z[7],
        z[0] * z[3],
        1.,
    ]);
    f
}

fn channel(x: Coords, normal: bool) -> Vec<f64> {
    let mut z = x.to_vec();
    if normal {
        let scales = [
            20. / 11.,
            8. / 5.,
            0.5,
            0.5,
            20. / 35.,
            15. / 26.,
            18. / 12.,
            1.6,
            1.6,
            1.6,
            1.6,
            1.6,
        ];
        for (v, s) in z.iter_mut().zip(scales) {
            *v *= s;
        }
    } else {
        z.push(3. * x[6]);
    }
    z
}

fn distance2(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(u, v)| (u - v).powi(2)).sum()
}
fn weight(a: &[f64], b: &[f64]) -> f64 {
    (-(distance2(a, b) / 9.).powf(0.75)).exp()
}

// Three separately reweighted ridge fits prevent large angular errors from
// giving a point less influence over normal velocity.
#[derive(Deserialize, Serialize)]
struct Head<const N: usize>(Matrix, Vec<Vec<f64>>);
impl<const N: usize> Head<N> {
    fn fit(rows: &[Row], y: &[Launch], start: usize, limit: usize) -> Result<Self> {
        let inputs: Vec<_> = rows
            .iter()
            .map(|r| channel(coords(r), start == 0))
            .collect();
        let data: Vec<_> = inputs
            .iter()
            .zip(y)
            .filter_map(|(x, t)| {
                let z: [f64; N] = from_fn(|i| t[start + i]);
                z.iter().all(|v| v.is_finite()).then_some((x, z))
            })
            .collect();
        if data.is_empty() {
            return Err("missing impact channel".into());
        }
        let mut centers: Vec<_> = data.iter().map(|(x, _)| (*x).clone()).collect();
        centers.sort_by(|a, b| a.partial_cmp(b).expect("finite features"));
        centers.dedup();
        if centers.len() > limit {
            centers = random::Rng::new(13)
                .sample(centers.len(), limit)?
                .into_iter()
                .map(|i| centers[i].clone())
                .collect();
        }
        let beta = kernel::ridge(&data, &centers, 0.08, 3, |a, b| weight(a, b))?;
        Ok(Self(centers, beta.into_iter().map(Vec::from).collect()))
    }
    fn predict(&self, z: &[f64]) -> Result<[f64; N]> {
        if !(1..=kernel::MAX_CENTERS).contains(&self.0.len()) || self.0.len() != self.1.len() {
            return Err("invalid multiscale dictionary".into());
        }
        let mut result = [0.; N];
        for (center, coef) in self.0.iter().zip(&self.1) {
            if coef.len() != N || center.len() != z.len() {
                return Err("invalid multiscale feature or target width".into());
            }
            let k = weight(z, center);
            for (out, c) in result.iter_mut().zip(coef) {
                *out += c * k;
            }
        }
        Ok(result)
    }
}

pub fn fit(
    name: &str,
    seed: u64,
    inputs: &[Value],
    targets: &[Launch],
    dates: &[String],
) -> Result<Value> {
    if inputs.len() != targets.len() || inputs.len() != dates.len() {
        return Err("expected aligned impact labels and dates".into());
    }
    if matches!(name, "physics" | "unfit") {
        return Ok(json!({"name":name}));
    }
    let mut rows = Vec::new();
    let mut labels = Vec::new();
    let mut days = Vec::new();
    for ((input, &target), date) in inputs.iter().zip(targets).zip(dates) {
        let Some(r) = clubhead::read(input) else {
            continue;
        };
        let mut y = target;
        if !y[3].is_finite() || !y[4].is_finite() {
            y[3..].fill(f64::NAN);
        }
        rows.push(r);
        labels.push(y);
        days.push(date.as_str());
    }
    if !labels.iter().any(|y| y.iter().all(|v| v.is_finite())) {
        return Err("expected supported contact observations with joint spin labels".into());
    }
    if HYBRID.contains(&name) {
        return hybrid::fit(name, &rows, &labels, &days);
    }
    if !ARCH.iter().any(|a| a.0 == name) {
        return Err("unknown impact architecture".into());
    }
    let mut y: Vec<_> = rows
        .iter()
        .zip(labels)
        .map(|(r, t)| r.gear_target(t))
        .collect::<Result<_>>()?;
    if name == "impulse_gp" {
        return gaussian::fit(&rows, &y);
    }
    for t in &mut y {
        for (v, s) in t.iter_mut().zip(SCALE) {
            *v /= s;
        }
    }
    let weights = if name == "impulse_multiscale" {
        let cap = kernel::MAX_CENTERS;
        json!([
            Head::<1>::fit(&rows, &y, 0, cap)?,
            Head::<2>::fit(&rows, &y, 1, cap)?,
            Head::<2>::fit(&rows, &y, 3, cap)?
        ])
    } else {
        let x: Vec<_> = rows.iter().map(features).collect();
        if name == "impulse_forest" {
            json!(forest::fit(&x, &y, seed)?)
        } else {
            json!(network::fit(name, &x, &y, seed))
        }
    };
    Ok(json!({"name":name,"weights":weights}))
}

// Decode weights once for the batch. Unsupported deliveries keep their
// original positions and never contribute a zero launch.
pub fn predict(state: &Value, inputs: &[Value]) -> Result<Vec<Option<Launch>>> {
    let name = state["name"].as_str().ok_or("missing impact model")?;
    let rows: Vec<_> = inputs.iter().map(clubhead::read).collect();
    if HYBRID.contains(&name) {
        return hybrid::predict(name, state, &rows);
    }
    if !ARCH.iter().any(|a| a.0 == name) {
        return Err("unknown impact architecture".into());
    }
    let apply = |f: &dyn Fn(&Row) -> Result<Launch>| -> Result<Vec<_>> {
        rows.iter()
            .map(|row| {
                let Some(r) = row else { return Ok(None) };
                let mut d = f(r)?;
                let g = r.gear()?;
                for i in 0..5 {
                    d[i] = g[i] + d[i] * if name == "impulse_gp" { 1. } else { SCALE[i] };
                }
                Ok(r.nominal().contact(d).ok())
            })
            .collect()
    };
    let weights = &state["weights"];
    match name {
        "impulse_gp" => {
            let model: gaussian::Model = decode(state)?;
            apply(&|r| model.predict(r))
        }
        "impulse_multiscale" => {
            let (n, t, s): (Head<1>, Head<2>, Head<2>) = decode(weights)?;
            apply(&|r| {
                let z = coords(r);
                let a = channel(z, false);
                let [v] = n.predict(&channel(z, true))?;
                let [b, c] = t.predict(&a)?;
                let [d, e] = s.predict(&a)?;
                Ok([v, b, c, d, e])
            })
        }
        "impulse_forest" => {
            let model: forest::Forest = decode(weights)?;
            apply(&|r| forest::predict(&model, &features(r)))
        }
        _ => {
            let model: network::Network = decode(weights)?;
            network::validate(name, &model)?;
            apply(&|r| Ok(network::predict(name, &model, &features(r))))
        }
    }
}
