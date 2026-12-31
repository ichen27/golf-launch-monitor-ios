//! Fit each club on training rows only and choose the regularization,
//! spin parameterization and per-output motion gates on development rows.
use super::*;
use crate::impact::kernel;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
pub const LAUNCH: [usize; 6] = [0, 1, 2, 28, 29, 30];
const RECENTER: [usize; 18] = [
    0, 1, 2, 8, 9, 10, 11, 12, 13, 18, 19, 20, 21, 22, 23, 28, 29, 30,
];
const TARGETS: [&str; 6] = ["speed", "path", "face", "side", "height", "loft"];
pub type Input = [f64; 34];
pub type Output = [f64; 8];
type Pair = (Input, Output);
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Regression {
    pub columns: Vec<usize>,
    #[serde(default)]
    pub vector: bool,
    pub center: Vec<f64>,
    pub scale: Vec<f64>,
    pub weights: [Vec<f64>; 8],
    pub bias: Output,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Family {
    pub simple: Regression,
    pub motion: Regression,
    #[serde(rename = "use")]
    pub enabled: [bool; 8],
    #[serde(rename = "speedScale")]
    pub speed_scale: f64,
}
#[derive(Serialize, Deserialize)]
pub struct Model {
    pub version: usize,
    pub driver: Family,
    pub iron: Family,
}
pub fn load(path: &Path) -> Result<Vec<Value>> {
    BufReader::new(fs::File::open(path).map_err(err)?)
        .lines()
        .map(|v| serde_json::from_str(&v.map_err(err)?).map_err(err))
        .collect()
}
pub fn check(rows: &[Value], split: &str) -> Result<BTreeSet<u64>> {
    let mut seen = BTreeSet::new();
    for row in rows {
        let truth = &row["ref"];
        if truth["split"] != split
            || !seen.insert(truth["seed"].as_u64().ok_or("missing strike seed")?)
        {
            return Err("duplicate delivery or mixed partitions".into());
        }
    }
    if seen.is_empty() {
        return Err("empty Close Trail partition".into());
    }
    Ok(seen)
}
pub fn inputs(raw: &[f64]) -> Result<Input> {
    if !matches!(raw.len(), 3 | 28) || raw.iter().any(|v| !v.is_finite()) || raw[0] <= 0. {
        return Err("expected a valid launch or two-sided motion record".into());
    }
    let (v, e, a) = (raw[0], raw[1], raw[2]);
    let mut x = [0.; 34];
    x[..raw.len()].copy_from_slice(raw);
    let extra = [
        v * e,
        e * a,
        v * a,
        (x[9] - x[19]) / v,
        x[20] - x[10],
        x[24] - x[14],
    ];
    x[28..].copy_from_slice(&extra);
    if x.iter().any(|v| !v.is_finite()) {
        return Err("invalid motion features".into());
    }
    Ok(x)
}
pub(super) fn record(p: &Value, k: &str) -> Result<Input> {
    let a: Vec<f64> = serde_json::from_value(p[k].clone()).map_err(err)?;
    if a.len() != if k == "launch" { 3 } else { 28 } {
        return Err("invalid motion vector size".into());
    }
    inputs(&a)
}
pub(super) fn targets(r: &Value) -> Result<Output> {
    let mut y = [0.; 8];
    for (v, name) in y.iter_mut().zip(TARGETS) {
        *v = num(&r[name])?;
    }
    y[6] = num(&r["shot"][3])?;
    y[7] = num(&r["shot"][4])?;
    Ok(y)
}
fn pairs(rows: &[Value], club: &str, motion: bool) -> Result<Vec<Pair>> {
    let mut pairs = vec![];
    for row in rows {
        let (r, p) = (&row["ref"], &row["pred"]);
        if r["club"] == club
            && r["miss"] == false
            && p.get("launch").is_some()
            && (!motion || p.get("trail").is_some())
        {
            pairs.push((
                record(p, if motion { "trail" } else { "launch" })?,
                targets(r)?,
            ));
        }
    }
    if pairs.len() < 8 {
        return Err(format!("too few {club} examples"));
    }
    Ok(pairs)
}
fn quantile(values: &[f64], q: f64) -> f64 {
    let pos = q * (values.len() - 1) as f64;
    let k = pos as usize;
    values[k] + pos.fract() * (values[pos.ceil() as usize] - values[k])
}
impl Regression {
    pub fn predict(&self, x: &Input) -> Result<Output> {
        let n = self.columns.len();
        if n == 0
            || self.center.len() != n
            || self.scale.len() != n
            || self.weights.iter().any(|w| w.len() != n)
            || self.columns.iter().any(|&i| i >= 34)
            || self.scale.iter().any(|&s| s <= 0.)
        {
            return Err("malformed Close Trail regression".into());
        }
        let mut y = self.bias;
        for (j, &i) in self.columns.iter().enumerate() {
            let u = ((x[i] - self.center[j]) / self.scale[j]).clamp(-2.5, 2.5);
            for (w, v) in self.weights.iter().zip(&mut y) {
                *v += w[j] * u;
            }
        }
        if self.vector {
            let (back, side) = (y[6], y[7]);
            y[6] = x[0] * back.hypot(side);
            y[7] = side.atan2(back).to_degrees();
        }
        if y.iter().any(|v| !v.is_finite()) {
            return Err("nonfinite motion prediction".into());
        }
        Ok(y)
    }
}
pub fn fit(
    data: &[(Input, Output)],
    columns: &[usize],
    penalty: f64,
    vector: bool,
) -> Result<Regression> {
    if data.is_empty() || columns.is_empty() || columns.iter().any(|&j| j >= 34) || penalty <= 0. {
        return Err("invalid ridge design".into());
    }
    let n = data.len() as f64;
    let k = columns.len();
    let mut center = vec![];
    let mut scale = vec![];
    for &i in columns {
        let mut v: Vec<_> = data.iter().map(|row| row.0[i]).collect();
        v.sort_by(f64::total_cmp);
        center.push(quantile(&v, 0.5));
        scale.push((quantile(&v, 0.75) - quantile(&v, 0.25)).max(1e-6));
    }
    let mut av = vec![0.; k];
    let mut bias = [0.; 8];
    let mut rows = Vec::with_capacity(data.len());
    for &(x, mut y) in data {
        if vector {
            if x[0] <= 0. {
                return Err("spin vector needs positive launch speed".into());
            }
            let mag = y[6] / x[0];
            let (s, c) = y[7].to_radians().sin_cos();
            y[6] = mag * c;
            y[7] = mag * s;
        }
        let u: Vec<_> = columns
            .iter()
            .enumerate()
            .map(|(j, &i)| ((x[i] - center[j]) / scale[j]).clamp(-2.5, 2.5))
            .collect();
        for (mean, v) in av.iter_mut().zip(&u) {
            *mean += v;
        }
        for (mean, v) in bias.iter_mut().zip(y) {
            *mean += v;
        }
        rows.push((u, y));
    }
    for v in av.iter_mut().chain(&mut bias) {
        *v /= n;
    }
    let mut a = vec![vec![0.; k]; k];
    let mut b = vec![[0.; 8]; k];
    for (i, col) in a.iter_mut().enumerate() {
        col[i] = penalty;
    }
    for (u, y) in rows {
        for j in 0..k {
            let x = u[j] - av[j];
            for i in 0..=j {
                a[j][i] += x * (u[i] - av[i]);
            }
            for i in 0..8 {
                b[j][i] += x * (y[i] - bias[i]);
            }
        }
    }
    kernel::solve(a, &mut b)?;
    for (x, w) in av.iter().zip(&b) {
        for i in 0..8 {
            bias[i] -= x * w[i];
        }
    }
    Ok(Regression {
        columns: columns.to_vec(),
        vector,
        center,
        scale,
        weights: from_fn(|i| b.iter().map(|row| row[i]).collect()),
        bias,
    })
}
pub(super) fn error(i: usize, a: f64, b: f64) -> f64 {
    if i == 7 {
        ((a - b + 180.).rem_euclid(360.) - 180.).abs()
    } else {
        (a - b).abs()
    }
}
fn select(
    train: &[Pair],
    dev: &[Pair],
    groups: &[&[usize]],
    scale: Output,
) -> Result<(Regression, Output)> {
    let mut best = None;
    let mut cost = f64::INFINITY;
    for cols in groups {
        for p in [0.1, 1., 8., 32.] {
            for vector in [false, true] {
                let model = fit(train, cols, p, vector)?;
                let mut loss = [0.; 8];
                for (x, y) in dev {
                    let pred = model.predict(x)?;
                    for j in 0..8 {
                        loss[j] += error(j, pred[j], y[j]);
                    }
                }
                let loss = loss.map(|v| v / dev.len() as f64);
                let value = loss
                    .iter()
                    .zip(scale)
                    .map(|(v, s)| v / s.max(1e-6))
                    .sum::<f64>();
                if value < cost {
                    best = Some((model, loss));
                    cost = value;
                }
            }
        }
    }
    best.ok_or_else(|| "no usable motion model".into())
}
fn family(train: &[Value], dev: &[Value], club: &str) -> Result<Family> {
    let a = pairs(train, club, false)?;
    let b = pairs(train, club, true)?;
    let d = pairs(dev, club, true)?;
    if b.len() < 40 || d.len() < 15 {
        return Err("insufficient matched swings".into());
    }
    let n = d.len() as f64;
    let scale = from_fn(|i| {
        let mean = d.iter().map(|r| r.1[i]).sum::<f64>() / n;
        (d.iter().map(|r| (r.1[i] - mean).powi(2)).sum::<f64>() / n).sqrt()
    });
    let (simple, mut base) = select(&a, &d, &[&LAUNCH], scale)?;
    for i in [3, 4] {
        base[i] = base[i].min(d.iter().map(|r| r.1[i].abs()).sum::<f64>() / n);
    }
    let shape: [usize; 34] = from_fn(|i| i);
    let (motion, cost) = select(&b, &d, &[&RECENTER, &shape], base)?;
    let enabled = from_fn(|i| cost[i] < 0.95 * base[i]);
    let mut ratios = vec![];
    for row in train {
        let (r, p) = (&row["ref"], &row["pred"]);
        if r["club"] == club && r["miss"] == false && p.get("launch").is_some() {
            ratios.push(num(&r["shot"][0])? * 0.44704 / num(&p["launch"][0])?);
        }
    }
    ratios.sort_by(f64::total_cmp);
    Ok(Family {
        simple,
        motion,
        enabled,
        speed_scale: quantile(&ratios, 0.5).clamp(0.94, 1.06),
    })
}
pub fn fit_archived(train: &[Value], dev: &[Value]) -> Result<Model> {
    if !check(train, "train")?.is_disjoint(&check(dev, "dev")?) {
        return Err("overlapping partitions".into());
    }
    Ok(Model {
        version: 2,
        driver: family(train, dev, "Driver")?,
        iron: family(train, dev, "7i")?,
    })
}
