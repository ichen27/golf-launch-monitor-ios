//! Calibrated offline comparison, with the historical crop and camera rules.
//! Read only capture and alignment fields. Never use outcomes to locate impact.
use super::{capture, station, Camera, Path, Result, Value};
use crate::launch::RADIUS;
use glam::{DMat3, DVec2 as P, DVec3 as V};
use serde_json::json;
use std::process::Command;

const N: usize = 16;
const BEFORE: usize = 6;
const WIDTH: usize = 464;
const HEIGHT: usize = 192;

fn club(label: &str) -> Result<String> {
    let mut key = label;
    if let Some(("PW" | "GW" | "LW" | "SW", loft)) = label.split_once(' ') {
        if let Some(n) = loft
            .strip_suffix('°')
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|n| (44..=64).step_by(2).any(|a| a == *n))
        {
            key = match n {
                46 => "PW",
                50 => "GW",
                56 => "SW",
                60 => "LW",
                _ => loft,
            };
        }
    }
    let key = capture::club_name(key)?;
    if !crate::portrait::clubs()
        .iter()
        .any(|(name, _)| name == &key)
    {
        return Err("club is absent from the legacy impact matrix".into());
    }
    Ok(key)
}

/// Require local 240 Hz sampling through all 16 frames, allowing unrelated
/// dropped frames earlier or later in the movie.
pub fn window(times: &[f64], impact: f64) -> Result<usize> {
    if times.len() < N
        || !impact.is_finite()
        || times[0] != 0.
        || times.iter().any(|t| !t.is_finite())
        || times.windows(2).any(|w| w[0] >= w[1])
    {
        return Err("missing or invalid capture clock".into());
    }
    let center = times
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (**a - impact).abs().total_cmp(&(**b - impact).abs()))
        .unwrap()
        .0;
    let Some(first) = center.checked_sub(BEFORE).filter(|&i| i <= times.len() - N) else {
        return Err("impact falls outside the usable movie window".into());
    };
    let burst = &times[first..first + N];
    if (times[center] - impact).abs() > 0.55 / 240.
        || burst
            .windows(2)
            .any(|w| ((w[1] - w[0]) * 240. - 1.).abs() > 0.05)
        || burst
            .iter()
            .enumerate()
            .any(|(i, t)| ((t - times[center]) * 240. - (i as f64 - BEFORE as f64)).abs() > 0.15)
    {
        return Err("gap or irregular 240 fps sampling near impact".into());
    }
    Ok(first)
}

fn verify_probe(raw: &Value, times: &[f64], portrait: bool) -> Result<()> {
    let stream = &raw["streams"][0];
    let turn = stream["side_data_list"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|s| s.get("rotation"))
        .map_or(Some(0), Value::as_i64)
        .ok_or("missing movie rotation")?;
    if stream["width"] != 1920
        || stream["height"] != 1080
        || turn.rem_euclid(360) != if portrait { 270 } else { 0 }
    {
        return Err("MOV dimensions or clockwise display transform disagree with the take".into());
    }
    let frames = raw["frames"]
        .as_array()
        .filter(|f| !f.is_empty() && f.len() == times.len())
        .ok_or("movie and capture timestamps do not match")?;
    let pts = |frame: &Value| {
        frame["best_effort_timestamp_time"]
            .as_str()
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|t| t.is_finite())
            .ok_or("missing movie timestamp")
    };
    let base = pts(&frames[0])?;
    for (frame, &time) in frames.iter().zip(times) {
        if !time.is_finite() || (pts(frame)? - base - time).abs() > 0.00002 {
            return Err("movie and capture timestamps do not match".into());
        }
    }
    Ok(())
}

pub fn verify_movie(path: &Path, times: &[f64], portrait: bool) -> Result<()> {
    let result = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-threads",
            "2",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height:stream_side_data=rotation:frame=best_effort_timestamp_time",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|e| format!("cannot probe movie: {e}"))?;
    if !result.status.success() {
        return Err("cannot read movie clock".into());
    }
    verify_probe(
        &serde_json::from_slice(&result.stdout).map_err(|e| e.to_string())?,
        times,
        portrait,
    )
}

fn number(d: &Value, key: &str) -> Result<f64> {
    d[key]
        .as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| format!("missing or invalid {key}"))
}

/// Recover the archived geometry from a separately measured calibration and
/// recorded gravity. A station label is insufficient to accept a camera.
pub fn inputs(d: &Value, cal: &Value) -> Result<Value> {
    let capture = &d["capture"];
    let portrait = d["mount"] == "portrait";
    let (mode, width, height) = if portrait {
        ("portrait", 540, 960)
    } else {
        ("horizontal", 960, 540)
    };
    let viewpoint = station(mode)?;
    let focal = number(cal, "focalPixels")? / 2.;
    let reported = number(d, "focalPixels")?;
    let exposure = number(capture, "exposure")?;
    if !matches!(d["mount"].as_str(), Some("portrait" | "landscape"))
        || cal["mount"] != d["mount"]
        || d.get("viewpoint").map_or(Some("rear"), Value::as_str) != Some(viewpoint)
        || cal["displaySize"] != json!([width * 2, height * 2])
        || capture["width"] != 1920
        || capture["height"] != 1080
        || number(capture, "fps")? != 240.
        || number(cal, "fps")? != 240.
        || capture["camera"].is_null()
        || cal["camera"] != capture["camera"]
        || capture["demo"] == true
        || !(0.00028..=0.0026).contains(&exposure)
        || !(655.0..=700.).contains(&focal)
        || (reported - 2. * focal).abs() > 0.005 * reported.abs().max(2. * focal)
    {
        return Err("expected the calibrated camera, mount and 1080p240 capture format".into());
    }
    let timing = &cal["timing"];
    let scan = number(timing, "scanSeconds")?;
    if timing["scanAxis"] != (if portrait { "-x" } else { "+y" })
        || !(0.0..=1. / 240.).contains(&scan)
        || !(0.0..=100.).contains(&number(timing, "splitDifferenceUs")?)
    {
        return Err("unverified or out-of-range sensor timing".into());
    }
    let alignment = &cal["alignment"];
    let eye = V::from_array(
        serde_json::from_value(alignment["eyeMeters"].clone())
            .map_err(|_| "invalid camera position")?,
    );
    let matrix: [[f64; 3]; 3] = serde_json::from_value(alignment["rotation"].clone())
        .map_err(|_| "invalid camera rotation")?;
    let m = DMat3::from_cols_array_2d(&matrix).transpose();
    let product = m * m.transpose();
    if !eye.is_finite()
        || !m.is_finite()
        || !product.is_finite()
        || m.determinant() < 0.
        || (0..3).any(|i| {
            (0..3).any(|j| {
                if i == j {
                    (product.col(i)[j] - 1.).abs() > 1.1e-5
                } else {
                    product.col(i)[j].abs() > 1e-6
                }
            })
        })
        || !(0.0..=3.).contains(&number(alignment, "fitRmsPx")?)
        || !(0.0..=4.).contains(&number(alignment, "checkRmsPx")?)
        || number(alignment, "checkLineDeg")?.abs() > 1.
    {
        return Err("missing or invalid camera alignment".into());
    }
    let heading = matrix[2][1].atan2(matrix[2][0]);
    let forward = P::from_angle(heading);
    let back = -eye.truncate().dot(forward);
    let across = forward.perp_dot(eye.truncate());
    let (distance, lateral, z, pitch, yaw) = if portrait {
        (2.5, -0.48, 0.90, -3_f64, 0.)
    } else {
        (1.86, 0., 0.89, -16., -18.)
    };
    let [x, y, b]: [f64; 3] =
        serde_json::from_value(d["upRaw"].clone()).map_err(|_| "missing camera gravity vector")?;
    let up = if portrait {
        V::new(y, -x, b)
    } else {
        V::new(x, y, b)
    };
    if (heading.to_degrees() - yaw).abs() > 3.
        || (back - distance).abs() > 0.15
        || (across - lateral).abs() > 0.08
        || (eye.z - z).abs() > 0.08
        || (m.z_axis.z - pitch.to_radians().sin()).abs() > 0.035
        || m.z_axis.x.abs() > 0.055
        || !up.is_finite()
        || up.distance(m.z_axis) > 0.06
    {
        return Err("camera outside the supported trail-arm or rear station".into());
    }
    let club = club(d["club"].as_str().ok_or("missing club")?)?;
    let tee = if club == "Driver" { 35. } else { 0. };
    if d.get("teeMM").is_some_and(|v| v.as_f64() != Some(tee)) {
        return Err("expected a 35 mm driver tee or 0 mm for other clubs".into());
    }
    let cam = Camera {
        eye,
        matrix: m,
        focal,
        width,
        height,
        readout: scan,
    };
    let [u, v, diameter] = cam.project(V::Z * (RADIUS + tee / 1000.));
    if diameter <= 0. || !diameter.is_finite() {
        return Err("ball projects behind the lens".into());
    }
    let address = P::new(u, v);
    if !d["alignment"].is_null() {
        let mark = &d["alignment"]["ballRaw"];
        let x = number(mark, "x")?;
        let y = number(mark, "y")?;
        let xy = if portrait {
            P::new(539. - y, x)
        } else {
            P::new(x, y)
        };
        if xy.distance(address) > 10. {
            return Err("resting ball mark has moved from the calibrated spot".into());
        }
    }
    let offset = cam.crop_at([u, v]).map(|v| v as usize);
    let address = [u - offset[0] as f64, v - offset[1] as f64];
    if !(12.0..(WIDTH - 12) as f64).contains(&address[0])
        || !(12.0..(HEIGHT - 12) as f64).contains(&address[1])
    {
        return Err("ball too close to frame boundary".into());
    }
    Ok(
        json!({"mode":mode,"station":viewpoint,"club":club,"eye":eye.to_array(),"matrix":matrix,"focal":focal,
        "offset":offset,"address":address,"scan":scan,"exposure":exposure}),
    )
}

// Match the earlier 2x2 area sampler before the fixed-point BGR to Y conversion.
// Inverse-map the small crop, avoiding a second full frame and double rotation.
fn crop(frame: &[u8], portrait: bool, [x0, y0]: [usize; 2], out: &mut Vec<u8>) -> Result<()> {
    if frame.len() != 1920 * 1080 * 3
        || x0 > if portrait { 540 - WIDTH } else { 960 - WIDTH }
        || y0 > if portrait { 960 - HEIGHT } else { 540 - HEIGHT }
    {
        return Err("invalid native sensor crop".into());
    }
    const STRIDE: usize = 1920 * 3;
    for y in y0..y0 + HEIGHT {
        for x in x0..x0 + WIDTH {
            let (u, v) = if portrait { (y, 539 - x) } else { (x, y) };
            let i = 2 * (v * STRIDE + u * 3);
            let [b, g, r] = [0, 1, 2].map(|k| {
                [i + k, i + k + 3, i + k + STRIDE, i + k + STRIDE + 3]
                    .map(|j| frame[j] as u32)
                    .into_iter()
                    .sum::<u32>()
                    .wrapping_add(2)
                    >> 2
            });
            out.push(((3735 * b + 19235 * g + 9798 * r + 16384) >> 15) as u8);
        }
    }
    Ok(())
}

pub fn read_take(
    folder: &Path,
    calibration: &Value,
    impact_seconds: f64,
) -> Result<(Value, Vec<u8>)> {
    let d = capture::read_metadata(folder)?;
    let meta = inputs(&d, calibration)?;
    let times: Vec<f64> = serde_json::from_value(d["clock"]["seconds"].clone())
        .map_err(|_| "invalid capture clock")?;
    let first = window(&times, impact_seconds)?;
    let portrait = meta["mode"] == "portrait";
    verify_movie(&folder.join("swing.mov"), &times, portrait)?;
    let offset =
        serde_json::from_value(meta["offset"].clone()).map_err(|_| "missing crop offset")?;
    let mut burst = Vec::with_capacity(N * WIDTH * HEIGHT);
    capture::sensor_frames(folder, &d, first, N, |frame| {
        crop(frame, portrait, offset, &mut burst)
    })?;
    Ok((meta, burst))
}

#[cfg(test)]
mod tests;
