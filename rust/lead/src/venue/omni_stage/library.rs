//! Historical motion library. Each NPZ preserves both independent view clocks
//! for one attempt. The library stays local and retains review-only rows.
use super::{
    mocap,
    reference::{
        self, field, linear, local, manifest, smooth, unique_times, Capture, Position, Row,
    },
    scenes::{self, SceneSwing},
};
use dimple_ios_tools::Result;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
pub type Arc = ([f64; 3], Vec<f64>);
pub fn hand_landmarks(seconds: &[f64], heights: &[f64]) -> Result<Arc> {
    if seconds.len() < 3
        || seconds.len() != heights.len()
        || !seconds.iter().chain(heights).all(|v| v.is_finite())
        || seconds.windows(2).any(|q| q[0] > q[1])
    {
        return Err("invalid_clock_or_height".into());
    }
    let unique = unique_times(seconds);
    let t = unique.iter().map(|&i| seconds[i]).collect::<Vec<_>>();
    let y = unique.iter().map(|&i| heights[i]).collect::<Vec<_>>();
    if t.len() < 3 || t[0] > -1. || *t.last().unwrap() < 0. {
        return Err("short_window".into());
    }
    let window = t.partition_point(|&v| v <= -1.) - 1..=t.partition_point(|&v| v < 0.);
    if t[window].windows(2).any(|w| w[1] - w[0] > 0.050001) {
        return Err("clock_gap".into());
    }
    let time = |i: usize| i as f64 / 240. - 1.;
    let grid = (0..=240)
        .map(|i| [linear(&t, &y, time(i))])
        .collect::<Vec<_>>();
    let curve = smooth(&grid, 3.6)
        .into_iter()
        .map(|a| a[0])
        .collect::<Vec<_>>();
    let k = (0..=240)
        .min_by(|&i, &j| curve[j].total_cmp(&curve[i]))
        .unwrap();
    if k == 0 || k == 240 || curve[k] - curve[0].max(curve[240]) < 0.15 {
        return Err("incomplete_arc".into());
    }
    let rise = 0.5 * (curve[k] + curve[0]);
    let fall = 0.5 * (curve[k] + curve[240]);
    let a = (0..k)
        .rev()
        .find(|&i| curve[i] < rise)
        .ok_or("incomplete_arc")?;
    let b = (k..240)
        .find(|&i| curve[i + 1] < fall)
        .ok_or("incomplete_arc")?;
    let crossing = |i: usize, h: f64| {
        time(i) + (h - curve[i]) / (curve[i + 1] - curve[i]) * (time(i + 1) - time(i))
    };
    Ok(([crossing(a, rise), time(k), crossing(b, fall)], curve))
}
pub fn describe(t: &[f64], p: &[Position]) -> (Value, Option<Arc>) {
    let cm = p.iter().map(|j| j.map(|v| v * 100.)).collect::<Vec<_>>();
    let mut screen = reference::measure(t, &cm);
    let obj = screen.as_object_mut().unwrap();
    if let Some(reason) = obj.remove("rejected") {
        obj.insert("status".into(), reason);
        return (screen, None);
    }
    if let Some(Value::Object(values)) = obj.remove("metrics") {
        obj.extend(values)
    }
    let h = p
        .iter()
        .map(|j| 0.5 * (j[16].y + j[20].y) - j[0].y)
        .collect::<Vec<_>>();
    match hand_landmarks(t, &h) {
        Err(e) => {
            screen["status"] = json!(e.to_string());
            (screen, None)
        }
        Ok((marks, curve)) => {
            for (key, v) in ["rise_half_s", "apex_s", "fall_half_s"]
                .into_iter()
                .zip(marks)
            {
                screen[key] = json!((v * 1e6).round_ties_even() / 1e6)
            }
            screen["tempo_band"] = json!(if marks[1] > -0.30 {
                "quick"
            } else if marks[1] > -0.40 {
                "medium"
            } else {
                "extended"
            });
            screen["status"] = json!("arc");
            (screen, Some((marks, curve)))
        }
    }
}
fn verified(root: &Path, row: &Row, name: &str) -> Result<PathBuf> {
    let file = local(root, row, &format!("{name}_file"))?;
    let digest = format!("{:x}", Sha256::digest(fs::read(&file)?));
    if digest != field(row, &format!("{name}_sha256"))? {
        return Err(format!("hash mismatch for {name}").into());
    }
    Ok(file)
}
fn clock(path: &Path, key: &str, index: usize, impact: f64) -> Result<Vec<f64>> {
    let (_, rows) = manifest(path)?;
    let mut t = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let v = field(row, key)?.parse::<f64>()? - impact;
        if field(row, "frame_index_in_swing")?.parse::<usize>()? != i
            || !v.is_finite()
            || t.last().is_some_and(|&u| u >= v)
        {
            return Err("inconsistent source annotation".into());
        }
        t.push(v)
    }
    if index >= t.len() || t[index].abs() > 0.001 {
        return Err("inconsistent source annotation".into());
    }
    Ok(t)
}
fn one(root: &Path, row: &Row, output: &Path) -> Result<Value> {
    let f = Capture::open(&verified(root, row, "imc")?)?;
    let (t, mut p) = f.positions(field(row, "front_impact_unix_s")?.parse()?)?;
    for v in p.iter_mut().flatten() {
        if !v.is_finite() {
            return Err("bad body samples".into());
        }
        *v /= 100.
    }
    let (mut info, arc) = describe(&t, &p);
    let mut clocks = Vec::new();
    for (view, col) in [
        ("front", "timestamp_color_unix_s"),
        ("fpv", "timestamp_unix_s"),
    ] {
        let times = clock(
            &verified(root, row, &format!("{view}_timestamps"))?,
            col,
            field(row, &format!("{view}_impact_source"))?.parse()?,
            field(row, &format!("{view}_impact_unix_s"))?.parse()?,
        )?;
        if let Some(([_, apex, _], _)) = &arc {
            if times[0] <= *apex && *apex <= times[times.len() - 1] {
                let index = (0..times.len())
                    .min_by(|&i, &j| (times[i] - apex).abs().total_cmp(&(times[j] - apex).abs()))
                    .unwrap();
                info[format!("{view}_apex_frame")] = json!(index);
            }
        }
        clocks.push((view, times))
    }
    let mut dst = crate::npz::Writer::create(output)?;
    dst.floats("time_s", &t)?;
    dst.array_f32(
        "joints_m",
        &[p.len(), 21, 3],
        &p.iter()
            .flatten()
            .flat_map(|v| v.as_vec3().to_array())
            .collect::<Vec<_>>(),
    )?;
    if let Some((marks, curve)) = arc {
        dst.floats("landmarks_s", &marks)?;
        dst.floats("hand_y_m", &curve)?
    }
    for (view, times) in clocks {
        dst.floats(&format!("{view}_s"), &times)?
    }
    dst.finish()?;
    Ok(info)
}
pub fn write_table(path: &Path, rows: &[Value]) -> Result<()> {
    let mut writer = csv::Writer::from_path(path)?;
    let mut keys = Vec::new();
    for r in rows {
        for k in r.as_object().ok_or("expected capture row")?.keys() {
            if !keys.contains(&k) {
                keys.push(k)
            }
        }
    }
    writer.write_record(&keys)?;
    for r in rows {
        writer.write_record(keys.iter().map(|&k| match &r[k] {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            x => x.to_string(),
        }))?;
    }
    writer.flush()?;
    Ok(())
}
fn roster(rows: &[Row]) -> Result<()> {
    if rows.is_empty() {
        return Err("empty manifest".into());
    }
    for key in ["shot", "imc_sha256", "front_sha256", "ball_sha256"] {
        let mut seen = BTreeSet::new();
        for r in rows {
            if !seen.insert(field(r, key)?) {
                return Err(format!("duplicate {key}").into());
            }
        }
    }
    for r in rows {
        if field(r, "license")? != "CC0-1.0"
            || field(r, "club")? != "7-iron"
            || field(r, "group_id")? != field(r, "golfer")?
            || !field(r, "shot")?
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            return Err("invalid source, club, shot or group".into());
        }
    }
    Ok(())
}
fn usage(r: &Value, flags: &str) -> &'static str {
    if flags == "none"
        && r["status"] == "arc"
        && r["dropped_rows"].as_u64().unwrap_or_default() == 0
    {
        "development"
    } else {
        "review_only"
    }
}
pub fn build(path: &Path, output: &Path) -> Result<Value> {
    let (root, rows) = manifest(path)?;
    roster(&rows)?;
    if output.exists() && output.read_dir()?.next().is_some() {
        return Err("expected a new or empty library directory".into());
    }
    fs::create_dir_all(output.join("tracks"))?;
    let mut records = Vec::new();
    for r in &rows {
        let shot = field(r, "shot")?;
        let key = format!("tracks/{shot}.npz");
        let info = one(&root, r, &output.join(&key))?;
        let flags = field(r, "clock_or_track_flags")?;
        let mut record = json!({"shot":shot,"group_id":r["group_id"],"club":r["club"],"track":key,"source_sha256":r["imc_sha256"],"clock_or_track_flags":flags,"usage":usage(&info,flags)});
        if let Value::Object(m) = info {
            record.as_object_mut().unwrap().extend(m)
        }
        records.push(record)
    }
    write_table(&output.join("swings.csv"), &records)?;
    let counts = |key: &str| {
        let mut counts = BTreeMap::<&str, usize>::new();
        for r in &records {
            if key == "tempo_band" && r["usage"] != "development" {
                continue;
            }
            *counts.entry(r[key].as_str().unwrap()).or_default() += 1
        }
        counts
    };
    let summary = json!({"attempts":records.len(),"groups":counts("group_id").len(),"usage":counts("usage"),
        "status":counts("status"),"development_bands":counts("tempo_band")});
    fs::write(
        output.join("summary.json"),
        serde_json::to_string_pretty(&summary)? + "\n",
    )?;
    Ok(summary)
}
pub fn compare(swing: &SceneSwing, rows: &[Row]) -> Result<Vec<Value>> {
    let (source, _) = mocap::reference_arc(swing)?;
    let dense = (0..=864).map(|k| k as f64 / 480. - 1.8).collect::<Vec<_>>();
    let heights = dense
        .iter()
        .map(|&t| {
            let j = swing.body(t)?.joints;
            Ok(j["grip"].z - j["pelvis"].z)
        })
        .collect::<Result<Vec<_>>>()?;
    let grid = (0..=240).map(|k| k as f64 / 240. - 1.).collect::<Vec<_>>();
    let mut checks = Vec::new();
    for r in rows {
        let mut check =
            json!({"shot":field(r,"shot")?,"group_id":field(r,"group_id")?,"status":"review_only"});
        if field(r, "usage")? == "development" {
            let target = ["rise_half_s", "apex_s", "fall_half_s"]
                .map(|k| field(r, k)?.parse::<f64>().map_err(Into::into))
                .into_iter()
                .collect::<Result<Vec<_>>>()?;
            if let Ok(clock) = mocap::phase_clock([source[0], source[1]], [target[0], target[1]]) {
                let sampled = grid
                    .iter()
                    .map(|&t| linear(&dense, &heights, clock.at(t)))
                    .collect::<Vec<_>>();
                let (actual, _) = hand_landmarks(&grid, &sampled)?;
                check["status"] = json!("matched");
                for (j, k) in ["rise", "apex", "fall"].into_iter().enumerate() {
                    for (name, v) in [("original", source[j]), ("matched", actual[j])] {
                        check[format!("{k}_{name}_error_ms")] =
                            json!(format!("{:.3}", 1000. * (v - target[j])).parse::<f64>()?);
                    }
                }
            } else {
                check["status"] = json!("tempo_limit")
            }
        }
        checks.push(check)
    }
    Ok(checks)
}
pub fn pilot(events: &[Value], arc: &Path, manifest: &Path) -> Result<(Value, SceneSwing)> {
    let mut row = scenes::assignments(events)?
        .get(71)
        .ok_or("missing pilot row")?
        .clone();
    if row["split"] != "train" || row["club"] != "7i" || row["control"] != false {
        return Err("expected the development seven iron".into());
    }
    for (k, v) in [
        ("environment", "simulator"),
        ("ground", "mat"),
        ("ball", "orange"),
        ("lighting", "warm-led"),
    ] {
        row["scene"][k] = json!(v)
    }
    let event = events
        .iter()
        .find(|e| e["id"] == row["event"])
        .ok_or("missing pilot event")?;
    let (mut plan, _, base) = scenes::prepare_scene(
        event,
        &row,
        arc,
        scenes::Options {
            samples: 8,
            fidelity: true,
            review: true,
            motion_profile: Some("measured"),
            fit_arms: true,
        },
    )?;
    if plan["interaction"]["training_ok"] != true || plan["lie"]["variant"] != "original" {
        return Err("unexpected lie or impact".into());
    }
    for k in ["venue", "tailored"] {
        plan.as_object_mut().unwrap().remove(k);
    }
    plan["smooth_grip"] = json!(true);
    Ok((plan, mocap::retarget(base, mocap::load_track(manifest)?)?))
}

/// Historical timing audit. Each selected stage gets a new instance of the
/// same retargeted swing so no fitted clock can carry over to another shot.
pub fn check_archived(
    events: &[Value],
    arc: &Path,
    capture: &Path,
    folder: &Path,
    stages: &[String],
) -> Result<Vec<Value>> {
    let (_, rows) = manifest(&folder.join("swings.csv"))?;
    let mut targets = BTreeSet::new();
    for name in stages {
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || !targets.insert(name)
            || rows.iter().filter(|r| r.get("shot") == Some(name)).count() != 1
        {
            return Err("invalid or non-unique take".into());
        }
    }
    let (_, swing) = pilot(events, arc, capture)?;
    let checks = compare(&swing, &rows)?;
    let timing = folder.join("timing.csv");
    if timing.exists() {
        return Err("expected a new timing report".into());
    }
    if !targets.is_empty() {
        let dest = folder.join("stages");
        fs::create_dir(&dest)?;
        crate::venue::variants::grip::legacy::prepare(&dest.join("grasp.npz"))?;
        for name in stages {
            let row = rows
                .iter()
                .find(|r| r.get("shot") == Some(name))
                .ok_or("unknown take")?;
            let (plan, swing) = pilot(events, arc, capture)?;
            let driven = mocap::match_timing(swing, &json!(row))?;
            scenes::export_motion(&plan, &driven, &dest.join(format!("{name}.usdc")))?;
        }
    }
    write_table(&timing, &checks)?;
    Ok(checks)
}
#[cfg(test)]
mod tests {
    use super::super::V;
    use super::*;
    #[test]
    fn landmarks_use_hip_relative_heights_and_discard_ties() -> Result<()> {
        let mut t = (-110..=10).map(|x| x as f64 / 100.).collect::<Vec<_>>();
        let mut p = t
            .iter()
            .map(|&s| {
                let mut p = [V::Y * (0.30 * s); 21];
                p[12].y += 0.65;
                for (k, x) in [(16, -0.05), (20, 0.05)] {
                    p[k].x = x;
                    p[k].y += 0.6 * (s * std::f64::consts::PI).sin().powi(2)
                }
                p
            })
            .collect::<Vec<_>>();
        let (info, arc) = describe(&t, &p);
        assert_eq!(info["status"], "arc");
        assert_eq!(info["tempo_band"], "extended");
        assert_eq!(usage(&info, "none"), "development");
        assert_eq!(usage(&info, "bad_clock"), "review_only");
        let (marks, curve) = arc.unwrap();
        for (a, b) in marks.into_iter().zip([-0.75, -0.50, -0.25]) {
            assert!((a - b).abs() < 0.002)
        }
        assert_eq!(curve.len(), 241);
        t.insert(16, t[16]);
        p.insert(16, [V::splat(200.); 21]);
        let (tied, _) = describe(&t, &p);
        assert_eq!(tied["dropped_rows"], 2);
        assert_eq!(usage(&tied, "none"), "review_only");
        assert!(hand_landmarks(&t, &vec![0.; t.len()]).is_err());
        t.drain(45..55);
        p.drain(45..55);
        let (gap, arc) = describe(&t, &p);
        assert_eq!(gap["status"], "clock_gap");
        assert!(arc.is_none());
        for rise in [-0.50, -0.90] {
            assert!(mocap::phase_clock([-0.75, -0.50], [rise, -0.37]).is_err())
        }
        Ok(())
    }
    #[test]
    fn source_flags_duplicates_path_and_view_clocks() -> Result<()> {
        let row: Row = serde_json::from_value(
            json!({"shot":"s1","golfer":"group","group_id":"group","club":"7-iron","license":"CC0-1.0",
            "clock_or_track_flags":"none","imc_sha256":"body","front_sha256":"front","ball_sha256":"ball"}),
        )?;
        roster(std::slice::from_ref(&row))?;
        assert!(roster(&[]).is_err());
        for (key, v) in [
            ("shot", "../s"),
            ("club", "Driver"),
            ("license", "other"),
            ("group_id", "other"),
        ] {
            let mut r = row.clone();
            r.insert(key.into(), v.into());
            assert!(roster(&[r]).is_err());
        }
        for key in ["shot", "imc_sha256", "front_sha256", "ball_sha256"] {
            let mut second = row.clone();
            for field in ["shot", "imc_sha256", "front_sha256", "ball_sha256"] {
                if key != field {
                    second.insert(field.into(), format!("{field}2"));
                }
            }
            assert!(roster(&[row.clone(), second]).is_err())
        }
        let d = tempfile::tempdir()?;
        let path = d.path().join("camera.csv");
        for (i, v, k, reference) in [
            (1, "10.1", 2, 10.1),
            (1, "10.1", 1, 10.12),
            (3, "10.1", 1, 10.1),
            (1, "nan", 0, 10.),
            (1, "10", 0, 10.),
            (1, "9.9", 0, 10.),
        ] {
            fs::write(&path, format!("frame_index_in_swing,time\n0,10\n{i},{v}\n"))?;
            assert!(clock(&path, "time", k, reference).is_err());
        }
        for fps in [20, 40] {
            let csv = (0..=fps)
                .map(|i| format!("{i},{}\n", 9. + i as f64 / fps as f64))
                .collect::<String>();
            fs::write(&path, "frame_index_in_swing,time\n".to_owned() + &csv)?;
            let times = clock(&path, "time", fps, 10.)?;
            assert_eq!(times[fps / 2], -0.5);
        }
        Ok(())
    }
    #[test]
    fn private_two_views_and_timing_population() -> Result<()> {
        let Some(path) = std::env::var_os("IMC_MANIFEST") else {
            return Ok(());
        };
        let d = tempfile::tempdir()?;
        let report = build(Path::new(&path), d.path())?;
        eprintln!("library {report}");
        assert_eq!(report["attempts"], 200);
        assert_eq!(report["groups"], 23);
        assert_eq!(report["usage"], json!({"development":105,"review_only":95}));
        let (_, rows) = manifest(&d.path().join("swings.csv"))?;
        for r in &rows {
            let mut track = crate::npz::Reader::open(&d.path().join(&r["track"]))?;
            let times = track.vector("time_s")?;
            assert_eq!(track.float_array("joints_m")?.0, [times.len(), 21, 3]);
            for view in ["front", "fpv"] {
                let clock = track.vector(&format!("{view}_s"))?;
                assert!(clock.windows(2).all(|w| w[1] > w[0]));
                if let Some(i) = r
                    .get(&format!("{view}_apex_frame"))
                    .filter(|v| !v.is_empty())
                {
                    let apex = track.vector("landmarks_s")?[1];
                    let at = (0..clock.len())
                        .min_by(|&a, &b| {
                            (clock[a] - apex).abs().total_cmp(&(clock[b] - apex).abs())
                        })
                        .unwrap();
                    assert_eq!(at, i.parse::<usize>()?);
                }
            }
        }
        let Some(arc) = std::env::var_os("ARC_LAB_ROOT") else {
            return Ok(());
        };
        let (_, s) = pilot(&scenes::events()?, Path::new(&arc), Path::new(&path))?;
        let audit = compare(&s, &rows)?;
        let matched = audit
            .iter()
            .filter(|r| r["status"] == "matched")
            .collect::<Vec<_>>();
        assert_eq!(matched.len(), 80);
        assert_eq!(
            matched
                .iter()
                .map(|r| r["group_id"].as_str().unwrap())
                .collect::<BTreeSet<_>>()
                .len(),
            17
        );
        let entry = rows
            .iter()
            .find(|x| matched[0]["shot"] == x["shot"])
            .unwrap();
        let original = s.motion(0.);
        let warped = mocap::match_timing(s, &serde_json::to_value(entry)?)?;
        assert_eq!(warped.motion(0.), original);
        Ok(())
    }
}
