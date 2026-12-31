//! Independent development recordings. The insole maps only compare
//! timing and relative load. Their raw counts are never converted to force.
use super::*;
use reference::{field, linear, median, unique_times, Capture};

fn at(times: &[f64], x: f64) -> (usize, usize, f64) {
    let i = times.partition_point(|&t| t < x);
    if i == 0 {
        return (0, 0, 0.);
    }
    if i == times.len() {
        return (i - 1, i - 1, 0.);
    }
    (i - 1, i, (x - times[i - 1]) / (times[i] - times[i - 1]))
}

pub(super) fn recording(times: &[f64], poses: &[Position], kg: f64) -> Result<Input> {
    if times.len() != poses.len() {
        return Err("invalid_imu_shape".into());
    }
    if times.iter().any(|v| !v.is_finite())
        || times.windows(2).any(|p| p[0] > p[1])
        || poses.iter().flatten().any(|p| !p.is_finite())
    {
        return Err("invalid_imu".into());
    }
    let indices = unique_times(times);
    let t = indices.iter().map(|&i| times[i]).collect::<Vec<_>>();
    if t.is_empty() || t[0] > -1. || t[t.len() - 1] < 0.50 {
        return Err("short_imu".into());
    }
    let a = t.partition_point(|&v| v < -1.).saturating_sub(1);
    let b = t.partition_point(|&v| v < 0.50);
    if t[a..=b].windows(2).any(|p| p[1] - p[0] > 0.05001) {
        return Err("clock_gap".into());
    }
    let time = (-100..=50).map(|k| f64::from(k) * 0.01).collect::<Vec<_>>();
    let samples = time
        .iter()
        .map(|&x| {
            let (i, j, u) = at(&t, x);
            std::array::from_fn(|k| poses[indices[i]][k].lerp(poses[indices[j]][k], u) * 0.01)
        })
        .collect::<Vec<Position>>();
    let feet = [6, 3].map(|j: usize| {
        V::from_array(std::array::from_fn(|a| {
            median(samples[..21].iter().map(|q| q[j][a]))
        }))
    });
    let line = (feet[0] - feet[1]).with_y(0.);
    if !(line.length() > 0.18 && line.length() < 0.65) {
        return Err("narrow_or_invalid_stance".into());
    }
    if samples.iter().any(|q| q[6].distance(feet[0]) > 0.100) {
        return Err("unstable_lead_foot".into());
    }
    let fwd = line.normalize();
    let origin = (feet[0] + feet[1]).with_y(0.) * 0.5;
    let mut joints = Vec::with_capacity(time.len());
    for s in samples {
        let mut q = [V::ZERO; 21];
        for (dst, src) in [
            (0, 0),
            (17, 1),
            (18, 2),
            (19, 3),
            (13, 4),
            (14, 5),
            (15, 6),
            (3, 11),
            (4, 12),
            (10, 14),
            (11, 15),
            (12, 16),
            (6, 18),
            (7, 19),
            (8, 20),
        ] {
            let p = s[src] - origin;
            q[dst] = V::new(p.dot(fwd), p.dot(V::Y.cross(fwd)), p.y);
        }
        if q[0].z < 0.45 || q[8].distance(q[12]) > 0.40 {
            return Err("invalid_landmarks".into());
        }
        // This capture stops at the ankle. Place a virtual toe on the
        // ground only where a 17 cm segment can reach it.
        for i in [15, 19] {
            let ankle = q[i];
            let z = (ankle.z - 0.16).max(0.);
            q[i + 1] =
                ankle.with_z(z) - V::Y * (0.17_f64.powi(2) - (z - ankle.z).powi(2)).max(0.).sqrt();
        }
        joints.push(q);
    }
    Ok(Input {
        time,
        joints,
        kg,
        head: None,
    })
}

// Archived insole maps are float32. A reduction in f64 changes the
// left-minus-right residual after subtracting two large sensor means.
fn pressure_mean(a: &[f64; 240], single: bool) -> f64 {
    if !single {
        return a.iter().sum::<f64>() / 240.;
    }
    let block = |values: &[f64]| {
        let mut lane = [0f32; 8];
        for row in values.as_chunks::<8>().0 {
            for (sum, &v) in lane.iter_mut().zip(row) {
                *sum += v as f32
            }
        }
        ((lane[0] + lane[1]) + (lane[2] + lane[3])) + ((lane[4] + lane[5]) + (lane[6] + lane[7]))
    };
    f64::from((block(&a[..120]) + block(&a[120..])) / 240.)
}
fn trace(
    capture: &Capture,
    impact: f64,
    side: &str,
) -> std::result::Result<(Vec<f64>, Vec<f64>), &'static str> {
    let key = format!("wireless-insole-{side}/pressure-data");
    if !capture.group_exists(&key) {
        return Err("missing_insole");
    }
    let (_, mut t) = capture
        .values(&key, "time_s")
        .map_err(|_| "invalid_insole")?;
    let (shape, pressure) = capture.values(&key, "data").map_err(|_| "invalid_insole")?;
    for x in &mut t {
        *x -= impact;
    }
    if shape != [t.len(), 24, 10]
        || t.windows(2).any(|w| w[0] >= w[1])
        || t.iter().any(|x| !x.is_finite())
        || pressure.iter().any(|v| !(0.0..=4095.).contains(v))
    {
        return Err("invalid_insole");
    }
    let single = capture
        .is_float32(&key, "data")
        .map_err(|_| "invalid_insole")?;
    Ok((
        t,
        pressure
            .as_chunks::<240>()
            .0
            .iter()
            .map(|a| pressure_mean(a, single))
            .collect(),
    ))
}

pub(super) fn pressure(capture: &Capture, impact: f64, out: &Output) -> Value {
    let (t, l) = match trace(capture, impact, "left") {
        Ok(data) => data,
        Err(status) => return json!({"status":status}),
    };
    let (other, r) = match trace(capture, impact, "right") {
        Ok(data) => data,
        Err(status) => return json!({"status":status}),
    };
    if t.len() != other.len()
        || t.iter()
            .zip(other)
            .any(|(a, b)| (a - b).abs() > 0.01 + 1e-5 * b.abs())
    {
        return json!({"status":"unpaired_insole"});
    }
    let samples = (0..t.len())
        .filter(|&k| in_window(t[k]))
        .collect::<Vec<_>>();
    let nearest = samples
        .iter()
        .map(|&k| t[k].abs())
        .fold(f64::INFINITY, f64::min);
    if samples.len() < 8 || nearest > 0.06 {
        return json!({"status":"short_insole"});
    }
    let adc = samples.iter().map(|&k| l[k] - r[k]).collect::<Vec<_>>();
    let loads = out.vectors["LeftGRF_N"]
        .iter()
        .zip(&out.vectors["RightGRF_N"])
        .map(|(a, b)| a.z - b.z)
        .collect::<Vec<_>>();
    let rate = samples
        .iter()
        .map(|&k| linear(&out.time, &loads, t[k]))
        .collect::<Vec<_>>();
    let centered = |v: &[f64]| {
        let m = v.iter().sum::<f64>() / v.len() as f64;
        let diff = v.iter().map(|x| x - m).collect::<Vec<_>>();
        let norm = diff.iter().map(|x| x * x).sum::<f64>().sqrt();
        (diff, norm)
    };
    let (x, u) = centered(&adc);
    let (y, v) = centered(&rate);
    if u.min(v) <= 1e-6 * (x.len() as f64).sqrt() {
        return json!({"status":"constant_insole_or_force"});
    }
    let corr = x.iter().zip(y).map(|(a, b)| a * b).sum::<f64>() / (u * v);
    let range = adc.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        - adc.iter().copied().fold(f64::INFINITY, f64::min);
    json!({"status":"paired","sample_count":samples.len(),"nearest_ms":nearest*1000.,"signed_r":corr,"adc_range":range})
}

pub(super) fn alignment(body: &Output, rig: &Output) -> Result<Value> {
    fn crossing(track: &Output) -> Option<f64> {
        let t = &track.time;
        let x = &track.vectors["hands_m"];
        let mut keys = (0..x.len() - 1)
            .filter(|&k| x[k].x <= 0. && x[k + 1].x > 0. && t[k] >= -0.15 && t[k + 1] <= 0.15);
        let k = keys.next()?;
        keys.next()
            .is_none()
            .then(|| linear(&[x[k].x, x[k + 1].x], &t[k..=k + 1], 0.))
    }
    let distance = |lag: f64| -> Result<f64> {
        let mut sum = 0.;
        let mut n = 0;
        for (&t, &p) in body.time.iter().zip(&body.vectors["hands_m"]) {
            let x = t - lag;
            if !in_window(x) || x < rig.time[0] || x > rig.time[rig.time.len() - 1] {
                continue;
            }
            let (i, j, u) = at(&rig.time, x);
            let h = &rig.vectors["hands_m"];
            sum += h[i].lerp(h[j], u).distance(p);
            n += 1;
        }
        if n == 0 {
            return Err("no shared motion window".into());
        }
        Ok(100. * sum / n as f64)
    };
    let (a, b) = (crossing(body), crossing(rig));
    let mut result =
        json!({"hands_error_cm":distance(0.)?,"recording_crossing_s":a,"rig_crossing_s":b});
    if let (Some(a), Some(b)) = (a, b) {
        result["crossing_lag_ms"] = json!(1000. * (a - b));
        result["shifted_hands_error_cm"] = json!(distance(a - b)?);
    }
    Ok(result)
}

fn measure(path: &Path, impact: f64, kg: f64, rig: &Output, record: &mut Value) -> Result<Output> {
    let f = Capture::open(path).map_err(|_| "unreadable")?;
    let (t, samples) = f.positions(impact).map_err(|e| {
        if e.to_string() == "bad_shape" {
            "invalid_imu_shape"
        } else {
            "unreadable"
        }
    })?;
    let body = recording(&t, &samples, kg)?.solve(0.7, 0.030, None)?;
    record["dynamics"] = body.describe(kg)?;
    record["timing"] = alignment(&body, rig)?;
    record["pressure"] = pressure(&f, impact, &body);
    Ok(body)
}

pub(super) fn evaluate(
    path: &Path,
    participants: &Path,
    shot: Option<&str>,
    folder: &Path,
    rig: &Output,
) -> Result<Value> {
    let mut masses = BTreeMap::<String, f64>::new();
    for r in reference::manifest(participants)?.1 {
        if field(&r, "Swing Handedness")? == "Right" {
            masses.insert(
                field(&r, "Participant Number")?.into(),
                field(&r, "Body Mass (kg)")?.parse()?,
            );
        }
    }
    let (root, rows) = reference::manifest(path)?;
    let mut attempts = Vec::new();
    for r in &rows {
        let name = field(r, "shot")?;
        let group = field(r, "golfer")?;
        let mut record = json!({"shot":name,"group":group});
        let file = root.join(field(r, "imc_file")?);
        if file.strip_prefix(&root).is_err()
            || file
                .components()
                .any(|c| c == std::path::Component::ParentDir)
            || file.canonicalize().is_ok_and(|v| !v.starts_with(&root))
        {
            return Err("motion file outside dataset".into());
        }
        if let Some(&mass) = masses
            .get(group)
            .filter(|_| r.get("club").is_some_and(|s| s == "7-iron"))
        {
            match measure(
                &file,
                field(r, "front_impact_unix_s")?.parse()?,
                mass,
                rig,
                &mut record,
            ) {
                Ok(out) if Some(name) == shot => out.save(&folder.join("recording.npz"))?,
                Ok(_) => (),
                Err(e) => record["rejected"] = json!(e.to_string()),
            }
        } else {
            record["rejected"] = json!("missing_mass_or_unsupported")
        }
        attempts.push(record);
    }
    write(&folder.join("attempts.json"), &json!(attempts))?;
    let valid = attempts
        .iter()
        .filter(|r| r["dynamics"].is_object() && r.get("rejected").is_none())
        .collect::<Vec<_>>();
    let counts = |keys: Vec<&str>| {
        let mut result = BTreeMap::new();
        for k in keys {
            *result.entry(k.to_owned()).or_insert(0) += 1
        }
        result
    };
    let statistic =
        |group: &str, key: &str| median(valid.iter().filter_map(|r| r[group][key].as_f64()));
    Ok(
        json!({"attempts":rows.len(),"accepted":valid.len(),"groups":valid.iter().filter_map(|r|r["group"].as_str()).collect::<BTreeSet<_>>().len(),
        "rejected":counts(attempts.iter().filter_map(|r|r["rejected"].as_str()).collect()),
        "closures":valid.iter().filter(|r|r["dynamics"]["closed_at_impact"]==true).count(),
        "median_required_peak_BW":statistic("dynamics","vertical_peak_BW"),"median_impact_BW":statistic("dynamics","impact_vertical_BW"),
        "insole":counts(valid.iter().filter_map(|r|r["pressure"]["status"].as_str()).collect()),
        "insole_signed_r_median":statistic("pressure","signed_r"),
        "unambiguous_hand_crossings":valid.iter().filter(|r|r["timing"]["crossing_lag_ms"].is_number()).count(),
        "median_crossing_lag_ms":statistic("timing","crossing_lag_ms"),
        "selected":attempts.iter().find(|r|Some(r["shot"].as_str().unwrap())==shot)}),
    )
}
