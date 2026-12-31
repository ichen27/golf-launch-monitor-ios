//! Timestamp-preserving camera plans and native movie export. The Swift
//! writer performs the platform encode. Always audit its packet stream.
use super::{
    continuous::{plan, projected},
    digest, fs, json, list, number, point, read, recorded, response, string, write, Command, Path,
    Result, Stdio, Value, Write, P, VIEWS,
};
use crate::venue::{check, media::Frame};
pub mod acquire;
pub mod crops;
pub mod rtx;
pub mod temporal;

/// Require the native recording clock for every requested view. A borrowed
/// Lead clock remains usable only as a historical preview.
pub fn capture_clock(
    profiles: &Value,
    views: &[&str],
    before: usize,
    after: usize,
    scale: usize,
    probe: bool,
) -> Result<Vec<Value>> {
    if probe && (before < 8 || after < 6) {
        return Err("probe requires eight frames before and six after".into());
    }
    let mut clock = None;
    for &view in views {
        let profile = &profiles[view];
        if !VIEWS.contains(&view)
            || profile["source_view"] != view
            || profile["clock_source"] != "original_mov_pts"
            || profile["observed"] == false
        {
            return Err(format!("expected the {view} recording").into());
        }
        super::continuous::sensor_pose(&profile["camera"], super::optics::REST)?;
        let exposures = plan(profile, before, after, scale)?;
        if clock.as_ref().is_some_and(|v| v != &exposures) {
            return Err("run views with different recorded clocks separately".into());
        }
        clock = Some(exposures);
    }
    clock.ok_or_else(|| "missing views".into())
}

pub fn cameras(
    behind: &Value,
    trail: &Value,
    scenes: &Value,
    behind_rest: usize,
    trail_rest: usize,
) -> Result<Value> {
    let mut result = json!({});
    for (view, record, rest) in [
        ("behind", behind, behind_rest),
        ("trail", trail, trail_rest),
    ] {
        if record["view"] != view
            || record["rotation_deg"] != if view == "behind" { -90 } else { 0 }
            || record["timescale"] != 60_000
            || number(&record["fps"])? != 240.
            || number(&record["tee_m"])? != 0.
        {
            return Err("expected a ground-level 240 Hz Dimple capture".into());
        }
        let mut profile = json!({"last_rest":rest,"observed":true,"source_view":view,"clock_source":"original_mov_pts"});
        for key in [
            "camera",
            "pts",
            "timescale",
            "exposure_s",
            "readout_s",
            "rotation_deg",
            "iso",
        ] {
            profile[key] = record.get(key).ok_or("incomplete capture profile")?.clone();
        }
        plan(&profile, 1, 1, 1)?;
        result[view] = profile;
    }
    let mut lead = scenes["cameras"]["lead"].clone();
    if lead["width"] != 960 || lead["height"] != 540 {
        return Err("unexpected nominal Lead geometry".into());
    }
    lead["width"] = json!(1920);
    lead["height"] = json!(1080);
    lead["focal"] = json!(number(&lead["focal"])? * 2.);
    result["lead"] = result["trail"].clone();
    result["lead"]["camera"] = lead;
    result["lead"]["observed"] = json!(false);
    Ok(result)
}

fn audit_stream(data: &Value, view: &str, stamps: &[i64]) -> Result<Value> {
    let [stream] = list(&data["streams"])? else {
        return Err("expected one silent video track".into());
    };
    let rotation = stream["side_data_list"]
        .as_array()
        .and_then(|a| a.iter().find_map(|r| r.get("rotation")))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let pts = recorded::timestamps(data)?;
    let mut keys = Vec::new();
    for (i, p) in list(&data["packets"])?.iter().enumerate() {
        if string(&p["flags"])?.contains('K') {
            keys.push(i);
        }
    }
    if !VIEWS.contains(&view)
        || stream["codec_name"] != "h264"
        || stream["width"] != 1920
        || stream["height"] != 1080
        || stream["has_b_frames"] != 0
        || stream["pix_fmt"] != "yuv420p"
        || stream["time_base"] != "1/60000"
        || rotation != if view == "behind" { -90 } else { 0 }
        || pts != stamps
        || keys.first() != Some(&0)
        || keys.windows(2).any(|k| k[1] - k[0] > 60)
        || pts.len() - keys.last().unwrap() > 60
    {
        return Err("output diverges from original capture settings".into());
    }
    let gaps = pts
        .windows(2)
        .enumerate()
        .filter_map(|(i, p)| (p[1] - p[0] > 375).then_some(i))
        .collect::<Vec<_>>();
    let mut result = json!({"format":{},"rotation_deg":rotation,"frames":pts.len(),"keyframes":keys,"clock_verified":true,"gaps_after":gaps});
    for key in [
        "profile",
        "level",
        "codec_name",
        "pix_fmt",
        "width",
        "height",
        "time_base",
        "color_space",
        "color_range",
        "color_transfer",
        "color_primaries",
        "has_b_frames",
        "bit_rate",
    ] {
        result["format"][key] = stream[key].clone();
    }
    Ok(result)
}
pub fn audit_movie(movie: &Path, view: &str, stamps: &[i64]) -> Result<Value> {
    let mut summary = audit_stream(&recorded::probe(movie, None)?, view, stamps)?;
    summary["sha256"] = json!(digest(movie)?);
    Ok(summary)
}
pub fn validate_render(capture: &Value, profile: &Value, view: &str) -> Result<usize> {
    let rows = list(&capture["records"])?;
    if rows.is_empty()
        || capture["sensor_wh"] != json!([1920, 1080])
        || number(&capture["contact_tick"])? != 324.
        || !VIEWS.contains(&view)
        || !list(&capture["views"])?.iter().any(|v| v == view)
    {
        return Err("wrong render configuration".into());
    }
    let mut before = 0;
    for row in rows {
        before += usize::from(number(&row["mid"])? < 324.);
    }
    let after = rows.len() - before;
    let mut expected = plan(profile, before, after, 1)?;
    let ticks = list(&rows[0]["ticks"])?.len();
    let nominal = list(&expected[0]["ticks"])?.len();
    if ticks == 0 || !ticks.is_multiple_of(nominal) {
        return Err("wrong temporal sampling density".into());
    }
    if ticks != nominal {
        expected = plan(profile, before, after, ticks / nominal)?;
    }
    let anchor = point(&rows[0]["ball_m"])?;
    for (i, (r, e)) in rows.iter().zip(expected).enumerate() {
        let enabled = match r.get("ball_enabled") {
            None => true,
            Some(v) => v.as_bool().ok_or("invalid stage visibility")?,
        };
        if i == 0 && !enabled {
            return Err("missing ball at setup".into());
        }
        let pixel = r["uv"].get(view).ok_or("missing projected coordinate")?;
        let valid = if enabled {
            match projected(
                &profile["camera"],
                point(&r["ball_m"])?,
                anchor,
                i > 0 && pixel.is_null(),
            )? {
                None => pixel.is_null(),
                Some(uv) => {
                    P::from_array(serde_json::from_value(pixel.clone())?).abs_diff_eq(uv, 1e-5)
                }
            }
        } else {
            pixel.is_null()
        };
        let actual = list(&r["ticks"])?;
        let reference = list(&e["ticks"])?;
        if r["index"] != i
            || r["pts"] != e["pts"]
            || (number(&r["mid"])? - number(&e["mid"])?).abs() > 1e-8
            || actual.len() != reference.len()
            || actual.iter().zip(reference).any(
                |(a, b)| !matches!((a.as_f64(),b.as_f64()),(Some(x),Some(y)) if (x-y).abs()<=1e-8),
            )
            || !valid
        {
            return Err(format!("wrong camera or shutter at frame {i}").into());
        }
    }
    Ok(before)
}
fn note(view: &str, profile: &Value) -> &'static str {
    if profile["development_only"] == true {
        "Original movie timestamps and initial camera settings. The pose at impact is unverified."
    } else if view == "lead" {
        "Nominal Lead geometry with borrowed Trail exposure, response and timing. MOV is a preview."
    } else {
        "The app pose and clock are replayed around a synthetic strike. No phone pixels are embedded."
    }
}
pub fn movie(
    folder: &Path,
    profiles: &Value,
    view: &str,
    target: &Value,
    writer: &Path,
    out: &Path,
    seed: u32,
) -> Result<Value> {
    let source = folder.join("complete.json");
    let capture = read(&source)?;
    check::require_receipt(&capture["scene"])?;
    let rows = list(&capture["records"])?;
    let profile = &profiles[view];
    let before = validate_render(&capture, profile, view)?;
    let read_frame = |index: usize| -> Result<Frame> {
        let image = Frame::read(&folder.join(view).join(format!("{index:04}.png")))?;
        if image.size() != [1920, 1080] {
            return Err(format!("wrong exposure dimensions at frame {index}").into());
        }
        Ok(image)
    };
    let center = P::from_array(serde_json::from_value(rows[0]["uv"][view].clone())?);
    let response = response::fit_response(&read_frame(0)?, center, target)?;
    let stamps = rows
        .iter()
        .map(|r| r["pts"].as_i64().ok_or("invalid presentation time"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let setup = (center - 0.5) * 0.5;
    let crop = if view == "lead" {
        None
    } else {
        Some(crops::crop_box(view, setup)?)
    };
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(out)?;
    let clock = out.join("clock.json");
    write(&clock, &json!(stamps))?;
    let result = out.join(format!("{view}.mov"));
    let mut cmd = Command::new(writer.canonicalize()?);
    cmd.arg(view).arg(&clock).arg(&result);
    let gray = out.join("frames.gray");
    if view == "lead" {
        cmd.arg(&gray);
    }
    let mut child = cmd.stdin(Stdio::piped()).spawn()?;
    let mut pixels = Vec::new();
    let sent = (|| -> Result<()> {
        let mut stdin = child.stdin.take().ok_or("missing writer input")?;
        for (i, &stamp) in stamps.iter().enumerate() {
            let tick = (stamp as f64 * 240. / 60_000.).round_ties_even() as i32;
            let frame = response::apply_response(&read_frame(i)?, &response, seed, tick)?;
            if let Some(bounds) = crop {
                crops::append(&frame, bounds, view == "behind", &mut pixels);
            }
            stdin.write_all(frame.pixels.as_flattened())?;
        }
        Ok(())
    })();
    let status = child.wait()?;
    sent?;
    if !status.success() {
        return Err("native video writer failed".into());
    }
    let summary = audit_movie(&result, view, &stamps)?;
    if view == "lead" {
        if fs::metadata(&gray)?.len() != 960 * 540 * rows.len() as u64 {
            return Err("incomplete Lead luma output".into());
        }
    } else {
        let times = stamps
            .iter()
            .map(|&t| t as f64 / 60_000.)
            .collect::<Vec<_>>();
        let (recorded, times) = crops::decode(&result, view, setup, &times)?;
        for (name, data) in [("before_codec", pixels), ("recorded", recorded)] {
            crops::save(&out.join(format!("{name}.npz")), &data, &times)?;
        }
    }
    let mut report = summary.clone();
    report["view"] = json!(view);
    report["seed"] = json!(seed);
    report["derived_from_phone"] = json!(profile["observed"]
        .as_bool()
        .unwrap_or(profile["clock_source"] == "original_mov_pts"));
    report["scene"] = capture["scene"].clone();
    report["development_only"] = json!(profile["development_only"] == true);
    report["mount_changed"] = profile["mount_changed"].clone();
    report["pose_verified"] = json!(profile["pose_verified"] == true);
    report["response"] = response;
    report["readout_measured"] = json!(!profile["readout_s"].is_null());
    report["acquisition_note"] = json!(note(view, profile));
    report["impact_time_s"] = json!((stamps[before - 1] as f64 + stamps[before] as f64) / 120000.);
    report["setup_native"] = json!(center.to_array());
    report["source_manifest"] = json!(digest(&source)?);
    write(&out.join("report.json"), &report)?;
    Ok(summary)
}

pub fn run(args: &[String]) -> Result<()> {
    match args{
        [cmd,scenes,behind,trail,out,opt,a,b] if cmd=="plan"&&opt=="--last-rest"=>{
            let profiles=cameras(&read(Path::new(behind))?,&read(Path::new(trail))?,&read(&Path::new(scenes).join("venues.json"))?,a.parse()?,b.parse()?)?;
            write(Path::new(out),&profiles)
        }
        [cmd,folder,profiles,view,target,writer,out,opts @ ..] if cmd=="encode"=>{
            let seed=match opts{[]=>17012,[k,s] if k=="--seed"=>s.parse()?,_=>return Err("expected --seed N".into())};
            let summary=movie(Path::new(folder),&read(Path::new(profiles))?,view,&read(Path::new(target))?,Path::new(writer),Path::new(out),seed)?;
            println!("{}",serde_json::to_string_pretty(&summary)?);
            Ok(())
        }
        _=>Err("expected camera-movie plan SCENES BEHIND TRAIL NEW_PROFILE --last-rest I J | encode FOLDER PROFILES VIEW TARGET WRITER NEW_OUTPUT [--seed N]".into()),
    }
}

#[cfg(test)]
mod tests;
