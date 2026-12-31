//! Short 240 Hz optical control and its historical 960 × 540 raster.
//! All views and light variants share motion, tagged by a single seed.
use super::{number, point, Result, Value, P, RADIUS, V, VIEWS};
use crate::{impact::contact::random::Rng, venue::Projection};
use glam::DMat3;
use serde_json::json;

mod proposal;
mod raster;
pub(crate) use proposal::blur;
pub use proposal::{candidates, proposals, Candidates, Proposal};
pub use raster::{burst, fast, local_pair, optical_groups, Burst, Example, Groups, LocalPair};

pub const REST: V = V::new(0., 0., RADIUS);
pub const MID: P = P::new(479.5, 269.5);
pub const NPIXELS: usize = 960 * 540;
pub const CLOCK: std::ops::Range<i32> = -2..25;

pub struct Camera {
    pub eye: V,
    pub matrix: DMat3,
    pub focal: f64,
}

impl Camera {
    pub fn read(data: &Value) -> Result<Self> {
        let rows: [[f64; 3]; 3] = serde_json::from_value(data["matrix"].clone())?;
        let matrix = DMat3::from_cols_array_2d(&rows).transpose();
        let focal = number(&data["focal"])?;
        if matrix.determinant() <= 0.
            || focal <= 0.
            || !(matrix * matrix.transpose()).abs_diff_eq(DMat3::IDENTITY, 1e-5)
        {
            return Err("invalid camera basis".into());
        }
        Ok(Self {
            eye: point(&data["eye"])?,
            matrix,
            focal,
        })
    }

    pub fn project(&self, p: V) -> Projection {
        let q = self.matrix * (p - self.eye);
        let scale = self.focal / q.z.max(1e-5);
        let pixel = MID + P::new(q.x, -q.y) * scale;
        Projection {
            pixel,
            radius: RADIUS * scale,
            inside: (pixel - MID).abs().cmple(MID + 0.5).all(),
        }
    }
    pub fn mount(&self, id: &str, observations: &[[f64; 5]]) -> Result<Value> {
        if !self.project(REST).inside {
            return Err("address outside capture".into());
        }
        Ok(
            json!({"id":id,"rest":(self.matrix*(REST-self.eye)).to_array(),"height":self.eye.z,
          "focal":self.focal,"up":self.matrix.z_axis.to_array(),"forward":self.matrix.x_axis.to_array(),
          "observations":observations}),
        )
    }
}

pub struct Sample {
    pub camera: Camera,
    pub shutter: [[V; 5]; 27],
    pub velocity: V,
}

fn uniform(rng: &mut Rng, lo: f64, hi: f64) -> f64 {
    lo + (hi - lo) * rng.uniform()
}

pub fn sample(seed: u32, view: &str, stationary: bool) -> Result<Sample> {
    let view = VIEWS
        .iter()
        .position(|&name| name == view)
        .ok_or("unknown camera")?;
    let mut rng = Rng::new(seed as u64);
    let speed = uniform(&mut rng, 17., 72.);
    let (se, ce) = uniform(&mut rng, 7., 39.).to_radians().sin_cos();
    let (sa, ca) = uniform(&mut rng, -11., 11.).to_radians().sin_cos();
    let velocity = speed * V::new(ce * ca, ce * sa, se);
    let phase = uniform(&mut rng, -0.48, 0.48);
    let drag = uniform(&mut rng, 0.003, 0.006);
    let lift = uniform(&mut rng, 0.0006, 0.0027);
    let exposure = uniform(&mut rng, 0.00032, 0.00125);
    let acc = -drag * speed * velocity + speed * speed * lift * V::new(-se * ca, -se * sa, ce)
        - 9.80665 * V::Z;
    let shutter = std::array::from_fn(|i| {
        [-0.4, -0.2, 0., 0.2, 0.4].map(|offset| {
            if stationary {
                return REST;
            }
            let t = ((i as f64 - 2. - phase) / 240. + exposure * offset).max(0.);
            REST + t * velocity + 0.5 * t * t * acc
        })
    });
    let mut rng = Rng::from_words([seed, view as u32, 11, 0]);
    Ok(Sample {
        camera: random_camera(&mut rng, view),
        shutter,
        velocity: if stationary { V::ZERO } else { velocity },
    })
}

pub(super) fn random_camera(rng: &mut Rng, view: usize) -> Camera {
    let origin = [[-2.85, -0.16, 0.97], [-1.9, 0.76, 0.92], [0.21, 1.04, 1.53]][view];
    let rand = |rng: &mut Rng, lo, hi| V::from_array(std::array::from_fn(|_| uniform(rng, lo, hi)));
    let eye = V::from_array(origin) * rand(rng, 0.84, 1.18) + rand(rng, -0.12, 0.12);
    let mut target = V::new(
        uniform(rng, -0.18, 0.18),
        uniform(rng, -0.09, 0.09),
        uniform(rng, 0.12, 0.44),
    );
    if view == 0 {
        target.z += 0.43;
    }
    let forward = (target - eye).normalize();
    let right = V::Z.cross(forward).normalize();
    let up = forward.cross(right);
    let (right, up) = if view == 0 { (-up, right) } else { (right, up) };
    let matrix = DMat3::from_cols(right, up, forward).transpose();
    Camera {
        eye,
        matrix,
        focal: uniform(rng, 646., 777.),
    }
}

/// Uniformly dim a rendered plate in linear light and approximate read
/// noise in display codes. A separately lit ball needs its own radiance.
pub struct Sensor {
    table: [(f32, f32); 256],
    rng: Rng,
}
impl Sensor {
    pub fn new(seed: u32, view: usize, light: &str) -> Result<Self> {
        let gain = match light {
            "day" => 1.,
            "dim" => 0.25,
            "dark" => 0.0625,
            _ => return Err("expected uniform illumination".into()),
        };
        let table = std::array::from_fn(|i| {
            let y = super::super::visibility::sensor::linear(i as u8) * gain;
            let c = if y < 0.0031308 {
                12.92 * y
            } else {
                1.055 * y.powf(1. / 2.4) - 0.055
            };
            let code = (c * 255.).round_ties_even() as f32;
            (code, 1.8 + 2.5 * (-code / 25.).exp())
        });
        Ok(Self {
            rng: Rng::from_words([seed, view as u32, 0, 0]),
            table,
        })
    }
    pub fn apply(&mut self, frame: &[u8]) -> Vec<u8> {
        frame
            .iter()
            .map(|&p| {
                let (code, sigma) = self.table[p as usize];
                (code + sigma * self.rng.normal_f32()).round_ties_even() as u8
            })
            .collect()
    }
}

/// Learn the lighting arm from the pre-event raster alone.
pub fn exposure_arm(frame: &[u8]) -> Result<&'static str> {
    if frame.len() != NPIXELS {
        return Err("expected native 960 by 540 luma".into());
    }
    let mut values = frame
        .as_chunks::<960>()
        .0
        .iter()
        .step_by(4)
        .flat_map(|row| row.iter().step_by(4).copied())
        .collect::<Vec<_>>();
    values.sort_unstable();
    let p = 0.98 * (values.len() - 1) as f64;
    let percentile = values[p.floor() as usize] as f64 * (1. - p.fract())
        + values[p.ceil() as usize] as f64 * p.fract();
    Ok(if percentile >= 150. { "day" } else { "mixed" })
}

pub struct Offer {
    pub tick: usize,
    pub center: P,
    pub diameter: f64,
    pub probability: f64,
    pub correction: [f64; 3],
}

pub fn observe(offers: &[Offer]) -> Vec<[f64; 5]> {
    let mut chosen = std::collections::BTreeMap::<usize, [f64; 5]>::new();
    for offer in offers {
        let [dx, dy, ratio] = offer.correction;
        let xy = offer.center + P::new(dx, dy);
        if offer.probability < 0.52 || !(xy - MID).abs().cmple(MID + 0.5).all() {
            continue;
        }
        if chosen
            .get(&offer.tick)
            .is_none_or(|row| row[4] < offer.probability)
        {
            chosen.insert(
                offer.tick,
                [
                    offer.tick as f64 / 240.,
                    xy.x,
                    xy.y,
                    ratio * offer.diameter,
                    offer.probability,
                ],
            );
        }
    }
    chosen.into_values().collect()
}
