//! Numeric spin transfer under five synthetic label sources. This archived
//! comparison uses anonymized numeric cues only, never a player's club ID.
use super::{delivery::wrap, json, BTreeMap, Pair, Path, Result, Value};
use crate::{
    impact::contact::random::Rng,
    npz::{Reader, Writer},
};
use std::array::from_fn;

mod panel;
pub use panel::{
    joint_report, joint_rows, load_splits, panel, panels, write, Dataset, Tables, CLUBS, COLUMNS,
    PROFILES, SOURCES, SPLITS, START,
};
mod model;
pub use model::{components, features, polar, prior, SpinModel};
mod net;
mod replay;
pub use replay::{export, historical_rate, replay, Frozen, Output};

pub type Input = [f64; 8];
pub type Row = [f64; 10];

pub const NOISE: Input = [1.6, 0.9, 0.6, 5., 1.6, 2.1, 5., 7.];
pub const FAMILIES: [&str; 5] = ["linear", "forest", "boost", "net", "residual"];
pub const EXACT: [(&str, &[usize]); 11] = [
    ("noisy", &[]),
    ("launch", &[0, 1, 2]),
    ("motion", &[3, 4, 5]),
    ("strike", &[6, 7]),
    ("pose", &[3, 4, 5, 6, 7]),
    ("all", &[0, 1, 2, 3, 4, 5, 6, 7]),
    ("speed", &[3]),
    ("attack", &[4]),
    ("path", &[5]),
    ("offset", &[6]),
    ("height", &[7]),
];

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn targets(rows: &[Row]) -> Vec<Pair> {
    rows.iter().map(|r| [r[8], r[9]]).collect()
}

pub fn perturb(rows: &[Row], seed: u64) -> Vec<Input> {
    let mut rng = Rng::new(seed);
    rows.iter()
        .map(|v| {
            let mut r = from_fn(|j| v[j] + rng.normal() * NOISE[j]);
            for j in [0, 3] {
                r[j] = r[j].max(1.);
            }
            r
        })
        .collect()
}

pub fn inputs(rows: &[Row], seed: u64, exact: &[usize]) -> Result<Vec<Input>> {
    if exact.iter().any(|&j| j >= 8) {
        return Err("invalid input column".into());
    }
    let mut result = perturb(rows, seed);
    for (r, raw) in result.iter_mut().zip(rows) {
        for &j in exact {
            r[j] = raw[j];
        }
    }
    Ok(result)
}

pub fn measure(predicted: &[Pair], truth: &[Pair]) -> Result<Value> {
    if predicted.is_empty()
        || predicted.len() != truth.len()
        || predicted
            .iter()
            .chain(truth)
            .any(|r| r[0] < 0. || r.iter().any(|v| !v.is_finite()))
    {
        return Err("this synthetic benchmark requires complete estimates".into());
    }
    let mut total = [0.; 2];
    let mut bias = [0.; 2];
    let mut passes = 0;
    for (p, y) in predicted.iter().zip(truth) {
        let d = [p[0] - y[0], wrap(p[1] - y[1])];
        for i in 0..2 {
            total[i] += d[i].abs();
            bias[i] += d[i];
        }
        passes += i32::from(d[0].abs() < 100. && d[1].abs() < 1.);
    }
    let n = truth.len();
    let average = |v: f64| (v / n as f64 * 1e4).round_ties_even() / 1e4;
    Ok(json!({"n":n,"mae":total.map(average),"bias":bias.map(average),"passes":passes}))
}

pub fn compare(data: &Dataset, family: &str, source: &str, phone: Option<&Path>) -> Result<Value> {
    let train = data
        .get("train")
        .and_then(|t| t.get(source))
        .ok_or("missing training source")?;
    let model = SpinModel::fit(family, &perturb(train, 5121), &targets(train), 243)?;
    let mut result = json!({"family":family,"training":source,"count":train.len()});
    for (split, seed) in [("dev", 6113), ("test", 7297)] {
        let panels = data.get(split).ok_or("missing evaluation split")?;
        for &name in &SOURCES {
            let table = panels.get(name).ok_or("incomplete panel")?;
            let p = model.predict(&perturb(table, seed))?;
            result[split][name] = measure(&p, &targets(table))?;
        }
    }
    if let Some(path) = phone {
        result["predictions"] = json!(model.predict(&Reader::open(path)?.rows("x")?)?);
    }
    Ok(result)
}

pub fn dev_choice<'a>(scores: &'a [Value], source: &str) -> Result<&'a str> {
    let mut best = f64::INFINITY;
    let mut family = None;
    for row in scores.iter().filter(|r| r["training"] == source) {
        let [rate, axis]: Pair =
            serde_json::from_value(row["dev"][source]["mae"].clone()).map_err(error)?;
        let cost = rate / 100. + axis;
        if cost < best {
            best = cost;
            family = row["family"].as_str();
        }
    }
    family.ok_or_else(|| "missing matching development score".into())
}

pub fn benchmark(directory: &Path) -> Result<Value> {
    let data = load_splits(directory)?;
    let mut scores = vec![];
    for family in FAMILIES {
        for source in SOURCES {
            scores.push(compare(&data, family, source, None)?);
        }
    }
    let mut chosen = json!({});
    for name in SOURCES {
        chosen[name] = json!(dev_choice(&scores, name)?);
    }
    Ok(
        json!({"version":"contact-transfer-v2","noise_std":NOISE,"dev_choice":chosen,"scores":scores}),
    )
}

pub fn sensitivity(directory: &Path) -> Result<Value> {
    let train = panels(directory, "train")?
        .remove("free")
        .ok_or("missing training set")?;
    let test = panels(directory, "test")?
        .remove("free")
        .ok_or("missing test set")?;
    let mut result = json!({});
    let (target, reference) = (targets(&train), targets(&test));
    for (name, cols) in EXACT {
        let model = SpinModel::fit("net", &inputs(&train, 5121, cols)?, &target, 243)?;
        result[name] = measure(&model.predict(&inputs(&test, 7297, cols)?)?, &reference)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests;

/// Reproduce the archived nine-club numeric coverage report.
pub fn run(args: &[String]) -> Result<()> {
    let (mut count, mut seed) = (100_000, START);
    let mut args = args.iter();
    while let Some(key) = args.next() {
        match key.as_str() {
            "--count" => {
                count = args
                    .next()
                    .ok_or("missing --count")?
                    .parse()
                    .map_err(error)?
            }
            "--seed" => {
                seed = args
                    .next()
                    .ok_or("missing --seed")?
                    .parse()
                    .map_err(error)?
            }
            _ => return Err("joint-strikes [--count N] [--seed N]".into()),
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&joint_report(count, seed)?).map_err(error)?
    );
    Ok(())
}
