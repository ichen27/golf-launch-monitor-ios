//! Frozen-camera alternatives. History is held out by date. At prediction
//! time the normalization can only use unlabeled observations seen so far.
use super::{
    error, model::Ridge, panels, perturb, targets, BTreeMap, Input, Pair, Path, Reader, Result,
    SpinModel, Writer,
};
use crate::spin_evidence::delivery::median;
use std::array::from_fn;

pub struct Frozen {
    pub launch: Vec<[f64; 3]>,
    pub base: Vec<[f64; 4]>,
    pub pose: Vec<[f64; 18]>,
    pub difference: Vec<[f64; 18]>,
    pub flight: Vec<[f64; 4]>,
}
pub struct Output {
    pub predictions: BTreeMap<&'static str, Vec<[f64; 5]>>,
    pub used_pose: Vec<bool>,
    pub used_flight: Vec<bool>,
}

fn clipped(x: f64) -> f64 {
    if x.is_nan() {
        0.
    } else {
        x.clamp(-3., 3.)
    }
}
fn statistics(values: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    let xs: Vec<_> = values.filter(|x| x.is_finite()).collect();
    let n = xs.len() as f64;
    if n == 0. {
        return None;
    }
    let mean = xs.iter().sum::<f64>() / n;
    let variance = xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
    Some((median(xs)?, variance.sqrt()))
}

/// History columns are half the inverse swing radius, lateral and vertical
/// strike in mm, attack in degrees, then held-out reference minus fit in rpm.
pub fn historical_rate(
    history: &[[f64; 5]],
    observed: &[[f64; 4]],
    rate: &[f64],
) -> Result<Vec<f64>> {
    if history.len() < 2
        || observed.len() != rate.len()
        || history
            .iter()
            .any(|r| !r[4].is_finite() || r.iter().any(|x| x.is_infinite()))
    {
        return Err("expected four historical cues and a finite rate error".into());
    }
    let mut normal = [(0., 0.); 4];
    for (j, prior) in normal.iter_mut().enumerate() {
        let (center, spread) =
            statistics(history.iter().map(|r| r[j])).ok_or("empty historical cue")?;
        *prior = (center, spread.max(1e-4));
    }
    let n = history.len() as f64;
    let mean = history.iter().map(|r| r[4]).sum::<f64>() / n;
    let x: Vec<[f64; 4]> = history
        .iter()
        .map(|r| from_fn(|j| clipped((r[j] - normal[j].0) / normal[j].1)))
        .collect();
    let y: Vec<_> = history
        .iter()
        .map(|r| [(r[4] - mean).clamp(-3000., 3000.)])
        .collect();
    let beta = Ridge::fit(&x, &y, 0.35 * n)?.weights;
    let mut result = rate.to_vec();
    for (i, row) in observed.iter().enumerate() {
        if result[i].is_nan() {
            continue;
        }
        let t = i as f64 / (i + 12) as f64;
        for (j, &v) in row.iter().enumerate() {
            if !v.is_finite() {
                continue;
            }
            let (mu, sd) =
                statistics(observed[..=i].iter().map(|r| r[j])).ok_or("missing current cue")?;
            let center = normal[j].0 * (1. - t) + mu * t;
            let spread = normal[j].1 * (1. - t) + sd * t;
            result[i] += clipped((v - center) / spread) * beta[j][0];
        }
        result[i] = result[i].max(0.);
    }
    Ok(result)
}

fn aligned<const N: usize>(rows: &[[f64; N]], count: usize) -> bool {
    rows.len() == count && rows.iter().flatten().all(|x| !x.is_infinite())
}

/// The camera replay intentionally has no reference fields. A missing
/// baseline remains missing, even when motion cues are available.
pub fn replay(
    data: &Frozen,
    model: impl Fn(&[Input]) -> Result<Vec<Pair>>,
    history: Option<&[[f64; 5]]>,
) -> Result<Output> {
    let Frozen {
        launch,
        base,
        pose,
        difference,
        flight,
    } = data;
    let n = launch.len();
    if n == 0
        || !aligned(launch, n)
        || !aligned(base, n)
        || !aligned(pose, n)
        || !aligned(difference, n)
        || !aligned(flight, n)
        || launch.iter().any(|r| r[0] <= 0.)
        || base.iter().any(|r| r[2] < 0.)
    {
        return Err("expected aligned pose replay arrays with NaN for missing".into());
    }
    let mut baseline = Vec::with_capacity(n);
    let mut inputs = Vec::new();
    let mut observed = Vec::with_capacity(n);
    let mut used_pose = vec![false; n];
    let mut used_flight = vec![false; n];
    for i in 0..n {
        let [speed, elev, yaw] = launch[i];
        let raw = [speed, elev, yaw, base[i][2], base[i][3]];
        let d = &difference[i];
        let input = [
            speed,
            elev,
            yaw,
            d[5],
            d[6],
            d[7],
            pose[i][0] * 1000.,
            d[1] * 1000.,
        ];
        baseline.push(raw);
        observed.push([pose[i][16].hypot(pose[i][17]), input[6], input[7], input[4]]);
        if d[5] > 0. && raw.iter().chain(&input).all(|x| x.is_finite()) {
            used_pose[i] = true;
            used_flight[i] = flight[i][0].is_finite();
            inputs.push(input);
        }
    }
    let pairs = if inputs.is_empty() {
        vec![]
    } else {
        model(&inputs)?
    };
    if pairs.len() != inputs.len() {
        return Err("spin estimator changed sample count".into());
    }
    let mut free = baseline.clone();
    let mut cue = baseline.clone();
    let mut blend = baseline.clone();
    for (i, pair) in (0..n).filter(|&i| used_pose[i]).zip(pairs) {
        free[i][3..].copy_from_slice(&pair);
        // Empirical signs and scales were selected on one historical session.
        let d = &difference[i];
        let signals = [
            (0.94 - d[14]) / 0.05,
            (pose[i][16] - 0.37) / 0.03,
            d[15] - 1.,
            (5. - flight[i][0]) / 6.,
        ];
        let rate = (base[i][2] + 250. * signals.map(clipped).iter().sum::<f64>()).max(0.);
        cue[i] = free[i];
        cue[i][3] = rate;
        blend[i] = free[i];
        blend[i][3] = (rate + pair[0]) * 0.5;
    }
    let mut predictions = BTreeMap::new();
    if let Some(history) = history {
        let rates = historical_rate(
            history,
            &observed,
            &base.iter().map(|r| r[2]).collect::<Vec<_>>(),
        )?;
        let mut rows = free.clone();
        for i in 0..n {
            if used_pose[i] {
                rows[i][3] = rates[i];
            }
        }
        predictions.insert("historical", rows);
    }
    predictions.extend([
        ("free", free),
        ("cue", cue),
        ("blend", blend),
        ("baseline", baseline),
    ]);
    Ok(Output {
        predictions,
        used_pose,
        used_flight,
    })
}

fn read_history(path: &Path) -> Result<Vec<[f64; 5]>> {
    let f = npyz::NpyFile::new(std::fs::File::open(path).map_err(error)?).map_err(error)?;
    let &[count, 5] = f.shape() else {
        return Err("expected history matrix with five columns".into());
    };
    let n = usize::try_from(count).map_err(error)?;
    let column_major = f.order() == npyz::Order::Fortran;
    let values = match f.dtype() {
        npyz::DType::Plain(t) if t.num_bytes() == Some(4) => f
            .into_vec::<f32>()
            .map_err(error)?
            .into_iter()
            .map(f64::from)
            .collect(),
        _ => f.into_vec::<f64>().map_err(error)?,
    };
    Ok((0..n)
        .map(|i| from_fn(|j| values[if column_major { j * n + i } else { i * 5 + j }]))
        .collect())
}

pub fn export(
    directory: &Path,
    source: &Path,
    output: &Path,
    history: Option<&Path>,
) -> Result<()> {
    let train = panels(directory, "train")?
        .remove("free")
        .ok_or("missing free-head panel")?;
    let model = SpinModel::fit("linear", &perturb(&train, 5121), &targets(&train), 243)?;
    let mut data = Reader::open(source)?;
    let frozen = Frozen {
        launch: data.rows("launch")?,
        base: data.rows("base")?,
        pose: data.rows("pose")?,
        difference: data.rows("difference")?,
        flight: data.rows("flight")?,
    };
    let history = history.map(read_history).transpose()?;
    let result = replay(&frozen, |x| model.predict(x), history.as_deref())?;
    let mut writer = Writer::create(output)?;
    for (k, rows) in result.predictions {
        writer.rows(k, &rows)?;
    }
    writer.booleans("used_pose", &result.used_pose)?;
    writer.booleans("used_flight", &result.used_flight)?;
    writer.finish()
}
