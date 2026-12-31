//! Legacy 960x540 half-resolution profile. Native raster promotion preserves
//! angular FOV, exposure and subframe timing. Pixel labels stay at 960x540.
use super::value;
use dimple_ios_tools::Result;
use serde_json::{json, Value};
pub const FOCAL: f64 = 677.2726912522646;
pub fn matched_profile(samples: usize) -> Value {
    json!({"width":960,"height":540,"focal_px":FOCAL,"exposure_s":0.000999,"readout_s":0.,"samples":samples,"scan_axis":"y","fps":240,"iso":3432,"k1":0.,"blur_sigma_px":0.,"gamma":2.2,"rgb_gain":[1.,1.,1.],"shot_sigma":0.008,"read_sigma":0.001,"observation_count":14})
}
pub fn fidelity_profile(samples: usize) -> Value {
    let mut profile = matched_profile(samples);
    profile["focal_px"] = json!(677.27272727);
    profile["readout_s"] = json!(0.0025);
    profile["k1"] = json!(-0.015);
    profile["blur_sigma_px"] = json!(0.6);
    profile["rgb_gain"] = json!([1.02, 1., 0.98]);
    profile["fps"] = json!(240.);
    profile
}
pub fn native_capture(plan: &Value) -> Result<Value> {
    let c = &plan["camera"];
    let p = &plan["phone"];
    let focal = value(&c["focal"])?;
    if [c, p]
        .iter()
        .any(|x| x["width"] != 960 || x["height"] != 540)
        || value(&p["focal_px"])? != focal
        || !plan["scene"]["camera"].is_object()
    {
        return Err("expected matching half-resolution cameras".into());
    }
    if value(&p["blur_sigma_px"])? != 0. || value(&p["k1"])? != 0. {
        return Err("expected matched camera without assumed blur or distortion".into());
    }
    let mut result = plan.clone();
    result["scene"]["camera"]["focal"] = json!(2. * focal);
    for (component, key) in [("camera", "focal"), ("phone", "focal_px")] {
        result[component]["width"] = json!(1920);
        result[component]["height"] = json!(1080);
        result[component][key] = json!(2. * focal);
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focal_scales_without_changing_the_capture() -> Result<()> {
        let mut plan = json!({"scene":{"camera":{"focal":FOCAL}},"camera":{"width":960,"height":540,"focal":FOCAL},"phone":matched_profile(12),"frames":[[{"time":0.}]]});
        let full = native_capture(&plan)?;
        assert_eq!(full["camera"]["width"], 1920);
        assert_eq!(full["phone"]["height"], 1080);
        assert_eq!(full["phone"]["focal_px"], 2. * FOCAL);
        assert_eq!(full["frames"], plan["frames"]);
        assert_eq!(full["scene"]["camera"]["focal"], 2. * FOCAL);
        assert_eq!(plan["camera"]["width"], 960);
        assert!(native_capture(&full).is_err());
        for key in ["blur_sigma_px", "k1", "focal_px", "width", "height"] {
            let old = plan["phone"][key].take();
            plan["phone"][key] = json!(0.01);
            assert!(native_capture(&plan).is_err());
            plan["phone"][key] = old;
        }
        Ok(())
    }
}

const WIDTH: usize = 960;
const HEIGHT: usize = 540;
const FRAMES: usize = 16;
const SIZE: usize = WIDTH * HEIGHT;
pub const REFERENCE: [(&str, [f64; 3]); 4] = [
    ("luma_median", [104.111, 108.300, 117.323]),
    ("luma_p95_minus_p05", [194.256, 196.084, 198.662]),
    ("edge_width_p50_px", [2.298, 2.515, 2.686]),
    ("flat_temporal_p50", [0.315, 0.356, 0.811]),
];
fn edge_widths(img: &[f32]) -> Vec<f64> {
    crop_widths(img, WIDTH, HEIGHT)
}
pub(crate) fn crop_widths(img: &[f32], width: usize, height: usize) -> Vec<f64> {
    if width < 14 || height < 14 || width.checked_mul(height).is_none_or(|n| n > img.len()) {
        return vec![];
    }
    let mut widths = Vec::new();
    for (rows, cols, dy, dx) in [(height, width, width, 1), (width, height, 1, width)] {
        for y in (0..rows).step_by(4) {
            let get = |x: usize| img[y * dy + x * dx];
            let slope = |x: usize| (get(x + 1) - get(x)).abs();
            for x in 6..cols - 7 {
                let d = slope(x);
                if d < 8. || d <= slope(x - 1) || d < slope(x + 1) {
                    continue;
                }
                let profile: [f32; 14] = std::array::from_fn(|i| get(x - 6 + i));
                let avg = |v: &[f32]| v.iter().sum::<f32>() / 3.;
                let spread = |v: &[f32]| {
                    v.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                        - v.iter().copied().fold(f32::INFINITY, f32::min)
                };
                let (a, b) = (avg(&profile[..3]), avg(&profile[11..]));
                if (b - a).abs() < 40. || spread(&profile[..3]) > 8. || spread(&profile[11..]) > 8.
                {
                    continue;
                }
                let p = profile.map(|v| (v - a) / (b - a));
                if p.windows(2).any(|w| w[1] - w[0] < -0.1)
                    || p[6] > 0.5
                    || p[7] < 0.5
                    || p[0] >= 0.1
                    || p[13] <= 0.9
                {
                    continue;
                }
                let crossing = |level: f32| {
                    let i = p.iter().position(|&v| v >= level).unwrap() - 1;
                    i as f64 + ((level - p[i]) / (p[i + 1] - p[i])) as f64
                };
                widths.push(crossing(0.9) - crossing(0.1));
            }
        }
    }
    widths
}
pub(crate) fn variation(img: &[f32]) -> Vec<f64> {
    let mut values = Vec::new();
    for y in (0..528).step_by(16) {
        'tile: for x in (0..WIDTH).step_by(16) {
            let (mut min, mut max, mut sum) = (f64::INFINITY, f64::NEG_INFINITY, 0.);
            for frame in 0..FRAMES {
                let (mut level, mut square) = (0., 0.);
                for row in y..y + 16 {
                    let start = frame * SIZE + row * WIDTH + x;
                    for i in start..start + 16 {
                        let v = img[i] as f64;
                        level += v;
                        square += v * v;
                        if frame > 0 {
                            sum += ((img[i] - img[i - SIZE]) as f64).powi(2)
                        }
                    }
                }
                let mean = level / 256.;
                min = min.min(mean);
                max = max.max(mean);
                if square / 256. - mean * mean > 16. || min < 16. || max > 235. || max - min > 6. {
                    continue 'tile;
                }
            }
            values.push((sum / (256. * 15. * 2.)).sqrt())
        }
    }
    values
}
pub fn measure_rgb(bytes: &[u8]) -> Result<Value> {
    use super::reference::{median, percentile};
    if bytes.len() != FRAMES * SIZE * 3 {
        return Err("expected 16×540×960 RGB8".into());
    }
    let img = bytes
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[r, g, b]| 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32)
        .collect::<Vec<_>>();
    let mut first = img[..SIZE].iter().map(|&v| v as f64).collect::<Vec<_>>();
    first.sort_unstable_by(f64::total_cmp);
    let edges = edge_widths(&img[..SIZE]);
    let flats = variation(&img);
    let sufficient = |v: &[f64]| (v.len() >= 32).then(|| median(v.iter().copied()));
    Ok(
        json!({"luma_median":percentile(&first,0.5),"luma_p95_minus_p05":percentile(&first,0.95)-percentile(&first,0.05),
        "edge_width_p50_px":sufficient(&edges),"flat_temporal_p50":sufficient(&flats),"edge_count":edges.len(),"flat_tile_count":flats.len()}),
    )
}
pub fn compare(bytes: &[u8]) -> Result<Value> {
    let measured = measure_rgb(bytes)?;
    let mut stats = json!({"reference_clips":14});
    for (k, reference) in REFERENCE {
        stats["delta_from_median"][k] = json!(measured[k].as_f64().map(|x| x - reference[1]));
        stats["reference_min_median_max"][k] = json!(reference)
    }
    stats["measured"] = measured;
    Ok(stats)
}
use std::{fs, path::Path};
fn decode(path: &Path) -> Result<Vec<u8>> {
    let output = std::process::Command::new("ffmpeg")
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
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-frames:v",
            "16",
            "-an",
            "-vf",
            "scale=960:540:flags=area",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ])
        .output()?;
    if !output.status.success() {
        return Err("development movie decode failed".into());
    }
    Ok(output.stdout)
}
pub fn development_summary(root: &Path) -> Result<Value> {
    summarize(root, decode)
}
fn summarize(root: &Path, mut movie: impl FnMut(&Path) -> Result<Vec<u8>>) -> Result<Value> {
    use dimple_ios_tools::data::load;
    let mut paths = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(folder) = stack.pop() {
        for item in fs::read_dir(&folder)? {
            let item = item?;
            let kind = item.file_type()?;
            if kind.is_dir() {
                stack.push(item.path())
            }
            if kind.is_file() && item.file_name() == "case.json" {
                paths.push(item.path())
            }
        }
    }
    paths.sort();
    let mut rows = Vec::new();
    for case in paths {
        if !matches!(
            load(&case)?["split"].as_str(),
            Some("dev" | "private development")
        ) {
            continue;
        }
        let row = load(&case.with_file_name("shot.json"))?;
        let cap = &row["capture"];
        if cap["camera"] != "Back Camera"
            || cap["demo"] == true
            || cap["width"] != 1920
            || cap["height"] != 1080
            || cap["fps"].as_f64() != Some(240.)
            || cap["iso"].as_f64() != Some(3432.)
            || cap["exposure"].as_f64() != Some(0.000999)
            || row["calibration"]["focal"]
                .as_f64()
                .is_none_or(|v| (v - FOCAL).abs() > 1e-8 + 1e-5 * FOCAL)
        {
            continue;
        }
        rows.push(measure_rgb(&movie(&case.with_file_name("swing.mov"))?)?);
    }
    let mut stats = json!({});
    for key in rows
        .first()
        .ok_or("no matching development clips")?
        .as_object()
        .unwrap()
        .keys()
    {
        let mut v = rows
            .iter()
            .filter_map(|r| r[key].as_f64())
            .collect::<Vec<_>>();
        v.sort_by(f64::total_cmp);
        stats[key] = json!({"count":v.len(),"min_median_max":(!v.is_empty()).then(||[v[0],super::reference::percentile(&v,0.5),v[v.len()-1]])})
    }
    Ok(json!({"clips":rows.len(),"metrics":stats}))
}
pub fn decoded(path: &Path) -> Result<Value> {
    let f = npyz::NpyFile::new(std::io::BufReader::new(fs::File::open(path)?))?;
    if f.shape() != [16, 540, 960, 3] || f.order() != npyz::Order::C {
        return Err("expected row-major 16x540x960 RGB8 array".into());
    }
    compare(&f.into_vec::<u8>()?)
}
#[cfg(test)]
mod diagnostics {
    use super::*;
    #[test]
    fn transition_units_and_missing_coverage() -> Result<()> {
        let mut rgb = vec![0; FRAMES * SIZE * 3];
        let measurements = compare(&rgb)?;
        for k in ["edge_width_p50_px", "flat_temporal_p50"] {
            assert!(measurements["measured"][k].is_null());
            assert!(measurements["delta_from_median"][k].is_null())
        }
        for (i, x) in rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            x.fill((if i % WIDTH < 480 { 30 } else { 210 }) + 2 * ((i / SIZE) % 2) as u8)
        }
        let report = compare(&rgb)?;
        let m = &report["measured"];
        assert!((value(&m["edge_width_p50_px"])? - 0.8).abs() < 1e-4);
        assert!((value(&m["flat_temporal_p50"])? - std::f64::consts::SQRT_2).abs() < 1e-4);
        assert_eq!(m["edge_count"], 135);
        assert_eq!(m["flat_tile_count"], 1980);
        assert!(measure_rgb(&rgb[..2 * SIZE * 3]).is_err());
        Ok(())
    }
    #[test]
    fn development_filter_precedes_asset_access() -> Result<()> {
        let d = tempfile::tempdir()?;
        for split in ["test", "blind", "holdout", "train", "dev"] {
            let f = d.path().join(split);
            fs::create_dir(&f)?;
            fs::write(f.join("case.json"), json!({"split":split}).to_string())?;
        }
        assert!(summarize(d.path(), |_| unreachable!()).is_err());
        fs::write(d.path().join("dev/shot.json"),json!({"capture":{"camera":"Back Camera","fps":240,"width":1920,"height":1080,"iso":3432,"exposure":0.000999},"calibration":{"focal":677.272691}}).to_string())?;
        let report = summarize(d.path(), |path| {
            assert_eq!(path, d.path().join("dev/swing.mov"));
            Ok(vec![125; FRAMES * SIZE * 3])
        })?;
        assert_eq!(report["clips"], 1);
        assert!(!report
            .to_string()
            .contains(&d.path().to_string_lossy().into_owned()));
        Ok(())
    }
}
