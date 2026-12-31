//! Reviewed portrait clips. Preserve the real time stamps separately from
//! the normalized 30 Hz comparison and reject an incomplete impact window.
use super::*;
use crate::venue::media::Frame;
use camera::Camera;
use std::process::Command;
pub(super) const WEIGHTS: [f64; 3] = [0.2126, 0.7152, 0.0722];
pub fn window(times: &[f64], marker: f64) -> Result<(&[f64], Vec<f64>)> {
    if !marker.is_finite()
        || times.is_empty()
        || times.iter().any(|t| !t.is_finite())
        || times.windows(2).any(|w| w[0] >= w[1])
    {
        return Err("need ordered unique presentation times and a finite marker".into());
    }
    let hit = (0..times.len())
        .min_by(|&i, &j| {
            (times[i] - marker)
                .abs()
                .total_cmp(&(times[j] - marker).abs())
        })
        .unwrap();
    if hit < 40 || hit + 20 >= times.len() || (times[hit] - marker).abs() > 1. / 60. {
        return Err("marker outside complete window".into());
    }
    let selected = &times[hit - 40..=hit + 20];
    let residual: Vec<_> = selected
        .iter()
        .enumerate()
        .map(|(j, &t)| t - times[hit] - (j as f64 - 40.) / 30.)
        .collect();
    if residual.iter().any(|t| t.abs() > 1. / 60.)
        || selected
            .windows(2)
            .any(|w| (w[1] - w[0] - 1. / 30.).abs() > 1. / 60.)
    {
        return Err("recording skips or retimes a frame".into());
    }
    Ok((selected, residual))
}
pub(super) fn probe(file: &Path, entries: &str) -> Result<Value> {
    let data = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            entries,
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .map_err(error)?;
    if !data.status.success() {
        return Err(format!(
            "{}: {}",
            file.display(),
            String::from_utf8_lossy(&data.stderr)
        ));
    }
    serde_json::from_slice(&data.stdout).map_err(error)
}
pub(super) fn checked(cmd: &mut Command) -> Result<()> {
    let result = cmd.output().map_err(error)?;
    if !result.status.success() {
        return Err(format!(
            "media conversion failed: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    Ok(())
}
fn extract(file: &Path, output: &Path, marker: f64, style: &str) -> Result<()> {
    let info = probe(
        file,
        "stream=width,height:packet=pts_time:stream_side_data=rotation",
    )?;
    let [stream] = list(&info["streams"])? else {
        return Err("expected one video stream".into());
    };
    let width = if matches!(style, "daylight" | "overcast") {
        540
    } else {
        720
    };
    let rotation = stream["side_data_list"]
        .as_array()
        .and_then(|v| v.iter().find_map(|x| x["rotation"].as_i64()))
        .unwrap_or(0);
    let mut extent = [index(&stream["width"])?, index(&stream["height"])?];
    if rotation % 180 != 0 {
        extent.reverse()
    }
    if extent != [2 * width, 1920] {
        return Err("unexpected recording orientation or extent".into());
    }
    let mut pts = list(&info["packets"])?
        .iter()
        .map(|p| number(&p["pts_time"]))
        .collect::<Result<Vec<_>>>()?;
    pts.sort_by(f64::total_cmp);
    let (times, residual) = window(&pts, marker)?;
    fs::create_dir_all(output).map_err(error)?;
    checked(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-threads",
                "1",
                "-seek_timestamp",
                "1",
                "-ss",
                &format!("{:.6}", (times[0] - 0.001).max(0.)),
                "-i",
            ])
            .arg(file)
            .args([
                "-map",
                "0:v:0",
                "-an",
                "-map_metadata",
                "-1",
                "-map_chapters",
                "-1",
                "-frames:v",
                "61",
                "-filter_threads",
                "1",
                "-vf",
                &format!("scale={width}:960:flags=area,settb=1/30,setpts=N"),
                "-r",
                "30",
                "-fps_mode",
                "cfr",
                "-c:v",
                "libx264",
                "-crf",
                "13",
                "-threads",
                "2",
                "-movflags",
                "+faststart",
                "-pix_fmt",
                "yuv420p",
                "-n",
            ])
            .arg(output.join("Phone.mp4")),
    )?;
    let name = file
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.get(..8))
        .ok_or("invalid recording prefix")?;
    let max = residual.into_iter().map(f64::abs).fold(0., f64::max) * 1000.;
    let details = json!({"reference":name,"style":style,"width":width,"height":960,"marker_s":times[40],"pts_s":times,"max_cadence_residual_ms":max,"note":"Manual visual frame marker at nominal 30 fps. Actual contact unresolved within this sampling interval."});
    save_json(&output.join("reference.json"), &details)?;
    println!("{style} {} {max:.3} ms", times.len());
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let [root, map, output] = args else {
        return Err("matched-reference RECORDINGS MANIFEST OUTPUT".into());
    };
    let refs = read(Path::new(map))?;
    let files = fs::read_dir(root)
        .map_err(error)?
        .map(|r| r.map(|e| e.path()).map_err(error))
        .collect::<Result<Vec<_>>>()?;
    for style in STYLES {
        let [prefix, marker] = list(&refs[style])? else {
            return Err("invalid reference row".into());
        };
        let prefix = prefix
            .as_str()
            .filter(|s| s.len() == 8 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
            .ok_or("use eight-character recording prefixes")?;
        let matches: Vec<_> = files
            .iter()
            .filter(|f| {
                f.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".MP4"))
            })
            .collect();
        let [file] = matches.as_slice() else {
            return Err(format!("{style}: expected one matching recording"));
        };
        extract(file, &Path::new(output).join(style), number(marker)?, style)?;
    }
    Ok(())
}
pub(super) fn decoded(path: &Path, size: [usize; 2], count: usize) -> Result<Vec<Frame>> {
    filtered(path, size, count, "null")
}
pub(super) fn filtered(
    path: &Path,
    size: [usize; 2],
    count: usize,
    filter: &str,
) -> Result<Vec<Frame>> {
    let limit = count
        .checked_add(1)
        .ok_or("invalid frame count")?
        .to_string();
    let data = Command::new("ffmpeg")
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
        .args(["-map", "0:v:0", "-vf", filter, "-frames:v", &limit])
        .args([
            "-an",
            "-fps_mode",
            "passthrough",
            "-threads",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .map_err(error)?;
    let [width, height] = size;
    let stride = width
        .checked_mul(height)
        .filter(|&n| n > 0)
        .ok_or("invalid video dimensions")?;
    let (pixels, tail) = data.stdout.as_chunks::<3>();
    if !data.status.success() || !tail.is_empty() || stride.checked_mul(count) != Some(pixels.len())
    {
        return Err(format!("invalid decoded frame count in {}", path.display()));
    }
    Ok(pixels
        .chunks(stride)
        .map(|p| Frame {
            width,
            height,
            pixels: p.to_vec(),
        })
        .collect())
}
pub fn decode(path: &Path, camera: Camera, fps: usize) -> Result<Vec<Frame>> {
    let count = match fps {
        30 => 61,
        240 => 25,
        _ => return Err("expected 30 or 240 Hz".into()),
    };
    let info = probe(path, "stream=width,height:frame=pts_time")?;
    let [s] = list(&info["streams"])? else {
        return Err("expected a single video stream".into());
    };
    let frames = list(&info["frames"])?;
    if [index(&s["width"])?, index(&s["height"])?] != camera.size
        || frames.len() != count
        || frames.iter().enumerate().any(|(i, p)| {
            !number(&p["pts_time"]).is_ok_and(|v| (v - i as f64 / fps as f64).abs() <= 2e-6)
        })
    {
        return Err(format!(
            "unexpected raster or time grid in {}",
            path.display()
        ));
    }
    decoded(path, camera.size, count)
}
pub(super) fn signal([r, g, b]: [f32; 3], yellow: bool) -> f64 {
    if yellow {
        (r.min(g) - 0.7 * b) as f64
    } else {
        r.min(g).min(b) as f64
    }
}
fn component(mut mask: Vec<bool>, size: usize, origin: P) -> Option<[f64; 3]> {
    let mut result = None;
    for start in 0..mask.len() {
        if !mask[start] {
            continue;
        }
        mask[start] = false;
        let mut work = vec![start];
        let mut sum = P::ZERO;
        let (mut lo, mut hi, mut area) = (f64::INFINITY, 0_f64, 0);
        while let Some(i) = work.pop() {
            let p = P::new((i % size) as f64, (i / size) as f64) - P::splat((size / 2) as f64);
            let r = p.length_squared();
            lo = lo.min(r);
            hi = hi.max(r);
            sum += p;
            area += 1;
            for j in [i - 1, i + 1, i - size, i + size] {
                if mask[j] {
                    mask[j] = false;
                    work.push(j)
                }
            }
        }
        if lo > 16. || hi >= 256. || !(26..=450).contains(&area) {
            continue;
        }
        let d = sum / area as f64;
        if d.length() > 6. {
            continue;
        }
        if result.is_some() {
            return None;
        }
        let p = origin + d;
        result = Some([p.x, p.y, 2. * (area as f64 / std::f64::consts::PI).sqrt()]);
    }
    result
}
pub fn appearance(frames: &[Frame], expected: P, yellow: bool) -> Result<Value> {
    let [x, y] = expected.to_array().map(|p| p.round_ties_even() as usize);
    if !expected.is_finite()
        || frames.is_empty()
        || x < 40
        || y < 40
        || frames
            .iter()
            .any(|f| x >= f.width.saturating_sub(40) || y >= f.height.saturating_sub(40))
    {
        return Err("need an interior setup point and RGB frames".into());
    }
    let mut ring = vec![];
    let mut mat = vec![];
    let mut peak = vec![];
    let mut patches = vec![vec![f64::NEG_INFINITY; 81 * 81]; frames.len()];
    for row in 0..81 {
        for col in 0..81 {
            let radius = (col as i32 - 40).pow(2) + (row as i32 - 40).pow(2);
            if radius > 36 * 36 {
                continue;
            }
            let mut rgb = [0.; 3];
            for (c, level) in rgb.iter_mut().enumerate() {
                let mut values: Vec<_> = frames
                    .iter()
                    .map(|f| f.pixels[(y + row - 40) * f.width + x + col - 40][c])
                    .collect();
                values.sort_unstable();
                *level =
                    0.5 * (values[values.len() / 2] as f32 + values[(values.len() - 1) / 2] as f32);
            }
            if radius >= 18 * 18 {
                ring.push(signal(rgb, yellow));
                mat.push(rgb)
            }
            if radius <= 25 {
                peak.push(signal(rgb, yellow))
            }
            if radius <= 18 * 18 {
                for (f, p) in frames.iter().zip(&mut patches) {
                    let px = f.pixels[(y + row - 40) * f.width + x + col - 40];
                    p[row * 81 + col] = signal(px.map(f32::from), yellow)
                }
            }
        }
    }
    let bg = percentile(ring, 0.5)?;
    let high = percentile(peak, 0.8)?;
    if high < bg + 22. {
        return Err("insufficient ball contrast at the projected position".into());
    }
    let threshold = (bg + high) / 2.;
    let measured = patches
        .into_iter()
        .filter_map(|patch| {
            let mask = patch.into_iter().map(|v| v >= threshold).collect();
            component(mask, 81, P::new(x as f64, y as f64))
        })
        .collect::<Vec<_>>();
    if measured.len() * 2 < frames.len() {
        return Err("insufficient stationary ball coverage".into());
    }
    let mut ball = [0.; 3];
    let mut mat_rgb = [0.; 3];
    for i in 0..3 {
        ball[i] = percentile(measured.iter().map(|p| p[i]).collect(), 0.5)?;
        mat_rgb[i] = percentile(mat.iter().map(|p| f64::from(p[i])).collect(), 0.5)?;
    }
    Ok(
        json!({"u":ball[0],"v":ball[1],"diameter_px":ball[2],"luma":V::from_array(mat_rgb).dot(V::from_array(WEIGHTS)),"mat_rgb":mat_rgb,"coverage":measured.len(),"observations":frames.len(),"contrast_threshold":threshold}),
    )
}
pub fn foot_error(camera: Camera, marks: &Value) -> Result<f64> {
    let rows = list(marks)?;
    if rows.len() != 4 {
        return Err("expected four foot landmarks".into());
    }
    let mut err = 0.;
    for m in rows {
        let [a, b, _] = list(m)? else {
            return Err("invalid foot coordinates".into());
        };
        err += camera.project(vector(a)?)?.distance_squared(point(b)?)
    }
    Ok((err * 0.25).sqrt())
}
pub fn measure(root: &Path, style: &str, cam: Camera, feet: Option<&Value>) -> Result<Value> {
    if !STYLES.contains(&style) {
        return Err("unknown style".into());
    }
    let dir = root.join(style);
    let meta = read(&dir.join("reference.json"))?;
    let center = cam.project(V::Z * RADIUS)?;
    let read = |name: &str| {
        let frames = decode(&dir.join(name), cam, 30)?;
        appearance(
            &frames[4..34],
            center,
            matches!(style, "overcast" | "olive"),
        )
    };
    let p = read("Phone.mp4")?;
    let q = read("Render.mp4")?;
    let delta = |k: &str| Ok::<_, String>(number(&q[k])? - number(&p[k])?);
    let mut result = json!({"style":style,"reference":meta["reference"],"marker_s":meta["marker_s"],"method":"Median of successful pre-strike observations in frames 4 to 33. Local half-contrast diameter. The centre was fitted to this recording.","offset_px":delta("u")?.hypot(delta("v")?),"diameter_delta_px":delta("diameter_px")?,"mat_luma_delta":delta("luma")?,"phone":p,"render":q});
    if let Some(feet) = feet {
        result["foot_rmse_px"] = json!(foot_error(cam, feet)?)
    }
    Ok(result)
}
pub fn validate(info: &Value, camera: &Value, shot: &Value, style: &str) -> Result<()> {
    if info["flight_end_key"] != 592
        || info["camera"] != *camera
        || info["shot"] != *shot
        || info["style"] != style
        || info["frames"] != json!(schedule(shot, style, false)?)
    {
        return Err("capture and scheduled shot disagree".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn centred_exposures_and_exact_capture_manifest() -> Result<()> {
        let shot =
            json!({"fps":240,"impact":375,"ball_m":[0.,RADIUS,0.],"velocity_mps":[36.,12.,2.]});
        let rows = schedule(&shot, "dusk", false)?;
        assert_eq!(rows.len(), 86);
        for (i, item) in rows.iter().enumerate() {
            let (fps, k, index, exposure) = if i < 61 {
                (30, 55 + i * 8, i, 5.)
            } else {
                (240, 363 + i - 61, i - 61, 1.)
            };
            assert_eq!(item["key"], k);
            assert_eq!(item["fps"], fps);
            assert_eq!(item["index"], index);
            assert_eq!(item["exposure_ms"], exposure);
            let times: Vec<f64> = parse(&item["times"])?;
            assert!((times.iter().sum::<f64>() / times.len() as f64 - k as f64).abs() < 1e-10);
            assert!(times
                .iter()
                .all(|&t| (t - k as f64).abs() < 0.12 * exposure));
            assert!(times
                .windows(2)
                .all(|w| (w[1] - w[0] - 0.24 * exposure / times.len() as f64).abs() < 1e-10))
        }
        assert_eq!(list(&rows[40]["times"])?.len(), 8);
        assert_eq!(list(&rows[85]["times"])?.len(), 4);
        let sample = schedule(&shot, "daylight", true)?;
        assert_eq!(
            sample
                .iter()
                .map(|p| p["index"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            [0, 31, 38, 40, 41, 50]
        );
        for (k, v) in [
            ("fps", json!(30)),
            ("impact", json!(320)),
            ("impact", json!(432)),
            ("impact", Value::Null),
        ] {
            let mut bad = shot.clone();
            bad[k] = v;
            assert!(schedule(&bad, "daylight", false).is_err())
        }
        assert!(schedule(&shot, "unknown", false).is_err());
        assert!(render::stage::ball(&shot, 535, Some(0.12))?.is_none());
        assert!(render::stage::ball(&shot, 535, None)?
            .unwrap()
            .abs_diff_eq(V::new(24., RADIUS + 8. - 4.905 * 4. / 9., 4. / 3.), 1e-10));
        let camera = json!({"focal":500});
        let info =
            json!({"camera":camera,"shot":shot,"style":"dusk","frames":rows,"flight_end_key":592});
        validate(&info, &camera, &shot, "dusk")?;
        for (key, v) in [
            ("flight_end_key", json!(352)),
            ("camera", json!({"focal":510})),
            ("shot", json!({"impact":376})),
            ("style", json!("olive")),
            ("frames", json!(&rows[..85])),
        ] {
            let mut bad = info.clone();
            bad[key] = v;
            assert!(validate(&bad, &camera, &shot, "dusk").is_err());
        }
        let mut wrong = info;
        wrong["frames"][0]["times"] = json!([55]);
        assert!(validate(&wrong, &camera, &shot, "dusk").is_err());
        Ok(())
    }
    #[test]
    fn pts_window_preserves_drift() -> Result<()> {
        let times: Vec<_> = (0..100).map(|i| 2.5 + i as f64 * 1001. / 30000.).collect();
        let (picked, error) = window(&times, times[50] - 0.01)?;
        assert_eq!(picked, &times[10..71]);
        for (i, x) in error.into_iter().enumerate() {
            assert!((x - (i as f64 - 40.) / 30000.).abs() < 1e-12)
        }
        for marker in [times[39], times[80], f64::NAN] {
            assert!(window(&times, marker).is_err())
        }
        for f in [0.9, 1.1] {
            let shifted = times.iter().map(|v| v * f).collect::<Vec<_>>();
            assert!(window(&shifted, shifted[50]).is_err())
        }
        let mut skipped = times.clone();
        skipped.remove(53);
        assert!(window(&skipped, times[50]).is_err());
        let mut bad = times;
        bad[53] = bad[52];
        assert!(window(&bad, bad[50]).is_err());
        Ok(())
    }
    #[test]
    fn occlusion_contrast_and_half_level_ball_area() -> Result<()> {
        for yellow in [true, false] {
            let mut frames = vec![Frame::blank([120, 100], [30, 90, 40]); 5];
            for f in &mut frames[..4] {
                for (i, p) in f.pixels.iter_mut().enumerate() {
                    if ((i % 120) as i32 - 63).pow(2) + ((i / 120) as i32 - 48).pow(2) <= 25 {
                        *p = [245, 240, if yellow { 15 } else { 235 }]
                    }
                }
            }
            let a = appearance(&frames, P::new(61., 49.), yellow)?;
            assert_eq!(a["u"], 63.);
            assert_eq!(a["v"], 48.);
            assert!(
                (number(&a["diameter_px"])? - 2. * (81. / std::f64::consts::PI).sqrt()).abs()
                    < 1e-10
            );
            assert_eq!(a["coverage"], 4);
            assert_eq!(a["observations"], 5);
            assert_eq!(a["mat_rgb"], json!([30., 90., 40.]));
        }
        let mut frames = vec![Frame::blank([100, 100], [0; 3]); 3];
        assert!(appearance(&frames, P::splat(50.), false)
            .unwrap_err()
            .contains("contrast"));
        assert!(appearance(&frames, P::new(39., 50.), false)
            .unwrap_err()
            .contains("interior"));
        for f in &mut frames {
            f.rect(38, 38, 24, 24, [255; 3]);
        }
        assert!(appearance(&frames, P::splat(50.), false)
            .unwrap_err()
            .contains("coverage"));
        let camera = Camera {
            size: [540, 960],
            eye: V::ZERO,
            axes: M::IDENTITY,
            focal: 500.,
        };
        let marks = vec![json!([[0, 0, 1], [272.5, 483.5], 1]); 4];
        assert_eq!(foot_error(camera, &json!(marks))?, 5.);
        assert!(foot_error(camera, &json!(&marks[..2])).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "private matched phone and render clips, FFmpeg"]
    fn archived_measurements() -> Result<()> {
        let dir = rig::pose::archive()?
            .0
            .with_file_name("range-matched-20261218");
        let cameras = read(&dir.join("cameras.json"))?;
        let marks = read(&dir.join("Private/landmarks.json"))?;
        let record = read(&dir.join("Private/Integrated/complete.json"))?;
        let shot = read(&dir.join("shot.json"))?;
        for style in STYLES {
            let c = Camera::read(&cameras[style])?;
            validate(&record["scenes"][style], &cameras[style], &shot, style)?;
            let feet = &list(&marks[style]["marks"])?[..4];
            let actual = measure(&dir, style, c, Some(&json!(feet)))?;
            let expected = read(&dir.join(style).join("metrics.json"))?;
            let delta = |a: &Value, b: &Value, k: &str| -> Result<()> {
                let diff = (number(&a[k])? - number(&b[k])?).abs();
                if diff > 1e-6 {
                    return Err(format!("{style} {k}: {} vs {}", a[k], b[k]));
                }
                Ok(())
            };
            for key in [
                "offset_px",
                "diameter_delta_px",
                "mat_luma_delta",
                "foot_rmse_px",
            ] {
                delta(&actual, &expected, key)?
            }
            for side in ["phone", "render"] {
                for key in ["coverage", "observations", "diameter_px", "u", "v", "luma"] {
                    delta(&actual[side], &expected[side], key)?
                }
            }
            eprintln!("{style} offset {} px", actual["offset_px"]);
        }
        Ok(())
    }
}
