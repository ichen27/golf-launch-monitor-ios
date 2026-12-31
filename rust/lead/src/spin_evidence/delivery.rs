//! Historical delivery denoising and separate spin-rate and axis estimates.
//! Spin-derived face orientation is a one-way diagnostic only.
use super::{
    estimate, json, paired, score, simulation::direction, study::history, Data, Inputs, Pair, Path,
    Predictions, Result, Session, Subset, Value,
};
use crate::{
    impact::{contact::random::Rng, kernel},
    npz::{Reader, Writer},
};
use jiff::civil::Date;
use std::{array::from_fn, collections::BTreeSet, fs};

/// Illustrative independent standard deviations in session column order.
pub const NOISE: Inputs = [2., 1., 1., 6., 2., 2., 3., 2., 4., 7.];

pub fn denoise(train: &[Inputs], observed: &[Inputs], noise: Inputs) -> Result<Vec<Inputs>> {
    if train.len() < 2
        || train.iter().flatten().any(|v| !v.is_finite())
        || observed.iter().flatten().any(|v| v.is_infinite())
        || noise.iter().any(|&v| !v.is_finite() || v <= 0.)
    {
        return Err("need complete history and positive noise standard deviations".into());
    }
    let center: Inputs = from_fn(|i| train.iter().map(|r| r[i]).sum::<f64>() / train.len() as f64);
    let mut cov = vec![vec![0.; 10]; 10];
    for (i, row) in cov.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = train
                .iter()
                .map(|x| (x[i] - center[i]) * (x[j] - center[j]))
                .sum::<f64>()
                / (train.len() - 1) as f64;
        }
    }
    let mut gain: [[f64; 5]; 10] = from_fn(|i| from_fn(|j| cov[i][j + 3]));
    for (i, row) in cov.iter_mut().enumerate() {
        row[i] += noise[i].powi(2);
    }
    kernel::solve(cov, &mut gain)?;
    let mut out = observed.to_vec();
    for (v, x) in out.iter_mut().zip(observed) {
        if x.iter().all(|v| v.is_finite()) && x[0] > 0. && x[3] > 0. {
            for j in 3..8 {
                v[j] = center[j]
                    + (0..10)
                        .map(|i| (x[i] - center[i]) * gain[i][j - 3])
                        .sum::<f64>();
            }
        }
    }
    Ok(out)
}

pub(super) fn median(mut values: Vec<f64>) -> Option<f64> {
    let n = values.len();
    values.sort_unstable_by(f64::total_cmp);
    (n > 0).then(|| (values[n / 2] + values[(n - 1) / 2]) * 0.5)
}

pub fn transverse(x: &Inputs) -> f64 {
    x[0] * direction(x[2], x[1]).cross(direction(x[7], x[6])).length()
}

pub fn coefficient(train: &Data) -> Result<f64> {
    if train.x.len() != train.y.len() {
        return Err("unaligned contact labels".into());
    }
    let ratios = train
        .x
        .iter()
        .zip(&train.y)
        .filter_map(|(x, y)| {
            let v = transverse(x);
            (v > 1e-6).then(|| y[0] / v)
        })
        .collect();
    median(ratios).ok_or_else(|| "need nonzero transverse velocity in training".into())
}

pub(super) fn wrap(x: f64) -> f64 {
    (x + 180.).rem_euclid(360.) - 180.
}

pub fn plane(x: &Inputs, face: bool) -> f64 {
    let i = if face { 6 } else { 4 };
    let launch = direction(x[2], x[1]);
    let normal = direction(x[i + 1], x[i]).cross(launch);
    if !(x[0] > 0. && normal.length() > 1e-6) {
        return f64::NAN;
    }
    let right = direction(x[2] + 90., 0.);
    let up = launch.cross(right);
    wrap(normal.dot(up).atan2(-normal.dot(right)).to_degrees() + if face { 180. } else { 0. })
}

pub fn inferred_orientation(mut obs: Inputs, rate: f64, slope: f64) -> Inputs {
    let ball = direction(obs[2], obs[1]);
    let club = direction(obs[5], obs[4]);
    let tangent = ball * ball.dot(club) - club;
    let length = tangent.length();
    let scale = slope * obs[0];
    obs[6..8].fill(f64::NAN);
    if length > 1e-6 && scale > 0. && rate >= 0. && rate <= scale {
        let s = rate / scale;
        let normal = ball * (1. - s * s).sqrt() + tangent * s / length;
        obs[6] = normal.z.clamp(-1., 1.).asin().to_degrees();
        obs[7] = normal.y.atan2(normal.x).to_degrees();
    }
    obs
}

pub fn candidates(train: &Data, obs: &[Inputs]) -> Result<(Vec<Inputs>, Predictions)> {
    let (x, y) = (&train.x, &train.y);
    if x.len() != y.len()
        || y.iter()
            .any(|t| t[0] <= 0. || t.iter().any(|v| !v.is_finite()))
        || x.iter().any(|v| v[0] <= 0. || v[3] <= 0.)
    {
        return Err("need positive speeds and aligned positive spin labels".into());
    }
    let filtered = denoise(x, obs, NOISE)?;
    let slope = coefficient(train)?;
    let (mut num, mut den) = (0., 1.);
    for (v, t) in x.iter().zip(y) {
        let residual = wrap(t[1] - plane(v, false));
        if residual.is_finite() {
            num += v[8] * residual;
            den += v[8] * v[8];
        }
    }
    let gear = num / den;
    let predict = |rows: &[Inputs]| {
        rows.iter()
            .map(|v| {
                let rate = if v[0] > 0. {
                    slope * transverse(v)
                } else {
                    f64::NAN
                };
                let axis = if v[3] > 0. {
                    wrap(plane(v, false) + v[8] * gear)
                } else {
                    f64::NAN
                };
                [rate, axis]
            })
            .collect::<Vec<_>>()
    };
    let center = from_fn(|j| median(y.iter().map(|t| t[j]).collect()).unwrap());
    let constant = obs
        .iter()
        .map(|v| {
            if v[0] > 0. && v[..3].iter().all(|x| x.is_finite()) {
                center
            } else {
                [f64::NAN; 2]
            }
        })
        .collect();
    let estimates = Predictions::from([
        ("constant".into(), constant),
        ("forest".into(), estimate(x, y, Subset::Full, obs)?),
        ("raw".into(), predict(obs)),
        ("filtered".into(), predict(&filtered)),
    ]);
    Ok((filtered, estimates))
}

fn delivery_scores(observed: &[Inputs], truth: &[Inputs]) -> Value {
    let mut report = json!({});
    for (j, name) in ["speed", "attack", "path", "loft", "face", "toe", "height"]
        .into_iter()
        .enumerate()
    {
        let i = j + 3;
        let mut sum = 0.;
        let mut signed = 0.;
        let mut n = 0;
        for (a, b) in observed.iter().zip(truth) {
            let d = a[i] - b[i];
            if d.is_finite() {
                sum += d.abs();
                signed += d;
                n += 1;
            }
        }
        report[name] =
            json!({"n":n,"mae":(n>0).then(||sum/n as f64),"bias":(n>0).then(||signed/n as f64)});
    }
    report
}

fn scores(predictions: &Predictions, truth: &[Pair]) -> Result<Value> {
    let mut result = json!({});
    for (k, p) in predictions {
        result[k] = score(p, truth)?;
    }
    Ok(result)
}

pub fn forward(dates: &[Date], data: &Data) -> Result<Value> {
    let days = dates.iter().collect::<BTreeSet<_>>();
    if days.len() < 2
        || dates.len() != data.x.len()
        || dates.len() != data.y.len()
        || dates
            .iter()
            .filter(|d| *d == *days.first().unwrap())
            .count()
            < 2
    {
        return Err("need at least two initial contacts and a later date".into());
    }
    let mut rng = Rng::new(87);
    let mut board = json!({});
    for panel in ["measured", "perturbed"] {
        let mut daily = json!({});
        let mut guesses = Predictions::new();
        let (mut raw, mut corrections, mut targets, mut truth) = (vec![], vec![], vec![], vec![]);
        for &day in days.iter().skip(1) {
            let mut train = Data::default();
            let (mut observed, mut labels) = (vec![], vec![]);
            for ((&x, &y), date) in data.x.iter().zip(&data.y).zip(dates) {
                if date < day {
                    train.x.push(x);
                    train.y.push(y);
                } else if date == day {
                    targets.push(x);
                    labels.push(y);
                    observed.push(if panel == "perturbed" {
                        from_fn(|i| x[i] + rng.normal() * NOISE[i])
                    } else {
                        x
                    });
                }
            }
            let (corrected, predictions) = candidates(&train, &observed)?;
            daily[day.to_string()] = json!({"train":train.x.len(),"test":observed.len(),"spin":scores(&predictions,&labels)?});
            for (k, p) in predictions {
                guesses.entry(k).or_default().extend(p);
            }
            truth.extend(labels);
            corrections.extend(corrected);
            raw.extend(observed);
        }
        board[panel] = json!({"dates":daily,"pooled":scores(&guesses,&truth)?,"raw":delivery_scores(&raw,&targets),"filtered":delivery_scores(&corrections,&targets)});
    }
    Ok(board)
}

/// Controls for common dependence between monitor fields on the same shot.
pub fn coupling(
    phone: &[Inputs],
    reference: &[Inputs],
    truth: &[Pair],
    slope: f64,
) -> Result<(Value, Vec<Pair>)> {
    if phone.len() != reference.len() || reference.len() != truth.len() {
        return Err("mismatched coupling rows".into());
    }
    let mut rates = vec![];
    let (mut n_rate, mut n_axis) = (0, 0);
    let (mut errors, mut axes) = ([0.; 5], [0.; 3]);
    let mut tolerance = vec![];
    for ((p, r), t) in phone.iter().zip(reference).zip(truth) {
        let pair = [slope * transverse(r), slope * transverse(p)];
        if pair.iter().all(|v| v.is_finite()) && p[0] > 0. && r[0] > 0. {
            n_rate += 1;
            rates.push(pair);
            let a = (pair[0] / (slope * r[0])).clamp(0., 1.).asin();
            let b = (pair[1] / (slope * p[0])).clamp(0., 1.).asin();
            errors[0] += (pair[0] - t[0]).abs();
            errors[1] += (pair[1] - t[0]).abs();
            errors[2] += (slope * p[0] * a.sin() - t[0]).abs();
            errors[3] += (slope * r[0] * b.sin() - t[0]).abs();
            errors[4] += (a - b).abs().to_degrees();
            let sensitivity = slope * r[0] * a.cos();
            if sensitivity > 1e-6 {
                tolerance.push((100. / sensitivity).to_degrees());
            }
        } else {
            rates.push([f64::NAN; 2]);
        }
        let a = plane(r, false);
        let b = plane(r, true);
        if a.is_finite() && b.is_finite() {
            n_axis += 1;
            axes[0] += wrap(a - b).abs();
            axes[1] += wrap(a - t[1]).abs();
            axes[2] += wrap(b - t[1]).abs();
        }
    }
    let mean = |j: usize| (n_rate > 0).then(|| errors[j] / n_rate as f64);
    let report = json!({
        "rpm_per_mph":slope,"rate_pairs":n_rate,
        "reference_rate_mae":mean(0),"phone_rate_mae":mean(1),
        "phone_speed_only_mae":mean(2),"phone_angle_only_mae":mean(3),"separation_mae":mean(4),
        "median_degrees_per_100_rpm":median(tolerance),"axis_pairs":n_axis,
        "plane_disagreement":(n_axis>0).then(||axes[0]/n_axis as f64),
        "axis_mae":(n_axis>0).then(||[axes[1]/n_axis as f64,axes[2]/n_axis as f64])
    });
    Ok((report, rates))
}

pub fn read_hybrid(path: &Path, session: &Session) -> Result<Vec<Pair>> {
    let mut r = Reader::open(path)?;
    let hybrid = r.rows::<2>("hybrid")?;
    let replay = r.rows::<2>("replay")?;
    if session.id != r.integers("id")?
        || replay.len() != session.replay.len()
        || hybrid.len() != replay.len()
        || hybrid
            .iter()
            .any(|p| p[0] < 0. || p[0].is_infinite() || p[1].is_infinite())
        || replay
            .iter()
            .flatten()
            .zip(session.replay.iter().flatten())
            .any(|(a, b)| a != b && !(a.is_nan() && b.is_nan()))
    {
        return Err("hybrid archive does not match this session".into());
    }
    Ok(hybrid)
}

pub struct Delivery {
    pub report: Value,
    pub guesses: Predictions,
    pub filtered: Vec<Inputs>,
    pub implied: Vec<Inputs>,
    pub paired_rate: Vec<Pair>,
}

pub fn study(
    dates: &[Date],
    train: &Data,
    s: &Session,
    hybrid: Option<Vec<Pair>>,
) -> Result<Delivery> {
    s.validate()?;
    let (filtered, mut guesses) = candidates(train, &s.phone)?;
    if let Some(p) = hybrid {
        guesses.insert("hybrid".into(), p);
    }
    guesses.insert("replay".into(), s.replay.clone());
    let split = s
        .replay
        .iter()
        .zip(&guesses["raw"])
        .map(|(t, p)| [t[0], p[1]])
        .collect();
    guesses.insert("split".into(), split);

    // The reverse pass estimates orientation using replay spin. Score its
    // agreement with reference pose without returning it to any predictor.
    let slope = coefficient(train)?;
    let implied = s
        .phone
        .iter()
        .zip(&s.replay)
        .map(|(&x, p)| inferred_orientation(x, p[0], slope))
        .collect::<Vec<_>>();
    let (check, paired_rate) = coupling(&s.phone, &s.reference, &s.truth, slope)?;
    let mut report = json!({
        "history":train.x.len(),"days":dates.iter().collect::<BTreeSet<_>>().len(),
        "attempts":s.attempts,"day":s.day,"matched":s.id.len(),
        "forward":forward(dates,train)?,"coupling":check,"phone":scores(&guesses,&s.truth)?,
        "delivery":{"raw":delivery_scores(&s.phone,&s.reference),"filtered":delivery_scores(&filtered,&s.reference),"implied":delivery_scores(&implied,&s.reference)}
    });
    for (k, p) in &guesses {
        report["vs_replay"][k] = paired(p, &s.replay, &s.truth)?;
    }
    Ok(Delivery {
        report,
        guesses,
        filtered,
        implied,
        paired_rate,
    })
}

pub fn write(
    history_path: &Path,
    s: &Session,
    output: &Path,
    archive: Option<&Path>,
) -> Result<()> {
    let (dates, train) = history(history_path, &s.day, true)?;
    let prior = archive.map(|p| read_hybrid(p, s)).transpose()?;
    let delivery = study(&dates, &train, s, prior)?;
    let mut directory = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        directory.mode(0o700);
    }
    directory.create(output).map_err(|e| e.to_string())?;
    let mut writer = Writer::create(&output.join("predictions.npz"))?;
    writer.integers("id", &s.id)?;
    for (name, v) in &delivery.guesses {
        writer.rows(name, v)?;
    }
    writer.rows("phone_inputs", &s.phone)?;
    writer.rows("filtered_inputs", &delivery.filtered)?;
    writer.rows("implied_inputs", &delivery.implied)?;
    writer.rows("paired_rate", &delivery.paired_rate)?;
    writer.finish()?;
    let summary = serde_json::to_string_pretty(&delivery.report).map_err(|e| e.to_string())?;
    fs::write(output.join("summary.json"), format!("{summary}\n")).map_err(|e| e.to_string())
}

pub fn run(args: &[String]) -> Result<()> {
    let (history, session, output, archive) = match args {
        [h, s, o] => (h, s, o, None),
        [h, s, o, flag, a] if flag == "--archive" => (h, s, o, Some(Path::new(a))),
        _ => return Err(
            "expected delivery-calibration HISTORY_CSV SESSION_NPZ NEW_OUTPUT [--archive SPIN_NPZ]"
                .into(),
        ),
    };
    let s = Session::load(Path::new(session))?;
    write(Path::new(history), &s, Path::new(output), archive)
}

#[cfg(test)]
mod tests;
