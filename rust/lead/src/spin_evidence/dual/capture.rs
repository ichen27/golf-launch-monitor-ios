//! Shared FullSwings sidecar and native sensor decoding. A caller that needs
//! upright pixels is responsible for applying the display transform once.
use super::{fs, Path, Result, Value};
use std::{
    io::Read,
    process::{Command, Stdio},
};

/// Resolve the complete historical engine picker. Models with a narrower
/// training matrix must check membership separately.
pub fn club_name(label: &str) -> Result<String> {
    let mut key = label.trim().to_ascii_lowercase().replace(' ', "");
    for (long, short) in [
        ("wood", "w"),
        ("hybrid", "h"),
        ("iron", "i"),
        ("pitchingwedge", "pw"),
        ("gapwedge", "gw"),
        ("sandwedge", "sw"),
        ("lobwedge", "lw"),
    ] {
        key = key.replace(long, short);
    }
    let explicit = (44..=64).step_by(2).map(|loft| {
        let group = match loft {
            ..=48 => "PW",
            49..=52 => "GW",
            53..=56 => "SW",
            _ => "LW",
        };
        format!("{group}{loft}°")
    });
    crate::portrait::clubs()
        .into_iter()
        .map(|(name, _)| name)
        .chain(["6W", "8W", "8H", "9H", "50°", "56°", "60°"].map(str::to_string))
        .chain(explicit)
        .find(|name| name.eq_ignore_ascii_case(&key))
        .ok_or_else(|| format!("unsupported club {label}"))
}

pub fn native_club(label: &str) -> Result<String> {
    let name = club_name(label)?;
    for (suffix, kind) in [('W', "wood"), ('H', "hybrid"), ('i', "iron")] {
        if let Some(number) = name
            .strip_suffix(suffix)
            .filter(|s| s.parse::<u8>().is_ok())
        {
            return Ok(format!("{number} {kind}"));
        }
    }
    if name.ends_with('°') && matches!(name.get(..2), Some("PW" | "GW" | "SW" | "LW")) {
        return Ok(format!("{} {}", &name[..2], &name[2..]));
    }
    Ok(name)
}

pub fn read_metadata(folder: &Path) -> Result<Value> {
    let d: Value =
        serde_json::from_slice(&fs::read(folder.join("capture.json")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let c = &d["capture"];
    if d.get("mountChanged").is_some_and(|v| v != false)
        || d.get("interrupted").is_some_and(|v| v != false)
        || !matches!(d["mount"].as_str(), Some("portrait" | "landscape"))
        || d["clock"]["seconds"].as_array().is_none_or(Vec::is_empty)
        || c["width"].as_u64().unwrap_or(0) <= c["height"].as_u64().unwrap_or(u64::MAX)
    {
        return Err("need an uninterrupted FullSwings take with verified timestamps".into());
    }
    Ok(d)
}

/// Stream native landscape BGR frames without seeking by nominal frame rate.
/// Decoding by index preserves dropped-frame gaps before the requested burst.
pub fn sensor_frames(
    folder: &Path,
    metadata: &Value,
    start: usize,
    count: usize,
    consume: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    let capture = &metadata["capture"];
    let bytes = capture["width"]
        .as_u64()
        .zip(capture["height"].as_u64())
        .and_then(|(w, h)| w.checked_mul(h))
        .filter(|&n| n > 0 && n <= 8192 * 8192)
        .ok_or("invalid native sensor dimensions")? as usize
        * 3;
    if count == 0
        || start.checked_add(count).is_none_or(|n| {
            metadata["clock"]["seconds"]
                .as_array()
                .is_none_or(|times| n > times.len())
        })
    {
        return Err("not enough frames in capture".into());
    }
    frames(&folder.join("swing.mov"), start, count, bytes, consume)
}

/// Stream a fixed-length BGR24 window in native sensor order. Callers must
/// first verify the media dimensions and timestamps against their manifest.
pub fn frames(
    path: &Path,
    start: usize,
    count: usize,
    bytes: usize,
    consume: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    formatted_frames(path, start, count, bytes, "bgr24", consume)
}

pub(crate) fn formatted_frames(
    path: &Path,
    start: usize,
    count: usize,
    bytes: usize,
    format: &str,
    mut consume: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    let mut process = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-threads",
            "2",
            "-noautorotate",
            "-i",
        ])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-vf",
            &format!("trim=start_frame={start}"),
            "-fps_mode",
            "passthrough",
            "-frames:v",
            &count.to_string(),
            "-pix_fmt",
            format,
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start ffmpeg: {e}"))?;
    let decoded: Result<()> = (|| {
        let mut video = process.stdout.take().ok_or("missing decoder output")?;
        let mut frame = vec![0; bytes];
        for _ in 0..count {
            video
                .read_exact(&mut frame)
                .map_err(|_| "not enough native frames")?;
            consume(&frame)?;
        }
        if video.read(&mut [0]).map_err(|e| e.to_string())? != 0 {
            return Err("unexpected sensor dimensions".into());
        }
        Ok(())
    })();
    if decoded.is_err() {
        let _ = process.kill();
    }
    let status = process.wait().map_err(|e| e.to_string())?;
    decoded?;
    if !status.success() {
        return Err("cannot decode the native sensor frames".into());
    }
    Ok(())
}
