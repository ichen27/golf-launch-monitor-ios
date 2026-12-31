//! Blind two-stage detections for historical whole-swing orientation studies.
//! Each clip has a fixed window. Labels are supplied only to the scorer.
use super::{half, Result, Trajectory};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
};
use tch::Device;
const FPS: usize = 240;
const IMPACT: usize = 2;
const RADIUS: usize = 12;
const CENTER: usize = FPS * IMPACT;
const END: usize = CENTER + RADIUS + 1;
const WINDOW: std::ops::Range<usize> = CENTER - RADIUS..END;

pub fn select(candidates: &[[f64; 4]]) -> Result<Vec<[f64; 4]>> {
    let mut accepted = Vec::new();
    for &[x, y, d, p] in candidates {
        if ![x, y, d, p].into_iter().all(f64::is_finite) {
            return Err("Non-finite detector output".into());
        }
        if p >= 0.18 && d > 0. {
            accepted.push([2. * x + 0.5, 2. * y + 0.5, 2. * d, p]);
        }
    }
    accepted.sort_by(|a, b| b[3].total_cmp(&a[3]));
    Ok(accepted)
}

pub struct Window {
    pub width: usize,
    pub height: usize,
    pub count: usize,
    /// Upright RGB at half the display size.
    pub detail: Vec<Vec<u8>>,
}
fn full_hd(width: usize, height: usize) -> bool {
    matches!((width, height), (1920, 1080) | (1080, 1920))
}
pub fn read_window(movie: &Path) -> Result<Window> {
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,avg_frame_rate,nb_frames:stream_side_data=rotation",
            "-of",
            "json",
        ])
        .arg(movie)
        .output()?;
    if !probe.status.success() {
        return Err("Expected a 240 fps swing video".into());
    }
    let data: Value = serde_json::from_slice(&probe.stdout)?;
    let stream = &data["streams"][0];
    let (n, d) = stream["avg_frame_rate"]
        .as_str()
        .and_then(|s| s.split_once('/'))
        .ok_or("unknown video rate")?;
    let rate = n.parse::<f64>()? / d.parse::<f64>()?;
    if !rate.is_finite() || (rate - FPS as f64).abs() > 0.01 {
        return Err("Expected a 240 fps swing video".into());
    }
    let count = stream["nb_frames"]
        .as_str()
        .ok_or("missing video frame count")?
        .parse::<usize>()?;
    let mut width = stream["width"].as_u64().ok_or("no width")? as usize;
    let mut height = stream["height"].as_u64().ok_or("no height")? as usize;
    let rotation = stream["side_data_list"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|r| r["rotation"].as_i64())
        .unwrap_or(0);
    if rotation.rem_euclid(180) == 90 {
        std::mem::swap(&mut width, &mut height)
    }
    if !full_hd(width, height) || rotation % 90 != 0 || count < END {
        return Err("Expected upright Full HD frames through impact".into());
    }
    // Decode from frame zero. Trim by presentation index, never by a truth timestamp.
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-threads", "2", "-i"])
        .arg(movie)
        .args([
            "-map",
            "0:v:0",
            "-vf",
            &format!("trim=start_frame={}:end_frame={END}", WINDOW.start),
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-c:v",
            "rawvideo",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "-",
        ])
        .stdout(Stdio::piped())
        .spawn()?;
    let detail = (|| -> Result<Vec<Vec<u8>>> {
        let mut pipe = child.stdout.take().ok_or("missing frame pipe")?;
        let mut buf = vec![0u8; 3 * width * height];
        WINDOW
            .map(|i| {
                pipe.read_exact(&mut buf)
                    .map_err(|_| format!("missing frame {i}"))?;
                half(&buf, width, height)
            })
            .collect()
    })();
    if detail.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let detail = detail?;
    if !status.success() {
        return Err("invalid video decode".into());
    }
    Ok(Window {
        width,
        height,
        count,
        detail,
    })
}

pub fn infer(movie: &Path, weights: &Path) -> Result<Value> {
    let clip = read_window(movie)?;
    let dense = weights.join("dense-15.pt");
    let precision = weights.join("precision.pt");
    let model = Trajectory::load(&dense, Some(&precision), Device::Cpu)?;
    let tracks = model.detect_sized(&clip.detail, clip.width / 2, clip.height / 2)?;
    let detections = tracks
        .iter()
        .map(|row| {
            select(
                &row.iter()
                    .map(|&[x, y, d, p, ..]| [x, y, d, p])
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let hash = |p| -> Result<String> { Ok(format!("{:x}", Sha256::digest(fs::read(p)?))) };
    Ok(
        json!({"width":clip.width,"height":clip.height,"count":clip.count,"weights":{"dense-15.pt":hash(dense)?,"precision.pt":hash(precision)?},"detections":detections}),
    )
}

fn summarize(rows: &[Value]) -> Value {
    let count = |k: &str| rows.iter().filter(|r| r[k] == true).count();
    let dist = rows
        .iter()
        .filter_map(|r| r["center_error_px"].as_f64())
        .collect::<Vec<_>>();
    let mut diameters = rows
        .iter()
        .filter(|r| r["visible"] == true)
        .filter_map(|r| r["diameter_px"].as_f64())
        .collect::<Vec<_>>();
    diameters.sort_by(f64::total_cmp);
    let n = diameters.len();
    let median = (n > 0).then(|| (diameters[(n - 1) / 2] + diameters[n / 2]) / 2.);
    let mean = (!dist.is_empty()).then(|| dist.iter().sum::<f64>() / dist.len() as f64);
    json!({"total":rows.len(),"in_frame":count("in_frame"),"visible":n,
        "candidate_hits":count("candidate_hit"),"selected_hits":count("selected_hit"),
        "within_2px":dist.iter().filter(|&&e|e<=2.).count(),
        "no_reads":rows.iter().filter(|r|r["selected"].is_null()).count(),
        "visible_no_reads":n-dist.len(),"selected_mae_px":mean,"median_ball_px":median})
}

pub fn score(prediction: &Value, truth: &Value) -> Result<Value> {
    let w = prediction["width"].as_u64().ok_or("missing width")? as usize;
    let h = prediction["height"].as_u64().ok_or("missing height")? as usize;
    let frames = truth["frames"].as_array().ok_or("missing truth frames")?;
    let detections = prediction["detections"]
        .as_array()
        .ok_or("missing detections")?;
    if !full_hd(w, h)
        || truth["width"] != w
        || truth["height"] != h
        || truth["fps"].as_f64() != Some(FPS as f64)
        || truth["impact"].as_f64() != Some(IMPACT as f64)
        || prediction["count"] != frames.len()
        || frames.len() < END
        || detections.len() != WINDOW.len()
    {
        return Err("Video and truth must share dimensions, timebase and frame count".into());
    }
    let mut rows = vec![];
    for (i, raw) in WINDOW.zip(detections) {
        let [x, y, d]: [f64; 3] = serde_json::from_value(frames[i]["ball"].clone())?;
        let fraction = frames[i]["visible"].as_f64().ok_or("invalid visibility")?;
        if !(0.0..=1.).contains(&fraction) || (fraction > 0. && d <= 0.) {
            return Err(format!("Invalid ball label at frame {i}").into());
        }
        let inside = (0.0..w as f64).contains(&x) && (0.0..h as f64).contains(&y) && d > 0.;
        let visible = inside && fraction >= 0.5;
        let candidates: Vec<[f64; 4]> = serde_json::from_value(raw.clone())?;
        let error = |p: &[f64; 4]| (p[0] - x).hypot(p[1] - y);
        let chosen = candidates.first();
        let dist = chosen.filter(|_| visible).map(error);
        rows.push(json!({"frame":i,"in_frame":inside,"visible":visible,"diameter_px":d,"candidates":candidates.len(),"selected":chosen,"center_error_px":dist,
            "candidate_hit":visible&&candidates.iter().any(|p|error(p)<=d/2.),
            "selected_hit":dist.is_some_and(|e|e<=d/2.)}));
    }
    Ok(
        json!({"width":w,"height":h,"fps":FPS,"impact_seconds":IMPACT,"weights":prediction.get("weights").ok_or("missing weight receipt")?,
        "all":summarize(&rows),"pre":summarize(&rows[..RADIUS]),"impact":summarize(&rows[RADIUS..=RADIUS]),"post":summarize(&rows[RADIUS+1..]),"frames":rows}),
    )
}
#[cfg(test)]
mod tests;
