//! Fixed setup-conditioned RGB crops shared by camera export and recorded replay.
use super::{list, string, Command, Frame, Path, Result, Value, P};
use crate::npz::Writer;
const SIDE: usize = 192;

pub fn crop_box(view: &str, setup: P) -> Result<[usize; 3]> {
    let (side, target) = match view {
        "behind" => (300., P::new(108., 95.)),
        "trail" => (384., P::new(90., 114.)),
        _ => return Err("expected a Behind or Trail movie".into()),
    };
    let origin =
        2. * (setup + 0.5 - (target + 0.5) * (side / (2. * SIDE as f64))).map(f64::round_ties_even);
    if !origin.is_finite()
        || origin.min_element() < 0.
        || origin.x > 1920. - side
        || origin.y > 1080. - side
    {
        return Err("setup crop leaves the frame".into());
    }
    Ok([origin.x as usize, origin.y as usize, side as usize])
}

/// Integrate source pixel footprints before applying the portrait rotation.
pub(super) fn append(frame: &Frame, [x, y, side]: [usize; 3], portrait: bool, out: &mut Vec<u8>) {
    let start = out.len();
    out.resize(start + SIDE * SIDE * 3, 0);
    let weights = (0..SIDE)
        .map(|i| {
            let left = i * side;
            let right = left + side;
            (left / SIDE..right.div_ceil(SIDE))
                .map(|j| {
                    (
                        j,
                        ((SIDE * (j + 1)).min(right) - (j * SIDE).max(left)) as u32,
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let scale = (side * side) as u32;
    for (v, ys) in weights.iter().enumerate() {
        for (u, xs) in weights.iter().enumerate() {
            let mut sums = [0u32; 3];
            for &(j, wy) in ys {
                for &(i, wx) in xs {
                    let pixel = frame.pixels[(y + j) * frame.width + x + i];
                    for (s, p) in sums.iter_mut().zip(pixel) {
                        *s += wx * wy * p as u32;
                    }
                }
            }
            let index = if portrait {
                u * SIDE + SIDE - 1 - v
            } else {
                v * SIDE + u
            };
            let value = sums.map(|s| {
                if side == 384 {
                    ((s + scale / 2) / scale) as u8
                } else {
                    (s as f64 / scale as f64).round_ties_even() as u8
                }
            });
            out[start + 3 * index..start + 3 * index + 3].copy_from_slice(&value);
        }
    }
}
pub fn clock(probe: &Value, expected: &[f64]) -> Result<Vec<f64>> {
    let [stream] = list(&probe["streams"])? else {
        return Err("expected native encoded sensor pixels".into());
    };
    if stream["width"] != 1920 || stream["height"] != 1080 {
        return Err("expected a 1920 by 1080 movie".into());
    }
    let mut times = list(&probe["packets"])?
        .iter()
        .map(|p| -> Result<f64> {
            let v = &p["pts_time"];
            Ok(if let Some(x) = v.as_f64() {
                x
            } else {
                string(v)?.parse()?
            })
        })
        .collect::<Result<Vec<_>>>()?;
    times.sort_unstable_by(f64::total_cmp);
    let ordered = |t: &[f64]| t.iter().all(|v| v.is_finite()) && t.windows(2).all(|v| v[1] > v[0]);
    if times.len() != expected.len() || times.len() < 2 || !ordered(&times) || !ordered(expected) {
        return Err("missing, duplicate or unordered camera timestamps".into());
    }
    let offsets = expected.iter().map(|v| v - expected[0]).collect::<Vec<_>>();
    if offsets
        .iter()
        .zip(&times)
        .any(|(&offset, &t)| !offset.is_finite() || (offset - (t - times[0])).abs() > 1.1e-6)
    {
        return Err("movie timestamps disagree with acquisition clock".into());
    }
    Ok(offsets)
}
pub fn decode(path: &Path, view: &str, setup: P, expected: &[f64]) -> Result<(Vec<u8>, Vec<f64>)> {
    let path = path.canonicalize()?;
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height:packet=pts_time",
            "-of",
            "json",
        ])
        .arg(&path)
        .output()?;
    if !probe.status.success() {
        return Err("could not inspect camera timestamps".into());
    }
    let times = clock(&serde_json::from_slice(&probe.stdout)?, expected)?;
    let [x, y, side] = crop_box(view, setup)?;
    let mut filter = format!("crop={side}:{side}:{x}:{y},scale=192:192:flags=area");
    if view == "behind" {
        filter.push_str(",transpose=clock");
    }
    let result = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-filter_threads",
            "1",
            "-threads",
            "1",
            "-noautorotate",
            "-i",
        ])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-vf",
            &filter,
            "-fps_mode",
            "passthrough",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ])
        .output()?;
    if !result.status.success() || result.stdout.len() != times.len() * SIDE * SIDE * 3 {
        return Err("decoder dropped or inserted frames".into());
    }
    Ok((result.stdout, times))
}
pub fn save(path: &Path, data: &[u8], times: &[f64]) -> Result<()> {
    let mut archive = Writer::create(path)?;
    archive.bytes("pixels", &[times.len(), SIDE, SIDE, 3], data)?;
    archive.floats("times", times)?;
    Ok(archive.finish()?)
}
