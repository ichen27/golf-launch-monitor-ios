//! Offline video scoring. A paired snapshot is extra evidence only. Missing
//! pairs retain their original roster positions and never receive a score.
use crate::impact::{evidence::parse, kernel::solve};
use jiff::civil::Date;
use serde_json::{json, Value};
use std::{
    array::from_fn,
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const WIDTH: usize = 8;
const MIN_SCALE: f64 = 0.05;
const L2: f64 = 3.;
pub mod ground;
pub mod live;
fn rows(path: &Path) -> Result<Vec<Value>> {
    fs::read_to_string(path)?
        .lines()
        .enumerate()
        .map(|(j, line)| {
            parse(line.as_bytes()).map_err(|e| format!("invalid row {}: {e}", j + 1).into())
        })
        .collect()
}
fn vector<const N: usize>(v: &Value) -> Result<[f64; N]> {
    let values = serde_json::from_value::<Vec<f64>>(v.clone())?;
    if !values.iter().all(|v| v.is_finite()) {
        return Err("expected finite numeric vector".into());
    }
    values
        .try_into()
        .map_err(|_| "invalid numeric vector width".into())
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64().ok_or_else(|| "expected finite number".into())
}
fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| "expected string".into())
}
fn normalize<const N: usize>(row: &[f64; N], mean: &[f64; N], scale: &[f64; N]) -> [f64; N] {
    from_fn(|i| ((row[i] - mean[i]) / scale[i]).clamp(-3., 3.))
}
fn sigmoid(t: f64) -> f64 {
    if t < 0. {
        let x = t.exp();
        x / (1. + x)
    } else {
        1. / (1. + (-t).exp())
    }
}
fn logit(w: &[f64], x: &[f64], bias: f64) -> f64 {
    w.iter().zip(x).fold(bias, |s, (a, b)| s + a * b)
}
fn logistic<const N: usize>(records: &[([f64; N], bool)], total: usize) -> Result<(Value, Value)> {
    if ![true, false]
        .iter()
        .all(|v| records.iter().any(|(_, y)| y == v))
    {
        return Err("both strike and non-strike examples need usable features".into());
    }
    let n = records.len() as f64;
    let mean = from_fn(|j| records.iter().map(|(x, _)| x[j]).sum::<f64>() / n);
    let scale = from_fn(|j| {
        (records
            .iter()
            .map(|(x, _)| (x[j] - mean[j]).powi(2))
            .sum::<f64>()
            / n)
            .sqrt()
            .max(MIN_SCALE)
    });
    if !mean.iter().chain(&scale).all(|v| v.is_finite()) {
        return Err("nonfinite training statistics".into());
    }
    let design = records
        .iter()
        .map(|(x, y)| (normalize(x, &mean, &scale), u8::from(*y) as f64))
        .collect::<Vec<_>>();
    let mut coeff = vec![0.; N + 1];
    for _ in 0..100 {
        let mut a = vec![vec![0.; N + 1]; N + 1];
        let mut g = vec![[0.]; N + 1];
        for i in 0..N {
            a[i][i] = L2;
            g[i][0] = L2 * coeff[i]
        }
        for (x, y) in &design {
            let p = sigmoid(logit(&coeff, x, coeff[N]));
            let h = p * (1. - p);
            for (i, &u) in x.iter().chain([1.].iter()).enumerate() {
                g[i][0] += u * (p - y);
                for (j, &v) in x.iter().chain([1.].iter()).take(i + 1).enumerate() {
                    a[i][j] += h * u * v
                }
            }
        }
        solve(a, &mut g)?;
        for (value, step) in coeff.iter_mut().zip(&g) {
            *value -= step[0]
        }
        if g.iter().all(|s| s[0].abs() < 1e-10) {
            let model = json!({"version":1,"mean":mean.as_slice(),"scale":scale.as_slice(),"weights":&coeff[..N],"bias":coeff[N]});
            return Ok((
                model,
                json!({"fitted":records.len(),"unavailable":total-records.len(),"total":total}),
            ));
        }
    }
    Err("video fit did not converge".into())
}
pub fn fit(training: &[Value]) -> Result<(Value, Value)> {
    let mut records = vec![];
    let mut seen = BTreeSet::new();
    let mut day = None;
    for (index, row) in training.iter().enumerate() {
        let mut check = || -> Result<()> {
            if row
                .as_object()
                .is_none_or(|v| v.len() != 4 || !v.contains_key("features"))
            {
                return Err("expected id, day, features and strike".into());
            }
            let key = text(&row["id"])?;
            if key.trim().is_empty() || !seen.insert(key) {
                return Err("invalid or duplicate id".into());
            }
            let stamp = text(&row["day"])?;
            if stamp == "rendered" {
                return Err("Deprecated unverified Behind renders".into());
            }
            let date = stamp.parse::<Date>()?;
            if stamp != date.to_string()
                || date.year() < 1
                || day.replace(date).is_some_and(|d| d != date)
            {
                return Err("invalid or mixed training days".into());
            }
            let label = row["strike"]
                .as_bool()
                .ok_or("expected a boolean strike label")?;
            if !row["features"].is_null() {
                records.push((vector::<WIDTH>(&row["features"])?, label))
            }
            Ok(())
        };
        check().map_err(|e| format!("invalid training row {}: {e}", index + 1))?;
    }
    logistic(&records, training.len())
}
fn probability<const N: usize>(model: &Value, features: &Value) -> Result<f64> {
    let mean = vector::<N>(&model["mean"])?;
    let scale = vector::<N>(&model["scale"])?;
    let weights = vector::<N>(&model["weights"])?;
    let bias = number(&model["bias"])?;
    if model["version"] != 1 || scale.iter().any(|s| *s < MIN_SCALE) {
        return Err("invalid video model".into());
    }
    let x = normalize(&vector(features)?, &mean, &scale);
    Ok(sigmoid(logit(&weights, &x, bias)))
}
pub fn predict(model: &Value, features: &Value) -> Result<f64> {
    probability::<WIDTH>(model, features)
}
fn write_model(path: &str, model: &Value) -> Result<()> {
    let mut f = fs::File::create_new(path)?;
    writeln!(f, "{model}")?;
    Ok(())
}
pub fn run(op: &str, args: &[String]) -> Result<()> {
    match op {
        "behind-video" => {
            let [training, output] = args else {
                return Err("behind-video TRAINING.jsonl NEW_MODEL.json".into());
            };
            let (model, counts) = fit(&rows(training.as_ref())?)?;
            write_model(output, &model)?;
            println!("{counts}");
            Ok(())
        }
        "ground-video" => ground::run(args),
        "field-live3d" => live::run(args),
        _ => Err("unknown video command".into()),
    }
}
#[cfg(test)]
mod tests;
