//! Original impact regressions and whole-date stacking. Features and target
//! transforms preserve the layout of the historical JSON states.
use super::*;
use std::sync::OnceLock;

fn features(r: &Row, name: &str) -> Vec<f64> {
    let [speed, attack, path, face, loft, toe, high] = r.shot.delivery;
    let a = toe / 20.;
    let b = high / 15.;
    let turn = (face - path).to_radians();
    let angle = (loft - attack).to_radians();
    let z = [
        (speed - 70.) / 25.,
        attack / 6.,
        8. * turn.sin(),
        3. * angle.sin() - 1.,
        a,
        b,
    ];
    let mut club = [0.; 5];
    club[r.family] = 1.;
    let mut f = vec![1.];
    f.extend(z);
    f.extend(club);
    f.extend([
        path / 8.,
        loft / 25.,
        a * a,
        b * b,
        a * b,
        angle.cos() * turn.cos(),
        z[0] * z[3],
        z[0] * z[2],
    ]);
    for c in club {
        f.extend(z.map(|v| v * c));
    }
    if name == "contact_spectral" {
        static SPECTRUM: OnceLock<[[f64; 48]; 11]> = OnceLock::new();
        let basis = SPECTRUM.get_or_init(|| {
            let mut rng = random::Rng::new(17);
            from_fn(|_| from_fn(|_| rng.normal() * 0.8))
        });
        let mut p = [0.; 48];
        for (v, w) in f[1..12].iter().zip(basis) {
            for (o, s) in p.iter_mut().zip(w) {
                *o += v * s;
            }
        }
        f.extend(p.map(f64::cos));
        f.extend(p.map(f64::sin));
    }
    if matches!(name, "direct" | "contact_nonlinear") {
        for (i, x) in z.iter().enumerate() {
            f.extend(z[i..].iter().map(|u| u * x));
        }
        f.extend(z.map(|v| (2. * v).tanh()));
        f.extend([(-b - 1.).max(0.), (a - 1.).max(0.), (-a - 1.).max(0.)]);
    }
    f
}

fn regress(name: &str, rows: &[&Row], y: &[Launch]) -> Result<Vec<Launch>> {
    let penalty = match name {
        "direct" => 0.4,
        "contact_ridge" | "contact_huber" => 8.,
        "contact_spectral" | "contact_nonlinear" => 64.,
        _ => return Err("unknown regression".into()),
    };
    let x: Vec<_> = rows.iter().map(|r| features(r, name)).collect();
    let n = x[0].len();
    let mut out = vec![[0.; 5]; n];
    for col in 0..5 {
        let data: Vec<_> = x
            .iter()
            .zip(y)
            .filter_map(|(a, b)| b[col].is_finite().then_some((a, b[col])))
            .collect();
        if data.is_empty() {
            return Err("missing contact training labels".into());
        }
        let mut weights = vec![1.; data.len()];
        for _ in 0..if name == "contact_ridge" { 1 } else { 6 } {
            let mut lhs: Matrix = (0..n)
                .map(|i| {
                    let mut row = vec![0.; i + 1];
                    if i > 0 {
                        row[i] = penalty;
                    }
                    row
                })
                .collect();
            let mut beta = vec![[0.]; n];
            for ((a, b), w) in data.iter().zip(&weights) {
                for (i, v) in a.iter().enumerate() {
                    if *v == 0. {
                        continue;
                    }
                    let u = v * w;
                    beta[i][0] += u * b;
                    for (g, s) in lhs[i].iter_mut().zip(*a) {
                        *g += u * s;
                    }
                }
            }
            kernel::solve(lhs, &mut beta)?;
            for (row, b) in out.iter_mut().zip(&beta) {
                row[col] = b[0];
            }
            let err: Vec<_> = data
                .iter()
                .map(|(a, b)| (a.iter().zip(&beta).map(|(v, w)| v * w[0]).sum::<f64>() - b).abs())
                .collect();
            let scale = (1.5 * median(err.iter().copied())).max(1e-7);
            for (v, e) in weights.iter_mut().zip(err) {
                *v = (scale / e.max(1e-12)).min(1.);
            }
        }
    }
    Ok(out)
}

fn regression(name: &str, rows: &[&Row], labels: &[Launch]) -> Result<Vec<Launch>> {
    let y: Vec<_> = rows
        .iter()
        .zip(labels)
        .map(|(r, &t)| {
            if name == "direct" {
                let (s, c) = t[4].to_radians().sin_cos();
                [t[0], t[1], t[2], t[3] * c, t[3] * s]
            } else {
                r.nominal().encode(t)
            }
        })
        .collect();
    regress(name, rows, &y)
}

fn infer(name: &str, beta: &[Launch], r: &Row) -> Result<Option<Launch>> {
    let f = features(r, name);
    if f.len() != beta.len() {
        return Err("contact regression width mismatch".into());
    }
    let mut p = [0.; 5];
    for (w, a) in beta.iter().zip(f) {
        for (u, b) in p.iter_mut().zip(w) {
            *u += a * b;
        }
    }
    if !p.iter().all(|v| v.is_finite()) {
        return Ok(None);
    }
    if name == "direct" {
        let [a, b, c, t, s] = p;
        Ok(Some([a, b, c, t.hypot(s), s.atan2(t).to_degrees()]))
    } else {
        Ok(r.nominal().contact(p).ok())
    }
}

fn pair(r: &Row, direct: &[Launch], contact: &[Launch]) -> Result<Option<(Launch, Launch)>> {
    let d = infer("direct", direct, r)?;
    let c = infer("contact_spectral", contact, r)?;
    let law = r.nominal();
    Ok(d.zip(c).map(|(a, b)| (law.encode(a), law.encode(b))))
}

fn folds(dates: &[&str]) -> Vec<usize> {
    let mut days = dates.to_vec();
    days.sort_unstable();
    days.dedup();
    dates
        .iter()
        .map(|d| days.binary_search(d).unwrap() % 3)
        .collect()
}

fn blend(rows: &[Row], y: &[Launch], days: &[&str]) -> Result<Launch> {
    let plan = folds(days);
    let mut scores = [[0.; 11]; 5];
    for fold in 0..3 {
        let (train, test): (Vec<_>, Vec<_>) = (0..rows.len()).partition(|&i| plan[i] != fold);
        if test.is_empty() || !train.iter().any(|&i| y[i][3].is_finite()) {
            continue;
        }
        let a: Vec<_> = train.iter().map(|&i| &rows[i]).collect();
        let t: Vec<_> = train.iter().map(|&i| y[i]).collect();
        let d = regression("direct", &a, &t)?;
        let c = regression("contact_spectral", &a, &t)?;
        for i in test {
            let Some((u, v)) = pair(&rows[i], &d, &c)? else {
                continue;
            };
            let truth = rows[i].nominal().encode(y[i]);
            for (j, loss) in scores.iter_mut().enumerate() {
                if !truth[j].is_finite() {
                    continue;
                }
                for (k, e) in loss.iter_mut().enumerate() {
                    *e += (v[j] - truth[j] + (u[j] - v[j]) * k as f64 * 0.1).abs();
                }
            }
        }
    }
    Ok(scores.map(|loss| {
        (0..11)
            .min_by(|&a, &b| loss[a].total_cmp(&loss[b]))
            .unwrap() as f64
            * 0.1
    }))
}

pub(super) fn fit(name: &str, rows: &[Row], y: &[Launch], days: &[&str]) -> Result<Value> {
    if kernel::Spec::new(name).is_ok() {
        let x: Vec<_> = rows.iter().map(|r| (r.shot.delivery, r.family)).collect();
        let labels: Vec<_> = rows
            .iter()
            .zip(y)
            .map(|(r, &t)| {
                if name == "contact_gear" {
                    r.gear_target(t)
                } else {
                    Ok(r.nominal().encode(t))
                }
            })
            .collect::<Result<_>>()?;
        return Ok(json!(kernel::fit(name, &x, &labels)?));
    }
    let data: Vec<_> = rows.iter().collect();
    if name == "contact_stack" {
        return Ok(json!({"name":name,"mix":blend(rows,y,days)?,
            "direct":{"name":"direct","weights":regression("direct",&data,y)?},
            "contact":{"name":"contact_spectral","weights":regression("contact_spectral",&data,y)?}
        }));
    }
    Ok(json!({"name":name,"weights":regression(name,&data,y)?}))
}

// Only this historical comparator uses the browser solver's club catalog,
// limits, ellipse and full gear effect. They never filter training inputs.
fn original(r: &Row) -> Option<Launch> {
    let [speed, attack, path, face, loft, toe, high] = r.shot.delivery;
    if matches!(r.club, "2Wood" | "1Iron" | "2Iron" | "3Iron")
        || r.family == 2
        || !(5.0..=150.).contains(&speed)
        || !(-15.0..=12.).contains(&attack)
        || path.abs() > 20.
        || face.abs() > 30.
        || !(4.0..=75.).contains(&loft)
        || (toe / 32.).hypot(high / 17.) > 1.04
    {
        return None;
    }
    let mut p = r.nominal().contact([0.; 5]).ok()?;
    p[3] = (p[3] - 35. * high).max(0.);
    let gear = if r.family <= 1 { 0.5 } else { 0.12 };
    p[4] = (p[4] - gear * toe + 540.) % 360. - 180.;
    ((1.0..=230.).contains(&p[0]) && p[1] > 0. && p[3] <= 16000.).then_some(p)
}

pub(super) fn predict(
    name: &str,
    state: &Value,
    rows: &[Option<Row>],
) -> Result<Vec<Option<Launch>>> {
    let apply = |f: &dyn Fn(&Row) -> Result<Option<Launch>>| -> Result<Vec<_>> {
        rows.iter()
            .map(|r| match r {
                None => Ok(None),
                Some(r) => f(r),
            })
            .collect()
    };
    match name {
        "physics" => apply(&|r| Ok(original(r))),
        "unfit" => apply(&|r| Ok(r.nominal().contact([0.; 5]).ok())),
        "contact_stack" => {
            let mix: Launch = decode(&state["mix"])?;
            if state["direct"]["name"] != "direct"
                || state["contact"]["name"] != "contact_spectral"
                || mix.iter().any(|v| !(0.0..=1.).contains(v))
            {
                return Err("invalid stacked model".into());
            }
            let d: Vec<Launch> = decode(&state["direct"]["weights"])?;
            let c: Vec<Launch> = decode(&state["contact"]["weights"])?;
            apply(&|r| {
                let Some((u, v)) = pair(r, &d, &c)? else {
                    return Ok(None);
                };
                let p = from_fn(|j| v[j] + (u[j] - v[j]) * mix[j]);
                Ok(r.nominal().contact(p).ok())
            })
        }
        _ if kernel::Spec::new(name).is_ok() => {
            let k: Kernel = decode(state)?;
            apply(&|r| {
                if name == "contact_gear" {
                    return r.control(&k);
                }
                let p = kernel::predict(&k, r.shot.delivery, r.family)?;
                Ok(r.nominal().contact(p).ok())
            })
        }
        _ => {
            let beta: Vec<Launch> = decode(&state["weights"])?;
            apply(&|r| infer(name, &beta, r))
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn inner_folds_hold_out_whole_dates_in_sorted_order() {
        assert_eq!(
            super::folds(&["C", "D", "A", "C", "B", "B", "A", "E"]),
            [2, 0, 0, 2, 1, 1, 0, 1]
        );
    }
}
