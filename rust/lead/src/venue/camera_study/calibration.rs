//! Residual calibration of existing camera readings only.
use super::*;
use crate::impact::kernel;
use serde::{Deserialize, Serialize};

const CAP: [f64; 12] = [8., 3., 2., 18., 9., 7., 5., 7., 10., 10., 3500., 30.];

pub(super) fn difference(k: &str, x: f64, y: f64) -> f64 {
    if k == "axis_deg" {
        (x - y + 180.).rem_euclid(360.) - 180.
    } else {
        x - y
    }
}
fn eligible(k: &str, v: &Value) -> bool {
    match v[k]["source"].as_str() {
        Some("inferred") => matches!(k, "axis_deg" | "spin_rpm"),
        Some("image" | "unknown") => !matches!(k, "axis_deg" | "spin_rpm"),
        _ => false,
    }
}
pub(super) fn features(
    view: &str,
    club: &str,
    raw: &Value,
    values: &Value,
) -> Result<Option<Vec<f64>>> {
    let [nominal, rated, _, mass] = crate::portrait::clubs()
        .into_iter()
        .find(|(name, _)| name == club)
        .ok_or("unknown selected equipment")?
        .1;
    let data = FIELDS.map(|k| values[k]["value"].as_f64());
    let [speed, elev, direction, head, path, attack, face, loft, toe, height, rpm, axis] =
        data.map(|v| v.unwrap_or(0.));
    let mut x = data.map(|v| v.unwrap_or(0.)).to_vec();
    x.extend(data.map(|v| u8::from(v.is_some()) as f64));
    x.extend([
        nominal,
        nominal * nominal,
        rated,
        mass,
        u8::from(club == "Driver") as f64,
        speed * speed,
        speed * elev.to_radians().sin(),
        speed * elev.to_radians().cos(),
        speed * nominal,
        speed * elev,
        speed * direction,
        speed * path,
        head * nominal,
        head * attack,
        head * loft,
        head * toe,
        head * height,
        elev * direction,
        elev * path,
        face - path,
        loft - attack,
        (face - path) / (loft - attack).max(10.),
        rpm * axis.to_radians().sin(),
        rpm * axis.to_radians().cos(),
        rpm * speed,
        speed / head.max(30.),
    ]);
    match view {
        "behind" => {
            let Some(station) = raw["station"].as_array().filter(|s| {
                s.len() == 128 && s[38].as_f64() == Some(0.) && s[39].as_f64() == Some(0.)
            }) else {
                return Ok(None);
            };
            x.extend(
                station[12..48]
                    .iter()
                    .map(|v| v.as_f64().unwrap_or(f64::NAN)),
            );
        }
        "trail" => x.extend([
            raw["club"]["speedError"].as_f64().unwrap_or(0.),
            raw["club"]["count"].as_f64().unwrap_or(0.),
            raw["track"].as_array().map_or(0, Vec::len) as f64,
            raw["launch"]["medianPixelError"].as_f64().unwrap_or(0.),
        ]),
        "lead" => {
            x.extend(["ballPx", "positions", "headCount"].map(|k| raw[k].as_f64().unwrap_or(0.)))
        }
        _ => return Err("unknown position".into()),
    }
    Ok(x.iter().all(|v| v.is_finite()).then_some(x))
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub(super) struct Model {
    center: Vec<f64>,
    spread: Vec<f64>,
    beta: Vec<f64>,
    scale: f64,
    penalty: f64,
    n: usize,
}
pub(super) type Heads = BTreeMap<String, Model>;
#[derive(Clone)]
pub(super) struct Row {
    pub x: Option<Vec<f64>>,
    pub values: Value,
    pub reference: Value,
}
type Examples<'a> = Vec<(&'a [f64], f64)>;
fn examples<'a>(rows: &'a [Row], k: &str) -> Examples<'a> {
    rows.iter()
        .filter(|r| eligible(k, &r.values))
        .filter_map(|r| {
            let y = difference(k, r.reference[k].as_f64()?, r.values[k]["value"].as_f64()?);
            Some((r.x.as_deref()?, y))
        })
        .collect()
}

pub(super) fn percentile(mut xs: Vec<f64>, q: f64) -> f64 {
    xs.sort_unstable_by(f64::total_cmp);
    let p = q * (xs.len() - 1) as f64;
    let i = p as usize;
    xs[i] + (xs[p.ceil() as usize] - xs[i]) * p.fract()
}
fn mean(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}
fn dot(x: &[f64], y: &[f64]) -> f64 {
    x.iter().zip(y).map(|(x, y)| x * y).sum()
}
impl Model {
    fn design(&self, x: &[f64]) -> Result<Vec<f64>> {
        if x.len() != self.center.len()
            || self.spread.len() != x.len()
            || self.spread.iter().any(|v| *v <= 0.)
            || self.beta.len() != x.len() + 1
        {
            return Err("invalid camera head".into());
        }
        Ok(std::iter::once(1.)
            .chain((0..x.len()).map(|i| ((x[i] - self.center[i]) / self.spread[i]).clamp(-4., 4.)))
            .collect())
    }
    fn estimate(&self, x: &[f64], cap: f64) -> Result<f64> {
        Ok(dot(&self.design(x)?, &self.beta).clamp(-cap, cap))
    }
    fn fit(train: &Examples<'_>, penalty: f64) -> Result<Self> {
        let d = train[0].0.len();
        let n = train.len();
        let mut center = vec![0.; d];
        let mut spread = vec![0.; d];
        for &(x, _) in train {
            if x.len() != d {
                return Err("inconsistent feature width".into());
            }
            for (c, v) in center.iter_mut().zip(x) {
                *c += v;
            }
        }
        for c in &mut center {
            *c /= n as f64;
        }
        for &(x, _) in train {
            for i in 0..d {
                spread[i] += (x[i] - center[i]).powi(2);
            }
        }
        for s in &mut spread {
            *s = (*s / n as f64).sqrt();
            if *s < 1e-7 {
                *s = 1.;
            }
        }
        let mut model = Self {
            center,
            spread,
            beta: vec![0.; d + 1],
            n,
            penalty,
            scale: 1.,
        };
        let design = train
            .iter()
            .map(|&(x, _)| model.design(x))
            .collect::<Result<Vec<_>>>()?;
        let mut weights = vec![1.; n];
        for _ in 0..5 {
            let mut gram = vec![vec![0.; d + 1]; d + 1];
            for (i, row) in gram.iter_mut().enumerate().skip(1) {
                row[i] = penalty;
            }
            let mut rhs = vec![[0.]; d + 1];
            for ((x, &(_, y)), &w) in design.iter().zip(train).zip(&weights) {
                for (i, (&v, h)) in x.iter().zip(&mut gram).enumerate() {
                    for (a, &b) in h[..=i].iter_mut().zip(x) {
                        *a += v * w * b;
                    }
                    rhs[i][0] += v * w * y;
                }
            }
            kernel::solve(gram, &mut rhs)?;
            model.beta = rhs.into_iter().map(|r| r[0]).collect();
            let residual: Vec<_> = design
                .iter()
                .zip(train)
                .map(|(x, &(_, y))| (dot(x, &model.beta) - y).abs())
                .collect();
            let sigma = 1.5 * percentile(residual.clone(), 0.5).max(1e-5);
            weights = residual
                .iter()
                .map(|r| (sigma / r.max(1e-8)).min(1.))
                .collect();
        }
        Ok(model)
    }
}

pub(super) fn correct(heads: &Heads, x: Option<&[f64]>, values: &Value) -> Result<Value> {
    let mut output = values.clone();
    let Some(x) = x else { return Ok(output) };
    for (k, model) in heads {
        let j = FIELDS
            .iter()
            .position(|&v| v == k)
            .ok_or("unrecognized calibration field")?;
        if !eligible(k, values) {
            continue;
        }
        let mut v = values[k]["value"]
            .as_f64()
            .ok_or("missing observed value")?
            + model.scale * model.estimate(x, CAP[j])?;
        if k == "axis_deg" {
            v = difference(k, v, 0.);
        } else if (matches!(k.as_str(), "club_mph" | "ball_mph" | "spin_rpm") && v <= 0.)
            || (k.ends_with("_deg") && v.abs() > 180.)
        {
            continue;
        }
        output[k]["value"] = json!(v);
    }
    Ok(output)
}
fn passes(values: &Value, reference: &Value, gate: &[(&str, f64)]) -> bool {
    gate.iter().all(|&(k, limit)| {
        values[k]["value"]
            .as_f64()
            .zip(reference[k].as_f64())
            .is_some_and(|(v, y)| difference(k, v, y).abs() <= limit)
    })
}
pub(super) fn guard(heads: &mut Heads, dev: &[Row]) -> Result<()> {
    for (_, gate) in GATES {
        let mut change = 0;
        for row in dev {
            let after = correct(heads, row.x.as_deref(), &row.values)?;
            change += i32::from(passes(&after, &row.reference, gate))
                - i32::from(passes(&row.values, &row.reference, gate));
        }
        if change < 0 {
            for &(k, _) in gate {
                heads.remove(k);
            }
        }
    }
    Ok(())
}
pub(super) fn choose(train: &[Row], dev: &[Row]) -> Result<Heads> {
    let mut heads = Heads::new();
    for (k, cap) in FIELDS.into_iter().zip(CAP) {
        let t = examples(train, k);
        let z = examples(dev, k);
        if t.len().min(z.len()) < 80 {
            continue;
        }
        let original: Vec<_> = z.iter().map(|(_, v)| v.abs()).collect();
        let threshold = GATES
            .iter()
            .flat_map(|(_, g)| *g)
            .find(|(field, _)| *field == k)
            .map(|(_, t)| *t);
        let original_mean = mean(&original);
        let p95 = percentile(original.clone(), 0.95);
        let mut best = original_mean;
        for penalty in [5., 50., 500.] {
            let mut model = Model::fit(&t, penalty)?;
            let changes = z
                .iter()
                .map(|(x, _)| model.estimate(x, cap))
                .collect::<Result<Vec<_>>>()?;
            for scale in [0.5, 1.] {
                let error: Vec<_> = z
                    .iter()
                    .zip(&changes)
                    .map(|((_, e), dx)| difference(k, *e, scale * dx).abs())
                    .collect();
                let avg = mean(&error);
                if avg >= best
                    || avg > 0.985 * original_mean
                    || percentile(error.clone(), 0.95) > 1.05 * p95
                    || threshold.is_some_and(|limit| {
                        error.iter().filter(|&&x| x <= limit).count()
                            < original.iter().filter(|&&x| x <= limit).count()
                    })
                {
                    continue;
                }
                best = avg;
                model.scale = scale;
                heads.insert(k.to_string(), model.clone());
            }
        }
    }
    guard(&mut heads, dev)?;
    Ok(heads)
}
