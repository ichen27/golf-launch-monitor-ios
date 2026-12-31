//! Archived strike-location ambiguity check and leave-one-date-out transfer.
//! Offsets are labels only. Missing entries use NaN, never a zero sentinel.
use super::Result;
use crate::{
    impact::{
        contact::{forest::ForestSpec, random::Rng},
        kernel::solve,
    },
    portrait::views::offset_strike,
    spin_evidence::simulation::direction,
};
use glam::{DMat3, DVec3 as V};
use jiff::civil::Date;
use serde_json::{json, Value};
use std::{
    array::from_fn,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

fn impact(q: V, [x, y]: [f64; 2]) -> Result<[V; 4]> {
    let n = direction(q.x, q.y);
    let right = direction(q.x + 90., 0.);
    let arm = 0.04 * n + 0.001 * (x * right + y * n.cross(right));
    offset_strike(
        45. * V::X,
        n,
        0.203,
        V::new(0.0003, 0.0003, 0.00045),
        arm,
        q.z,
        0.22,
    )
}
pub fn ambiguity() -> Result<Value> {
    let low = [-15., -7.];
    let high = [15., 7.];
    let first = V::new(0., 12., 0.8);
    let reference = impact(first, low)?[0];
    let mut q = first;
    // Solve for the unknown yaw, loft and normal restitution giving the
    // identical velocity at the opposite contact point.
    for _ in 0..20 {
        let v = impact(q, high)?[0];
        if (v - reference).length() <= 1e-9 {
            break;
        }
        let mut j = DMat3::ZERO;
        for (i, d) in [V::X, V::Y, V::Z].into_iter().enumerate() {
            let h = 1e-6;
            *j.col_mut(i) = (impact(q + h * d, high)?[0] - v) / h
        }
        q = (q - j.inverse() * (v - reference))
            .clamp(V::new(-15., 3., 0.65), V::new(15., 25., 0.85));
    }
    if !q.is_finite() || (impact(q, high)?[0] - reference).length() > 1e-6 {
        return Err("could not match launch velocities".into());
    }
    let example = |q: V, offset: [f64; 2]| -> Result<Value> {
        let [v, w, ..] = impact(q, offset)?;
        Ok(
            json!({"offset_mm":offset,"face_loft_restitution":q.to_array(),"ball_velocity_mps":v.to_array(),"rpm":w.length()*30./std::f64::consts::PI}),
        )
    };
    Ok(
        json!({"club_mph_attack_path":[45./0.44704,0,0],"examples":[example(first,low)?,example(q,high)?]}),
    )
}
type X = [f64; 6];
type Y = [f64; 2];
type Predictions = BTreeMap<&'static str, Vec<Y>>;
const MODELS: [&str; 5] = ["ridge", "huber", "knn", "extra", "extra-noise"];
fn quantile(mut v: Vec<f64>, p: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    let k = p * (v.len() - 1) as f64;
    let j = k as usize;
    v[j] + (v[k.ceil() as usize] - v[j]) * k.fract()
}
fn features<const N: usize>(row: X) -> [f64; N] {
    let [v, e, d, head, attack, path] = row;
    let mut x = [0.; N];
    let n = if N == 5 { 3 } else { 6 };
    x[..n].copy_from_slice(&row[..n]);
    x[n] = d.abs();
    x[n + 1] = v * e.to_radians().sin();
    if n == 6 {
        x[n + 2..].copy_from_slice(&[
            v / head,
            e - attack,
            d - path,
            (d - path).abs(),
            v / head - (e - attack).to_radians().cos(),
        ])
    }
    x
}
fn linear<const N: usize>(
    x: &[[f64; N]],
    y: &[Y],
    column: usize,
    robust: bool,
) -> Result<Vec<f64>> {
    // Iterate weighted least squares for Huber's joint scale and slope
    // objective. Solve the convex scale subproblem by bisection.
    let mut weights = vec![1.; x.len()];
    let mut beta = vec![0.; N + 1];
    for _ in 0..if robust { 500 } else { 1 } {
        let mut gram = vec![vec![0.; N + 1]; N + 1];
        let mut rhs = vec![[0.]; N + 1];
        for ((row, target), &weight) in x.iter().zip(y).zip(&weights) {
            for (a, v) in std::iter::once(1.).chain(row.iter().copied()).enumerate() {
                let w = v * weight;
                rhs[a][0] += w * target[column];
                gram[a][0] += w;
                for (b, &u) in row.iter().take(a).enumerate() {
                    gram[a][b + 1] += w * u
                }
            }
        }
        for (i, row) in gram.iter_mut().enumerate().skip(1) {
            row[i] += if robust { 1e-4 } else { 20. }
        }
        solve(gram, &mut rhs)?;
        let mut delta = 0_f64;
        for (b, [v]) in beta.iter_mut().zip(rhs) {
            delta = delta.max((*b - v).abs());
            *b = v
        }
        if !robust || delta < 1e-8 {
            break;
        }
        let residual = x
            .iter()
            .zip(y)
            .map(|(r, y)| (apply(&beta, r) - y[column]).abs())
            .collect::<Vec<_>>();
        let (mut low, mut high) = (0., residual.iter().copied().fold(1e-8, f64::max));
        for _ in 0..44 {
            let scale = (low + high) * 0.5;
            let energy = residual
                .iter()
                .map(|&r| (r / scale).min(1.35).powi(2))
                .sum::<f64>();
            if energy > x.len() as f64 {
                low = scale
            } else {
                high = scale
            }
        }
        for (w, r) in weights.iter_mut().zip(residual) {
            *w = 1. / high.max(r / 1.35).max(1e-8)
        }
    }
    Ok(beta)
}
fn apply(beta: &[f64], x: &[f64]) -> f64 {
    beta[0] + beta[1..].iter().zip(x).map(|(a, b)| a * b).sum::<f64>()
}
fn predict<const N: usize>(name: &str, x: &[X], y: &[Y], query: &[X]) -> Result<Vec<Y>> {
    if query.is_empty() {
        return Ok(vec![]);
    }
    let mut train = x.iter().copied().map(features::<N>).collect::<Vec<_>>();
    let mut test = query.iter().copied().map(features::<N>).collect::<Vec<_>>();
    if name.starts_with("extra") {
        let mut targets = y.to_vec();
        if name == "extra-noise" {
            let mut rng = Rng::new(755);
            targets = y.repeat(8);
            train.clear();
            for &r in x.iter().cycle().take(targets.len()) {
                let mut q = r;
                for (i, v) in q.iter_mut().take(if N == 5 { 3 } else { 6 }).enumerate() {
                    *v += rng.normal() * [3., 1.25, 0.75, 6., 3., 3.][i];
                    if i % 3 == 0 {
                        *v = v.max(3.)
                    }
                }
                train.push(features(q))
            }
        }
        let model = ForestSpec {
            size: 100,
            seed: 117,
            leaf_size: 5,
            depth: usize::MAX,
            candidates: N,
        }
        .fit(&train, &targets)?;
        return test.iter().map(|v| model.predict(v)).collect();
    }
    for i in 0..N {
        let n = train.len() as f64;
        let mu = train.iter().map(|v| v[i]).sum::<f64>() / n;
        let sd = (train.iter().map(|v| (v[i] - mu).powi(2)).sum::<f64>() / n).sqrt();
        for v in train.iter_mut().chain(&mut test) {
            v[i] = (v[i] - mu) / if sd > 1e-12 { sd } else { 1. }
        }
    }
    if name == "knn" {
        let k = 16.min(train.len());
        return Ok(test
            .iter()
            .map(|r| {
                let mut d = train
                    .iter()
                    .map(|v| v.iter().zip(r).map(|(a, b)| (a - b).powi(2)).sum::<f64>())
                    .enumerate()
                    .collect::<Vec<_>>();
                d.sort_by(|a, b| a.1.total_cmp(&b.1));
                from_fn(|j| d[..k].iter().map(|&(i, _)| y[i][j]).sum::<f64>() / k as f64)
            })
            .collect());
    }
    let weights = [
        linear(&train, y, 0, name == "huber")?,
        linear(&train, y, 1, name == "huber")?,
    ];
    Ok(test
        .iter()
        .map(|q| from_fn(|j| apply(&weights[j], q)))
        .collect())
}
fn finite(row: &[f64]) -> bool {
    row.iter().all(|v| v.is_finite())
}
fn fit<const N: usize>(
    history: &[X],
    labels: &[Y],
    dates: &[Date],
    query: &[X],
) -> Result<(Predictions, Value)> {
    let valid = |r: &X| finite(&r[..if N == 5 { 3 } else { 6 }]);
    let mut x = vec![];
    let mut y = vec![];
    let mut d = vec![];
    for ((&row, &label), &date) in history.iter().zip(labels).zip(dates) {
        if valid(&row) && finite(&label) {
            x.push(row);
            y.push(label);
            d.push(date)
        }
    }
    let days = d.iter().copied().collect::<BTreeSet<_>>();
    if days.len() < 2 {
        return Err("need strike references on at least two earlier dates".into());
    }
    let median = from_fn(|k| quantile(y.iter().map(|v| v[k]).collect(), 0.5));
    let mut out = Predictions::from([
        ("center", vec![[0.; 2]; query.len()]),
        ("median", vec![median; query.len()]),
    ]);
    let mut validation = json!({});
    let mut best = [f64::INFINITY; 2];
    let mut selected = [""; 2];
    let test = query.iter().copied().filter(valid).collect::<Vec<_>>();
    for name in MODELS {
        let mut error = [0.; 2];
        for &day in &days {
            let (mut tx, mut ty, mut held, mut truth) = (vec![], vec![], vec![], vec![]);
            for (i, &date) in d.iter().enumerate() {
                if date == day {
                    held.push(x[i]);
                    truth.push(y[i]);
                } else {
                    tx.push(x[i]);
                    ty.push(y[i]);
                }
            }
            for (p, y) in predict::<N>(name, &tx, &ty, &held)?.iter().zip(truth) {
                for k in 0..2 {
                    error[k] += (p[k] - y[k]).abs()
                }
            }
        }
        for k in 0..2 {
            error[k] /= x.len() as f64;
            if error[k] < best[k] {
                best[k] = error[k];
                selected[k] = name
            }
        }
        validation[name] = json!(error);
        let mut guesses = predict::<N>(name, &x, &y, &test)?.into_iter();
        out.insert(
            name,
            query
                .iter()
                .map(|r| {
                    if valid(r) {
                        guesses.next().unwrap()
                    } else {
                        [f64::NAN; 2]
                    }
                })
                .collect(),
        );
    }
    let chosen = (0..query.len())
        .map(|i| from_fn(|k| out[selected[k]][i][k]))
        .collect();
    out.insert("selected", chosen);
    Ok((
        out,
        json!({"rows":x.len(),"days":days.len(),"validation_mae_mm":validation,"selected":selected}),
    ))
}
fn summary(pred: &[Y], truth: &[Y], mask: &[bool]) -> Value {
    let errors = pred
        .iter()
        .zip(truth)
        .zip(mask)
        .filter(|((_, v), ok)| **ok && finite(*v))
        .map(|((p, t), _)| [(p[0] - t[0]).abs(), (p[1] - t[1]).abs()])
        .collect::<Vec<_>>();
    let n = errors.len();
    if n == 0 {
        return json!({"n":0});
    }
    let mae: [f64; 2] = from_fn(|k| errors.iter().map(|e| e[k]).sum::<f64>() / n as f64);
    let p90: [f64; 2] = from_fn(|k| quantile(errors.iter().map(|e| e[k]).collect(), 0.9));
    json!({"n":n,"mae_mm":mae,"p90_mm":p90,"within_5mm_both":errors.iter().filter(|e|e[0]<=5.&&e[1]<=5.).count()})
}
pub fn compare(
    history: &[X],
    labels: &[Y],
    dates: &[Date],
    x: &[X],
    y: &[Y],
    day: Date,
) -> Result<Value> {
    if history.len() != labels.len()
        || history.len() != dates.len()
        || x.len() != y.len()
        || dates.iter().any(|d| *d >= day)
    {
        return Err("unaligned records or invalid training date".into());
    }
    if history
        .iter()
        .chain(x)
        .any(|q| q[0] <= 0. || q[3] <= 0. || q.iter().any(|v| v.is_infinite()))
        || labels.iter().chain(y).flatten().any(|v| v.is_infinite())
    {
        return Err("supply positive speeds and NaN for missing values".into());
    }
    let (launch, three) = fit::<5>(history, labels, dates, x)?;
    let (motion, six) = fit::<13>(history, labels, dates, x)?;
    let available = x.iter().map(|r| finite(&r[..3])).collect::<Vec<_>>();
    let full = x.iter().map(|r| finite(r)).collect::<Vec<_>>();
    let mut results = json!({});
    for (&name, p) in &launch {
        let m = &motion[name];
        let mix = full
            .iter()
            .enumerate()
            .map(|(i, &ok)| if ok { m[i] } else { p[i] })
            .collect::<Vec<_>>();
        results[name] = json!({"launch":summary(p,y,&available),"motion":summary(m,y,&full),"fallback":summary(&mix,y,&available)})
    }
    Ok(
        json!({"attempts":y.len(),"references":y.iter().filter(|v|finite(*v)).count(),"launch_reads":available.iter().filter(|&&v|v).count(),"motion_reads":full.iter().filter(|&&v|v).count(),"train_launch":three,"train_motion":six,"results":results}),
    )
}
pub fn replay(path: &Path) -> Result<Value> {
    let mut data = crate::npz::Reader::open(path)?;
    let (ds, dates) = data.string_array("train_days")?;
    let (ts, held) = data.string_array("test_day")?;
    if ds != [dates.len()] || !ts.is_empty() || held.len() != 1 {
        return Err("expected date vector and held scalar".into());
    }
    let parse = |s: &String| s.parse::<Date>().map_err(|e| e.to_string());
    compare(
        &data.rows("train_x")?,
        &data.rows("train_y")?,
        &dates.iter().map(parse).collect::<Result<Vec<_>>>()?,
        &data.rows("test_x")?,
        &data.rows("test_y")?,
        parse(&held[0])?,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indistinguishable_velocity_not_spin() -> Result<()> {
        let a = ambiguity()?;
        let q = &a["examples"];
        let v = |k: usize| {
            serde_json::from_value::<[f64; 3]>(q[k]["ball_velocity_mps"].clone()).unwrap()
        };
        assert!((V::from(v(0)) - V::from(v(1))).length() < 1e-6);
        for (j, delta) in [30., 14.].into_iter().enumerate() {
            assert_eq!(
                q[1]["offset_mm"][j].as_f64().unwrap() - q[0]["offset_mm"][j].as_f64().unwrap(),
                delta
            )
        }
        assert!((q[1]["rpm"].as_f64().unwrap() - q[0]["rpm"].as_f64().unwrap()).abs() > 1000.);
        Ok(())
    }
    #[test]
    fn leave_date_out_and_partial_coverage() -> Result<()> {
        use jiff::civil::date;
        let mut rng = Rng::new(57);
        let x: Vec<X> = (0..36)
            .map(|_| {
                from_fn(|j| {
                    rng.normal() * [5., 2., 1., 4., 2., 2.][j] + [112., 18., 0., 84., -3., 0.][j]
                })
            })
            .collect();
        let y: Vec<Y> = (0..36)
            .map(|_| [rng.normal() * 10., rng.normal() * 6.])
            .collect();
        let dates = (0..36)
            .map(|j| {
                if j < 18 {
                    date(2024, 1, 10)
                } else {
                    date(2024, 2, 12)
                }
            })
            .collect::<Vec<_>>();
        let mut test = x[..4].to_vec();
        test[1][3..].fill(f64::NAN);
        test[2].fill(f64::NAN);
        let labels = [[0., 0.], [12., -4.], [1., 2.], [f64::NAN; 2]];
        assert!(compare(&x, &y, &dates, &test, &labels, date(2024, 2, 12)).is_err());
        let r = compare(&x, &y, &dates, &test, &labels, date(2024, 3, 5))?;
        assert_eq!(r["references"], 3);
        assert_eq!(r["launch_reads"], 3);
        assert_eq!(r["motion_reads"], 2);
        let s = &r["results"];
        assert_eq!(s["selected"]["motion"]["n"], 1);
        assert_eq!(s["selected"]["fallback"]["n"], 2);
        assert_eq!(s["center"]["fallback"]["mae_mm"], json!([6., 2.]));
        assert_eq!(s["center"]["fallback"]["within_5mm_both"], 1);
        Ok(())
    }
}
