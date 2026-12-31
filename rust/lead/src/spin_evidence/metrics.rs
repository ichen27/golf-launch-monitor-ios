use super::{json, Inputs, Pair, Result, Value};
use crate::impact::contact::random::Rng;
use std::array::from_fn;

pub fn errors(guess: Pair, truth: Pair) -> Pair {
    [
        (guess[0] - truth[0]).abs(),
        ((guess[1] - truth[1] + 180.).rem_euclid(360.) - 180.).abs(),
    ]
}

fn mean(rows: &[Pair]) -> Pair {
    from_fn(|j| rows.iter().map(|v| v[j]).sum::<f64>() / rows.len() as f64)
}

fn percentile(rows: &[Pair], p: f64) -> Pair {
    let k = (rows.len() - 1) as f64 * p;
    let t = k.fract();
    from_fn(|j| {
        let mut v = rows.iter().map(|r| r[j]).collect::<Vec<_>>();
        v.sort_unstable_by(f64::total_cmp);
        let a = v[k.floor() as usize];
        let b = v[k.ceil() as usize];
        a + t * (b - a)
    })
}

pub fn score(guess: &[Pair], truth: &[Pair]) -> Result<Value> {
    if guess.len() != truth.len() {
        return Err("spin length mismatch".into());
    }
    let valid = guess
        .iter()
        .zip(truth)
        .map(|(&p, &t)| errors(p, t))
        .filter(|d| d.iter().all(|v| v.is_finite()))
        .collect::<Vec<_>>();
    let joint = valid.iter().filter(|d| d[0] < 100. && d[1] < 1.).count();
    let mae = (!valid.is_empty()).then(|| mean(&valid));
    let p90 = (!valid.is_empty()).then(|| percentile(&valid, 0.90));
    Ok(json!({"total":truth.len(),"reads":valid.len(),"joint":joint,"mae":mae,"p90":p90}))
}

/// Descriptive shot resampling, with each draw shared between the two metrics.
pub fn paired(guess: &[Pair], baseline: &[Pair], truth: &[Pair]) -> Result<Value> {
    if guess.len() != truth.len() || baseline.len() != truth.len() {
        return Err("paired length mismatch".into());
    }
    let diff = guess
        .iter()
        .zip(baseline)
        .zip(truth)
        .filter_map(|((&g, &b), &t)| {
            let a = errors(g, t);
            let c = errors(b, t);
            let d = [a[0] - c[0], a[1] - c[1]];
            d.iter().all(|v| v.is_finite()).then_some(d)
        })
        .collect::<Vec<_>>();
    let n = diff.len();
    if n == 0 {
        return Ok(Value::Null);
    }
    if n > u32::MAX as usize {
        return Err("too many rows for resampling".into());
    }
    let mut rng = Rng::new(81);
    let samples = (0..2000)
        .map(|_| {
            let mut sum = [0.; 2];
            for _ in 0..n {
                let d = diff[rng.index(n)];
                sum[0] += d[0];
                sum[1] += d[1];
            }
            sum.map(|v| v / n as f64)
        })
        .collect::<Vec<_>>();
    Ok(
        json!({"n":n,"delta":mean(&diff),"limits":[percentile(&samples,0.025),percentile(&samples,0.975)]}),
    )
}

pub fn landing_scores(prediction: &[Pair], reference: &[Pair]) -> Result<Value> {
    if prediction.len() != reference.len() {
        return Err("landing length mismatch".into());
    }
    let forward = |[carry, side]: Pair| (carry * carry - side * side).max(0.).sqrt();
    let mut misses = Vec::new();
    let mut radial = 0.;
    for (&p, &t) in prediction.iter().zip(reference) {
        if p.iter().chain(&t).all(|v| v.is_finite()) {
            let delta = [(p[0] - t[0]).abs(), (p[1] - t[1]).abs()];
            radial += (forward(p) - forward(t)).hypot(delta[1]);
            misses.push(delta);
        }
    }
    let n = misses.len();
    let mae = (n > 0).then(|| mean(&misses));
    let miss = (n > 0).then(|| radial / n as f64);
    Ok(json!({"reads":n,"mae":mae,"radial_miss":miss}))
}

/// Average over every order of replacing the eight absolute inputs.
/// A predictor using face-to-path must recompute that relative angle for each
/// mixed row. Mixed strikes are a diagnostic and can be physically infeasible.
pub fn attribute_inputs(
    phone: &[Inputs],
    reference: &[Inputs],
    truth: &[Pair],
    predict: impl Fn(&[Inputs]) -> Result<Vec<Pair>>,
) -> Result<Value> {
    if phone.len() != reference.len() || truth.len() != phone.len() {
        return Err("attribution length mismatch".into());
    }
    let mut report = json!({});
    if phone.is_empty() {
        return Ok(report);
    }
    let mut mae = [[0.; 2]; 256];
    let mut mixed = phone.to_vec();
    for (mask, avg) in mae.iter_mut().enumerate() {
        for ((row, a), b) in mixed.iter_mut().zip(phone).zip(reference) {
            for j in 0..8 {
                row[j] = if mask & (1 << j) == 0 { a[j] } else { b[j] };
            }
        }
        let out = predict(&mixed)?;
        if out.len() != truth.len() || out.iter().flatten().any(|v| !v.is_finite()) {
            return Err("missing replacement prediction".into());
        }
        for (p, &t) in out.into_iter().zip(truth) {
            let delta = errors(p, t);
            avg[0] += delta[0];
            avg[1] += delta[1];
        }
        *avg = avg.map(|d| d / truth.len() as f64);
    }
    let names = [
        "ball_speed",
        "elevation",
        "direction",
        "club_speed",
        "attack",
        "path",
        "dynamic_loft",
        "face",
    ];
    let combinations = [1., 7., 21., 35., 35., 21., 7., 1.];
    for (i, name) in names.into_iter().enumerate() {
        let bit = 1 << i;
        let mut reduction = [0.; 2];
        for mask in (0usize..256).filter(|m| m & bit == 0) {
            let w = 1. / (8. * combinations[mask.count_ones() as usize]);
            for (j, r) in reduction.iter_mut().enumerate() {
                *r += w * (mae[mask][j] - mae[mask + bit][j]);
            }
        }
        report[name] = json!({"alone":mae[bit],"average_reduction":reduction});
    }
    Ok(report)
}
