//! Evaluate matched records. Timing and physics remain distinct from the
//! temporal trigger, and every control and additional alarm counts.
use super::*;
use dimple_ios_tools::measurement::{self, LAUNCH};

fn limits() -> Value {
    json!({"recall":0.99,"false_per_hour":1.0,"timing_mae_frames":1.0,"launch_coverage":0.95,
        "ball_mph_mae":2.0,"elevation_deg_mae":1.5,"spin_rpm_mae":500.0})
}
fn band(v: f64) -> Result<&'static str> {
    if !(0.0..=102.).contains(&v) {
        return Err("expected tee clearance in mm from 0 to 102".into());
    }
    Ok(if v == 0. {
        "ground"
    } else if v <= 34. {
        "low"
    } else if v <= 68. {
        "medium"
    } else {
        "high"
    })
}
fn strike(r: &Value) -> bool {
    r["kind"] == "strike"
}
fn detected(r: &Value) -> bool {
    r["detected"] == true
}
fn extra(r: &Value) -> u64 {
    r["extra"].as_u64().unwrap()
}
fn measure(rows: &[Value], mode: &str, split: &str) -> Result<(Vec<Value>, Value)> {
    let mut roster = json!({"schema":1,"dataset":"temporal","version":"v1","stage":"gated","mode":mode,"split":split,"rows":[]});
    let mut predictions = roster.clone();
    predictions["run"] = json!("temporal");
    let mut prepared = vec![];
    let mut events = BTreeMap::new();
    for r in rows {
        let id = text(&r["event_id"])?;
        let kind = text(&r["kind"])?;
        let gap = number(&r["tee_mm"])?;
        let category = band(gap)?;
        let control = !strike(r);
        if !matches!(kind, "strike" | "practice" | "whiff" | "control")
            || !r["detected"].is_boolean()
            || !r["extra"].is_u64()
            || number(&r["duration_s"])? < 0.
            || r.get("frame_error").is_none()
            || (!r["frame_error"].is_null()
                && (!r["frame_error"].is_number() || control || !detected(r)))
        {
            return Err("invalid temporal decision or timing".into());
        }
        if events
            .insert(id, (kind, gap))
            .is_some_and(|state| state != (kind, gap))
        {
            return Err("inconsistent attempt or tee across views".into());
        }
        let reference = r.get("reference").cloned().unwrap_or_else(|| json!({}));
        roster["rows"].as_array_mut().unwrap().push(
            json!({"event_id":id,"view":r["view"],"club":r["club"],"family_id":r["family_id"],
            "reference":reference,"kind":if control{"control"}else{"strike"},"ball":"regulation"}),
        );
        let mut readings = r.get("readings").cloned().unwrap_or_else(|| json!({}));
        if !readings.is_object() {
            return Err("invalid measurement readings".into());
        }
        if readings.get("values").is_none() {
            readings = json!({"values":readings});
        }
        if readings
            .as_object()
            .unwrap()
            .keys()
            .any(|k| !matches!(k.as_str(), "values" | "reason"))
        {
            return Err("unknown measurement field".into());
        }
        let values = readings["values"]
            .as_object()
            .ok_or("invalid measurement values")?;
        if !values.is_empty() && !detected(r) {
            return Err("a missed trigger cannot have a gated reading".into());
        }
        if !LAUNCH.iter().all(|&(k, _)| values.contains_key(k)) && readings.get("reason").is_none()
        {
            readings["reason"] = json!(if detected(r) {
                "incomplete_launch"
            } else {
                "no_trigger"
            });
        }
        readings["event_id"] = json!(id);
        readings["view"] = r["view"].clone();
        if mode == "live" {
            readings["triggered"] = r["detected"].clone();
        }
        let mut row = r.clone();
        row["reference"] = reference;
        row["values"] = readings["values"].clone();
        row["band"] = json!(category);
        prepared.push(row);
        predictions["rows"].as_array_mut().unwrap().push(readings);
    }
    let report = measurement::score(&roster, &predictions, None, &[])?;
    Ok((prepared, report))
}
fn ratio(k: usize, n: usize) -> Option<f64> {
    (n > 0).then(|| k as f64 / n as f64)
}
fn errors(values: Vec<f64>) -> Value {
    if values.is_empty() {
        return json!({"n":0,"mae":null,"bias":null,"p95":null});
    }
    let n = values.len();
    let bias = values.iter().sum::<f64>() / n as f64;
    let mut abs: Vec<_> = values.into_iter().map(f64::abs).collect();
    let mae = abs.iter().sum::<f64>() / n as f64;
    abs.sort_unstable_by(f64::total_cmp);
    let pos = 0.95 * (n - 1) as f64;
    let i = pos as usize;
    let p95 = abs[i] + (abs[pos.ceil() as usize] - abs[i]) * pos.fract();
    json!({"n":n,"mae":mae,"bias":bias,"p95":p95})
}
fn family_rates(rows: &[&Value]) -> Result<Value> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for &r in rows {
        groups.entry(text(&r["family_id"])?).or_default().push(r);
    }
    fn stats(x: Vec<bool>) -> Value {
        let k = x.iter().filter(|&&v| v).count();
        let n = x.len();
        let rate = ratio(k, n);
        let ci = rate.map(|p| {
            let z = 1.959963984540054;
            let n = n as f64;
            let mid = (p + z * z / (2. * n)) / (1. + z * z / n);
            let half = z * ((p * (1. - p) + z * z / (4. * n)) / n).sqrt() / (1. + z * z / n);
            [(mid - half).max(0.), (mid + half).min(1.)]
        });
        json!({"k":k,"n":n,"rate":rate,"wilson95":ci})
    }
    let mut captured = vec![];
    let mut timed = vec![];
    let mut alarms = vec![];
    for group in groups.values() {
        let hits: Vec<_> = group.iter().copied().filter(|r| strike(r)).collect();
        if !hits.is_empty() {
            captured.push(hits.iter().all(|r| detected(r)));
            timed.push(
                hits.iter()
                    .all(|r| r["frame_error"].as_f64().is_some_and(|e| e.abs() <= 1.)),
            );
        }
        alarms.push(
            group
                .iter()
                .any(|r| extra(r) > 0 || (detected(r) && !strike(r))),
        );
    }
    Ok(
        json!({"all_strikes_detected":stats(captured),"all_strikes_within_one":stats(timed),"any_false_trigger":stats(alarms)}),
    )
}
fn panel(rows: &[&Value], mode: &str) -> Result<Value> {
    let strikes: Vec<_> = rows.iter().copied().filter(|r| strike(r)).collect();
    let n = strikes.len();
    let hits = strikes.iter().filter(|r| detected(r)).count();
    let false_controls = rows.iter().filter(|r| !strike(r) && detected(r)).count();
    let extras = rows
        .iter()
        .try_fold(0u64, |a, r| a.checked_add(extra(r)))
        .ok_or("extra trigger count overflow")?;
    let alarms = extras
        .checked_add(false_controls as u64)
        .ok_or("trigger count overflow")?;
    let false_timing = rows.iter().try_fold(0u64, |a, r| {
        a.checked_add(r["false_timing_accepts"].as_u64()?)
    });
    let (mut seconds, mut correction) = (0., 0.);
    for r in rows {
        let y = number(&r["duration_s"])? - correction;
        let sum = seconds + y;
        correction = (sum - seconds) - y;
        seconds = sum;
    }
    let rate = (mode != "replay" && seconds > 0.).then(|| alarms as f64 * 3600. / seconds);
    let samples: Vec<_> = strikes
        .iter()
        .filter_map(|r| r["frame_error"].as_f64())
        .collect();
    let within = samples.iter().filter(|x| x.abs() <= 1.).count();
    let count = samples.len();
    let mut timing = errors(samples);
    timing["within_one"] = json!(within);
    timing["within_one_rate"] = json!(ratio(within, n));
    timing["coverage"] = json!(ratio(count, n));
    let complete = strikes
        .iter()
        .filter(|r| LAUNCH.iter().all(|&(k, _)| r["values"].get(k).is_some()))
        .count();
    let coverage = ratio(complete, n);
    let recall = ratio(hits, n);
    let goals = limits();
    let passes = |k: &str, v: f64| v <= goals[k].as_f64().unwrap();
    let mut targets = json!({"recall":recall.map(|v|v>=goals["recall"].as_f64().unwrap()),
        "false_per_hour":rate.map(|v|v<goals["false_per_hour"].as_f64().unwrap()),
        "timing_mae_frames":(n>0&&count==n).then(||passes("timing_mae_frames",timing["mae"].as_f64().unwrap())),
        "launch_coverage":coverage.map(|v|v>=goals["launch_coverage"].as_f64().unwrap())});
    let mut fields = json!({});
    for k in ["ball_mph", "elevation_deg", "direction_deg", "spin_rpm"] {
        let residuals: Vec<_> = strikes
            .iter()
            .filter_map(|r| Some(r["values"][k]["value"].as_f64()? - r["reference"][k].as_f64()?))
            .collect();
        let enough = n > 0 && residuals.len() == n;
        let mut field = errors(residuals);
        for (name, key) in [("reads", "values"), ("references", "reference")] {
            field[name] = json!(strikes.iter().filter(|r| r[key].get(k).is_some()).count());
        }
        if k != "direction_deg" {
            let name = format!("{k}_mae");
            targets[&name] = json!(enough.then(|| passes(&name, field["mae"].as_f64().unwrap())));
        }
        fields[k] = field;
    }
    let unique = |k: &str| {
        rows.iter()
            .filter_map(|r| r[k].as_str())
            .collect::<BTreeSet<_>>()
            .len()
    };
    Ok(
        json!({"n":rows.len(),"events":unique("event_id"),"families":unique("family_id"),"strikes":n,
        "detected":hits,"missed":n-hits,"recall":recall,"controls":rows.len()-n,"false_controls":false_controls,
        "extra":extras,"false_triggers":alarms,"false_timing_accepts":false_timing,"seconds":seconds,
        "false_per_hour":rate,"timing":timing,"launch":{"complete":complete,"coverage":coverage},"fields":fields,"targets":targets}),
    )
}
fn groups<'a>(rows: &[&'a Value], k: &str) -> Result<BTreeMap<&'a str, Vec<&'a Value>>> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for &r in rows {
        groups.entry(text(&r[k])?).or_default().push(r);
    }
    Ok(groups)
}
pub fn summarize(rows: &[Value], mode: &str, split: &str) -> Result<Value> {
    if !matches!(mode, "rendered" | "live" | "replay") {
        return Err("unknown temporal camera mode".into());
    }
    let (prepared, measurement) = measure(rows, mode, split)?;
    let rows: Vec<_> = prepared.iter().collect();
    let mut result = json!({"schema":1,"mode":mode,"split":split,"limits":limits(),"measurement":measurement,
        "overall":panel(&rows,mode)?});
    for (field, k) in [("by_view", "view"), ("by_club", "club"), ("by_tee", "band")] {
        for (name, group) in groups(&rows, k)? {
            let mut p = panel(&group, mode)?;
            if field == "by_view" {
                if mode == "rendered" {
                    p["family_rates"] = family_rates(&group)?;
                }
                for (club, subset) in groups(&group, "club")? {
                    result["by_view_club"][name][club] = panel(&subset, mode)?;
                }
            }
            result[field][name] = p;
        }
    }
    Ok(result)
}
