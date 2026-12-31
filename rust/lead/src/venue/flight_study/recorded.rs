//! Archived native camera profile from packet headers and the saved setup.
//! Never interpret packet cadence as sensor readout timing.
use super::{
    json, list, number, point, read, string, write, BTreeMap, Command, Path, Result, Value, P,
    RADIUS, V, VIEWS,
};
use glam::DMat3;

const FORMAT: [&str; 13] = [
    "codec_name",
    "codec_tag_string",
    "pix_fmt",
    "profile",
    "level",
    "has_b_frames",
    "field_order",
    "width",
    "height",
    "color_space",
    "color_range",
    "color_primaries",
    "color_transfer",
];

pub(super) fn pixel(p: &Value) -> Result<P> {
    let xy = P::new(number(&p["x"])?, number(&p["y"])?);
    if xy.min_element() < 0. || xy.x >= 960. || xy.y >= 540. {
        return Err("invalid setup point".into());
    }
    Ok(xy)
}

pub(super) fn pose(view: &str, record: &Value, continuous: Option<P>) -> Result<Value> {
    let setup = &record["calibration"];
    if !record["foam"].is_null() {
        return Err("expected regulation camera geometry".into());
    }
    let (up, focal, height, tee, configured, ball, line) = if let Some(center) = continuous {
        (
            point(&record["upRaw"])?,
            number(&record["focalPixels"])?,
            number(&record["lensCM"])? / 100.,
            0.,
            &record["configuredReadoutSeconds"],
            center,
            &record["continuous"]["zone"]["targetLine"],
        )
    } else if view == "behind" {
        if record["mount"] != "portrait" || record["mountChanged"] == true {
            return Err("need a fixed portrait mount".into());
        }
        let automatic = &record["automatic"];
        (
            point(&record["upRaw"])?,
            number(&record["focalPixels"])?,
            number(&record["lensCM"])? / 100.,
            number(&record["teeMM"])? / 1000.,
            &record["configuredReadoutSeconds"],
            pixel(&automatic["ballRaw"])?,
            &automatic["zone"]["targetLine"],
        )
    } else if view == "trail" {
        if setup.get("k1").map(number).transpose()?.unwrap_or(0.) != 0. || !setup["foam"].is_null()
        {
            return Err("expected regulation pinhole capture".into());
        }
        (
            point(&setup["up"])?,
            number(&setup["focal"])? * 2.,
            number(&setup["height"])?,
            number(&setup["tee"])?,
            &setup["readout"],
            pixel(&setup["ball"])?,
            &Value::Null,
        )
    } else {
        return Err("expected Behind or Trail".into());
    };
    if focal <= 0.
        || !(0.0..=0.102).contains(&tee)
        || height <= tee + RADIUS
        || height > if view == "lead" { 2.5 } else { 2. }
    {
        return Err("invalid regulation camera geometry".into());
    }
    if up.length() <= 0.99 || up.length() >= 1.01 {
        return Err("invalid gravity vector".into());
    }
    let up = up.normalize();
    let floor = |q: P, h: f64| -> Result<V> {
        let ray = V::new((q.x - 479.5) * 2. / focal, (269.5 - q.y) * 2. / focal, 1.);
        let dot = ray.dot(up);
        if dot >= -0.005 {
            return Err("marker at or above horizon".into());
        }
        Ok(ray * ((h - height) / dot) - up * h)
    };
    let origin = floor(ball, tee + RADIUS)?;
    let (direction, heading) = if continuous.is_none() && view == "trail" {
        let first = if setup["matStart"].is_null() {
            origin
        } else {
            floor(pixel(&setup["matStart"])?, 0.)?
        };
        let d = floor(pixel(&setup["target"])?, 0.)? - first;
        if setup["screenEdge"] == true {
            (d.cross(up), "saved_screen_edge")
        } else {
            (d, "saved_target")
        }
    } else if !line.is_null() {
        (
            floor(pixel(&line["farRaw"])?, 0.)? - floor(pixel(&line["nearRaw"])?, 0.)?,
            "marked_floor_line",
        )
    } else if view == "behind" {
        (V::Z - up.z * up, "assumed_optical_heading")
    } else {
        return Err("a continuous side view needs ordered floor marks".into());
    };
    if direction.length() < 1e-6 || (view != "lead" && direction.dot(origin) <= 0.) {
        return Err("invalid target heading".into());
    }
    let forward = direction.normalize();
    let right = up.cross(forward);
    let m = DMat3::from_cols(forward, right, up);
    let eye = -(m.transpose() * origin);
    Ok(
        json!({"camera":{"width":1920,"height":1080,"focal":focal,"eye":eye.to_array(),"matrix":m.transpose().to_cols_array_2d()},
        "heading_source":heading,"yaw_deg":right.z.atan2(forward.z).to_degrees(),"pitch_deg":up.z.clamp(-1.,1.).asin().to_degrees(),
        "roll_deg":up.x.atan2(up.y).to_degrees(),"focal_px":focal,"horizontal_fov_deg":(2.*(960./focal).atan()).to_degrees(),
        "tee_m":tee,"setup_px":(2.*ball+0.5).to_array(),"configured_readout_s":configured,"readout_s":null}),
    )
}

pub fn probe(movie: &Path, seconds: Option<f64>) -> Result<Value> {
    let mut command = Command::new("ffprobe");
    command.args(["-v", "error"]);
    let fields = if let Some(t) = seconds {
        command.args(["-read_intervals", &format!("{}%+3", (t - 1.).max(0.))]);
        "stream=codec_type,codec_name,width,height,has_b_frames,time_base:stream_side_data=rotation:packet=pts".to_owned()
    } else {
        format!("stream={},codec_type,time_base,bit_rate,nb_frames:stream_side_data=rotation:packet=pts,flags",FORMAT.join(","))
    };
    let result = command
        .args(["-show_entries", &fields, "-of", "json"])
        .arg(movie.canonicalize()?)
        .output()?;
    if !result.status.success() {
        return Err("failed to inspect movie headers".into());
    }
    Ok(serde_json::from_slice(&result.stdout)?)
}

pub(super) fn stream<'a>(view: &str, c: &Value, data: &'a Value) -> Result<(&'a Value, i64)> {
    let [s] = list(&data["streams"])? else {
        return Err("expected exactly one silent video stream".into());
    };
    let rotation = s["side_data_list"]
        .as_array()
        .and_then(|a| a.iter().find_map(|r| r.get("rotation")))
        .map(integer)
        .transpose()?
        .unwrap_or(0);
    if !VIEWS.contains(&view)
        || s["codec_type"] != "video"
        || s["codec_name"] != "h264"
        || s["has_b_frames"] != 0
        || s["width"] != 1920
        || s["height"] != 1080
        || s["width"] != c["width"]
        || s["height"] != c["height"]
        || c["demo"] == true
        || rotation != if view == "behind" { -90 } else { 0 }
        || number(&c["iso"])? <= 0.
    {
        return Err("movie or setup does not match Dimple capture".into());
    }
    Ok((s, rotation))
}

fn integer(v: &Value) -> Result<i64> {
    match v.as_i64() {
        Some(n) => Ok(n),
        None => Ok(string(v)?.parse()?),
    }
}

pub(super) fn timestamps(data: &Value) -> Result<Vec<i64>> {
    let pts = list(&data["packets"])?
        .iter()
        .map(|p| integer(&p["pts"]))
        .collect::<Result<Vec<_>>>()?;
    if pts.len() < 2
        || pts.windows(2).any(|v| v[1] <= v[0])
        || pts.last().unwrap().checked_sub(pts[0]).is_none()
    {
        return Err("incomplete or unordered timestamps".into());
    }
    Ok(pts)
}

pub fn video_clock(
    view: &str,
    record: &Value,
    data: &Value,
    expected: Option<&[f64]>,
) -> Result<Value> {
    let c = &record["capture"];
    let (s, rotation) = stream(view, c, data)?;
    let fps = number(&c["fps"])?;
    let exposure = number(&c["exposure"])?;
    if !matches!(fps, 120. | 240.) || exposure <= 0. || exposure > 1. / fps {
        return Err("invalid recording cadence or exposure".into());
    }
    let (a, b) = string(&s["time_base"])?
        .split_once('/')
        .ok_or("invalid movie time base")?;
    let (a, b) = (a.parse::<i64>()?, b.parse::<i64>()?);
    if a <= 0 || b <= 0 || b % a != 0 {
        return Err("expected ticks per second".into());
    }
    let scale = b / a;
    let pts = timestamps(data)?;
    if integer(&s["nb_frames"])? != pts.len() as i64 {
        return Err("incomplete movie timestamps".into());
    }
    let gaps = pts
        .windows(2)
        .enumerate()
        .filter_map(|(i, p)| ((p[1] - p[0]) as f64 > scale as f64 * 1.5 / fps).then_some(i))
        .collect::<Vec<_>>();
    let reference = &record["clock"]["seconds"];
    let saved = if reference.is_null() {
        None
    } else {
        Some(serde_json::from_value::<Vec<f64>>(reference.clone())?)
    };
    for clock in [saved.as_deref(), expected].into_iter().flatten() {
        if clock.len() != pts.len()
            || pts.iter().zip(clock).any(|(&p, &t)| {
                !t.is_finite() || (t - clock[0] - (p - pts[0]) as f64 / scale as f64).abs() > 1.1e-6
            })
        {
            return Err("timestamp mismatch between recording and clip clock".into());
        }
    }
    let mut keys = Vec::new();
    for (i, p) in list(&data["packets"])?.iter().enumerate() {
        if string(&p["flags"])?.contains('K') {
            keys.push(i);
        }
    }
    let rate = integer(&s["bit_rate"])?;
    if keys.first() != Some(&0) || rate <= 0 {
        return Err("missing initial keyframe or bitrate".into());
    }
    let mut result = json!({"view":view,"rotation_deg":rotation,"fps":c["fps"],"timescale":scale,
        "pts":pts,"keyframes":keys,"gap_after":gaps,"measured_fps":(pts.len()-1) as f64*scale as f64/(pts[pts.len()-1]-pts[0]) as f64,
        "verified_clock":saved.is_some()||expected.is_some(),"app_target_bit_rate":fps as i64*300000,
        "bit_rate":rate,"exposure_s":exposure,"iso":c["iso"]});
    for k in FORMAT {
        result[k] = s[k].clone();
    }
    Ok(result)
}

pub fn measure(
    view: &str,
    record: &Value,
    data: &Value,
    expected: Option<&[f64]>,
) -> Result<Value> {
    let mut timing = video_clock(view, record, data, expected)?;
    let pose = pose(view, record, None)?;
    let configured = &pose["configured_readout_s"];
    if !configured.is_null() && number(configured)?.abs() > 1. / number(&timing["fps"])? {
        return Err("invalid configured sensor readout".into());
    }
    timing
        .as_object_mut()
        .unwrap()
        .extend(pose.as_object().unwrap().clone());
    Ok(timing)
}

pub(super) fn median(values: &mut [f64]) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    (values[(values.len() - 1) / 2] + values[values.len() / 2]) * 0.5
}

pub fn summarize(clips: &[Value]) -> Result<Value> {
    let first = clips.first().ok_or("need at least one recorded clip")?;
    let mut result = json!({});
    for k in FORMAT.into_iter().chain([
        "view",
        "fps",
        "timescale",
        "rotation_deg",
        "app_target_bit_rate",
    ]) {
        if clips.iter().any(|c| c[k] != first[k]) {
            return Err("split by camera and format before pooling".into());
        }
        result[k] = first[k].clone();
    }
    let mut frames = 0;
    let mut gaps = 0;
    let mut verified = 0;
    let mut with_gaps = 0;
    let mut readings = BTreeMap::new();
    let mut scans = Vec::<(Value, usize)>::new();
    for clip in clips {
        frames += list(&clip["pts"])?.len();
        let gap_count = list(&clip["gap_after"])?.len();
        gaps += gap_count;
        with_gaps += usize::from(gap_count > 0);
        verified += usize::from(clip["verified_clock"] == true);
        for (dst, key) in [("interval_ticks", "pts"), ("gop_frames", "keyframes")] {
            let obj = result
                .as_object_mut()
                .unwrap()
                .entry(dst)
                .or_insert(json!({}));
            for pair in list(&clip[key])?.windows(2) {
                let d = integer(&pair[1])?
                    .checked_sub(integer(&pair[0])?)
                    .ok_or("invalid clock")?
                    .to_string();
                obj[&d] = json!(obj[&d].as_u64().unwrap_or(0) + 1);
            }
        }
        let pair = (
            number(&clip["exposure_s"])?.to_bits(),
            number(&clip["iso"])?.to_bits(),
        );
        *readings.entry(pair).or_insert(0usize) += 1;
        let r = &clip["configured_readout_s"];
        if let Some((_, count)) = scans.iter_mut().find(|(v, _)| v == r) {
            *count += 1;
        } else {
            scans.push((r.clone(), 1));
        }
    }
    result["frames"] = json!(frames);
    result["gaps"] = json!(gaps);
    result["clips"] = json!(clips.len());
    result["clock_checks"] = json!(verified);
    result["clips_with_gaps"] = json!(with_gaps);
    result["configured_readouts"] = Value::Array(
        scans
            .into_iter()
            .map(|(s, n)| json!({"seconds":s,"clips":n}))
            .collect(),
    );
    result["exposure_iso_counts"]=Value::Array(readings.into_iter().map(|((t,i),n)|json!({"exposure_s":f64::from_bits(t),"iso":f64::from_bits(i),"clips":n})).collect());
    result["readout_s"] = Value::Null;
    for k in [
        "exposure_s",
        "iso",
        "bit_rate",
        "horizontal_fov_deg",
        "focal_px",
        "measured_fps",
    ] {
        let mut values = clips
            .iter()
            .map(|c| number(&c[k]))
            .collect::<Result<Vec<_>>>()?;
        result[k] = json!(median(&mut values));
        result["ranges"][k] = json!([values[0], values[values.len() - 1]]);
    }
    Ok(result)
}

pub fn run(args: &[String]) -> Result<()> {
    let [view, movie, sidecar, out] = args else {
        return Err(
            "expected recorded-camera behind|trail MOV SIDECAR.json NEW_PROFILE.json".into(),
        );
    };
    if !matches!(view.as_str(), "behind" | "trail") {
        return Err("expected Behind or Trail".into());
    }
    let record = read(Path::new(sidecar))?;
    let data = probe(Path::new(movie), None)?;
    write(Path::new(out), &measure(view, &record, &data, None)?)
}
