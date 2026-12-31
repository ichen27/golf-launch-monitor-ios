//! Alignment and appearance checks for the single reviewed development
//! recording. All model inputs and reference metrics stay local.
use super::*;
use crate::venue::{
    media::{poster, Fonts, Frame, BG, GREY, MINT, WHITE},
    omni_stage::{device, lens, reference::median},
};
use std::collections::BTreeMap;
mod media;
const SETUP: P = P::new(536., 418.);
const FIELDS:&str="condition,setup_count,setup_x_px,setup_y_px,diameter_px,setup_aspect,impact_area_ratio,flight_count,flight_aspect,rise_at_16ms_px,edge_count,edge_width_px,flat_tile_count,temporal_variation,luma_p50";
fn time(i: usize) -> f64 {
    (i as f64 - 12.) / 240.
}
pub fn match_times(times: &[f64], impact: f64) -> Result<([usize; 25], [f64; 25])> {
    if !impact.is_finite()
        || times.len() < 25
        || times.iter().any(|t| !t.is_finite())
        || times.windows(2).any(|v| v[1] <= v[0])
    {
        return Err("invalid phone clock".into());
    }
    let ids: [usize; 25] = std::array::from_fn(|i| {
        (0..times.len())
            .min_by(|&a, &b| {
                (times[a] - impact - time(i))
                    .abs()
                    .total_cmp(&(times[b] - impact - time(i)).abs())
            })
            .unwrap()
    });
    let seconds = ids.map(|i| times[i] - impact);
    if ids.windows(2).any(|p| p[1] != p[0] + 1)
        || seconds
            .iter()
            .enumerate()
            .any(|(i, t)| (t - time(i)).abs() > 1. / 480.)
    {
        return Err("incomplete or discontinuous impact window".into());
    }
    Ok((ids, seconds))
}
pub fn clip(path: &Path) -> Result<Vec<Frame>> {
    let info = measure::probe(path, "stream=width,height:frame=pts_time")?;
    let [s] = list(&info["streams"])? else {
        return Err("expected a single video stream".into());
    };
    let pts = list(&info["frames"])?
        .iter()
        .map(|v| number(&v["pts_time"]))
        .collect::<Result<Vec<_>>>()?;
    if s["width"] != 960
        || s["height"] != 540
        || pts.len() != 25
        || pts
            .iter()
            .enumerate()
            .any(|(i, t)| (t - pts[12] - time(i)).abs() > 1e-5)
    {
        return Err("expected a 25-frame 960×540 clip at 240 fps".into());
    }
    measure::decoded(path, [960, 540], 25)
}
pub fn phone(case: &Path) -> Result<(Vec<Frame>, Value)> {
    let device = device::inspect(case, &json!({})).map_err(error)?;
    if point(&device["setup_ball_px"])?.distance(SETUP) > 4. {
        return Err("requires the reviewed development setup".into());
    }
    let source = read(&case.join("shot.json"))?;
    let times: Vec<f64> = parse(&source["analysis"]["times"])?;
    let (ids, seconds) = match_times(&times, number(&device["timing"]["app_impact_s"])?)?;
    let drift = seconds
        .iter()
        .enumerate()
        .map(|(i, t)| (t - time(i)).abs())
        .fold(0., f64::max);
    let meta = json!({"frames":ids,"seconds":seconds,"max_alignment_ms":1000.*drift,"exposure_ms":1000.*number(&device["phone"]["exposure_s"])?,"iso":device["phone"]["iso"],"horizontal_fov_deg":device["horizontal_fov_deg"],"clock":"Presentation timestamps relative to estimated app impact"});
    // Exclude the right third in FFmpeg, before the decoded RGB enters this comparison.
    let filter=format!("trim=start_frame={}:end_frame={},crop=1280:1080:0:0,scale=640:540:flags=area,pad=960:540:0:0",ids[0],ids[0]+25);
    Ok((
        measure::filtered(&case.join("swing.mov"), [960, 540], 25, &filter)?,
        meta,
    ))
}
fn blob(frame: &Frame, airborne: bool) -> Value {
    let (x0, y0, w, h) = if airborne {
        (500, 267, 110, 142)
    } else {
        (510, 392, 52, 52)
    };
    let mut mask: Vec<_> = (0..w * h)
        .map(|i| {
            let [r, g, b] = frame.pixels[(i / w + y0) * 960 + i % w + x0];
            r.saturating_sub(g.max(b)) > 50
        })
        .collect();
    let mut result = None;
    for start in 0..w * h {
        if !mask[start] {
            continue;
        }
        mask[start] = false;
        let mut todo = vec![start];
        let mut pts = vec![];
        let mut clipped = false;
        while let Some(i) = todo.pop() {
            let (x, y) = (i % w, i / w);
            clipped |= x == 0 || x + 1 == w || y == 0 || y + 1 == h;
            pts.push(P::new((x + x0) as f64, (y + y0) as f64));
            for (valid, j) in [
                (x != 0, i.wrapping_sub(1)),
                (x + 1 < w, i + 1),
                (y != 0, i.wrapping_sub(w)),
                (y + 1 < h, i + w),
            ] {
                if valid && mask[j] {
                    mask[j] = false;
                    todo.push(j)
                }
            }
        }
        if clipped || !(24..=360).contains(&pts.len()) {
            continue;
        }
        let n = pts.len() as f64;
        let center = pts.iter().sum::<P>() / n;
        if !airborne && center.distance(SETUP) > 12. {
            continue;
        }
        let mut xx = 0.;
        let mut xy = 0.;
        let mut yy = 0.;
        for p in &pts {
            let d = *p - center;
            xx += d.x * d.x;
            xy += d.x * d.y;
            yy += d.y * d.y;
        }
        let diff = (xx - yy).hypot(2. * xy);
        let hi = xx + yy + diff;
        let lo = xx + yy - diff;
        if lo <= 0. {
            continue;
        }
        if result.is_some() {
            return Value::Null;
        }
        result = Some(
            json!({"x_px":center.x,"y_px":center.y,"pixels":pts.len(),"diameter_px":2.*(n/std::f64::consts::PI).sqrt(),"aspect":(hi/lo).sqrt()}),
        );
    }
    result.unwrap_or(Value::Null)
}
pub fn measure(frames: &[Frame]) -> Result<Value> {
    if frames.len() != 25
        || frames
            .iter()
            .any(|f| f.size() != [960, 540] || f.pixels.len() != 960 * 540)
    {
        return Err("expected 25 RGB images at 960×540".into());
    }
    let mut field = vec![0f32; 16 * 960 * 540];
    let mut crop = Vec::with_capacity(640 * 480);
    for (i, frame) in frames.iter().take(16).enumerate() {
        for y in 60..540 {
            for x in 0..640 {
                let j = y * 960 + x;
                let [r, g, b] = frame.pixels[j].map(f32::from);
                let luma = r * 0.2126 + g * 0.7152 + b * 0.0722;
                field[i * 540 * 960 + j] = luma;
                if i == 0 {
                    crop.push(luma)
                }
            }
        }
    }
    let edges = lens::crop_widths(&crop, 640, 480);
    let flats = lens::variation(&field);
    let enough = |v: &[f64]| (v.len() >= 32).then(|| median(v.iter().copied()));
    let samples: Vec<_> = frames
        .iter()
        .take(17)
        .enumerate()
        .map(|(i, f)| blob(f, i > 12))
        .collect();
    let (setup, flight) = (&samples[..12], &samples[13..]);
    let hit = &samples[12];
    let count = |rows: &[Value]| rows.iter().filter(|p| !p.is_null()).count();
    let mid = |rows: &[Value], k: &str| {
        let t = median(rows.iter().filter_map(|r| r[k].as_f64()));
        t.is_finite().then_some(t)
    };
    let y = mid(setup, "y_px");
    let ratio = hit["pixels"]
        .as_f64()
        .zip(mid(setup, "pixels"))
        .map(|(a, b)| a / b);
    let rise = y.zip(flight[3]["y_px"].as_f64()).map(|(a, b)| a - b);
    let metrics = json!({"setup_count":count(setup),"setup_x_px":mid(setup,"x_px"),"setup_y_px":y,"diameter_px":mid(setup,"diameter_px"),"setup_aspect":mid(setup,"aspect"),"impact_area_ratio":ratio,"flight_count":count(flight),"flight_aspect":mid(flight,"aspect"),"rise_at_16ms_px":rise,"edge_count":edges.len(),"edge_width_px":enough(&edges),"flat_tile_count":flats.len(),"temporal_variation":enough(&flats),"luma_p50":median(crop.into_iter().map(f64::from))});
    Ok(json!({"metrics":metrics,"orange_samples":samples}))
}
fn difference(a: &Value, b: Value) -> Result<Value> {
    let mut delta = json!({});
    for (k, v) in a["metrics"]
        .as_object()
        .ok_or("missing reference metrics")?
    {
        if !k.ends_with("_count") {
            delta[k] = json!(v.as_f64().zip(b["metrics"][k].as_f64()).map(|(x, y)| y - x))
        }
    }
    Ok(json!({"synthetic":b,"delta":delta}))
}
pub fn compare(real: &[Frame], synthetic: &[Frame]) -> Result<Value> {
    let reference = measure(real)?;
    let mut result = difference(&reference, measure(synthetic)?)?;
    result["phone"] = reference;
    Ok(result)
}
pub fn evaluate(case: &Path, conditions: &Path, out: &Path, hero: &str) -> Result<()> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(conditions).map_err(error)? {
        let entry = entry.map_err(error)?;
        let clip = entry.path().join("clip.mp4");
        if !clip.is_file() {
            continue;
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "expected text condition")?;
        if !name.starts_with(|c: char| c.is_ascii_alphabetic())
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err("invalid condition name".into());
        }
        files.insert(name, clip);
    }
    if !files.contains_key(hero) {
        return Err("missing hero condition".into());
    }
    let (real, meta) = phone(case)?;
    let source = measure(&real)?;
    let mut selected = None;
    let mut rows = vec![];
    let mut results = json!({});
    let row = |name: &str, metrics: &Value| {
        let mut r = metrics.clone();
        r["condition"] = json!(name);
        r
    };
    rows.push(row("iPhone", &source["metrics"]));
    for (name, path) in files {
        let frames = clip(&path)?;
        let result = measure(&frames)?;
        rows.push(row(&name, &result["metrics"]));
        results[&name] = difference(&source, result)?;
        if name == hero {
            selected = Some(frames)
        }
    }
    let report = json!({"basis":"Development only. One indoor foam-ball 7-iron recording compared to variants of a different outdoor synthetic swing. Differences are synthetic minus recorded. No blind test or camera fitting.",
     "units":"Decoded 960×540 analysis pixels. Time relative to separate impact events. Frame 12 is nominal impact. Frame 0 is 50 ms before it.",
     "method":"Isolated orange patch with red >50 above both other channels. Ambiguous or missing patches are unmeasured. The median area-equivalent diameter uses 12 pre-impact frames. Impact area is relative to median setup area. Aspect is the ratio of principal axes. Flight covers four frames after impact and rise is positive up at the fourth frame. Luma and 10–90% edge widths use the left 640×480 crop at frame 0. Temporal variation uses median RMS luma change divided by √2 on eligible quiet 16×16 tiles in the first 16 frames. Width and temporal medians require 32 observations each. Scene content and compression affect them.",
     "anchor":meta,"hero":hero,"phone":source,"conditions":results});
    if let Some(p) = out.parent() {
        fs::create_dir_all(p).map_err(error)?
    }
    fs::create_dir(out).map_err(error)?;
    save_json(&out.join("metrics.json"), &report)?;
    write_csv(
        &out.join("metrics.csv"),
        &rows,
        &FIELDS.split(',').collect::<Vec<_>>(),
    )?;
    media::export(
        &real,
        &selected.ok_or("missing hero data")?,
        &meta,
        hero,
        out,
    )
}
pub fn run(args: &[String]) -> Result<()> {
    let [case, conditions, out, flag, name] = args else {
        return Err("range-reference CASE CONDITIONS OUTPUT --hero CONDITION".into());
    };
    if flag != "--hero" {
        return Err("expected --hero CONDITION".into());
    }
    evaluate(Path::new(case), Path::new(conditions), Path::new(out), name)
}

pub mod gallery;

#[cfg(test)]
mod tests;
