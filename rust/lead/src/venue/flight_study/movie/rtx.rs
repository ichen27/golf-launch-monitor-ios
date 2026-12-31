//! Historical continuous-camera dataset adapter. Decode independently
//! encoded GOPs in event order. Opening labels is an explicit, separate step.
use super::{
    crops, digest, fs, json, list, number, read, string, write, Command, Path, Result, Stdio,
    Value, P, VIEWS,
};
use crate::{impact::contact::random::Rng, npz::Reader};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
    path::PathBuf,
};
mod pack;
pub use pack::{adapt, encode, ingest};

pub fn run(args: &[String]) -> Result<()> {
    const USAGE: &str = "usage: lead rtx-data ROOT [--new FILE | --first N --end N]";
    let [root, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let root = Path::new(root);
    if let [flag, file] = rest {
        if flag == "--new" {
            let source = Path::new(file);
            let stem = source.file_stem().and_then(|s| s.to_str()).ok_or(USAGE)?;
            let suffix = stem
                .get(stem.len().saturating_sub(2)..)
                .filter(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit()))
                .ok_or(USAGE)?;
            return ingest(root, source, suffix.parse()?);
        }
    }
    let (mut first, mut end) = (0usize, 39usize);
    let mut args = rest.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        match flag {
            "--first" => first = args.next().ok_or(USAGE)?.parse()?,
            "--end" => end = args.next().ok_or(USAGE)?.parse()?,
            _ => return Err(USAGE.into()),
        }
    }
    if first >= end || end > 39 {
        return Err("expected a nonempty subset of club00 through club38".into());
    }
    let (old, _) = sources(root)?;
    for i in first..end {
        ingest(root, &old.join(format!("captures/club{i:02}.npz")), i)?;
        println!("Packed {i}");
    }
    Ok(())
}
#[cfg(test)]
mod tests;

const SIDE: usize = 192;
const AREA: usize = SIDE * SIDE;
const SIZE: usize = AREA * 3;
const EXPOSURES: usize = 27;
pub const COUNTS: [(&str, usize); 3] = [("train", 1170), ("dev", 156), ("test", 234)];
pub fn count(split: &str) -> Result<usize> {
    COUNTS
        .iter()
        .find(|(s, _)| *s == split)
        .map(|(_, n)| *n)
        .ok_or_else(|| "invalid partition".into())
}
pub fn sources(root: &Path) -> Result<(PathBuf, PathBuf)> {
    let sources = read(&root.join("protocol/sources.json"))?;
    Ok((
        string(&sources["previous"])?.into(),
        string(&sources["phone"])?.into(),
    ))
}
pub fn settings(root: &Path, split: &str) -> Result<Value> {
    count(split)?;
    Ok(read(&root.join("settings").join(format!("{split}.json")))?)
}

pub fn labels(root: &Path, split: &str) -> Result<BTreeMap<String, Value>> {
    let n = count(split)?;
    if split == "test" && !root.join("predictions.json").is_file() {
        return Err("seal blind predictions before scoring".into());
    }
    let (previous, _) = sources(root)?;
    let folder = if split == "test" { root } else { &previous };
    let stamps = read(&root.join("protocol/targets.json"))?;
    let load = |suffix: &str| -> Result<Value> {
        let name = format!("{split}{suffix}.json");
        let path = root.join("keys").join(&name);
        if digest(&path)? != stamps[&name] {
            return Err("changed target file".into());
        }
        Ok(read(&path)?)
    };
    let metrics = load("-metrics")?;
    let mut result = BTreeMap::new();
    for truth in list(&load("")?)? {
        let id = string(&truth["id"])?;
        let mut row = truth.clone();
        row["event"] = metrics.get(id).ok_or("missing event metrics")?.clone();
        if result.insert(id.to_owned(), row).is_some() {
            return Err("duplicate label".into());
        }
    }
    for i in 0..39 {
        let file = folder.join("plans").join(format!("club{i:02}.json"));
        for shot in list(&read(&file)?["shots"])? {
            if let Some(target) = result.get_mut(string(&shot["id"])?) {
                if target.get("shot").is_some() {
                    return Err("duplicate shot metadata".into());
                }
                target["shot"] = shot.clone();
            }
        }
    }
    if result.len() != n || result.values().any(|r| r.get("shot").is_none()) {
        return Err("incomplete supervision".into());
    }
    Ok(result)
}

pub struct Indoor {
    pub rgb: Vec<u8>,
    pub center: P,
    pub radius: f64,
}
pub fn indoor(root: &Path, view: &str) -> Result<Indoor> {
    if !VIEWS.contains(&view) {
        return Err("unknown camera".into());
    }
    let folder = sources(root)?.1.join(view);
    let report = read(&folder.join("report.json"))?;
    let center = P::from_array(serde_json::from_value(report["setup_native"].clone())?);
    let radius = number(&report["response"]["source"]["radius_px"])?;
    let path = folder.join(if view == "lead" {
        "frames.gray"
    } else {
        "recorded.npz"
    });
    let supplement = read(&root.join("protocol/supplement.json"))?;
    let record = list(&supplement)?
        .iter()
        .find(|r| r["modality"] == "rendered" && r["view"] == view)
        .ok_or("no indoor capture")?;
    if digest(&path)? != record["asset_sha256"] {
        return Err("changed indoor capture".into());
    }
    if view == "lead" {
        let center = (center - 0.5) / 2.;
        let origin = center.map(f64::round_ties_even) - 96.;
        if origin.min_element() < 0. || origin.x > 768. || origin.y > 348. {
            return Err("indoor setup outside frame".into());
        }
        let mut file = fs::File::open(&path)?;
        if file.metadata()?.len() != 176 * 960 * 540 {
            return Err("expected 176 native frames".into());
        }
        let mut frame = vec![0; 960 * 540];
        let mut rgb = Vec::with_capacity(176 * SIZE);
        for _ in 0..176 {
            file.read_exact(&mut frame)?;
            for y in 0..SIDE {
                let start = (origin.y as usize + y) * 960 + origin.x as usize;
                for &level in &frame[start..start + SIDE] {
                    rgb.extend_from_slice(&[level; 3]);
                }
            }
        }
        Ok(Indoor {
            rgb,
            center: center - origin,
            radius: radius / 2.,
        })
    } else {
        let [x, y, side] = crops::crop_box(view, (center - 0.5) / 2.)?;
        let mut xy = (center - P::new(x as f64, y as f64) + 0.5) * 192. / side as f64 - 0.5;
        if view == "behind" {
            xy = P::new(191. - xy.y, xy.x);
        }
        let (shape, rgb) = Reader::open(&path)?.bytes("pixels")?;
        if shape != [176, 192, 192, 3] {
            return Err("missing incident frames".into());
        }
        Ok(Indoor {
            rgb,
            center: xy,
            radius: radius * 192. / side as f64,
        })
    }
}
pub fn verify(file: &Path) -> Result<Value> {
    let manifest = read(&file.with_extension("json"))?;
    if digest(file)? != manifest["sha256"] {
        return Err("video changed".into());
    }
    Ok(manifest)
}

// The archived decoder used limited-range BT.601 with Q13 coefficients.
// Truncate each contribution to half steps before rounding the final sum.
// Requesting rgb24 from newer FFmpeg builds can move an empty-scene peak.
fn historical_rgb(yuv: &[u8], rgb: &mut [u8]) {
    let (y, chroma) = yuv.split_at(AREA);
    let (u, v) = chroma.split_at(AREA / 4);
    for (i, pixel) in rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let j = i / (2 * SIDE) * (SIDE / 2) + (i % SIDE) / 2;
        let luma = ((i32::from(y[i]) - 16) * 9539) >> 12;
        let u = i32::from(u[j]) - 128;
        let v = i32::from(v[j]) - 128;
        let colors = [
            (v * 13075) >> 12,
            ((u * -3209) >> 12) + ((v * -6660) >> 12),
            (u * 16525) >> 12,
        ];
        *pixel = colors.map(|c| ((luma + c + 1) >> 1).clamp(0, 255) as u8);
    }
}

/// Require native dimensions and rate, and consume exactly the sealed
/// number of frames. Each call receives one complete, independent RGB clip.
pub fn decode(file: &Path, mut consume: impl FnMut(&str, &str, &[u8]) -> Result<()>) -> Result<()> {
    let info = verify(file)?;
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,avg_frame_rate,pix_fmt",
            "-of",
            "json",
        ])
        .arg(file)
        .output()?;
    let metadata: Value = serde_json::from_slice(&probe.stdout)?;
    let stream = &metadata["streams"][0];
    let (num, den) = string(&stream["avg_frame_rate"])?
        .split_once('/')
        .ok_or("missing frame rate")?;
    let fps = num.parse::<f64>()? / den.parse::<f64>()?;
    if !probe.status.success()
        || stream["width"] != SIDE
        || stream["height"] != SIDE
        || stream["pix_fmt"] != "yuv420p"
        || !fps.is_finite()
        || (fps - 240.).abs() > 0.01
    {
        return Err("expected 240 Hz 192 x 192 YUV420p video".into());
    }
    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-noautorotate",
            "-threads",
            "1",
            "-i",
        ])
        .arg(file)
        .args([
            "-map",
            "0:v:0",
            "-fps_mode",
            "passthrough",
            "-filter_threads",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "yuv420p",
            "-threads",
            "1",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .spawn()?;
    let mut block = vec![0; EXPOSURES * SIZE];
    let mut planar = vec![0; SIZE / 2];
    let result = (|| -> Result<()> {
        let mut stdout = child.stdout.take().ok_or("no video output")?;
        for entry in list(&info["entries"])? {
            let [token, view, _] = list(entry)? else {
                return Err("invalid clip receipt".into());
            };
            for frame in block.as_chunks_mut::<SIZE>().0 {
                stdout.read_exact(&mut planar)?;
                historical_rgb(&planar, frame);
            }
            consume(string(token)?, string(view)?, &block)?;
        }
        if stdout.read(&mut [0; 1])? != 0 {
            return Err("trailing exposure".into());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    if !status.success() {
        return Err("incomplete video".into());
    }
    Ok(())
}

pub fn clips(
    root: &Path,
    split: &str,
    mut consume: impl FnMut(&str, &str, &[u8]) -> Result<()>,
) -> Result<()> {
    let n = count(split)?;
    let mut seen = BTreeSet::new();
    for i in 0..39 {
        decode(
            &root
                .join("video")
                .join(split)
                .join(format!("club{i:02}.mp4")),
            |token, view, bytes| {
                if !VIEWS.contains(&view) || !seen.insert((token.to_owned(), view.to_owned())) {
                    return Err("repeated or unknown camera".into());
                }
                consume(token, view, bytes)
            },
        )?;
    }
    if seen.len() != 3 * n {
        return Err("missing clips".into());
    }
    Ok(())
}
