//! Historical 2x-downsampled camera stations, retained for paired replay only.
use super::station;
use crate::{
    impact::contact::random::Rng,
    launch::RADIUS,
    spin_evidence::{Pair, Result},
};
use glam::{DMat3, DVec3 as V};

pub struct Camera {
    pub eye: V,
    pub matrix: DMat3,
    pub focal: f64,
    pub width: usize,
    pub height: usize,
    pub readout: f64,
}

impl Camera {
    pub fn setup(mode: &str, seed: u64, scan: f64, lateral: Option<f64>) -> Result<Self> {
        Self::draw(mode, &mut Rng::new(seed), scan, lateral)
    }
    pub(crate) fn draw(mode: &str, rng: &mut Rng, scan: f64, lateral: Option<f64>) -> Result<Self> {
        let portrait = station(mode)? == "trailArm";
        if !scan.is_finite() || scan.abs() > 0.00417 {
            return Err("invalid camera readout".into());
        }
        let (radius, height, tilt) = if portrait {
            (2.5, 0.9, -3.)
        } else {
            (1.86, 0.89, -16.)
        };
        let distance = radius + (-0.12 + 0.24 * rng.uniform());
        let h = height + (-0.06 + 0.12 * rng.uniform());
        let pitch = (tilt + (-1. + 2. * rng.uniform())).to_radians();
        let yaw = (-2. + 4. * rng.uniform()).to_radians();
        let yaw0 = if portrait { 0. } else { 18_f64.to_radians() };
        let (sin, cos) = yaw0.sin_cos();
        let rotation = DMat3::from_rotation_z(yaw);
        let mut eye = rotation
            * V::new(
                -distance * cos,
                if portrait { -0.48 } else { distance * sin },
                h,
            );
        if let Some(offset) = lateral {
            if !(portrait && 0. < offset && offset < 1.) {
                return Err("expected portrait lateral offset in meters".into());
            }
            eye.y = -offset;
        }
        let front = rotation * V::new(cos, -sin, pitch.tan()).normalize();
        let right = V::Z.cross(front).normalize();
        Ok(Self {
            eye,
            matrix: DMat3::from_cols(right, front.cross(right), front).transpose(),
            focal: 677.2727,
            width: if portrait { 540 } else { 960 },
            height: if portrait { 960 } else { 540 },
            readout: scan,
        })
    }

    pub fn project(&self, point: V) -> [f64; 3] {
        let v = self.matrix * (point - self.eye);
        [
            self.width as f64 / 2. + self.focal * v.x / v.z - 0.5,
            self.height as f64 / 2. - self.focal * v.y / v.z - 0.5,
            2. * RADIUS * self.focal / v.z,
        ]
    }
    pub fn crop_at(&self, [x, y]: Pair) -> Pair {
        [
            (x.round_ties_even() - 232.).clamp(0., (self.width - 464) as f64),
            (y.round_ties_even() - 146.).clamp(0., (self.height - 192) as f64),
        ]
    }
}
