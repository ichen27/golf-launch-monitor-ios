//! Historical high Close Trail mount. One 26-window group contains 12
//! strikes and one whiff for each club. Keep standard Trail separate.
use super::*;
use crate::spin_evidence::dual::{
    engine::render::appearance,
    scene::{Frame, Renderer},
};
use std::{
    io::{BufRead, Write},
    process::{Command, Stdio},
};
pub mod fit;
pub mod score;
#[cfg(test)]
mod tests;
const W: usize = 960;
const H: usize = 540;
const EXPOSURE: f64 = 1. / 6000.;
pub struct Trial {
    pub camera: Camera,
    pub calibration: [f64; 4],
    pub truth: Value,
    swing: Swing,
    frame: Frame,
    impact: f64,
    rng: Rng,
}

pub fn prepare(index: u32, split: &str) -> Result<Trial> {
    let start = match split {
        "train" => 26_000,
        "dev" => 52_000,
        "test" => 78_000,
        _ => return Err("unknown Close Trail split".into()),
    };
    if index >= 10_000 {
        return Err("index outside Close Trail split".into());
    }
    let (swing, mut truth) = trial(start + index)?;
    let seed = truth["seed"].as_u64().ok_or("missing strike seed")? as u32;
    let mut rng = Rng::from_words([seed, 75120, 0, 0]);
    let mut jitter =
        |p: [f64; 3], r: f64| V::from_array(p.map(|x| x + (-r + 2. * r * rng.uniform())));
    let eye = jitter([-0.10, 0.75, 1.2], 0.02);
    let aim = jitter([0.16, 0., 0.17], 0.015);
    let focal = 710. + 30. * rng.uniform();
    let delta = aim - eye;
    let f = delta.normalize();
    let right = V::Z.cross(f).normalize();
    let camera = Camera {
        eye,
        matrix: M::from_cols(right, f.cross(right), f).transpose(),
        focal,
        width: W,
        height: H,
        readout: 0.0027 + 0.0006 * rng.uniform(),
    };
    let yaw = delta.x.atan2(-delta.y).to_degrees();
    let tilt = (-delta.z).atan2(delta.x.hypot(delta.y)).to_degrees();
    let fov = 2. * (480. / focal).atan().to_degrees();
    let [x, y, _] = camera.project(swing.origin);
    let calibration = [
        fov,
        tilt,
        x + (-3. + 6. * rng.uniform()),
        y + (-3. + 6. * rng.uniform()),
    ];
    let impact = (34. + rng.uniform()) / 240.;
    let light = ["day", "cool", "warm", "dim", "bright", "shade"][rng.index(6)];
    truth.as_object_mut().unwrap().extend(json!({"split":split,"index":index,"light":light,"impact":impact,
        "yaw":yaw,"tilt":tilt,"eye":eye.to_array(),"aim":aim.to_array(),"focal":focal,"readout":camera.readout,"exposure":EXPOSURE}).as_object().unwrap().clone());
    if truth["miss"] == true {
        truth["shot"] = json!([0., 0., 0., 0., 0.]);
    }
    let frame = Frame {
        seed,
        indoor: true,
        exposure: EXPOSURE,
        marking: 6,
        shaft_length: num(&truth["length"])?,
        appearance: appearance("white", light, &mut rng)?.0,
        clutter: rng.index(3) as i32,
        ..Default::default()
    };
    Ok(Trial {
        camera,
        calibration,
        truth,
        swing,
        frame,
        impact,
        rng,
    })
}
// OpenCV's three-tap sigma 0.6 kernel, with reflected edges and one
// fixed-point rounding after both passes.
fn gray(pixels: &[[u8; 4]]) -> Result<Vec<u8>> {
    if pixels.len() != W * H {
        return Err("unexpected Close Trail image size".into());
    }
    let luma: Vec<u32> = pixels
        .iter()
        .map(|&[r, g, b, _]| (9798 * r as u32 + 19235 * g as u32 + 3735 * b as u32 + 16384) >> 15)
        .collect();
    let pass = |v: &[u32], stride: usize, limit: usize| -> Vec<u32> {
        (0..W * H)
            .map(|i| {
                let k = (i / stride) % limit;
                let a = if k == 0 { i + stride } else { i - stride };
                let b = if k == limit - 1 {
                    i - stride
                } else {
                    i + stride
                };
                43 * (v[a] + v[b]) + 170 * v[i]
            })
            .collect()
    };
    Ok(pass(&pass(&luma, 1, W), W, H)
        .into_iter()
        .map(|v| ((v + 32768) >> 16) as u8)
        .collect())
}

impl Trial {
    pub fn header(&self) -> [f64; 7] {
        let [fov, tilt, x, y] = self.calibration;
        [
            60.,
            240.,
            fov,
            tilt,
            x,
            y,
            f64::from(self.truth["club"] == "Driver"),
        ]
    }
    pub fn stream(&mut self, renderer: &Renderer, output: &mut impl Write) -> Result<()> {
        let image = |t, plate| {
            gray(&renderer.frame(
                &self.camera,
                &self.swing,
                t,
                Frame {
                    address_plate: plate,
                    samples: if plate.is_some() { 1 } else { 3 },
                    ..self.frame
                },
            )?)
        };
        let still = image(0., Some(true))?;
        let empty = if self.truth["miss"] == true {
            still.clone()
        } else {
            image(0., Some(false))?
        };
        let sigma = if self.truth["light"] == "dim" { 5. } else { 3. };
        let grain: Vec<_> = (0..604 * 1024)
            .map(|_| (self.rng.normal() * sigma) as i8)
            .collect();
        let mut pixels = vec![0; W * H];
        for k in 0..60 {
            let (top, left) = (self.rng.index(65), self.rng.index(65));
            let frame;
            let source = if k < 28 {
                &still
            } else if k <= 41 {
                frame = image(k as f64 / 240. - self.impact, None)?;
                &frame
            } else {
                &empty
            };
            for (y, row) in pixels.as_chunks_mut::<W>().0.iter_mut().enumerate() {
                let offset = (top + y) * 1024 + left;
                for ((p, &v), &noise) in row.iter_mut().zip(&source[y * W..]).zip(&grain[offset..])
                {
                    *p = v.saturating_add_signed(noise);
                }
            }
            output.write_all(&pixels).map_err(err)?;
        }
        Ok(())
    }
}
/// Send only the seven capture values and the uncompressed pixels to
/// the original Swift estimator. Join reference information afterwards.
pub fn collect(
    binary: &Path,
    out: &Path,
    split: &str,
    first: u32,
    blocks: u32,
    model: Option<&Path>,
) -> Result<()> {
    let end = first
        .checked_add(blocks)
        .filter(|&end| blocks > 0 && end <= 10000 / 26)
        .ok_or("expected complete groups of 26")?;
    if !matches!(split, "train" | "dev" | "test") || split == "train" && model.is_some() {
        return Err("invalid split or training with a model".into());
    }
    let renderer = Renderer::new(W, H, true)?;
    let mut cmd = Command::new(binary.canonicalize().map_err(err)?);
    cmd.env("HORIZONTAL_CLOSE", "1")
        .env("STRIKE_EXPOSURE_SECONDS", EXPOSURE.to_string());
    for key in ["STRIKE_FIT", "STRIKE_NETWORK_DIR", "TRAIL_FIT"] {
        cmd.env_remove(key);
    }
    if let Some(file) = model {
        cmd.env("TRAIL_FIT", file.canonicalize().map_err(err)?);
    }
    let mut log = fs::File::create_new(out).map_err(err)?;
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let result = (|| -> Result<()> {
        let mut pipe = child.stdin.take().ok_or("no audit stream")?;
        let mut lines = BufReader::new(child.stdout.take().ok_or("no audit response")?).lines();
        for index in first * 26..end * 26 {
            let mut trial = prepare(index, split)?;
            for v in trial.header() {
                pipe.write_all(&v.to_le_bytes()).map_err(err)?;
            }
            trial.stream(&renderer, &mut pipe)?;
            pipe.flush().map_err(err)?;
            let response = lines
                .next()
                .ok_or("incomplete Swift results")?
                .map_err(err)?;
            let pred: Value = serde_json::from_str(&response).map_err(err)?;
            writeln!(log, "{}", json!({"ref":trial.truth,"pred":pred})).map_err(err)?;
            log.flush().map_err(err)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(err)?;
    result?;
    if !status.success() {
        return Err("Swift capture failed".into());
    }
    Ok(())
}
