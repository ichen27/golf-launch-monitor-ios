//! Encode a blind 240 Hz movie. Optional labels and decoded diagnostics stay
//! in separate local files and are never inputs to the image codec.
use super::*;
use dimple_ios_tools::data::load;
use npyz::WriterBuilder;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter, Write},
    path::Path,
    process::{Command, Stdio},
};
fn ffmpeg(args: &[&str], input: &[u8], output: Option<&Path>) -> Result<Vec<u8>> {
    let mut child = Command::new("ffmpeg")
        .args(["-nostdin", "-n", "-v", "error", "-filter_threads", "1"])
        .args(args)
        .arg(output.unwrap_or_else(|| Path::new("pipe:1")))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut pipe = child.stdin.take().ok_or("missing video input pipe")?;
    let (status, written) = std::thread::scope(|s| {
        let job = s.spawn(move || pipe.write_all(input));
        (child.wait_with_output(), job.join())
    });
    let result = status?;
    if !result.status.success() {
        return Err(format!("codec failed: {}", String::from_utf8_lossy(&result.stderr)).into());
    }
    written.map_err(|_| "video input stopped")??;
    Ok(result.stdout)
}
pub fn h264_roundtrip(
    rgb: &[u8],
    width: usize,
    height: usize,
    fps: f64,
    crf: u8,
    output: Option<&Path>,
) -> Result<Vec<u8>> {
    let stride = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(3))
        .ok_or("invalid raster")?;
    if stride == 0
        || rgb.is_empty()
        || !rgb.len().is_multiple_of(stride)
        || !width.is_multiple_of(2)
        || !height.is_multiple_of(2)
        || !fps.is_finite()
        || fps <= 0.
        || !(1..=51).contains(&crf)
    {
        return Err("expected even RGB8 dimensions, positive fps and CRF 1..51".into());
    }
    let size = format!("{width}x{height}");
    let rate = fps.to_string();
    let quality = crf.to_string();
    let mut args = vec![
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-video_size",
        &size,
        "-framerate",
        &rate,
        "-i",
        "pipe:0",
        "-an",
        "-c:v",
        "libx264",
        "-threads",
        "2",
        "-preset",
        "veryfast",
        "-profile:v",
        "high",
        "-bf",
        "0",
        "-crf",
        &quality,
        "-pix_fmt",
        "yuv420p",
    ];
    if output.is_some() {
        args.extend([
            "-map_metadata",
            "-1",
            "-movflags",
            "+faststart",
            "-video_track_timescale",
            "60000",
            "-f",
            "mp4",
        ])
    } else {
        args.extend(["-f", "h264"])
    }
    let mut encoded = ffmpeg(&args, rgb, output)?;
    if let Some(path) = output {
        encoded = fs::read(path)?
    }
    let data = ffmpeg(
        &[
            "-threads",
            "2",
            "-f",
            if output.is_some() { "mp4" } else { "h264" },
            "-i",
            "pipe:0",
            "-fps_mode",
            "passthrough",
            "-threads",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
        &encoded,
        None,
    )?;
    if data.len() != rgb.len() {
        return Err("decoded frame count mismatch".into());
    }
    Ok(data)
}
fn quality(path: &Path, p: &Profile, frames: &[u8], decoded: &[u8], crf: u8) -> Result<Value> {
    let result = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name,profile,width,height,pix_fmt,has_b_frames,avg_frame_rate,nb_frames",
            "-of",
            "json",
        ])
        .arg(path)
        .output()?;
    if !result.status.success() {
        return Err("invalid video metadata".into());
    }
    let stride = p.width * p.height * 3;
    let expected = json!({"codec_name":"h264","profile":"High","width":p.width,"height":p.height,"pix_fmt":"yuv420p","has_b_frames":0,
        "avg_frame_rate":"240/1","nb_frames":(frames.len()/stride).to_string()});
    let result: Value = serde_json::from_slice(&result.stdout)?;
    let streams = result["streams"].as_array().ok_or("missing MP4 stream")?;
    if streams.len() != 1
        || expected
            .as_object()
            .unwrap()
            .iter()
            .any(|(k, v)| &streams[0][k] != v)
    {
        return Err("unexpected MP4 stream layout".into());
    }
    let (mut total, mut max, mut sums) = (0_u64, 0_u8, [0_u64; 3]);
    for (k, (&a, &b)) in frames.iter().zip(decoded).enumerate() {
        let error = a.abs_diff(b);
        max = max.max(error);
        total += error as u64;
        sums[k % 3] += b as u64
    }
    let repeat = decoded
        .chunks_exact(stride)
        .zip(decoded[stride..].chunks_exact(stride))
        .filter(|(a, b)| a == b)
        .count();
    Ok(
        json!({"stream":streams[0],"crf":crf,"sha256":format!("{:x}",Sha256::digest(fs::read(path)?)),
        "codec_mae_rgb":(total as f64/decoded.len()as f64)as f32,"codec_max_error_rgb":max,
        "mean_decoded_rgb":sums.map(|v|v as f64/(decoded.len()/3)as f64),"repeated_adjacent_frames":repeat}),
    )
}
fn image(path: &Path, w: usize, h: usize) -> Result<Vec<u8>> {
    if !path.symlink_metadata()?.is_file() {
        return Err("expected regular sharp PNG".into());
    }
    let mut r = png::Decoder::new(BufReader::new(File::open(path)?)).read_info()?;
    let info = r.info();
    if info.bit_depth != png::BitDepth::Eight
        || info.width != w as u32
        || info.height != h as u32
        || info.animation_control.is_some()
        || !matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
    {
        return Err("expected one RGB8 or opaque RGBA8 frame".into());
    }
    let mut buf = vec![0; r.output_buffer_size().ok_or("invalid image size")?];
    let frame = r.next_frame(&mut buf)?;
    buf.truncate(frame.buffer_size());
    if frame.color_type == png::ColorType::Rgba {
        let pixels = buf.as_chunks::<4>().0;
        if pixels.iter().any(|v| v[3] != 255) {
            return Err("composite transparent inputs before integration".into());
        }
        return Ok(pixels.iter().flat_map(|q| [q[0], q[1], q[2]]).collect());
    }
    Ok(buf)
}
fn mapped(camera: &Camera, v: &Value) -> Result<Value> {
    let items = v
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("expected array of ideal pixel centers")?;
    if items[0].is_number() {
        return Ok(json!(camera.map_points(serde_json::from_value(v.clone())?)?));
    }
    Ok(Value::Array(
        items
            .iter()
            .map(|item| mapped(camera, item))
            .collect::<Result<_>>()?,
    ))
}
pub fn process_folder(
    source: &Path,
    destination: &Path,
    frames: usize,
    crf: u8,
    answers: Option<&Path>,
) -> Result<Value> {
    let plan = load(&source.join("plan.json"))?;
    if answers.is_some()
        && (plan["review_only"] == true
            || !matches!(&plan["scan"], Value::Null | Value::Bool(false)))
    {
        return Err("visual comparisons cannot be paired with training labels".into());
    }
    if plan["interaction"]["training_ok"] == false {
        return Err("ground screen failed, inspection only".into());
    }
    let p: Profile = serde_json::from_value(plan["phone"].clone())?;
    if !matches!((p.width, p.height), (960, 540) | (1920, 1080)) || p.fps != 240. || frames == 0 {
        return Err("expected nonempty 540p or 1080p clip at 240 fps".into());
    }
    let c = &plan["camera"];
    if c["width"] != p.width
        || c["height"] != p.height
        || c.get("focal")
            .is_some_and(|v| v.as_f64() != Some(p.focal_px))
        || plan
            .get("frames")
            .is_some_and(|v| v.as_array().map(Vec::len) != Some(frames))
    {
        return Err("sharp and phone camera plans disagree".into());
    }
    for (key, expected) in [
        ("samples", p.samples as f64),
        ("fps", p.fps),
        ("exposure", p.exposure_s),
        ("readout", p.readout_s),
    ] {
        if plan.get(key).is_some_and(|q| q.as_f64() != Some(expected)) {
            return Err(format!("inconsistent plan {key}").into());
        }
    }
    let mut camera = Camera::new(
        p.clone(),
        plan["scene"]["seed"]
            .as_u64()
            .ok_or("expected scene seed")?,
    )?;
    let path = |i: usize, j: usize| source.join(format!("sharp-{i:03}-{j:02}.png"));
    let count = fs::read_dir(source)?
        .filter_map(|v| v.ok())
        .filter(|entry| {
            let s = entry.file_name();
            let s = s.to_string_lossy();
            s.starts_with("sharp-") && s.ends_with(".png")
        })
        .count();
    if frames.checked_mul(p.samples) != Some(count)
        || (0..frames).any(|i| (0..p.samples).any(|k| !path(i, k).is_file()))
    {
        return Err("missing or extra sharp PNGs".into());
    }
    let mapping = if let Some(path) = answers {
        let mut labels = load(path)?;
        for v in labels
            .as_object_mut()
            .ok_or("expected named answers")?
            .values_mut()
        {
            *v = mapped(&camera, v)?
        }
        Some(labels)
    } else {
        None
    };
    fs::create_dir_all(destination)?;
    let names = [
        "blind.mp4",
        "decoded.npy",
        "quality.json",
        "mapped_answers.json",
    ];
    if names
        .iter()
        .any(|s| destination.join(s).symlink_metadata().is_ok())
    {
        return Err("previous clip outputs in destination".into());
    }
    let mut images = Vec::new();
    for i in 0..frames {
        images.extend(camera.integrate(|k| image(&path(i, k), p.width, p.height))?)
    }
    let stage = tempfile::tempdir_in(destination)?;
    let mp4 = stage.path().join(names[0]);
    let decoded = h264_roundtrip(&images, p.width, p.height, p.fps, crf, Some(&mp4))?;
    let report = quality(&mp4, &p, &images, &decoded, crf)?;
    let shape = [frames as u64, p.height as u64, p.width as u64, 3];
    let mut writer = npyz::WriteOptions::<u8>::new()
        .default_dtype()
        .shape(&shape)
        .writer(BufWriter::new(File::create(stage.path().join(names[1]))?))
        .begin_nd()?;
    writer.extend(decoded.iter().copied())?;
    writer.finish()?;
    writeln!(
        File::create(stage.path().join(names[2]))?,
        "{}",
        serde_json::to_string_pretty(&report)?
    )?;
    if let Some(m) = mapping {
        writeln!(File::create(stage.path().join(names[3]))?, "{m}")?
    }
    for key in names {
        let src = stage.path().join(key);
        if src.is_file() {
            fs::hard_link(src, destination.join(key))?
        }
    }
    Ok(report)
}
