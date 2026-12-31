//! Trigger-conditioned evaluation with the audited fixed-pose Swift bridge.
//! A one-frame shift can reuse a padded endpoint for inference, but never
//! provides an additional temporal match against the rendered sequence.
use super::*;
use crate::{launch::RADIUS, venue::flight_study::geometry};
use std::{
    io::{Read, Write},
    process::Stdio,
    time::{Duration, Instant},
};
const MODES: [&str; 2] = ["default", "centered"];
const READOUT: f64 = 0.003;
const SCHEMA: &str = "dimple-lead-trigger-1";
fn decode(entry: &Entry) -> Result<Vec<u8>> {
    if entry.path.extension().is_none_or(|ext| ext != "mp4")
        || entry.clip["chroma_format"] != "bt601-full-centered-420"
    {
        return Err("incompatible trigger render".into());
    }
    entry.verify()?;
    let output = video::ffmpeg()
        .args(["-threads", "1", "-filter_threads", "1", "-i"])
        .arg(&entry.path)
        .args(["-vsync", "0", "-pix_fmt", "yuvj420p", "-f", "rawvideo", "-"])
        .output()?;
    if !output.status.success() || output.stdout.len() != N * NPIXELS * 3 / 2 {
        return Err("invalid full range trigger decode".into());
    }
    let mut hash = Sha256::new();
    for frame in output.stdout.as_chunks::<{ NPIXELS * 3 / 2 }>().0 {
        hash.update(&frame[..NPIXELS]);
    }
    if format!("{:x}", hash.finalize()) != entry.clip["decoded_luma_sha256"] {
        return Err("unexpected decoded luma".into());
    }
    Ok(output.stdout)
}
fn detect(tool: &Path, pixels: &[u8], focal: f64, [x, y]: [i32; 2]) -> Result<Value> {
    let mut child = Command::new(tool.canonicalize()?)
        .args([
            "--lead-trigger",
            &focal.to_string(),
            &x.to_string(),
            &y.to_string(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().ok_or("missing trigger input")?;
    let mut output = child.stdout.take().ok_or("missing trigger output")?;
    std::thread::scope(|scope| -> Result<Value> {
        let sender = scope.spawn(move || input.write_all(pixels));
        let receiver = scope.spawn(move || {
            let mut bytes = Vec::new();
            output.read_to_end(&mut bytes).map(|_| bytes)
        });
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    return Err(format!("trigger exited with {status}").into());
                }
                break;
            }
            if start.elapsed() > Duration::from_secs(60) {
                child.kill()?;
                child.wait()?;
                return Err("trigger timed out".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        sender.join().map_err(|_| "trigger pipe failed")??;
        let bytes = receiver.join().map_err(|_| "trigger output failed")??;
        Ok(serde_json::from_slice(&bytes)?)
    })
}
fn integer(v: &Value) -> Result<i64> {
    v.as_i64()
        .ok_or_else(|| "invalid trigger clock or count".into())
}
fn summarize(rows: &[Value], mode: &str) -> Result<Value> {
    let (
        mut moving,
        mut triggered,
        mut multiple,
        mut full,
        mut aligned,
        mut stationary,
        mut false_positives,
    ) = (0, 0, 0, 0, 0, 0, 0);
    for row in rows {
        let r = &row[mode];
        let n = r["bursts"].as_u64().ok_or("invalid burst count")?;
        if row["stationary"] == true {
            stationary += 1;
            false_positives += i32::from(n > 0);
            continue;
        }
        moving += 1;
        if n == 0 {
            continue;
        }
        triggered += 1;
        multiple += i32::from(n > 1);
        full += i32::from(integer(&r["before"])? >= 12 && integer(&r["after"])? >= 24);
        aligned += i32::from(integer(&r["departure_tick"])?.unsigned_abs() <= 1);
    }
    Ok(
        json!({"moving":moving,"triggered":triggered,"multiple_bursts":multiple,"window_available":full,"within_one_tick":aligned,"stationary":stationary,"false_triggers":false_positives}),
    )
}
fn both(rows: &[Value]) -> Result<Value> {
    Ok(json!({"default":summarize(rows,"default")?,"centered":summarize(rows,"centered")?}))
}

pub fn audit(root: &Path, tool: &Path, group: &str) -> Result<Value> {
    let data = inventory(root, false)?;
    let binary = digest(tool)?;
    let mut rows = Vec::new();
    for entry in &data.entries {
        let c = &entry.clip;
        if split(c)? != group {
            continue;
        }
        let [x, y, d] = rest(c)?;
        let pixels = decode(entry)?;
        let cam = &c["camera"];
        let mut row = json!({"id":entry.token,"sha256":c["sha256"],"venue":c["venue"],"light":c["light"],"ball_color":c["ball_color"],"stationary":c["stationary"],
            "address_px":[x,y,d],"render_roll":cam["roll_deg"],"render_tilt":cam["pitch_deg"]});
        for (mode, seed) in MODES.into_iter().zip([
            [320, 270],
            [x.round_ties_even() as i32, y.round_ties_even() as i32],
        ]) {
            let mut hit = detect(tool, &pixels, number(&cam["focal"])?, seed)?;
            if hit["bursts"].as_u64().ok_or("invalid burst count")? > 0 {
                let r = point(&hit["rest"])?;
                hit["address_error_px"] = json!((r.x - x).hypot(r.y - y));
                hit["distinct_source_ticks"] = json!(
                    N.saturating_sub(integer(&hit["departure_tick"])?.unsigned_abs() as usize)
                );
            }
            row[mode] = hit;
        }
        rows.push(row);
    }
    if rows.is_empty() || digest(tool)? != binary {
        return Err("empty split or changed trigger".into());
    }
    Ok(
        json!({"schema":SCHEMA,"split":group,"render_sha256":data.receipt["render_sha256"],"tool_sha256":binary,
        "fixed_pose_degrees":{"tilt":45,"roll":0},"padding":{"repeat_first":33,"repeat_last":18},"summary":both(&rows)?,"clips":rows}),
    )
}

pub fn window(hit: &Value) -> Result<(Vec<i64>, Vec<usize>)> {
    let before = integer(&hit["before"])?;
    let after = integer(&hit["after"])?;
    let tick = integer(&hit["departure_tick"])?;
    if !(-45..=42).contains(&tick)
        || !(0..=tick + 45).contains(&before)
        || !(0..=42 - tick).contains(&after)
    {
        return Err("impossible trigger window".into());
    }
    let ticks = (-before.min(12)..=after.min(24)).collect::<Vec<_>>();
    let ids = ticks
        .iter()
        .map(|&t| ((t + tick).clamp(-12, 24) + 12) as usize)
        .collect();
    Ok((ticks, ids))
}
pub fn measured_rest(camera: &Camera, tee: f64, [x, y, _]: [f64; 3]) -> Option<(V, [f64; 3])> {
    let f = camera.focal;
    let ray = V::new((x - MID.x) / f, (MID.y - y) / f, 1.);
    let down = -ray.dot(camera.matrix.z_axis);
    if !(-0.5..=959.5).contains(&x) || !(-0.5..=539.5).contains(&y) || down <= 0.01 {
        return None;
    }
    let point = ray * ((camera.eye.z - tee - RADIUS) / down);
    if !point.is_finite() || point.z <= 2. * RADIUS || point.length() > 12. {
        return None;
    }
    Some((point, [x, y, 2. * RADIUS * f / point.z]))
}
fn verified<'a>(
    data: &'a Inventory,
    report: &Value,
    group: &str,
    trigger: &Path,
    detector: &Path,
    weights: &Path,
) -> Result<Vec<&'a Entry>> {
    let model =
        dimple_camera_ci::models::verify_model(weights, Some(dimple_camera_ci::models::LEAD))?;
    if model["detector"] != digest(detector)? || model["audit"] != data.receipt {
        return Err("training run, model, inventory or detector mismatch".into());
    }
    if report["schema"] != SCHEMA
        || report["split"] != group
        || report["render_sha256"] != data.receipt["render_sha256"]
        || report["tool_sha256"] != digest(trigger)?
        || report["padding"] != json!({"repeat_first":33,"repeat_last":18})
        || report["fixed_pose_degrees"] != json!({"tilt":45,"roll":0})
    {
        return Err("trigger configuration or render mismatch".into());
    }
    let clips = data
        .entries
        .iter()
        .filter(|e| split(&e.clip).ok() == Some(group))
        .collect::<Vec<_>>();
    let rows = list(&report["clips"])?;
    if clips.is_empty() || clips.len() != rows.len() {
        return Err("incomplete trigger panel".into());
    }
    for (entry, r) in clips.iter().zip(rows) {
        if r["id"] != entry.token
            || r["stationary"] != entry.clip["stationary"]
            || r["sha256"] != entry.clip["sha256"]
        {
            return Err("changed trigger panel".into());
        }
        entry.verify()?;
    }
    if report["summary"] != both(rows)? {
        return Err("trigger summary mismatch".into());
    }
    Ok(clips)
}
fn replay(
    clips: &[&Entry],
    rows: &[Value],
    detector: &Path,
    weights: &Path,
    solver: &Path,
) -> Result<Value> {
    let mut bridge = Bridge::open(detector, Some(weights))?;
    let mut predictions = json!({"default":[],"centered":[]});
    let mut pending = Vec::new();
    let mut requests = Vec::new();
    for (i, (entry, row)) in clips.iter().zip(rows).enumerate() {
        let mut pixels = None;
        for mode in MODES {
            let hit = &row[mode];
            let n = hit["bursts"].as_u64().ok_or("invalid burst count")?;
            let mut p = json!({"id":entry.token,"bursts":n,"departure_tick":hit["departure_tick"]});
            if n != 1 {
                p["blocked"] = json!(if n == 0 {
                    "missedTrigger"
                } else {
                    "multipleBursts"
                });
            } else {
                let (ticks, ids) = window(hit)?;
                let c = &entry.clip;
                let camera = Camera::read(&c["camera"])?;
                if ticks[0] > -6 || *ticks.last().unwrap() < 4 {
                    p["blocked"] = json!("shortWindow");
                } else if let Some((center, px)) = measured_rest(
                    &camera,
                    number(&c["tee_m"])?,
                    point(&hit["rest"])?.to_array(),
                ) {
                    if pixels.is_none() {
                        pixels = Some(entry.read()?);
                    }
                    let frames = pixels.as_ref().unwrap().as_chunks::<NPIXELS>().0;
                    let mut input = Vec::with_capacity(ids.len() * NPIXELS);
                    for &k in &ids {
                        input.extend_from_slice(&frames[k]);
                    }
                    let times = ticks.iter().map(|&t| t as f64 / 240.).collect::<Vec<_>>();
                    let tracks = bridge.measure(&input, &times, Some(px), READOUT)?;
                    let ball: Vec<[f64; 5]> = serde_json::from_value(tracks[0].clone())?;
                    let mut setup = camera.mount(&entry.token, &ball)?;
                    setup["rest"] = json!(center.to_array());
                    setup["diagnostics"] = json!(true);
                    p["setup"] = setup.clone();
                    p["club_track"] = tracks[1].clone();
                    let tick = integer(&hit["departure_tick"])?;
                    p["padded_frames"] = json!(ticks
                        .iter()
                        .filter(|&&t| !(-12..=24).contains(&(tick + t)))
                        .count());
                    pending.push((mode, i));
                    requests.push(setup);
                } else {
                    p["blocked"] = json!("invalidAddress");
                }
            }
            predictions[mode].as_array_mut().unwrap().push(p);
        }
    }
    bridge.finish()?;
    if !requests.is_empty() {
        for ((mode, i), fit) in pending.into_iter().zip(geometry(solver, &requests)?) {
            predictions[mode][i]["fit"] = fit;
        }
    }
    Ok(predictions)
}
pub fn event(p: &Value, entry: &Entry) -> Result<Value> {
    let offset = p["departure_tick"].as_i64().unwrap_or(0) as f64;
    let original = |data: &Value| -> Result<Vec<[f64; 5]>> {
        if data.is_null() {
            return Ok(Vec::new());
        }
        let mut rows: Vec<[f64; 5]> = serde_json::from_value(data.clone())?;
        rows.retain_mut(|r| {
            r[0] += offset / 240.;
            let tick = (240. * (r[0] - READOUT * ((r[2] + 0.5) / 540. - 0.5))).round_ties_even();
            (-12.0..=24.).contains(&tick)
        });
        Ok(rows)
    };
    let fit = if p["fit"].is_null() {
        json!({"id":entry.token,"result":p["blocked"]})
    } else {
        p["fit"].clone()
    };
    let fixed = json!({"id":p["id"],"sensor_readout_s":READOUT,"setup":{"observations":original(&p["setup"]["observations"])?},"club_track":original(&p["club_track"])?,"fit":fit});
    let mut e = score::compare(&fixed, &entry.token, &entry.clip)?;
    for k in ["departure_tick", "bursts"] {
        e[k] = p[k].clone();
    }
    e["padded_frames"] = json!(p["padded_frames"].as_u64().unwrap_or(0));
    Ok(e)
}
pub fn summary(events: &[Value]) -> Result<Value> {
    let mut result = score::summary(&events.iter().collect::<Vec<_>>())?;
    let mut statuses = BTreeMap::new();
    let (mut triggered, mut missed, mut early, mut late, mut controls) = (0, 0, 0, 0, 0);
    for e in events {
        let active = e["bursts"].as_u64().ok_or("invalid bursts")? > 0;
        if e["stationary"] == true {
            controls += i32::from(active);
            continue;
        }
        *statuses.entry(text(&e["status"])?).or_insert(0usize) += 1;
        if active {
            triggered += 1;
            let tick = integer(&e["departure_tick"])?;
            early += i32::from(tick < -1);
            late += i32::from(tick > 1);
        } else {
            missed += 1;
        }
    }
    result["triggered"] = json!(triggered);
    result["missed"] = json!(missed);
    result["early"] = json!(early);
    result["late"] = json!(late);
    result["statuses"] = json!(statuses);
    result["false_triggers"] = json!(controls);
    Ok(result)
}
pub fn run(command: &str, args: &[String]) -> Result<()> {
    let is_audit = command == "lead-trigger-audit";
    let count = if is_audit { 3 } else { 7 };
    if args.len() < count {
        return Err("expected lead-trigger-audit ROOT TOOL REPORT or lead-trigger-replay ROOT REPORT TRIGGER DETECTOR WEIGHTS SOLVER OUTPUT --audit-sha256 HASH [--split GROUP]".into());
    }
    let mut group = if is_audit { "train" } else { "dev" };
    let mut hash = None;
    let mut it = args[count..].iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--split" => group = it.next().ok_or("missing split")?,
            "--audit-sha256" if !is_audit => hash = it.next().map(String::as_str),
            _ => return Err("invalid trigger option".into()),
        }
    }
    if !SPLITS.contains(&group) {
        return Err("unknown split".into());
    }
    let root = Path::new(&args[0]);
    if is_audit {
        let report = audit(root, Path::new(&args[1]), group)?;
        write(Path::new(&args[2]), &report)?;
        println!("{}", report["summary"]);
        return Ok(());
    }
    let hash = hash.ok_or("expected audit digest")?;
    let raw = fs::read(&args[1])?;
    if sha(&raw) != hash {
        return Err("trigger audit digest mismatch".into());
    }
    let report: Value = serde_json::from_slice(&raw)?;
    let [trigger, detector, model, solver, out] = [2, 3, 4, 5, 6].map(|i| Path::new(&args[i]));
    let data = inventory(root, false)?;
    let clips = verified(&data, &report, group, trigger, detector, model)?;
    fs::create_dir(out)?;
    let mut receipt = json!({"split":group,"trigger_audit":hash,"trigger_tool":digest(trigger)?,"audit":data.receipt,"weights":digest(model)?,"detector":digest(detector)?,"solver":digest(solver)?,"readout_s":READOUT,"calibration":"Known synthetic pose, tee and aim with observed center"});
    let all = replay(&clips, list(&report["clips"])?, detector, model, solver)?;
    let path = out.join("predictions.json");
    write(&path, &all)?;
    receipt["predictions"] = json!(digest(&path)?);
    write(&out.join("freeze.json"), &receipt)?;
    let mut events = json!({});
    let mut scores = json!({});
    for mode in MODES {
        let rows = list(&all[mode])?
            .iter()
            .zip(&clips)
            .map(|(p, e)| event(p, e))
            .collect::<Result<Vec<_>>>()?;
        scores[mode] = summary(&rows)?;
        events[mode] = json!(rows);
    }
    write(&out.join("events.json"), &events)?;
    write(&out.join("score.json"), &scores)?;
    println!("{scores}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundary_padding_and_known_ball_plane_preserve_distinct_ticks() -> Result<()> {
        let (t, ids) = window(&json!({"before":15,"after":24,"departure_tick":-3}))?;
        assert_eq!(t, (-12..25).collect::<Vec<_>>());
        assert_eq!(&ids[..5], &[0, 0, 0, 0, 1]);
        let (t, ids) = window(&json!({"before":7,"after":5,"departure_tick":2}))?;
        assert_eq!(t, (-7..6).collect::<Vec<_>>());
        assert_eq!(ids, (7..20).collect::<Vec<_>>());
        assert!(window(&json!({"before":15,"after":24,"departure_tick":19})).is_err());
        let camera = json!({"eye":[0.28,1.4,0.82],"matrix":[[1,0,0],[0,0,1],[0,-1,0]],"focal":360.,"width":960,"height":540});
        let rig = Camera::read(&camera)?;
        let tee = 0.023;
        let px = project(&rig, super::super::REST + tee * V::Z);
        let [x, y, d] = px;
        let (rest, xy) = measured_rest(&rig, tee, [x, y, d * 1.1]).unwrap();
        assert!(rest.abs_diff_eq(V::new(-0.28, RADIUS + tee - 0.82, 1.4), 1e-10));
        assert!(V::from_array(xy).abs_diff_eq(V::from_array(px), 1e-10));
        assert!(measured_rest(&rig, tee, [x, 100., d]).is_none());
        let clip = json!({"id":"s00_2","camera":camera,"tee_m":tee,"impact_tick":0,"readout_s":0.003,"stationary":false,
            "venue":"Range","club":"Driver","light":"day","ball_color":"white","exposure_s":0.001,"ball_px":vec![px;37],"club_px":vec![[180,260];37],
            "launch":{"speed_mph":90,"elevation_deg":10,"direction_deg":2}});
        let e = Entry {
            token: "trial".into(),
            path: PathBuf::new(),
            clip,
        };
        let track =
            [22., 23., 24.].map(|t| [t / 240. + READOUT * ((y + 0.5) / 540. - 0.5), x, y, d, 0.9]);
        let p = json!({"id":"trial","departure_tick":2,"bursts":1,"padded_frames":2,"setup":{"observations":track},"fit":{"id":"trial","result":"noFit"}});
        let row = event(&p, &e)?;
        assert_eq!(row["ball"]["count"], 1);
        assert_eq!(row["ball"]["correct"], 1);
        let missed = event(
            &json!({"id":"trial","bursts":0,"blocked":"missedTrigger"}),
            &e,
        )?;
        let summary = summary(&[missed, row])?;
        assert_eq!(summary["attempts"], 2);
        assert_eq!(summary["missed"], 1);
        assert_eq!(summary["late"], 1);
        Ok(())
    }
    #[test]
    fn partial_windows_and_stationary_triggers_have_distinct_denominators() -> Result<()> {
        let rows = json!([
            {"stationary":false,"default":{"bursts":1,"before":12,"after":24,"departure_tick":0}},
            {"stationary":false,"default":{"bursts":2,"before":4,"after":20,"departure_tick":3}},
            {"stationary":false,"default":{"bursts":0}},
            {"stationary":true,"default":{"bursts":1}}
        ]);
        assert_eq!(
            summarize(list(&rows)?, "default")?,
            json!({"moving":3,"triggered":2,"multiple_bursts":1,"window_available":1,"within_one_tick":1,"stationary":1,"false_triggers":1})
        );
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("bad.mp4");
        fs::write(&path, b"x")?;
        let changed = Entry {
            token: "one".into(),
            path,
            clip: json!({"chroma_format":"bt601-full-centered-420","sha256":"a".repeat(64)}),
        };
        assert!(decode(&changed).is_err());
        Ok(())
    }
}
