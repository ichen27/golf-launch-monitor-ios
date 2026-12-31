//! Estimate mounting geometry and signed scan time independently of any shot.
use super::{capture, scene::number, session::read, study::percentile, Path, Result, Value};
use crate::{impact::contact::random::Rng, spin_evidence::delivery::median};
use glam::{DMat3 as M, DVec2 as P, DVec3 as V};
use serde_json::json;
use std::{
    f64::consts::{PI, TAU},
    fs,
};

mod geometry;
pub(crate) use geometry::eigen;
pub use geometry::{geometry, project, Mark};

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn phase(times: &[f64], profiles: &[Vec<f64>], hz: f64) -> Result<(f64, f64)> {
    let n = times.len() as f64;
    let count = profiles[0].len();
    let mut gram = M::ZERO;
    let mut rhs = vec![V::ZERO; count];
    let mut sum_sq = vec![0.; count];
    for (&t, profile) in times.iter().zip(profiles) {
        let (s, c) = (TAU * hz * (t - times[0])).sin_cos();
        let row = V::new(1., c, s);
        gram += M::from_cols(row, row * c, row * s);
        for ((v, sq), &x) in rhs.iter_mut().zip(&mut sum_sq).zip(profile) {
            *v += row * x;
            *sq += x * x;
        }
    }
    let eig = eigen(gram.to_cols_array_2d());
    if eig[0].0 <= 0. || eig[2].0 > 16. * eig[0].0 {
        return Err("too little temporal phase diversity".into());
    }
    let inverse = gram.inverse();
    let (mut magnitude, mut residual, mut phase) = (vec![], vec![], Vec::<f64>::new());
    for (v, sq) in rhs.into_iter().zip(sum_sq) {
        let fit = inverse * v;
        magnitude.push(fit.y.hypot(fit.z));
        let variance = sq / n - (v.x / n).powi(2);
        residual.push((sq - fit.dot(v)) / (n * variance.max(1e-6)));
        let mut a = (-fit.z).atan2(fit.y);
        if let Some(&last) = phase.last() {
            a += TAU * ((last - a) / TAU).round_ties_even();
        }
        phase.push(a);
    }
    if percentile(magnitude, 0.05)? < 8. || percentile(residual, 0.95)? > 0.2 {
        return Err("weak or irregular illumination".into());
    }
    let row = |i: usize| (i as f64 + 0.5) / count as f64 - 0.5;
    let intercept = phase.iter().sum::<f64>() / count as f64;
    let slope = phase
        .iter()
        .enumerate()
        .map(|(i, p)| row(i) * p)
        .sum::<f64>()
        / (0..count).map(|i| row(i).powi(2)).sum::<f64>();
    let rms = (phase
        .iter()
        .enumerate()
        .map(|(i, p)| (p - intercept - row(i) * slope).powi(2))
        .sum::<f64>()
        / count as f64)
        .sqrt();
    if !rms.is_finite() || rms > 0.12 {
        return Err("phase varies nonlinearly over the sensor".into());
    }
    Ok((slope / (TAU * hz), rms))
}

pub fn timing(
    times: &[f64],
    rows: &[Vec<f64>],
    hz: f64,
    fps: f64,
    portrait: bool,
) -> Result<Value> {
    let dt = times.windows(2).map(|q| q[1] - q[0]).collect::<Vec<_>>();
    if times.len() < 64
        || times.len() != rows.len()
        || rows[0].len() < 128
        || rows
            .iter()
            .any(|r| r.len() != rows[0].len() || r.iter().any(|x| !x.is_finite()))
        || !matches!(fps, 120. | 240.)
        || times.iter().any(|v| !v.is_finite())
        || !(100.0..=1000.).contains(&hz)
        || dt.iter().any(|v| *v <= 0.)
        || (median(dt.clone()).unwrap() * fps - 1.).abs() > 0.03
    {
        return Err("invalid timing trace, clock or cadence".into());
    }
    let n = times.len() / 2;
    let (a, _) = phase(&times[..n], &rows[..n], hz)?;
    let (b, _) = phase(&times[n..], &rows[n..], hz)?;
    let (delay, scatter) = phase(times, rows, hz)?;
    if delay.abs() > 1.05 / fps || (a - b).abs() > 1e-4 {
        return Err("unphysical scan or inconsistent halves".into());
    }
    Ok(
        json!({"scanSeconds":delay,"scanAxis":if portrait{"-x"}else{"+y"},"splitDifferenceUs":(a-b).abs()*1e6,
        "phaseRmsRad":scatter,"sampledFrames":times.len(),"gaps":dt.iter().filter(|&&v|v>1.5/fps).count()}),
    )
}

fn dimensions(meta: &Value) -> Result<[usize; 2]> {
    let capture = &meta["capture"];
    let w = capture["width"]
        .as_u64()
        .filter(|&x| (4..=8192).contains(&x))
        .ok_or("invalid capture width")?;
    let h = capture["height"]
        .as_u64()
        .filter(|&x| (1..w).contains(&x))
        .ok_or("invalid capture height")?;
    Ok([w as usize, h as usize])
}

pub fn still(folder: &Path, frame: usize, path: &Path) -> Result<()> {
    let d = capture::read_metadata(folder)?;
    let [w, h] = dimensions(&d)?;
    let portrait = d["mount"] == "portrait";
    let (width, height) = if portrait { (h, w) } else { (w, h) };
    let mut rgb = vec![0; w * h * 3];
    capture::sensor_frames(folder, &d, frame, 1, |bgr| {
        for (i, &[b, g, r]) in bgr.as_chunks::<3>().0.iter().enumerate() {
            let j = if portrait {
                (i % w) * h + h - 1 - i / w
            } else {
                i
            };
            rgb[j * 3..j * 3 + 3].copy_from_slice(&[r, g, b]);
        }
        Ok(())
    })?;
    let mut encoder = png::Encoder::new(
        fs::File::create_new(path).map_err(error)?,
        width as u32,
        height as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut file = encoder.write_header().map_err(error)?;
    file.write_image_data(&rgb).map_err(error)?;
    file.finish().map_err(error)
}

pub fn calibrate(path: &Path) -> Result<Value> {
    let setup = read(path)?;
    let parent = path.parent().ok_or("missing setup directory")?;
    let resolve = |key: &str| {
        parent
            .join(setup[key].as_str().ok_or("missing calibration recording")?)
            .canonicalize()
            .map_err(error)
    };
    let board = resolve("board")?;
    let lamp = resolve("lamp")?;
    let a = capture::read_metadata(&board)?;
    let b = capture::read_metadata(&lamp)?;
    let c = &a["capture"];
    let focal = number(&a, "focalPixels")?;
    if board == lamp
        || a["mount"] != b["mount"]
        || c["camera"].is_null()
        || ["width", "height", "fps", "camera"]
            .iter()
            .any(|k| c[k] != b["capture"][k])
        || (focal / number(&b, "focalPixels")? - 1.).abs() > 0.005
    {
        return Err("use separate takes at the same mount, camera and format".into());
    }
    let portrait = a["mount"] == "portrait";
    let [w, h] = dimensions(&a)?;
    let size = if portrait { [h, w] } else { [w, h] };
    let marks: Vec<Mark> = serde_json::from_value(setup["marks"].clone()).map_err(error)?;
    let checks: Vec<Mark> = serde_json::from_value(setup["checks"].clone()).map_err(error)?;
    let alignment = geometry(size, focal, &marks, &checks)?;
    let start = setup["firstFrame"].as_u64().ok_or("invalid first frame")? as usize;
    let clock: Vec<f64> = serde_json::from_value(b["clock"]["seconds"].clone()).map_err(error)?;
    let times = clock
        .get(start..clock.len().min(start.saturating_add(96)))
        .ok_or("invalid first frame")?;
    let mut rows = vec![];
    let margin = w / 4;
    capture::sensor_frames(&lamp, &b, start, times.len(), |frame| {
        rows.push(
            frame
                .chunks_exact(w * 3)
                .map(|line| {
                    let profile = &line[3 * margin..3 * (w - margin)];
                    profile
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|v| v[1] as f64)
                        .sum::<f64>()
                        / (w - 2 * margin) as f64
                })
                .collect::<Vec<_>>(),
        );
        Ok(())
    })?;
    let scan = timing(
        times,
        &rows,
        number(&setup, "frequencyHz")?,
        number(c, "fps")?,
        portrait,
    )?;
    Ok(
        json!({"mount":a["mount"],"displaySize":size,"focalPixels":focal,"camera":c["camera"],"fps":c["fps"],
        "frequencyHz":setup["frequencyHz"],"alignment":alignment,"timing":scan}),
    )
}

pub fn trial(n: usize, seed: u64) -> Result<Value> {
    if n == 0 {
        return Err("expected a positive sample count".into());
    }
    let mut rng = Rng::new(seed);
    let marks = [
        [-0.5, -0.34],
        [-0.5, 0.34],
        [0., -0.34],
        [0., 0.34],
        [0.5, -0.34],
        [0.5, 0.34],
        [-0.24, -0.11],
        [0.21, 0.16],
    ];
    let checks = [[-0.45, 0.], [0.45, 0.]];
    let mut report = json!({});
    for portrait in [false, true] {
        let dims = if portrait { [1080, 1920] } else { [1920, 1080] };
        let center = (P::from_array(dims.map(|v| v as f64)) - P::ONE) / 2.;
        let mut errors = vec![];
        for i in 0..n {
            let heading = (if portrait { 0. } else { -18. }) + (-2. + 4. * rng.uniform());
            let pitch = (if portrait { -3. } else { -16. }) + (-0.5 + rng.uniform());
            let (s, c) = heading.to_radians().sin_cos();
            let radius = (if portrait { 2.5 } else { 1.86 }) + (-0.03 + 0.06 * rng.uniform());
            let h = (if portrait { 0.90 } else { 0.89 }) + (-0.02 + 0.04 * rng.uniform());
            let side = V::new(-s, c, 0.);
            let eye =
                V::new(-radius * c, -radius * s, h) - side * (if portrait { 0.48 } else { 0. });
            let front = V::new(c, s, pitch.to_radians().tan()).normalize();
            let r = M::from_cols(side, front.cross(side), front).transpose();
            let hz = 317.;
            let times = (0..96)
                .map(|t| {
                    t as f64 / 239.5 + 1e-5 * rng.normal() + if t >= 40 { 1. / 239.5 } else { 0. }
                })
                .collect::<Vec<_>>();
            let delay = (if i % 2 == 0 { 1. } else { -1. }) * (0.0017 + 0.0024 * rng.uniform());
            let offset = -PI + TAU * rng.uniform();
            let phase = PI * hz * 0.001;
            let rows = times
                .iter()
                .map(|t| {
                    (0..256)
                        .map(|j| {
                            let y = j as f64 / 256.;
                            (115.
                                + 15. * y
                                + 55. * phase.sin() / phase
                                    * (TAU * hz * (t + y * delay) + offset).cos()
                                + 4. * rng.normal())
                            .round_ties_even()
                        })
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            let clock = times
                .iter()
                .map(|t| (t * 60000.).round_ties_even() / 60000.)
                .collect::<Vec<_>>();
            let Ok(scan) = timing(&clock, &rows, hz, 240., portrait) else {
                continue;
            };
            let f = 1354.5;
            let focal = f * (0.998 + 0.004 * rng.uniform());
            let mut pixels = |points: &[[f64; 2]]| {
                points
                    .iter()
                    .map(|&p| {
                        let q = P::from_array(p) - P::Y * (if portrait { 0.25 } else { 0. });
                        let v = project(q, eye, r, f, center);
                        [
                            q.x,
                            q.y,
                            v.x + 0.75 * rng.normal(),
                            v.y + 0.75 * rng.normal(),
                        ]
                    })
                    .collect::<Vec<_>>()
            };
            let Ok(fit) = geometry(dims, focal, &pixels(&marks), &pixels(&checks)) else {
                continue;
            };
            let fitted =
                V::from_array(serde_json::from_value(fit["eyeMeters"].clone()).map_err(error)?);
            errors.push([
                (number(&scan, "scanSeconds")? - delay).abs() * 1e6,
                (number(&fit, "headingDeg")? - heading).abs(),
                fitted.distance(eye) * 1000.,
            ]);
        }
        let mut stats = json!({});
        if !errors.is_empty() {
            for (i, key) in ["readoutUs", "headingDeg", "positionMm"]
                .into_iter()
                .enumerate()
            {
                let col = errors.iter().map(|row| row[i]).collect::<Vec<_>>();
                stats[key] = json!({"mean":col.iter().sum::<f64>()/col.len() as f64,"p95":percentile(col,0.95)?});
            }
        }
        report[if portrait {
            "portraitTrailArm"
        } else {
            "landscape18"
        }] = json!({"attempts":n,"accepted":errors.len(),"errors":stats});
    }
    Ok(report)
}

pub fn run(args: &[String]) -> Result<()> {
    let report =
        match args {
            [action, folder, frame, out] if action == "still" => {
                return still(
                    Path::new(folder),
                    frame.parse().map_err(error)?,
                    Path::new(out),
                )
            }
            [action, path] if action == "fit" => calibrate(Path::new(path))?,
            [action] if action == "trial" => trial(60, 613)?,
            _ => return Err(
                "expected whole-calibration (trial | fit SETUP_JSON | still FOLDER FRAME NEW_PNG)"
                    .into(),
            ),
        };
    println!("{}", serde_json::to_string_pretty(&report).map_err(error)?);
    Ok(())
}

#[cfg(test)]
mod tests;
