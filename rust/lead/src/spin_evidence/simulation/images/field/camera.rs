//! Signed sensor scan time from a reversing, rigid vertical edge.
use super::super::{err, Result};
use serde_json::{json, Value};
use std::{path::Path, process::Command};

#[derive(Default)]
pub struct Sweep {
    index: usize,
    samples: Vec<(usize, f64, f64)>,
}
fn line(points: &[(f64, f64)]) -> Result<(f64, f64, f64, f64)> {
    let n = points.len() as f64;
    let x = points.iter().map(|p| p.0).sum::<f64>() / n;
    let y = points.iter().map(|p| p.1).sum::<f64>() / n;
    let variance = points.iter().map(|(a, _)| (a - x).powi(2)).sum::<f64>();
    if !variance.is_finite() || variance <= 0. {
        return Err("degenerate edge fit".into());
    }
    let slope = points.iter().map(|(a, b)| (a - x) * (b - y)).sum::<f64>() / variance;
    let mid = y - x * slope;
    let ss = points
        .iter()
        .map(|(a, b)| (b - mid - a * slope).powi(2))
        .sum::<f64>();
    Ok((
        slope,
        mid,
        (ss / n).sqrt(),
        (ss / (n - 2.) / variance).sqrt(),
    ))
}
impl Sweep {
    pub fn observe<T: Copy + Into<f64>>(&mut self, pixels: &[T], w: usize, h: usize) -> Result<()> {
        if w < 20 || h < 3 || w.checked_mul(h) != Some(pixels.len()) {
            return Err("invalid grayscale geometry".into());
        }
        let index = self.index;
        self.index += 1;
        let mut points = Vec::with_capacity(35);
        let begin = 0.15 * h as f64;
        let step = (0.85 * h as f64 - begin) / 34.;
        for j in 0..35 {
            let y = (begin + j as f64 * step) as usize;
            let row = &pixels[y * w..(y + 1) * w];
            let base = |s: &[T]| s.iter().map(|&p| p.into()).sum::<f64>() / 10.;
            let black = base(&row[..10]);
            let contrast = base(&row[w - 10..]) - black;
            if contrast < 100. {
                return Ok(());
            }
            let center = row
                .iter()
                .map(|&p| 1. - (p.into() - black) / contrast)
                .sum::<f64>();
            points.push(((y as f64 + 0.5) / h as f64 - 0.5, center));
        }
        let (slope, mid, residual, _) = line(&points)?;
        if residual < 1.5 && mid > 0.2 * w as f64 && mid < 0.8 * w as f64 {
            self.samples.push((index, mid, slope));
        }
        Ok(())
    }
    pub fn estimate(&self, fps: f64) -> Result<Value> {
        let points = self
            .samples
            .windows(3)
            .filter_map(|s| {
                let delta = s[2].1 - s[0].1;
                (s[2].0 == s[0].0 + 2 && delta.abs() >= 6.).then_some((delta * fps / 2., s[1].2))
            })
            .collect::<Vec<_>>();
        if !fps.is_finite() || fps <= 0. || points.len() < 16 {
            return Err("insufficient moving edge samples".into());
        }
        let right = points.iter().filter(|p| p.0 > 0.).count();
        if right.min(points.len() - right) < 8 {
            return Err("move the edge in both directions".into());
        }
        let (duration, _, residual, uncertainty) = line(&points)?;
        if duration.abs() > 1. / fps || uncertainty > 0.00015 || residual > 1.5 {
            return Err("unstable fit, repeat in brighter light with a rigid edge".into());
        }
        let round = |x: f64| (x * 1000.).round_ties_even() / 1000.;
        Ok(
            json!({"samples":points.len(),"readout_ms":round(duration*1000.),"residual_px":round(residual)}),
        )
    }
}
pub fn measure(path: &Path) -> Result<Value> {
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-threads",
            "1",
            "-count_frames",
            "-show_entries",
            "stream=width,height,avg_frame_rate,nb_read_frames:stream_side_data=rotation",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(err)?;
    if !probe.status.success() {
        return Err("invalid calibration movie".into());
    }
    let data: Value = serde_json::from_slice(&probe.stdout).map_err(err)?;
    let stream = &data["streams"][0];
    let (n, d) = stream["avg_frame_rate"]
        .as_str()
        .and_then(|v| v.split_once('/'))
        .ok_or("missing frame rate")?;
    let fps = n.parse::<f64>().map_err(err)? / d.parse::<f64>().map_err(err)?;
    if !fps.is_finite() || (fps - 120.).abs().min((fps - 240.).abs()) > 1. {
        return Err("use the original 120 or 240 fps video".into());
    }
    let count = stream["nb_read_frames"]
        .as_str()
        .ok_or("missing frames")?
        .parse()
        .map_err(err)?;
    let [w, h]: [usize; 2] =
        serde_json::from_value(json!([stream["width"], stream["height"]])).map_err(err)?;
    let r = stream["side_data_list"][0]["rotation"]
        .as_i64()
        .unwrap_or(0)
        .rem_euclid(360);
    let (width, height) = match r {
        0 | 180 => (w, h),
        90 | 270 => (h, w),
        _ => return Err("invalid camera rotation".into()),
    };
    let mut sweep = Sweep::default();
    crate::spin_evidence::dual::capture::frames(
        path,
        0,
        count,
        w.checked_mul(h)
            .and_then(|n| n.checked_mul(3))
            .filter(|_| w <= 8192 && h <= 8192 && w > 0 && h > 0)
            .ok_or("invalid sensor size")?,
        |pixels| {
            let mut gray = vec![0; w * h];
            for (i, &[b, g, rgb]) in pixels.as_chunks::<3>().0.iter().enumerate() {
                let (x, y) = (i % w, i / w);
                let j = match r {
                    90 => (w - 1 - x) * h + y,
                    180 => w * h - 1 - i,
                    270 => (x + 1) * h - 1 - y,
                    _ => i,
                };
                gray[j] =
                    ((3735 * b as u32 + 19235 * g as u32 + 9798 * rgb as u32 + 16384) >> 15) as u8;
            }
            sweep.observe(&gray, width, height)
        },
    )?;
    sweep.estimate(fps)
}
pub fn run(args: &[String]) -> Result<()> {
    let [path] = args else {
        return Err("field-camera MOVIE".into());
    };
    println!("{}", measure(Path::new(path))?);
    Ok(())
}
#[test]
fn reversing_edge_preserves_sign_and_rejects_one_way_sweeps() -> Result<()> {
    for scan in [0.002, -0.0015] {
        let mut sweep = Sweep::default();
        for sign in [1., -1.] {
            for i in -12..=12 {
                let frame = (0..400 * 160)
                    .map(|k| {
                        let edge = 200.
                            + sign * 7. * i as f64
                            + (3. + sign * 7. * 240. * scan)
                                * (((k / 400) as f64 + 0.5) / 160. - 0.5);
                        ((k % 400) as f64 - edge + 0.5).clamp(0., 1.) * 200.
                    })
                    .collect::<Vec<_>>();
                sweep.observe(&frame, 400, 160)?;
            }
            if sign > 0. {
                assert!(sweep.estimate(240.).is_err());
            }
            sweep.observe(&vec![0u8; 160 * 400], 400, 160)?;
        }
        let result = sweep.estimate(240.)?;
        assert_eq!(result["readout_ms"], 1000. * scan);
        assert_eq!(result["samples"], 46);
        assert!(sweep.estimate(f64::NAN).is_err());
    }
    Ok(())
}
