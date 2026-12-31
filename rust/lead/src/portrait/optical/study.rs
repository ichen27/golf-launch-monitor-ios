//! Reproduction of the optical ranker. Freeze its threshold before opening
//! the test cohort. Detector checks must use the original, unaltered inputs.
use super::{render::number, *};
use crate::{
    impact::aero::optimizer::minimize_with_limits,
    spin_evidence::dual::{identifiers, tracked_launch, Detections},
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
};
pub type Row = Option<[f64; 3]>;
pub fn split(path: &Path, name: &str, seen: &mut BTreeSet<String>) -> Result<Vec<Value>> {
    if !["train", "dev", "test"].contains(&name) {
        return Err("invalid optical split".into());
    }
    let file = fs::File::open(path.join(format!("{name}.jsonl"))).map_err(err)?;
    BufReader::new(file)
        .lines()
        .map(|line| {
            let event: Value = serde_json::from_str(&line.map_err(err)?).map_err(err)?;
            let key = event["family"].as_str().ok_or("missing swing family")?;
            if event["split"] != name || !seen.insert(key.to_string()) {
                return Err("wrong split or repeated swing".into());
            }
            Ok(event)
        })
        .collect()
}
fn errors(event: &Value, rpm: f64, tilt: f64) -> Result<[f64; 2]> {
    let l = &event["launch"];
    Ok([
        (number(&l["spin"])? - rpm).abs(),
        (number(&l["axis"])? - tilt).abs(),
    ])
}
fn within([r, t]: [f64; 2]) -> bool {
    r <= 300. && t <= 5.
}
fn ranker(mut x: Vec<[f64; 27]>, y: &[bool], count: usize) -> Result<Model> {
    if x.len() != y.len() || !y.contains(&true) || !y.contains(&false) {
        return Err("expected positive and negative hypotheses".into());
    }
    let n = x.len() as f64;
    let mean = std::array::from_fn::<_, 27, _>(|j| x.iter().map(|v| v[j]).sum::<f64>() / n);
    let scale = std::array::from_fn::<_, 27, _>(|j| {
        (x.iter().map(|v| (v[j] - mean[j]).powi(2)).sum::<f64>() / n)
            .sqrt()
            .max(1e-6)
    });
    for row in &mut x {
        for j in 0..27 {
            row[j] = (row[j] - mean[j]) / scale[j];
        }
    }
    // Mean binomial deviance plus the L2 penalty for C = 0.2. The
    // intercept is unpenalized and the stopping test uses the mean gradient.
    let params = minimize_with_limits(&[0.; 28], 500, 1e-4, 64. * f64::EPSILON, |p| {
        let mut loss = 0.;
        let mut gradient = vec![0.; 28];
        for j in 0..27 {
            loss += 2.5 * p[j] * p[j];
            gradient[j] = 5. * p[j];
        }
        for (row, &target) in x.iter().zip(y) {
            let z = row.iter().zip(p).map(|(a, b)| a * b).sum::<f64>() + p[27];
            let sign = if target { -1. } else { 1. };
            loss += (sign * z).max(0.) + (-z.abs()).exp().ln_1p();
            let residual = sign / (1. + (-sign * z).exp());
            for (g, &value) in gradient.iter_mut().zip(row) {
                *g += residual * value;
            }
            gradient[27] += residual;
        }
        for g in &mut gradient {
            *g /= n;
        }
        Ok((loss / n, gradient))
    })?;
    let weights = std::array::from_fn(|i| params[i] / scale[i]);
    Ok(Model {
        version: VERSION.to_string(),
        weights,
        bias: params[27] - mean.iter().zip(weights).map(|(m, w)| m * w).sum::<f64>(),
        threshold: 0.,
        training_bursts: count,
        hypotheses: y.len(),
        positives: y.iter().filter(|&&t| t).count(),
    })
}
pub fn fit_archived(pilot: &Path, seen: &mut BTreeSet<String>) -> Result<Model> {
    let events = split(pilot, "train", seen)?;
    let mut x = Vec::new();
    let mut y = Vec::new();
    for (i, event) in events.iter().enumerate() {
        let kind = if i % 5 == 0 {
            Condition::ALL[1 + i % 3]
        } else {
            Condition::Marked
        };
        if let Some(peaks) = render(event, kind, None)?.peaks() {
            for p in peaks {
                x.push(p.features);
                y.push(kind == Condition::Marked && within(errors(event, p.rpm, p.tilt)?));
            }
        }
    }
    ranker(x, &y, events.len())
}
fn result(event: &Value, model: &Model, hypotheses: Option<Vec<Peak>>) -> Result<Row> {
    let Some([r, t, q]) = hypotheses.as_deref().and_then(|p| model.predict(p)) else {
        return Ok(None);
    };
    let [a, b] = errors(event, r, t)?;
    Ok(Some([q, a, b]))
}
pub fn evaluate(events: &[Value], model: &Model, kind: Condition) -> Result<Vec<Row>> {
    events
        .iter()
        .map(|e| result(e, model, render(e, kind, None)?.peaks()))
        .collect()
}
pub fn metrics(rows: &[Row], threshold: f64, marked: bool) -> Value {
    let mut n = 0;
    let mut good = 0;
    let (mut a, mut b) = (0., 0.);
    for &[q, r, t] in rows.iter().flatten() {
        if q >= threshold {
            n += 1;
            good += usize::from(within([r, t]));
            a += r;
            b += t;
        }
    }
    let mut report = json!({"attempts":rows.len(),"reads":n});
    if marked {
        report["within"] = json!(good);
        report["mae"] = json!((n > 0).then(|| [a / n as f64, b / n as f64]));
    }
    report
}
type Series = BTreeMap<&'static str, Vec<Row>>;
fn cohort(events: &[Value], model: &Model) -> Result<Series> {
    Condition::ALL
        .into_iter()
        .map(|k| Ok((k.name(), evaluate(events, model, k)?)))
        .collect()
}
fn summary(data: &Series, threshold: f64) -> Value {
    let mut report = json!({});
    for (k, rows) in data {
        report[*k] = metrics(rows, threshold, *k == "marked");
    }
    report
}
pub fn choose(data: &Series) -> Result<f64> {
    [0.5, 0.6, 0.7, 0.8, 0.9, 1.]
        .into_iter()
        .find(|t| {
            ["plain", "static", "scrambled"].iter().all(|k| {
                data.get(k).is_some_and(|rows| {
                    !rows.is_empty() && rows.iter().flatten().all(|p| p[0] < *t)
                })
            })
        })
        .ok_or_else(|| "no threshold rejects the development controls".into())
}
fn save(path: &Path, data: &impl Serialize) -> Result<()> {
    let mut f = fs::File::create_new(path).map_err(err)?;
    serde_json::to_writer_pretty(&mut f, data).map_err(err)?;
    writeln!(f).map_err(err)
}
pub fn reproduce_archived(
    pilot: &Path,
    out: &Path,
    check: impl FnOnce(&[Value], &Model) -> Result<Option<Value>>,
) -> Result<Value> {
    fs::create_dir(out).map_err(err)?;
    let mut seen = BTreeSet::new();
    let mut model = fit_archived(pilot, &mut seen)?;
    let dev = cohort(&split(pilot, "dev", &mut seen)?, &model)?;
    save(&out.join("dev.json"), &dev)?;
    model.threshold = choose(&dev)?;
    save(&out.join("Optical.json"), &model)?;
    let events = split(pilot, "test", &mut seen)?;
    let test = cohort(&events, &model)?;
    save(&out.join("test.json"), &test)?;
    let mut report =
        json!({"dev":summary(&dev,model.threshold),"test":summary(&test,model.threshold)});
    if let Some(results) = check(&events, &model)? {
        report["detectorTest"] = results;
    }
    save(&out.join("report.json"), &report)?;
    Ok(report)
}
pub fn detector_check(
    events: &[Value],
    model: &Model,
    portrait: &Path,
    split_name: &str,
    mut detect: impl FnMut(&[&[u8]]) -> Result<Vec<Detections>>,
) -> Result<Value> {
    if !["dev", "test"].contains(&split_name) {
        return Err("expected dev or test overlay".into());
    }
    let mut rows: [Vec<Row>; 3] = Default::default();
    let mut tracked = [0; 3];
    for (i, event) in events.iter().enumerate() {
        if event["split"] != split_name {
            return Err("wrong optical split".into());
        }
        let read = |miss| {
            crate::portrait::read_window(
                &portrait
                    .join("inputs")
                    .join(split_name)
                    .join(format!("{}.json", identifiers(event, miss)?)),
            )
        };
        let (meta, frames) = read(false)?;
        let marked = render(event, Condition::Marked, Some((frames.clone(), &meta)))?;
        let mut pairs = vec![(meta.clone(), marked.frames), (meta, frames)];
        if i % 10 == 0 {
            pairs.push(read(true)?);
        }
        let output = detect(&pairs.iter().map(|p| p.1.as_slice()).collect::<Vec<_>>())?;
        if output.len() != pairs.len() {
            return Err("missing optical detector batch".into());
        }
        for (k, ((meta, frames), hits)) in pairs.into_iter().zip(output).enumerate() {
            let peaks = if let Some((path, launch)) = tracked_launch(&meta, &hits)? {
                tracked[k] += 1;
                candidates(&frames, &path, launch, number(&meta["scan"])?)
            } else {
                None
            };
            rows[k].push(result(event, model, peaks)?);
        }
    }
    let mut out = json!({});
    for (i, k) in ["markedOverlay", "original", "whiff"]
        .into_iter()
        .enumerate()
    {
        out[k] = metrics(&rows[i], model.threshold, i == 0);
        out[k]["tracked"] = json!(tracked[i]);
    }
    Ok(out)
}
