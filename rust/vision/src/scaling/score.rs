//! Evaluate the same proposals under every model, retaining misses, whiffs
//! and foam controls. Intervals resample paired shots in their original order.
use super::{
    data::{Samples, Split},
    *,
};
use lead::{
    impact::contact::random::Rng,
    spin_evidence::simulation::{images::Lens, track},
};
use serde_json::{json, Value};
use std::{collections::BTreeSet, time::Instant};

pub fn clip(
    meta: &Value,
    rows: &[Vec<f64>],
    offset: &[[f32; 3]],
    lookback: usize,
) -> Result<Value> {
    let lens = Lens::parse(&meta["camera"])?;
    let n = meta["frames"]
        .as_u64()
        .filter(|n| (1..=10000).contains(n))
        .ok_or("invalid frame count")?;
    let mut frames = vec![vec![]; n as usize];
    if rows.len() != offset.len() {
        return Err("missing adjustments".into());
    }
    for (row, d) in rows.iter().zip(offset) {
        if row.len() != 5
            || row[0].fract() != 0.
            || row[0] < 0.
            || row[0] >= n as f64
            || !row.iter().all(|v| v.is_finite())
            || !d.iter().all(|v| v.is_finite())
        {
            return Err("bad proposal".into());
        }
        frames[row[0] as usize].push([
            row[1] + d[0] as f64,
            row[2] + d[1] as f64,
            row[3] + d[2] as f64,
            row[4],
        ]);
    }
    let long = meta["exposure"].as_f64().ok_or("missing exposure")? > 0.00135;
    if meta["foam"] == true || meta["miss"] == true {
        let (_, path) = track::associate(&lens, &frames, true);
        return Ok(
            json!({"seed":meta["seed"],"long":long,"kind":if meta["miss"]==true{"control"}else{"foam"},"linked":path.len()>=5}),
        );
    }
    let (path, est) = track::measure(&lens, &frames, true, lookback as f64)?;
    let error = if let Some(e) = est {
        let mut delta = [0.; 3];
        for i in 0..3 {
            delta[i] = (e[i] - meta["shot"][i].as_f64().ok_or("missing reference launch")?).abs()
        }
        Some(delta)
    } else {
        None
    };
    Ok(
        json!({"seed":meta["seed"],"long":long,"kind":"regulation","linked":path.len()>=5,
        "speed_boundary":est.is_some_and(|e|e[0]<=15.0001||e[0]>=204.9999),
        "error":error,"passed":error.is_some_and(|[s,a,b]|s<=3.&&a<=1.5&&b<=1.5)}),
    )
}
fn percentile(sorted: &[f64], q: f64) -> f64 {
    let position = q * (sorted.len() - 1) as f64;
    let i = position.floor() as usize;
    let w = position.fract();
    sorted[i] + (sorted[position.ceil() as usize] - sorted[i]) * w
}
pub fn summarize(rows: &[Value]) -> Result<Value> {
    let reg = rows
        .iter()
        .filter(|r| r["kind"] == "regulation")
        .collect::<Vec<_>>();
    let mut speed = vec![];
    let mut mae = [0.; 3];
    for r in &reg {
        if r["error"].is_null() {
            continue;
        }
        let e: [f64; 3] = serde_json::from_value(r["error"].clone())?;
        speed.push(e[0]);
        for i in 0..3 {
            mae[i] += e[i]
        }
    }
    speed.sort_by(f64::total_cmp);
    let counts = |long: Option<bool>| {
        let group = reg.iter().filter(|r| long.is_none_or(|b| r["long"] == b));
        json!({"total":group.clone().count(),"passed":group.clone().filter(|r|r["passed"]==true).count(),"no_read":group.filter(|r|r["error"].is_null()).count()})
    };
    let mut result = counts(None);
    result["long"] = counts(Some(true));
    result["short"] = counts(Some(false));
    result["speed_boundary"] = json!(reg.iter().filter(|r| r["speed_boundary"] == true).count());
    result["speed_percentiles"] =
        json!((!speed.is_empty()).then(|| [0.5, 0.9, 0.95, 1.].map(|v| percentile(&speed, v))));
    result["mae"] = json!((!speed.is_empty()).then(|| mae.map(|x| x / speed.len() as f64)));
    for key in ["control", "foam"] {
        let group = rows.iter().filter(|r| r["kind"] == key);
        result[key] = json!({"total":group.clone().count(),"linked":group.filter(|r|r["linked"]==true).count()});
    }
    Ok(result)
}
pub fn comparison(rows: &[Value], base: &[Value]) -> Result<Value> {
    if rows.len() != base.len()
        || rows
            .iter()
            .zip(base)
            .any(|(r, b)| r["seed"] != b["seed"] || r["kind"] != b["kind"])
    {
        return Err("unpaired results".into());
    }
    let changes = rows
        .iter()
        .zip(base)
        .filter(|(r, _)| r["kind"] == "regulation")
        .map(|(r, b)| (r["passed"] == true) as i32 - (b["passed"] == true) as i32)
        .collect::<Vec<_>>();
    let n = changes.len();
    if n == 0 {
        return Err("no regulation pairs".into());
    }
    let mut rng = Rng::new(823);
    let mut samples = (0..10000)
        .map(|_| (0..n).map(|_| changes[rng.index(n)]).sum::<i32>() as f64 / n as f64)
        .collect::<Vec<_>>();
    samples.sort_by(f64::total_cmp);
    Ok(
        json!({"gained":changes.iter().filter(|&&d|d>0).count(),"lost":changes.iter().filter(|&&d|d<0).count(),"paired_delta_95pct":[percentile(&samples,0.025),percentile(&samples,0.975)]}),
    )
}
fn predictions(model: &Refiner, data: &Samples) -> Result<Tensor> {
    let pred = model.predict(&data.images, &data.base, 256)?;
    if !bool::try_from(pred.isfinite().all())? {
        return Err("nonfinite prediction".into());
    }
    Ok(pred)
}
pub fn evaluate(
    root: &Path,
    split: Split,
    labels: &[&str],
    teachers: &[String],
    device: Device,
    lookback: usize,
    original: bool,
) -> Result<Value> {
    if split.supervised()
        || lookback == 0
        || labels.iter().collect::<BTreeSet<_>>().len() != labels.len()
        || teachers.iter().collect::<BTreeSet<_>>().len() != teachers.len()
        || teachers.iter().any(|t| !labels.contains(&t.as_str()))
    {
        return Err("invalid scaling protocol".into());
    }
    let data = Samples::load(root, split, original)?;
    let mut report =
        json!({"split":split.name(),"synthetic":true,"teachers":teachers,"results":{}});
    if lookback != 5 {
        report["experimental_impact_lookback"] = json!(lookback)
    }
    let mut average = Tensor::zeros([data.images.size()[0], 3], (Kind::Float, Device::Cpu));
    for label in std::iter::once("baseline")
        .chain(labels.iter().copied())
        .chain((!teachers.is_empty()).then_some("ensemble"))
    {
        let pred = match label {
            "baseline" => average.zeros_like(),
            "ensemble" => average.shallow_clone(),
            _ => {
                let p = predictions(&Refiner::restore(root, label, device)?, &data)?;
                if teachers.iter().any(|t| t == label) {
                    average += &p / teachers.len() as f64
                }
                p
            }
        };
        let adjustments = Vec::<f32>::try_from(pred.flatten(0, -1))?;
        let mut start = 0;
        let mut shots = vec![];
        for m in &data.clips {
            let end = start + m["count"].as_u64().ok_or("missing clip length")? as usize;
            shots.push(clip(
                m,
                &data.proposals[start..end],
                &adjustments.as_chunks::<3>().0[start..end],
                lookback,
            )?);
            start = end;
        }
        let mut summary = summarize(&shots)?;
        if label != "baseline" {
            let comparison = comparison(
                &shots,
                report["results"]["baseline"]["shots"].as_array().unwrap(),
            )?;
            summary
                .as_object_mut()
                .unwrap()
                .extend(comparison.as_object().unwrap().clone());
        }
        report["results"][label] = json!({"summary":summary,"shots":shots});
    }
    Ok(report)
}
pub fn benchmark(root: &Path, labels: &[&str], device: Device, original: bool) -> Result<Value> {
    let data = Samples::load(root, Split::Regression, original)?;
    if data.images.size()[0] < 20 {
        return Err("expected 20 proposals".into());
    }
    let x = data.images.narrow(0, 0, 20);
    let b = data.base.narrow(0, 0, 20);
    let mut report = json!({});
    for &name in labels {
        let model = Refiner::restore(root, name, device)?;
        let mut times = vec![];
        for i in 0..55 {
            let t = Instant::now();
            let _ = model.predict(&x, &b, 256)?;
            if i >= 5 {
                times.push(1000. * t.elapsed().as_secs_f64())
            }
        }
        times.sort_by(f64::total_cmp);
        report[name] = json!({"median_ms":percentile(&times,0.5),"p95_ms":percentile(&times,0.95),"weight_bytes":root.join(format!("{name}.pt")).metadata()?.len()});
    }
    Ok(report)
}
