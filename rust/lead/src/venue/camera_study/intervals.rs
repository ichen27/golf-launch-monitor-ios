//! Family-paired bootstrap. A no-read stays in the joint denominator while
//! per-field comparisons only use complete pairs for that field.
use super::*;
use crate::flight_calibration::portrait::benchmark::bootstrap::binomial;
use crate::impact::contact::random::Rng;
use calibration::{difference, percentile};

const N: usize = FIELDS.len() + GATES.len();
type Changes = [f64; N];

fn draws(rows: &[Changes]) -> [Value; N] {
    let mut rng = Rng::new(27);
    let mut samples: [Vec<f64>; N] = std::array::from_fn(|_| Vec::with_capacity(10_000));
    let p = 1. / rows.len() as f64;
    let mut sum = [0.; N];
    let mut n = [0usize; N];
    for row in rows {
        for (j, &x) in row.iter().enumerate() {
            if x.is_finite() {
                sum[j] += x;
                n[j] += 1;
            }
        }
    }
    // Sequential binomial decomposition reproduces the historical multinomial
    // stream with equal probabilities, one row per family in sorted order.
    for _ in 0..10_000 {
        let mut left = rows.len();
        let mut mass = 1.;
        let mut total = [0.; N];
        let mut count = [0usize; N];
        for (i, row) in rows.iter().enumerate() {
            let w = if i + 1 == rows.len() {
                left
            } else {
                binomial(&mut rng, left, p / mass)
            };
            left -= w;
            mass -= p;
            if w > 0 {
                for (j, &x) in row.iter().enumerate() {
                    if x.is_finite() {
                        total[j] += x * w as f64;
                        count[j] += w;
                    }
                }
            }
            if left == 0 {
                break;
            }
        }
        for j in 0..N {
            if count[j] > 0 {
                samples[j].push(total[j] / count[j] as f64);
            }
        }
    }
    std::array::from_fn(|j| {
        if n[j] < 2 {
            json!({"n":n[j]})
        } else {
            let ci = [0.025, 0.975].map(|q| percentile(samples[j].clone(), q));
            json!({"n":n[j],"change":sum[j]/n[j] as f64,"ci95":ci})
        }
    })
}

fn key(row: &Value) -> Result<(&str, &str)> {
    Ok((
        row["event_id"].as_str().ok_or("expected event ID")?,
        row["view"].as_str().ok_or("expected position")?,
    ))
}
fn index(doc: &Value) -> Result<BTreeMap<(&str, &str), &Value>> {
    let mut map = BTreeMap::new();
    for r in doc["rows"].as_array().ok_or("expected returns")? {
        if map.insert(key(r)?, &r["values"]).is_some() {
            return Err("duplicate return".into());
        }
    }
    Ok(map)
}
pub(super) fn compare(roster: &Value, native: &Value, candidate: &Value) -> Result<Value> {
    let before = index(native)?;
    let after = index(candidate)?;
    let mut groups = BTreeMap::<_, BTreeMap<_, Changes>>::new();
    for row in roster["rows"].as_array().ok_or("expected roster")? {
        if row["kind"] != "strike" {
            continue;
        }
        let id = key(row)?;
        let family = row["family_id"].as_str().ok_or("missing family")?;
        let y = &row["reference"];
        let a = before.get(&id).ok_or("missing native return")?;
        let b = after.get(&id).ok_or("missing candidate")?;
        let err = |v: &Value, k: &str| {
            v[k]["value"]
                .as_f64()
                .zip(y[k].as_f64())
                .map_or(f64::NAN, |(x, t)| difference(k, x, t).abs())
        };
        let mut changes = [0.; N];
        for (j, k) in FIELDS.iter().enumerate() {
            changes[j] = err(b, k) - err(a, k);
        }
        for (j, (_, gate)) in GATES.iter().enumerate() {
            if gate.iter().any(|&(k, _)| !y[k].is_number()) {
                return Err("missing simulation labels".into());
            }
            let pass = |v: &Value| gate.iter().all(|&(k, t)| err(v, k) <= t) as i32;
            changes[FIELDS.len() + j] = 100. * (pass(b) - pass(a)) as f64;
        }
        if row["ball"] != "regulation"
            || groups
                .entry(id.1)
                .or_default()
                .insert(family, changes)
                .is_some()
        {
            return Err("expected one regulation strike per family per camera".into());
        }
    }
    let mut out = json!({});
    for (view, group) in groups {
        let stats = draws(&group.into_values().collect::<Vec<_>>());
        for (field, s) in FIELDS.iter().zip(&stats) {
            out[view]["mae_on_common"][field] = s.clone();
        }
        for ((g, _), s) in GATES.iter().zip(&stats[FIELDS.len()..]) {
            out[view]["joint_percentage_points"][g] = s.clone();
        }
    }
    Ok(out)
}
