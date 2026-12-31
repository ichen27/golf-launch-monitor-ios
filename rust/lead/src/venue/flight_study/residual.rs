//! Offline short-flight residual of a fixed launch in a calibrated 1080p clip.
//! Timing, pose, light and aerodynamic error all affect this measurement.
use super::{list, number, Command, Path, Result, Stdio, Value, P, RADIUS, V};
use crate::{
    flight::air_acceleration,
    launch::{initial, INITIAL},
};
use glam::DMat3;
use std::io::{BufReader, Read};

mod cli;
pub use cli::run;
mod spot;
use spot::{Spot, HALF, SIDE};
const MID: P = P::new(959.5, 539.5);

struct Camera {
    focal: f64,
    rotation: DMat3,
    height: f64,
    readout: f64,
    exposure: f64,
    ball: P,
}

impl Camera {
    fn read(config: &Value) -> Result<Self> {
        let rows: [[f64; 3]; 3] = serde_json::from_value(config["rotation"].clone())?;
        let camera = Self {
            focal: number(&config["focal"])? * 2.,
            height: number(&config["height_above_tee"])?,
            rotation: DMat3::from_cols_array_2d(&rows),
            readout: number(&config["readout"])?,
            exposure: number(&config["exposure"])?,
            ball: P::from_array(serde_json::from_value(config["ball"].clone())?),
        };
        if config
            .get("k1")
            .map(number)
            .transpose()?
            .unwrap_or_default()
            != 0.
            || camera.focal <= 0.
            || camera.height <= RADIUS
            || camera.readout.abs() > 1. / 230.
            || camera.exposure <= 0.
            || camera.exposure > 1. / 230.
            || camera.ball.min_element() < 0.
            || camera.ball.x >= 960.
            || camera.ball.y >= 540.
            || !(camera.rotation.transpose() * camera.rotation).abs_diff_eq(DMat3::IDENTITY, 1e-5)
        {
            return Err("expected undistorted 240 fps burst calibration".into());
        }
        Ok(camera)
    }
}
struct Flight {
    origin: V,
    velocity: V,
    acceleration: V,
    focal: f64,
}
struct Projection {
    pixel: P,
    depth: f64,
    time: f64,
}
impl Flight {
    fn new(camera: &Camera, [mph, up, yaw]: [f64; 3]) -> Result<Self> {
        let ray = ((camera.ball * 2. + 0.5 - MID) * P::new(1., -1.) / camera.focal).extend(1.);
        let cosine = ray.dot(camera.rotation.z_axis);
        if cosine >= -0.005 {
            return Err("ball must be below the horizon".into());
        }
        let shot = initial([mph, up, yaw, 4000., 0.]);
        let v = shot.velocity;
        let speed = v.length().max(1e-7);
        let [a, b, c, d, e] = INITIAL;
        let acc = air_acceleration(
            v,
            shot.axis,
            [a, b, c, d, e, 0., 0.],
            [1.; 2],
            speed,
            (shot.rim / speed).min(0.6),
        );
        Ok(Self {
            origin: -(camera.height - RADIUS) / cosine * ray,
            velocity: camera.rotation * v,
            acceleration: camera.rotation * acc,
            focal: camera.focal,
        })
    }
    fn project(&self, dt: f64, readout: f64) -> Result<Projection> {
        let mut p = Projection {
            pixel: P::ZERO,
            depth: 0.,
            time: dt,
        };
        for _ in 0..5 {
            let xyz =
                self.origin + self.velocity * p.time + 0.5 * p.time.powi(2) * self.acceleration;
            if xyz.z < 0.1 {
                return Err("expected a forward trajectory".into());
            }
            p.depth = xyz.z;
            p.pixel = xyz.truncate() / xyz.z * P::new(self.focal, -self.focal) + MID;
            p.time = dt + readout * ((p.pixel.y + 0.5) / 1080. - 0.5);
        }
        Ok(p)
    }
}

struct Row {
    time: f64,
    depth: f64,
    error: P,
    weight: f64,
}
fn fit(rows: &[Row], focal: f64) -> Result<[f64; 4]> {
    let mut output = [0.; 4];
    for (i, intercept) in [0., 1.].into_iter().enumerate() {
        let mut coef = DMat3::ZERO;
        for iter in 0..4 {
            // Fix the unused intercept at zero in the anchored regression.
            let mut gram = DMat3::from_diagonal((1. - intercept) * V::X);
            let mut rhs = DMat3::ZERO;
            for row in rows {
                let t = row.time;
                let x = V::new(intercept, t, 0.5 * t * t) * focal / row.depth;
                let residual = row.error - (coef * x).truncate();
                let w = row.weight.powi(2)
                    / if iter == 0 {
                        1.
                    } else {
                        1. + residual.length_squared() / 1.44
                    };
                let scale = x * w;
                let outer = |v: V| DMat3::from_cols(v * scale.x, v * scale.y, v * scale.z);
                gram += outer(x);
                rhs += outer(row.error.extend(0.));
            }
            coef = rhs * gram.inverse();
            if !coef.is_finite() {
                return Err("degenerate residual fit".into());
            }
        }
        output[i * 2..i * 2 + 2].copy_from_slice(&coef.z_axis.truncate().to_array());
    }
    Ok(output)
}

struct Window {
    index: usize,
    center: P,
    projection: Projection,
}
fn crop(frame: &[u8], p: P) -> Vec<u8> {
    let mut values = Vec::with_capacity(SIDE * SIDE);
    for y in (p.y as usize - HALF)..=(p.y as usize + HALF) {
        let start = (y * 1920 + p.x as usize - HALF) * 3;
        for &[r, g, b] in frame[start..start + SIDE * 3].as_chunks::<3>().0 {
            values
                .push(((9798 * r as u32 + 19235 * g as u32 + 3735 * b as u32 + 16384) >> 15) as u8);
        }
    }
    values
}

/// Decode only the requested frames in presentation order. Keep three tiny
/// background patches per candidate and reuse the full-resolution buffer.
fn patches(movie: &Path, dt: &[f64], windows: &[Window]) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
    let mut indices = Vec::new();
    for target in [0.15, 0.12, 0.09] {
        let distance = |i: usize| (dt[i] + target).abs();
        let index = (0..dt.len())
            .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
            .ok_or("no movie timestamps")?;
        if distance(index) > 0.008 {
            return Ok(Vec::new());
        }
        indices.push(index);
    }
    if indices.windows(2).any(|p| p[0] >= p[1]) {
        return Ok(Vec::new());
    }
    indices.extend(windows.iter().map(|w| w.index));
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,nb_frames",
            "-of",
            "json",
        ])
        .arg(movie)
        .output()?;
    let info: Value = serde_json::from_slice(&probe.stdout)?;
    let meta = &info["streams"][0];
    if !probe.status.success()
        || meta["width"] != 1920
        || meta["height"] != 1080
        || meta["nb_frames"]
            .as_str()
            .and_then(|n| n.parse::<usize>().ok())
            != Some(dt.len())
    {
        return Err("expected one timestamp per 1080p frame".into());
    }
    let select = indices
        .iter()
        .map(|i| format!("eq(n\\,{i})"))
        .collect::<Vec<_>>()
        .join("+");
    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-threads",
            "1",
            "-filter_threads",
            "1",
            "-noautorotate",
            "-i",
        ])
        .arg(movie)
        .args([
            "-an",
            "-vf",
            &format!("select={select}"),
            "-frames:v",
            &indices.len().to_string(),
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .spawn()?;
    let mut stdout = BufReader::new(child.stdout.take().ok_or("missing video stream")?);
    let mut image = vec![0; 1920 * 1080 * 3];
    let mut background = Vec::new();
    let mut result = Vec::new();
    for i in 0..indices.len() {
        if let Err(e) = stdout.read_exact(&mut image) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("incomplete 1080p recording: {e}").into());
        }
        if i < 3 {
            background.push(
                windows
                    .iter()
                    .map(|w| crop(&image, w.center))
                    .collect::<Vec<_>>(),
            );
        } else {
            let j = i - 3;
            let reference = (0..SIDE * SIDE)
                .map(|k| {
                    let mut values = [
                        background[0][j][k],
                        background[1][j][k],
                        background[2][j][k],
                    ];
                    values.sort_unstable();
                    values[1]
                })
                .collect();
            result.push((crop(&image, windows[j].center), reference));
        }
    }
    if !child.wait()?.success() {
        return Err("could not decode recording".into());
    }
    Ok(result)
}

/// Return cross-track and along-track acceleration residuals (m/s²), first
/// with the initial position fixed, then with a floating intercept.
pub fn replay(movie: &Path, config: &Value, shot: [f64; 3]) -> Result<Option<[f64; 4]>> {
    let camera = Camera::read(config)?;
    let impact = number(&config["impact_seconds"])?;
    let dt = list(&config["times"])?
        .iter()
        .map(|v| number(v).map(|t| t - impact))
        .collect::<Result<Vec<_>>>()?;
    if dt.len() < 3
        || dt.iter().any(|v| !v.is_finite())
        || dt.windows(2).any(|t| t[0] >= t[1])
        || !shot.iter().all(|n| n.is_finite())
        || shot[0] <= 0.
        || shot[0] >= 250.
    {
        return Err("expected ordered timestamps and a valid launch".into());
    }
    let mut periods = dt.windows(2).map(|p| p[1] - p[0]).collect::<Vec<_>>();
    periods.sort_by(f64::total_cmp);
    let n = periods.len();
    let fps = 2. / (periods[(n - 1) / 2] + periods[n / 2]);
    if !(230. ..=250.).contains(&fps) {
        return Err("expected a 240 fps capture".into());
    }
    let indices = dt
        .iter()
        .enumerate()
        .filter(|&(_, &t)| (0.0005..=0.115).contains(&t))
        .collect::<Vec<_>>();
    if dt[0] > -0.15 || indices.len() < 5 {
        return Ok(None);
    }
    let speed = shot[0] * 0.44704;
    let flight = Flight::new(&camera, shot)?;
    let mut windows = Vec::new();
    for (index, &t) in indices {
        let projection = flight.project(t, camera.readout)?;
        let center = P::from_array(projection.pixel.to_array().map(f64::round_ties_even));
        if center.min_element() > 50.
            && center.x < 1870.
            && center.y < 1030.
            && projection.time * speed <= 3.
        {
            windows.push(Window {
                index,
                projection,
                center,
            });
        }
    }
    if windows.len() < 5 {
        return Ok(None);
    }
    let tangent = windows.last().unwrap().projection.pixel - camera.ball * 2. - 0.5;
    if tangent.length() < 1. {
        return Ok(None);
    }
    let tangent = tangent.normalize();
    let patches = patches(movie, &dt, &windows)?;
    let mut rows = Vec::new();
    for (window, (gray, bg)) in windows.iter().zip(patches) {
        let Projection { time, depth, pixel } = window.projection;
        if time <= 0.003 || time * speed > 2.8 {
            continue;
        }
        let velocity = (flight.project(time + 0.0001, 0.)?.pixel
            - flight.project(time - 0.0001, 0.)?.pixel)
            / 0.0002;
        let model = Spot {
            velocity,
            pixel,
            radius: RADIUS * camera.focal / depth,
            focal: camera.focal,
            exposure: camera.exposure,
            readout: camera.readout,
        };
        if let Some((shift, weight)) = model.locate(&gray, &bg) {
            let e = window.center + shift - pixel;
            if e.length() < 9. {
                rows.push(Row {
                    time,
                    depth,
                    error: P::new(tangent.perp().dot(e), tangent.dot(e)),
                    weight,
                });
            }
        }
    }
    if rows.len() < 5 || (rows.last().unwrap().time - rows[0].time) * speed < 1.15 {
        return Ok(None);
    }
    Ok(Some(fit(&rows, camera.focal)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn acceleration_and_floating_intercept() -> Result<()> {
        for offset in [0., 0.002] {
            let rows = (1..15)
                .map(|i| {
                    let time = i as f64 / 240.;
                    let depth = 2.5 + 30. * time;
                    let error = 1350. / depth
                        * (time * P::new(0.13, -0.27)
                            + 0.5 * time * time * P::new(-3., 2.)
                            + P::new(offset, -offset));
                    Row {
                        time,
                        depth,
                        error,
                        weight: 1.,
                    }
                })
                .collect::<Vec<_>>();
            let [x, y, u, v] = fit(&rows, 1350.)?;
            assert!((u + 3.).abs() < 1e-8 && (v - 2.).abs() < 1e-8);
            if offset == 0. {
                assert!((x + 3.).abs() < 1e-8 && (y - 2.).abs() < 1e-8);
            } else {
                assert!((x + 3.).abs() > 0.5);
            }
        }
        Ok(())
    }
    #[test]
    fn insufficient_video_and_invalid_bursts() -> Result<()> {
        let mut config = json!({"rotation":DMat3::IDENTITY.to_cols_array_2d(),"height_above_tee":0.9,"ball":[480,340],"focal":700,"readout":0.004,"exposure":0.001,
            "times":(0..60).map(|i|i as f64/240.).collect::<Vec<_>>(),"impact_seconds":0.1});
        let movie = Path::new("unused");
        let shot = [100., 20., 1.];
        assert_eq!(replay(movie, &config, shot)?, None);
        config["impact_seconds"] = json!(0.25);
        assert_eq!(replay(movie, &config, shot)?, None);
        for invalid in [[0., 10., 5.], [100., f64::NAN, 10.]] {
            assert!(replay(movie, &config, invalid).is_err());
        }
        for (field, value) in [
            ("exposure", json!(0)),
            ("times", json!([0, 0.004, 0.003])),
            ("k1", json!(0.01)),
        ] {
            let mut bad = config.clone();
            bad[field] = value;
            assert!(replay(movie, &bad, shot).is_err());
        }
        Ok(())
    }
}
