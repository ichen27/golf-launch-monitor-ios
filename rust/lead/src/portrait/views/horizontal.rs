//! Compare six indoor mounts on the same 24 launches and two whiffs.
use super::{score::*, *};
use crate::{
    flight_calibration::portrait::benchmark::paired_interval,
    spin_evidence::dual::study::percentile,
};
pub fn detail(
    swing: &Swing,
    seed: u64,
    placement: [f64; 3],
    exposure: f64,
) -> Result<(f64, f64, f64, bool)> {
    let (cam, _) = setup(placement, swing, &mut Rng::new(seed + 900))?;
    let hit = swing.pose(0.);
    let toe = hit.face.y_axis * 0.005;
    let displacement = |a, b| {
        let [x, y, _] = cam.project(a);
        let [u, v, _] = cam.project(b);
        (x - u).hypot(y - v)
    };
    Ok((
        cam.project(swing.origin)[2],
        displacement(hit.head - toe, hit.head + toe),
        displacement(swing.head_center(-exposure), swing.head_center(0.)),
        (cam.eye - hit.head).dot(hit.face.x_axis) > 0.,
    ))
}
pub fn compact(result: &Value) -> Result<Value> {
    let mut row = json!({});
    for (group, keys) in [
        ("launch", ["mph", "elevation", "direction"]),
        ("spin", ["rpm", "axisDegrees", "source"]),
    ] {
        if let Some(data) = result.get(group) {
            row[group] = json!({});
            for k in keys {
                if let Some(v) = data.get(k) {
                    row[group][k] = if v.is_f64() {
                        json!(round(num(v)?, 6))
                    } else {
                        v.clone()
                    };
                }
            }
        }
    }
    if row.get("launch").is_some() {
        let status = if result.get("club").is_some() {
            "delivery"
        } else {
            match result["clubError"].as_str() {
                Some("Club model unavailable." | "Experimental club model unavailable.") => {
                    "model_unavailable"
                }
                Some(s) if s.starts_with("No clear clubhead path.") => "no_path",
                _ => return Err("unknown club status".into()),
            }
        };
        row["club_status"] = json!(status);
    }
    Ok(row)
}
fn tracked(reading: &Value) -> bool {
    matches!(
        reading["club_status"].as_str(),
        Some("delivery" | "model_unavailable")
    )
}
pub fn score(rows: &[Value]) -> Result<Value> {
    if rows.len() != 26 {
        return Err("expected all 26 trials".into());
    }
    let mut strikes = vec![];
    let mut whiffs = vec![];
    for (i, row) in rows.iter().enumerate() {
        if row["trial"] != 104 + i
            || row["views"].as_object().is_none_or(|m| {
                m.len() != MOUNTS.len() || MOUNTS.iter().any(|&k| !m.contains_key(k))
            })
        {
            return Err("expected every trial in order at all six mounts".into());
        }
        let (swing, t) = trial(104 + i as u32)?;
        if t["miss"] == true {
            whiffs.push(row);
        } else {
            strikes.push((row, swing, t));
        }
    }
    let median = |v| percentile(v, 0.5).map(|p| round(p, 2));
    let mut report = json!({});
    for name in MOUNTS {
        let (mut ball, mut span, mut travel, mut front) = (vec![], vec![], [vec![], vec![]], 0);
        let (
            mut paths,
            mut bright,
            mut missing,
            mut launches,
            mut passed,
            mut both,
            mut gained,
            mut lost,
            mut spin,
            mut optical,
        ) = (0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        let (mut base, mut variant) = (vec![], vec![]);
        for (row, swing, t) in &strikes {
            let exposure = num(&row["exposure"])?;
            let dim = exposure > 0.001;
            let (d, w, v, f) = detail(swing, t["seed"].as_u64().unwrap(), mount(name)?, exposure)?;
            ball.push(d);
            span.push(w);
            travel[usize::from(dim)].push(v);
            front += usize::from(f);
            let view = &row["views"][name];
            let control = &row["views"]["range"];
            let e = errors(t, view)?;
            let b = errors(t, control)?;
            let current = passes(&e) && tracked(view);
            let prior = passes(&b) && tracked(control);
            paths += usize::from(tracked(view));
            bright += usize::from(!dim && tracked(view));
            missing += usize::from(view["club_status"] == "model_unavailable");
            launches += usize::from(e[0].is_finite());
            passed += usize::from(passes(&e));
            both += usize::from(current);
            gained += usize::from(current && !prior);
            lost += usize::from(!current && prior);
            spin += usize::from(e[8].is_finite());
            optical += usize::from(view["spin"]["source"] == "optical");
            base.push([b[8], b[9]]);
            variant.push([e[8], e[9]]);
        }
        let (shared_n, range_mae, view_mae) = matched(&base, &variant);
        let [light, dim] = travel;
        report[name] = json!({"strikes":strikes.len(),"ball_px":median(ball)?,"toe_10mm_px":median(span)?,
            "travel_px":[median(light)?,median(dim)?],"front":front,"launches":launches,"passes":passed,"paths":paths,
            "paths_bright":bright,"model_unavailable":missing,"both":both,"gained":gained,"lost":lost,
            "paired_interval":paired_interval(gained,lost,strikes.len()),"shared_n":shared_n,"range_mae":range_mae,"view_mae":view_mae,
            "spin":spin,"optical":optical,"whiffs":whiffs.len(),"false_launch":whiffs.iter().filter(|r|r["views"][name].get("launch").is_some()).count()});
    }
    Ok(report)
}
