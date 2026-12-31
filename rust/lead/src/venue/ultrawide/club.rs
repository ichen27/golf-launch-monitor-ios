//! Research-only speed estimate. The downswing arc is a prior, not a
//! measured clubhead trajectory or shaft direction.
use super::*;

pub fn speed_mph(track: &Value, setup: &Value, impact: Option<f64>) -> Option<f64> {
    let impact = impact.filter(|v| v.is_finite())?;
    let data: Vec<[f64; 5]> = serde_json::from_value(track.clone()).ok()?;
    if data.windows(2).any(|v| v[1][0] <= v[0][0]) || !data.iter().flatten().all(|v| v.is_finite())
    {
        return None;
    }
    let focal = setup["focal"].as_f64().filter(|v| *v > 0.)?;
    let samples = data
        .iter()
        .filter_map(|&[t, x, y, _, p]| {
            let lag = impact - t;
            ((0.002..0.027).contains(&lag) && p >= 0.3).then(|| {
                (
                    lag,
                    V::new((x - MID.x) / focal, (MID.y - y) / focal, 1.).normalize(),
                )
            })
        })
        .collect::<Vec<_>>();
    if samples.len() < 3 || samples[0].0 - samples.last()?.0 < 0.007 || samples.last()?.0 > 0.010 {
        return None;
    }
    let up = point(&setup["up"]).ok()?;
    let forward = point(&setup["forward"]).ok()?;
    let rest = point(&setup["rest"]).ok()?;
    let mut across = up.cross(forward);
    let side = across.dot(rest);
    if side.abs() < 0.3 {
        return None;
    }
    across *= side.signum();
    let mut best_loss = f64::INFINITY;
    let mut best = 0;
    let mut depths_valid = false;
    let mut residuals = Vec::new();
    let mut each = vec![(f64::INFINITY, 0.); samples.len()];
    for i in 0..236 {
        let speed = 7. + 0.25 * i as f64;
        let mut front = true;
        let mut loss = 0.;
        let mut errors = Vec::with_capacity(samples.len());
        for (k, &(lag, ray)) in samples.iter().enumerate() {
            let arc = lag * speed;
            let run = 0.020 + 1.36 * (arc / 1.36).sin();
            let bend = 1. - (arc / 1.36).cos();
            let prediction = rest - forward * run
                + up * (1.14 * bend + 0.04 * arc - 0.008)
                + across * (0.56 * bend);
            let depth = prediction.dot(ray);
            let e = (prediction - ray * depth).length();
            if e < each[k].0 {
                each[k] = (e, speed);
            }
            errors.push(e);
            loss += 0.01f64.min(e * e);
            front &= depth > 0.;
        }
        if loss < best_loss {
            best_loss = loss;
            best = i;
            depths_valid = front;
            residuals = errors;
        }
    }
    let n = each.len() as f64;
    let mean = each.iter().map(|v| v.1).sum::<f64>() / n;
    let std = (each.iter().map(|v| (v.1 - mean).powi(2)).sum::<f64>() / n).sqrt();
    if best == 0
        || best == 235
        || !depths_valid
        || std > 5.
        || residuals.iter().filter(|&&v| v <= 0.075).count() as f64 / n < 0.7
        || score::percentile(residuals, 0.5)? > 0.055
    {
        return None;
    }
    Some((7. + best as f64 * 0.25) / 0.44704)
}

pub fn summarize(pairs: &[(Option<f64>, Option<f64>)]) -> Value {
    let mut valid = 0;
    let mut errors = Vec::new();
    for &(estimate, reference) in pairs {
        if let Some(target) = reference.filter(|n| n.is_finite()) {
            valid += 1;
            if let Some(speed) = estimate {
                errors.push(speed - target);
            }
        }
    }
    let n = errors.len();
    json!({"attempts":pairs.len(),"references":valid,"reads":n,
      "mae_mph":(n>0).then(||errors.iter().map(|e|e.abs()).sum::<f64>()/n as f64),
      "bias_mph":(n>0).then(||errors.iter().sum::<f64>()/n as f64),
      "within_5_mph":errors.iter().filter(|v|v.abs()<=5.).count()})
}

pub fn simulation(data: &Inventory, frozen: &Path) -> Result<Value> {
    let freeze = read(&frozen.with_file_name("freeze.json"))?;
    let plans = list(&data.receipt["plans"])?
        .iter()
        .map(text)
        .collect::<Result<Vec<_>>>()?;
    let expected = dimple_camera_ci::models::provenance(&plans);
    if expected
        .as_object()
        .unwrap()
        .iter()
        .any(|(k, v)| freeze.get(k) != Some(v))
        || freeze["audit"] != data.receipt
        || freeze["baseline"] != false
        || freeze["predictions"] != digest(frozen)?
    {
        return Err("expected checked coupled Lead predictions for this inventory".into());
    }
    let clips = data
        .entries
        .iter()
        .map(|entry| (entry.token.as_str(), &entry.clip))
        .collect::<BTreeMap<_, _>>();
    let predictions = read(frozen)?;
    let mut seen = BTreeSet::new();
    let mut pairs = Vec::new();
    for p in list(&predictions)? {
        let id = text(&p["id"])?;
        if !seen.insert(id) {
            return Err("repeated prediction".into());
        }
        let clip = clips.get(id).ok_or("unknown prediction")?;
        if clip["stationary"] == true {
            continue;
        }
        let estimate = if score::play_status(&p["fit"])? == "resolved" {
            speed_mph(&p["club_track"], &p["setup"], p["fit"]["impact"].as_f64())
        } else {
            None
        };
        pairs.push((
            estimate,
            Some(number(&clip["delivery"]["club_speed_mps"])? / 0.44704),
        ));
    }
    Ok(summarize(&pairs))
}
pub fn run(args: &[String]) -> Result<()> {
    let [root, predictions] = args else {
        return Err("expected lead-club ROOT FROZEN_PREDICTIONS".into());
    };
    println!(
        "{}",
        simulation(
            &training_inventory(Path::new(root))?,
            Path::new(predictions)
        )?
    );
    Ok(())
}
