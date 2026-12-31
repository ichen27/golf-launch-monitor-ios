//! Calibrated 240 Hz regulation-ball studies. Pixel coordinates are on the
//! 960 × 540 analysis grid, even for a full-resolution source movie.
use super::{delivery::median, dual::session::read, json, Path, Result, Value};
use glam::{DMat3 as M, DVec2 as P, DVec3 as V};
use std::array::from_fn;

mod image;
pub use image::{candidates, Bgr};
mod track;
pub use track::{estimate, link, profile, Track};

const RADIUS: f64 = 0.021335;
const CENTER: P = P::new(479.5, 269.5);
const FLIP: P = P::new(1., -1.);
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn parse<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T> {
    serde_json::from_value(value.clone()).map_err(error)
}

/// The columns of this rotation are the target, lateral and up axes in
/// camera coordinates. This is the transpose of the stored row convention.
#[derive(Clone, Copy, Debug)]
pub struct BurstCamera {
    pub focal: f64,
    pub rotation: M,
    pub height: f64,
    pub readout: f64,
    pub k1: f64,
}

impl BurstCamera {
    pub fn new(focal: f64, rotation: M, height: f64, readout: f64, k1: f64) -> Result<Self> {
        let gram = rotation.transpose() * rotation;
        if ![focal, height, readout, k1].iter().all(|v| v.is_finite())
            || height <= RADIUS
            || focal <= 0.
            || readout.abs() > 1. / 230.
            || !rotation.is_finite()
            || !gram.abs_diff_eq(M::IDENTITY, 1e-5)
        {
            return Err("invalid burst calibration".into());
        }
        Ok(Self {
            focal,
            rotation,
            height,
            readout,
            k1,
        })
    }
    pub fn from_config(config: &Value) -> Result<Self> {
        let rotation = M::from_cols_array_2d(&parse(&config["rotation"])?);
        Self::new(
            parse(&config["focal"])?,
            rotation,
            parse(&config["height_above_tee"])?,
            parse(&config["readout"])?,
            config.get("k1").map(parse).transpose()?.unwrap_or_default(),
        )
    }
    pub fn neutral(focal: f64, up: V, height: f64, readout: f64, k1: f64) -> Result<Self> {
        if !up.is_finite() || up.truncate().length() < 1e-6 {
            return Err("need nonvertical optical axis and gravity".into());
        }
        let up = up.normalize();
        let side = up.cross(V::Z).normalize();
        Self::new(
            focal,
            M::from_cols(side.cross(up), side, up),
            height,
            readout,
            k1,
        )
    }
    pub fn ray(self, pixel: P) -> V {
        let uv = (pixel - CENTER) * FLIP / self.focal;
        let mut r = uv;
        for _ in 0..5 {
            r = uv / (1. + self.k1 * r.length_squared());
        }
        r.extend(1.)
    }
    pub fn transverse(self, left: P, right: P) -> Result<M> {
        let up = self.rotation.z_axis;
        let [a, b] = [left, right].map(|p| self.ray(p));
        if !a.is_finite()
            || !b.is_finite()
            || a.dot(up) >= -0.005
            || b.dot(up) >= -0.005
            || left.distance(right) < 100.
        {
            return Err("use a wide level edge below the horizon".into());
        }
        let side = (a / a.dot(up) - b / b.dot(up)).normalize();
        let target = side.cross(up);
        if target.dot(self.rotation.x_axis) <= 0. {
            return Err("check endpoint order".into());
        }
        Ok(M::from_cols(target, side, up))
    }
}

/// Damped Gauss-Newton, with soft-L1 weighting. Accept only reducing steps,
/// scale each unknown by its local sensitivity, and project to physical bounds.
pub(crate) fn fit<const N: usize>(
    mut q: [f64; N],
    low: [f64; N],
    high: [f64; N],
    scale: f64,
    limit: usize,
    residual: impl Fn([f64; N]) -> Vec<f64>,
) -> Option<([f64; N], Vec<f64>)> {
    let loss = |r: &[f64]| r.iter().map(|v| v.hypot(scale) - scale).sum::<f64>();
    let mut r = residual(q);
    let mut cost = loss(&r);
    let mut lambda = 0.001;
    if !cost.is_finite() || r.len() < N {
        return None;
    }
    for _ in 0..limit {
        let jac: [Vec<_>; N] = from_fn(|i| {
            let mut p = q;
            let step = (1. + p[i].abs()) * 1e-7;
            p[i] += step;
            residual(p)
                .into_iter()
                .zip(&r)
                .map(|(v, w)| (v - w) / step)
                .collect()
        });
        let mut gram = vec![vec![0.; N]; N];
        let mut rhs = [[0.]; N];
        for (i, &val) in r.iter().enumerate() {
            let weight = 1. / val.hypot(scale);
            for j in 0..N {
                let u = jac[j][i] * weight;
                rhs[j][0] -= u * val;
                for k in 0..=j {
                    gram[j][k] += u * jac[k][i];
                }
            }
        }
        for (j, row) in gram.iter_mut().enumerate() {
            row[j] += lambda * row[j].max(1e-10);
        }
        crate::impact::kernel::solve(gram, &mut rhs).ok()?;
        let p = from_fn(|i| (q[i] + rhs[i][0]).clamp(low[i], high[i]));
        let delta = (0..N)
            .map(|i| (p[i] - q[i]).abs() / (1. + q[i].abs()))
            .fold(0., f64::max);
        let next = residual(p);
        let alt = loss(&next);
        if alt < cost {
            let improved = cost - alt;
            q = p;
            r = next;
            cost = alt;
            lambda = (lambda * 0.3).max(1e-12);
            if improved < 1e-10 * (1. + cost) || delta < 1e-9 {
                return Some((q, r));
            }
        } else if delta < 1e-9 {
            return Some((q, r));
        } else {
            lambda *= 10.;
        }
    }
    None
}

mod setup;
pub use setup::{align_screen, ball_height, heading, propose_screen};
mod video;
pub use video::{observe, replay, run, Observation};
pub mod rotation;
#[cfg(test)]
mod tests;

pub mod motion;
pub mod pose;

pub mod benchmark;
pub mod iron;
pub mod rotation_limit;
pub mod synthetic;
pub mod template;
