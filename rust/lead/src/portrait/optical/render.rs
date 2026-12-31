use super::*;
use crate::{
    impact::contact::random::Rng,
    launch::RADIUS,
    spin_evidence::dual::{identifiers, Camera},
};
use glam::DQuat;
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    Marked,
    Plain,
    Static,
    Scrambled,
}
impl Condition {
    pub const ALL: [Self; 4] = [Self::Marked, Self::Plain, Self::Static, Self::Scrambled];
    pub fn name(self) -> &'static str {
        match self {
            Self::Marked => "marked",
            Self::Plain => "plain",
            Self::Static => "static",
            Self::Scrambled => "scrambled",
        }
    }
}
pub struct Burst {
    pub frames: Vec<u8>,
    pub track: Vec<Track>,
    pub launch: [f64; 3],
    pub scan: f64,
}
impl Burst {
    pub fn peaks(&self) -> Option<Vec<Peak>> {
        candidates(&self.frames, &self.track, self.launch, self.scan)
    }
}

fn layout(rng: &mut Rng) -> Vec<(V, f64)> {
    let n = 21 + rng.index(14);
    let dots = (0..n)
        .map(|i| {
            let z = 1. - 2. * (i as f64 + 0.5) / n as f64;
            let radius = (1. - z * z).sqrt();
            let (s, c) = (2.39996323 * i as f64).sin_cos();
            (V::new(radius * c, radius * s, z)
                + 0.11 * V::new(rng.normal(), rng.normal(), rng.normal()))
            .normalize()
        })
        .collect::<Vec<_>>();
    let cutoffs = (0..n)
        .map(|_| (1. - ((6. + 3. * rng.uniform()) / (2000. * RADIUS)).powi(2)).sqrt())
        .collect::<Vec<_>>();
    let rotation =
        DQuat::from_xyzw(rng.normal(), rng.normal(), rng.normal(), rng.normal()).normalize();
    dots.into_iter()
        .zip(cutoffs)
        .map(|(p, c)| (rotation * p, c))
        .collect()
}

pub(super) fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .ok_or_else(|| "missing camera or launch value".into())
}
fn route(event: &Value) -> Result<Vec<(f64, V)>> {
    let settings = &event["config"]["settings"];
    let grade = number(&settings["grade"])?;
    let cross = number(&settings["crossGrade"])?;
    let height = RADIUS + if event["club"] == "Driver" { 0.035 } else { 0. };
    let mut path = vec![];
    for point in event["path"].as_array().ok_or("missing flight path")? {
        let t = number(&point[0])?;
        let x = number(&point[1])?;
        let y = number(&point[2])?;
        let z = number(&point[3])? + (grade * x + cross * y) / 100. + height;
        path.push((t, V::new(x, y, z)));
    }
    if path.is_empty() || path.windows(2).any(|p| p[0].0 >= p[1].0) {
        return Err("invalid optical flight path".into());
    }
    Ok(path)
}
fn position(path: &[(f64, V)], t: f64) -> V {
    let j = path.partition_point(|p| p.0 < t);
    if j == 0 {
        return path[0].1;
    }
    let (t0, p) = path[j - 1];
    if j == path.len() {
        return p;
    }
    let (t1, q) = path[j];
    p + (q - p) * ((t - t0) / (t1 - t0))
}
const PATCH: usize = 21;
const AREA: usize = PATCH * PATCH;
fn blur(mut patch: [f64; AREA], sigma: [f64; 2]) -> [f64; AREA] {
    for (pass, s) in sigma.into_iter().enumerate() {
        let radius = (4. * s + 0.5) as i32;
        let mut weights = (-radius..=radius)
            .map(|i| (-0.5 * (i as f64 / s).powi(2)).exp())
            .collect::<Vec<_>>();
        let sum = weights.iter().sum::<f64>();
        for x in &mut weights {
            *x /= sum;
        }
        let stride = if pass == 0 { PATCH } else { 1 };
        patch = std::array::from_fn(|k| {
            let at = k / stride % PATCH;
            weights
                .iter()
                .enumerate()
                .map(|(i, w)| {
                    let j = at as i32 + i as i32 - radius;
                    let j = if j < 0 {
                        -j - 1
                    } else if j >= PATCH as i32 {
                        2 * PATCH as i32 - j - 1
                    } else {
                        j
                    };
                    patch[k - at * stride + j as usize * stride] * w
                })
                .sum()
        });
    }
    patch
}
struct Clock {
    camera: Camera,
    exposure: f64,
    phase: f64,
    offset: [f64; 2],
}
impl Clock {
    fn from_window(rng: &mut Rng, meta: &Value) -> Result<Self> {
        let scan = 0.00415 * rng.uniform();
        let camera = Camera::draw("portrait", rng, scan, None)?;
        let indoor = rng.index(2) != 0;
        let limit = if indoor { 0.0026 } else { 0.0012 };
        let exposure = 0.00028 + (limit - 0.00028) * rng.uniform();
        let phase = -1. + 2. * rng.uniform();
        let offset = {
            let eye: [f64; 3] = serde_json::from_value(meta["eye"].clone()).map_err(err)?;
            let close = |a: f64, b: f64| (a - b).abs() <= 1e-8 + 1e-5 * b.abs();
            if meta["station"] != "trailArm"
                || !close(scan, number(&meta["scan"])?)
                || !close(exposure, number(&meta["exposure"])?)
                || camera
                    .eye
                    .to_array()
                    .into_iter()
                    .zip(eye)
                    .any(|(a, b)| !close(a, b))
            {
                return Err("overlay requires the original portrait clock and camera".into());
            }
            serde_json::from_value(meta["offset"].clone()).map_err(err)?
        };
        Ok(Self {
            camera,
            exposure,
            phase,
            offset,
        })
    }
    fn visible(&self, path: &[(f64, V)]) -> Vec<(usize, f64, [f64; 3])> {
        let cam = &self.camera;
        (6..16)
            .filter_map(|tick| {
                let time = ((tick - 6) as f64 + self.phase) / 240.;
                let mut mid = time;
                let mut xy = [0.; 3];
                for _ in 0..5 {
                    xy = cam.project(position(path, mid));
                    mid = time + cam.readout * (0.5 - (xy[0] + 0.5) / cam.width as f64);
                }
                xy[0] -= self.offset[0];
                xy[1] -= self.offset[1];
                (mid > 0.0015 && (12.0..452.).contains(&xy[0]) && (12.0..180.).contains(&xy[1]))
                    .then_some((tick, time, xy))
            })
            .collect()
    }
}

/// Trace five shutter times at each pixel in the 21 px patch. Overlay
/// darkens a copy of the original pixels using that window's camera clock.
pub fn render(event: &Value, kind: Condition, overlay: Option<(Vec<u8>, &Value)>) -> Result<Burst> {
    let family = event["family"].as_str().ok_or("missing swing family")?;
    let hash = Sha256::digest(format!("{VERSION}/{family}/{}", kind.name()));
    let mut rng = Rng::new(u64::from_le_bytes(hash[..8].try_into().unwrap()));
    let path = route(event)?;
    // Preserve the source draw order: camera, dot layout, shutter.
    let scan = 0.00415 * rng.uniform();
    let camera = Camera::draw("portrait", &mut rng, scan, None)?;
    let dots = layout(&mut rng);
    let limit = if rng.uniform() < 0.5 { 0.0026 } else { 0.0012 };
    let exposure = 0.00028 + (limit - 0.00028) * rng.uniform();
    let phase = -1. + 2. * rng.uniform();
    let mask = overlay.is_some();
    let (clock, frames) = if let Some((frames, meta)) = overlay {
        if kind != Condition::Marked || frames.len() != COUNT {
            return Err("invalid optical overlay".into());
        }
        let seed = u64::from_str_radix(&identifiers(event, false)?[..15], 16).map_err(err)?;
        (Clock::from_window(&mut Rng::new(seed), meta)?, frames)
    } else {
        let [x, y, _] = camera.project(path[0].1);
        let offset = camera.crop_at([x, y]);
        (
            Clock {
                camera,
                exposure,
                phase,
                offset,
            },
            vec![0; COUNT],
        )
    };
    let cam = &clock.camera;
    let observations = clock.visible(&path);
    let launch = &event["launch"];
    let pitch = number(&launch["loft"])?;
    let yaw = number(&launch["direction"])?;
    let axis = axis(direction(yaw, pitch), yaw, number(&launch["axis"])?);
    let speed = number(&launch["spin"])? * std::f64::consts::PI / 30.;
    let mut burst = Burst {
        frames,
        track: vec![],
        launch: [
            number(&launch["speed"])? + 2. * rng.normal(),
            pitch + rng.normal(),
            yaw + 0.8 * rng.normal(),
        ],
        scan: cam.readout,
    };
    let count = observations.len();
    if count == 0 || (!mask && count < 5) {
        return Ok(burst);
    }
    let light = (V::new(-0.4, 0.1, 0.9) + 0.16 * V::new(rng.normal(), rng.normal(), rng.normal()))
        .normalize();
    let brightness = 162. + 83. * rng.uniform();
    let angles: Vec<_> = (0..count)
        .map(|_| {
            if kind == Condition::Scrambled {
                rng.uniform() * TAU
            } else {
                0.
            }
        })
        .collect();
    let ink_gain = if kind == Condition::Plain {
        1.
    } else {
        0.06 + 0.19 * rng.uniform()
    };
    let (background, sigma, noise) = if mask {
        (0., [0.5; 2], 0.)
    } else {
        (
            12. + 173. * rng.uniform(),
            [0.38 + 0.34 * rng.uniform(), 0.38 + 0.34 * rng.uniform()],
            1. + 5. * rng.uniform(),
        )
    };
    for (&(tick, time, [x, y, _]), angle) in observations.iter().zip(angles) {
        let left = x as usize - 10;
        let top = y as usize - 10;
        let mut patch = [0.; AREA];
        for i in 0..PATCH {
            let px = (left + i) as f64 + clock.offset[0] + 0.5;
            let shutter = time + cam.readout * (0.5 - px / cam.width as f64);
            let samples = [-0.4, -0.2, 0., 0.2, 0.4].map(|a| {
                let t = shutter + a * clock.exposure;
                let theta = if kind == Condition::Marked {
                    -speed * t
                } else {
                    angle
                };
                (
                    position(&path, t) - cam.eye,
                    DQuat::from_axis_angle(axis, theta),
                )
            });
            for j in 0..PATCH {
                let py = (top + j) as f64 + clock.offset[1] + 0.5;
                let ray = (cam.matrix.transpose()
                    * V::new((px - 270.) / cam.focal, (480. - py) / cam.focal, 1.))
                .normalize();
                let mut value = 0.;
                for (center, orientation) in samples {
                    let closest = ray * center.dot(ray) - center;
                    let residual = RADIUS * RADIUS - closest.length_squared();
                    if residual <= 0. {
                        value += background;
                        continue;
                    }
                    let surface = (closest - ray * residual.sqrt()) / RADIUS;
                    let rotated = orientation * surface;
                    let ink =
                        kind != Condition::Plain && dots.iter().any(|&(v, c)| rotated.dot(v) > c);
                    value += if mask {
                        if ink {
                            0.86
                        } else {
                            0.
                        }
                    } else {
                        brightness
                            * (0.84 + 0.20 * surface.dot(light))
                            * if ink { ink_gain } else { 1. }
                    };
                }
                patch[j * PATCH + i] = value / 5.;
            }
        }
        for (k, v) in blur(patch, sigma).into_iter().enumerate() {
            let p = &mut burst.frames[tick * FRAME + (top + k / PATCH) * W + left + k % PATCH];
            *p = if mask {
                (f64::from(*p) * (1. - v)).round_ties_even() as u8
            } else {
                (v + noise * rng.normal()) as u8
            };
        }
    }
    if !mask {
        for (tick, _, [x, y, d]) in observations {
            burst.track.push([
                tick as f64,
                x + 0.22 * rng.normal(),
                y + 0.28 * rng.normal(),
                d + 0.38 * rng.normal(),
                0.,
            ]);
        }
        for t in &mut burst.track {
            t[4] = 0.2 + 0.8 * rng.uniform();
        }
    }
    Ok(burst)
}
