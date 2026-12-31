//! Inspect a verified private seven-iron strike. All coordinates in this
//! historical report are in 960×540 setup pixels, with a centered principal
//! point. Real lens coefficients and sensor readout remain unknown.
use super::{phone::Profile, reference::median, value, Path, Value, M, V};
use crate::spin_evidence::dual::engine::sensor;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
use glam::DVec2 as P;
use serde_json::json;
use std::{
    fs,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
#[cfg(test)]
mod tests;
const MID: P = P::new(479.5, 269.5);
pub fn prescription(shot: &Value) -> Result<Value> {
    let (cap, cal) = (&shot["capture"], &shot["calibration"]);
    if cap["demo"] == true
        || cap["camera"] != "Back Camera"
        || cap["width"] != 1920
        || cap["height"] != 1080
        || value(&cap["fps"])? != 240.
    {
        return Err("expected a rear 1080p240 landscape recording".into());
    }
    if value(&cal["k1"])? != 0. || value(&cal["readout"])? != 0. {
        return Err("expected uncorrected setup".into());
    }
    let model = sensor(cal)?;
    let focal = value(&cal["focal"])?;
    let phone = Profile {
        width: 960,
        height: 540,
        focal_px: focal,
        fps: 240.,
        exposure_s: value(&cap["exposure"])?,
        iso: Some(value(&cap["iso"])?),
        observation_count: 1,
        readout_s: 0.,
        k1: 0.,
        blur_sigma_px: 0.,
        rgb_gain: [1.; 3],
        ..Profile::default()
    };
    Ok(
        json!({"camera":{"eye":model.eye.to_array(),"matrix":model.matrix.transpose().to_cols_array_2d(),"width":960,"height":540,"focal":focal},"phone":phone,
        "horizontal_fov_deg":2.*(480./focal).atan().to_degrees(),"principal_point_assumed_px":MID.to_array(),"measured_distortion":null,"measured_readout_s":null}),
    )
}
fn basis(camera: &Value) -> Result<(V, M)> {
    let eye = V::from_array(serde_json::from_value(camera["eye"].clone())?);
    let rows = serde_json::from_value(camera["matrix"].clone())?;
    Ok((eye, M::from_cols_array_2d(&rows)))
}
pub fn floor_points(camera: &Value, xy: &Value) -> Result<Value> {
    let points = xy.as_array().ok_or("expected floor pixels")?;
    if points.len() == 2 && points[0].is_number() {
        let (eye, rotation) = basis(camera)?;
        let d = P::new(value(&points[0])?, value(&points[1])?) - MID;
        let world = rotation * V::new(d.x, -d.y, value(&camera["focal"])?);
        if world.z >= 0. {
            return Err("floor ray must point down".into());
        }
        return Ok(json!((eye - world * (eye.z / world.z)).to_array()));
    }
    if points.is_empty() {
        return Err("no floor pixels".into());
    }
    Ok(Value::Array(
        points
            .iter()
            .map(|p| floor_points(camera, p))
            .collect::<Result<_>>()?,
    ))
}

pub fn timeline(analysis: &Value, pts: &[f64]) -> Result<Value> {
    let times: Vec<f64> = serde_json::from_value(analysis["times"].clone())?;
    if pts.len() < 16
        || pts.len() != times.len()
        || pts
            .iter()
            .zip(times)
            .any(|(x, y)| !x.is_finite() || (x - y).abs() > 1. / 60000.)
        || pts.windows(2).any(|t| t[0] >= t[1])
    {
        return Err("frame timestamps disagree with analysis".into());
    }
    let impact = value(&analysis["launch"]["impactSeconds"])?;
    let index = pts
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - impact).abs().total_cmp(&(b.1 - impact).abs()))
        .unwrap()
        .0;
    if index < 6 || index + 9 >= pts.len() {
        return Err("incomplete impact window".into());
    }
    let intervals = pts.windows(2).map(|s| s[1] - s[0]);
    let offsets: Vec<_> = pts[index - 6..=index + 9]
        .iter()
        .map(|t| t - impact)
        .collect();
    Ok(
        json!({"frame_count":pts.len(),"app_impact_s":impact,"anchor_frame":index,"anchor_pts_s":pts[index],
        "first_frame":index-6,"last_frame":index+9,"times_from_impact_s":offsets,
        "median_interval_s":median(intervals.clone()),"max_interval_s":intervals.fold(0.,f64::max)}),
    )
}

pub fn orange_check(rgb: &[u8], width: usize, height: usize, center: P) -> Result<Value> {
    let frame_size = width
        .checked_mul(height)
        .and_then(|a| a.checked_mul(3))
        .ok_or("invalid dimensions")?;
    let [x, y] = center.to_array().map(|v| v.round_ties_even() as usize);
    if !center.is_finite()
        || x < 16
        || y < 16
        || x >= width.saturating_sub(16)
        || y >= height.saturating_sub(16)
        || rgb.is_empty()
        || !rgb.len().is_multiple_of(frame_size)
    {
        return Err("expected complete RGB frames and an interior ball".into());
    }
    let mut checks = vec![];
    for threshold in [30, 50, 70] {
        let mut observations = vec![];
        for pixels in rgb.chunks_exact(frame_size) {
            let mut sum = P::ZERO;
            let mut n = 0;
            for j in y - 16..=y + 16 {
                for i in x - 16..=x + 16 {
                    let k = 3 * (j * width + i);
                    if pixels[k] as i32 - pixels[k + 1].max(pixels[k + 2]) as i32 > threshold {
                        n += 1;
                        sum += P::new(i as f64, j as f64);
                    }
                }
            }
            if (60..=320).contains(&n) {
                let mean = sum / (n as f64);
                observations.push([
                    mean.x,
                    mean.y,
                    2. * (n as f64 / std::f64::consts::PI).sqrt(),
                ]);
            }
        }
        if !observations.is_empty() {
            let [u, v, d] = std::array::from_fn(|i| median(observations.iter().map(|r| r[i])));
            checks.push(json!({"chroma_threshold":threshold,"frames":observations.len(),"center_px":[u,v],"area_diameter_px":d,"offset_px":center.distance(P::new(u,v))}));
        }
    }
    Ok(Value::Array(checks))
}

pub fn edge_check(gray: &[f64], width: usize, segment: [[f64; 2]; 2], focal: f64) -> Result<Value> {
    let [start, end] = segment.map(P::from_array);
    let length = start.distance(end);
    if width < 2
        || gray.len() < 2 * width
        || !gray.len().is_multiple_of(width)
        || !focal.is_finite()
        || focal <= 0.
        || !length.is_finite()
        || length < 80.
        || length > width as f64 + (gray.len() / width) as f64
    {
        return Err("expected a straight segment spanning at least 80 pixels".into());
    }
    let n = (end - start).perp() / length;
    let steps = length as usize;
    let mut samples = vec![];
    for i in 0..=steps {
        let t = 2. * i as f64 / steps as f64 - 1.;
        let p = start + (end - start) * ((t + 1.) * 0.5);
        let mut line = [0.; 33];
        for (k, level) in line.iter_mut().enumerate() {
            let q = p + n * (k as f64 * 0.25 - 4.);
            if q.min_element() < 0.
                || q.x >= (width - 1) as f64
                || q.y >= (gray.len() / width - 1) as f64
            {
                return Err("edge crosses image boundary".into());
            }
            let j = q.y as usize * width + q.x as usize;
            let a = q.x.fract();
            let b = q.y.fract();
            let lerp = |id: usize| gray[id] * (1. - a) + gray[id + 1] * a;
            *level = lerp(j) * (1. - b) + lerp(j + width) * b;
        }
        samples.push((t, p, line, line[32] - line[0]));
    }
    let polarity = median(samples.iter().map(|r| r.3)).signum();
    let mut accepted = vec![];
    let mut normal = M::ZERO;
    let mut shift_rhs = V::ZERO;
    let mut sensitivity_rhs = V::ZERO;
    for (t, p, line, change) in samples {
        let (mut sw, mut sx) = (0., 0.);
        for (i, pair) in line.windows(2).enumerate() {
            let w = (polarity * (pair[1] - pair[0])).max(0.);
            sw += w;
            sx += w * (i as f64 * 0.25 - 3.875);
        }
        if change * polarity <= 45. || sw >= 1.3 * change.abs() {
            continue;
        }
        let basis = V::new(t * t, t, 1.);
        let delta = p - MID;
        let sensitivity = delta.dot(n) * (delta / focal).length_squared();
        let shift = sx / sw;
        normal += M::from_cols(basis * basis.x, basis * basis.y, basis);
        shift_rhs += basis * shift;
        sensitivity_rhs += basis * sensitivity;
        accepted.push((basis, shift));
    }
    if accepted.len() * 2 < steps + 1 {
        return Ok(Value::Null);
    }
    let inverse = normal.inverse();
    let model = inverse * shift_rhs;
    let rms = (accepted
        .iter()
        .map(|(b, y)| (b.dot(model) - y).powi(2))
        .sum::<f64>()
        / accepted.len() as f64)
        .sqrt();
    Ok(
        json!({"length_px":length,"accepted":accepted.len(),"bow_px":-model.x,"residual_rms_px":rms,"bow_per_unit_k1_px":-(inverse*sensitivity_rhs).x}),
    )
}
fn output(cmd: &mut Command) -> Result<Vec<u8>> {
    let mut data = tempfile::tempfile()?;
    let mut child = cmd.stdin(Stdio::null()).stdout(data.try_clone()?).spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err("movie analysis failed".into());
            }
            break;
        }
        if start.elapsed() > Duration::from_secs(45) {
            let _ = child.kill();
            child.wait()?;
            return Err("movie analysis exceeded 45 seconds".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    use std::io::{Read, Seek};
    data.rewind()?;
    let mut bytes = vec![];
    data.read_to_end(&mut bytes)?;
    Ok(bytes)
}
fn load(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
pub fn inspect(folder: &Path, landmarks: &Value) -> Result<Value> {
    let case = load(&folder.join("case.json"))?;
    if !matches!(case["split"].as_str(), Some("dev" | "private development")) {
        return Err("development-only input required".into());
    }
    if case["verified_club"] != "7i" || case["classification"] != "strike" {
        return Err("expected a verified 7i strike".into());
    }
    let shot = load(&folder.join("shot.json"))?;
    let mut result = prescription(&shot)?;
    let movie = folder.join("swing.mov").canonicalize()?;
    let probe: Value = serde_json::from_slice(&output(
        Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height,time_base:frame=pts",
                "-of",
                "json",
            ])
            .arg(&movie),
    )?)?;
    let [stream] = probe["streams"].as_array().ok_or("no streams")?.as_slice() else {
        return Err("expected one video stream".into());
    };
    if stream["width"] != 1920 || stream["height"] != 1080 {
        return Err("unexpected sensor dimensions".into());
    }
    let (num, den) = stream["time_base"]
        .as_str()
        .and_then(|s| s.split_once('/'))
        .ok_or("missing movie time base")?;
    let (num, den) = (num.parse::<f64>()?, den.parse::<f64>()?);
    let pts = probe["frames"]
        .as_array()
        .ok_or("missing movie timestamps")?
        .iter()
        .map(|f| Ok(value(&f["pts"])? * num / den))
        .collect::<Result<Vec<_>>>()?;
    result["timing"] = timeline(&shot["analysis"], &pts)?;
    let first = result["timing"]["anchor_frame"].as_u64().unwrap() - 4;
    let rgb = output(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-threads",
                "1",
                "-filter_threads",
                "1",
                "-i",
            ])
            .arg(movie)
            .args([
                "-map",
                "0:v:0",
                "-vf",
                &format!(
                    "select='between(n,{first},{})',scale=960:540:flags=area",
                    first + 3
                ),
                "-frames:v",
                "4",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "pipe:1",
            ]),
    )?;
    if rgb.len() != 4 * 960 * 540 * 3 {
        return Err("missing pre-impact images".into());
    }
    let cal = &shot["calibration"];
    let center = P::new(value(&cal["ball"]["x"])?, value(&cal["ball"]["y"])?);
    result["setup_ball_px"] = json!(center.to_array());
    let focal = value(&cal["focal"])?;
    if cal["foam"].is_object() {
        let d = value(&cal["foam"]["diameterMM"])? / 1000.;
        let (eye, basis) = basis(&result["camera"])?;
        let depth = (basis.transpose() * (V::Z * (value(&cal["tee"])? + d / 2.) - eye)).z;
        if d <= 0. || depth <= 0. {
            return Err("invalid foam-ball depth".into());
        }
        result["setup_predicted_diameter_px"] = json!(focal * d / depth);
    }
    result["orange_ball_checks"] = orange_check(&rgb, 960, 540, center)?;
    result["manual_landmarks_px"] = landmarks.clone();
    result["floor_m"] = json!({});
    result["edge_checks"] = json!({});
    if let Some(points) = landmarks["floor"].as_object() {
        for (name, xy) in points {
            result["floor_m"][name] = floor_points(&result["camera"], xy)?;
        }
    }
    let mut gray = vec![0.; 960 * 540];
    for data in rgb.chunks(960 * 540 * 3) {
        for (p, [r, g, b]) in gray.iter_mut().zip(data.as_chunks::<3>().0) {
            *p += (0.2126 * f64::from(*r) + 0.7152 * f64::from(*g) + 0.0722 * f64::from(*b)) * 0.25;
        }
    }
    if let Some(edges) = landmarks["edges"].as_object() {
        for (name, segment) in edges {
            result["edge_checks"][name] =
                edge_check(&gray, 960, serde_json::from_value(segment.clone())?, focal)?;
        }
    }
    Ok(result)
}
pub fn run(args: &[String]) -> Result<()> {
    let (folder, landmarks) = match args {
        [path] => (path, json!({})),
        [path, flag, file] if flag == "--landmarks" => (path, load(Path::new(file))?),
        _ => return Err("expected omni-device PRIVATE_DEV_FOLDER [--landmarks FILE]".into()),
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&inspect(Path::new(folder), &landmarks)?)?
    );
    Ok(())
}
