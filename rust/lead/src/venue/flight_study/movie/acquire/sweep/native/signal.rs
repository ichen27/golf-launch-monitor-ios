//! Offline impact-pulse comparison on archived tee crops. Evaluation clips
//! provide no labels and therefore cannot influence fitting or thresholds.
use super::*;
use crate::impact::kernel::solve;
pub type Trace = [f64; 115];
pub type Features = [f64; 7];
pub fn changes(crop: &[u8]) -> Result<Trace> {
    const STRIDE: usize = 120 * 120 * 3;
    if crop.len() != 116 * STRIDE {
        return Err("expected 116 120×120 RGB or BGR frames".into());
    }
    let mut trace = [0.; 115];
    for (i, delta) in trace.iter_mut().enumerate() {
        for y in (55..113).step_by(2) {
            for x in (31..90).step_by(2) {
                let j = i * STRIDE + (120 * y + x) * 3;
                if (j..j + 3).any(|k| crop[k].abs_diff(crop[k + STRIDE]) > 45) {
                    *delta += 4.;
                }
            }
        }
    }
    Ok(trace)
}
pub fn candidates(area: &Trace) -> Result<(bool, Features)> {
    if area.iter().any(|&x| !x.is_finite() || x < 0.) {
        return Err("invalid motion area".into());
    }
    let mut fixed = false;
    let mut best = [0., 0., -1., 0., 0., 0., 0.];
    let edge = |v: &[f64]| {
        let mut a: [f64; 4] = v.try_into().unwrap();
        a.sort_by(f64::total_cmp);
        (a[1] + a[2]) * 0.5
    };
    for w in area.windows(21) {
        let peak = w[4..17].iter().copied().fold(0., f64::max);
        let floor = edge(&w[..4]).max(edge(&w[17..]));
        fixed |= peak >= 250. && peak >= 3. * floor;
        let ratio = peak / (40. + floor);
        if ratio > best[2] {
            let mut sorted: [f64; 21] = w.try_into().unwrap();
            sorted.sort_by(f64::total_cmp);
            best = [
                peak, floor, ratio, sorted[5], sorted[10], sorted[15], sorted[18],
            ]
        }
    }
    Ok((fixed, best))
}
fn logistic(x: &[Features], y: &[bool], test: &[Features]) -> Result<Vec<bool>> {
    let n = x.len() as f64;
    let positives = y.iter().filter(|&&p| p).count() as f64;
    let means: Features = std::array::from_fn(|j| x.iter().map(|row| row[j]).sum::<f64>() / n);
    let scales: Features = std::array::from_fn(|j| {
        let s = (x.iter().map(|r| (r[j] - means[j]).powi(2)).sum::<f64>() / n).sqrt();
        if s == 0. {
            1.
        } else {
            s
        }
    });
    let design = |row: &Features| -> [f64; 8] {
        std::array::from_fn(|j| {
            if j == 7 {
                1.
            } else {
                (row[j] - means[j]) / scales[j]
            }
        })
    };
    let dot = |x: [f64; 8], y: [f64; 8]| x.iter().zip(y).map(|(p, q)| p * q).sum::<f64>();
    let mut coef = [0.; 8];
    for _ in 0..100 {
        let mut h = vec![vec![0.; 8]; 8];
        let mut g = [[0.]; 8];
        for j in 0..7 {
            g[j][0] = coef[j];
            h[j][j] = 1.;
        }
        for (input, &label) in x.iter().zip(y) {
            let row = design(input);
            let w = n / (2. * if label { positives } else { n - positives });
            let p = 1. / (1. + (-dot(row, coef)).exp());
            for j in 0..8 {
                g[j][0] += w * (p - f64::from(u8::from(label))) * row[j];
                for k in 0..=j {
                    h[j][k] += w * p * (1. - p) * row[k] * row[j]
                }
            }
        }
        solve(h, &mut g)?;
        for (c, [d]) in coef.iter_mut().zip(g) {
            *c -= d;
        }
        if g.iter().all(|v| v[0].abs() < 1e-9) {
            break;
        }
    }
    Ok(test.iter().map(|t| dot(design(t), coef) > 0.).collect())
}
pub fn compare(train: &[Trace], labels: &[bool], eval: &[Trace]) -> Result<Value> {
    if labels.len() != train.len()
        || !labels.contains(&true)
        || !labels.contains(&false)
        || eval.is_empty()
    {
        return Err(
            "expected training labels from both classes and separate evaluation clips".into(),
        );
    }
    let x = train
        .iter()
        .map(|v| Ok(candidates(v)?.1))
        .collect::<Result<Vec<_>>>()?;
    let (fixed, test): (Vec<_>, Vec<_>) = eval
        .iter()
        .map(candidates)
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .unzip();
    Ok(
        json!({"pulse":fixed,"logistic":logistic(&x,labels,&test)?,"trees":trees::pulse(&x,labels,&test)}),
    )
}
#[test]
fn anchored_threshold_and_fit_see_only_the_training_block() -> Result<()> {
    let mut clip = vec![0; 116 * 120 * 120 * 3];
    for frame in clip
        .as_chunks_mut::<{ 120 * 120 * 3 }>()
        .0
        .iter_mut()
        .skip(55)
    {
        frame[..20 * 120 * 3].fill(255);
    }
    assert!(!candidates(&changes(&clip)?)?.0);
    for frame in clip
        .as_chunks_mut::<{ 120 * 120 * 3 }>()
        .0
        .iter_mut()
        .skip(55)
    {
        for y in 68..96 {
            frame[(y * 120 + 41) * 3..(y * 120 + 71) * 3].fill(180);
        }
    }
    assert!(candidates(&changes(&clip)?)?.0);
    assert!(changes(&clip[1..]).is_err());
    assert!(!candidates(&[400.; 115])?.0);
    let trace = |i: usize| {
        let mut out = [0.; 115];
        out[i] = 500.;
        out
    };
    let noise = [20.; 115];
    let train = (20..30).map(trace).chain([noise; 10]).collect::<Vec<_>>();
    let labels = (0..20).map(|i| i < 10).collect::<Vec<_>>();
    let report = compare(&train, &labels, &[noise, trace(70)])?;
    for key in ["pulse", "logistic", "trees"] {
        assert_eq!(report[key], json!([false, true]));
    }
    assert!(compare(&train, &[true; 20], &[noise]).is_err());
    Ok(())
}
