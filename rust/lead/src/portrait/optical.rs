//! Selective optical spin on the historical portrait crop. All features
//! come from the projected texture, frame clock and measured launch angles.
use super::{err, Result, COUNT};
use crate::spin_evidence::{dual::Track, simulation::direction};
use glam::DVec3 as V;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
mod render;
pub use render::{render, Burst, Condition};
pub mod study;
#[cfg(test)]
mod tests;
const W: usize = 464;
const FRAME: usize = W * 192;
const RINGS: usize = 9;
const N: usize = 72;
const MAP: usize = RINGS * N;
const TILTS: usize = 31;
const RATES: usize = 95;
const SIZE: usize = TILTS * RATES;
pub const VERSION: &str = "portrait-optical-1";
#[derive(Clone, Debug)]
pub struct Peak {
    pub rpm: f64,
    pub tilt: f64,
    pub features: [f64; 27],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub version: String,
    pub weights: [f64; 27],
    pub bias: f64,
    pub threshold: f64,
    #[serde(default)]
    pub training_bursts: usize,
    #[serde(default)]
    pub hypotheses: usize,
    #[serde(default)]
    pub positives: usize,
}
impl Model {
    pub fn predict(&self, peaks: &[Peak]) -> Option<[f64; 3]> {
        if self.version != VERSION || !(0.0..=1.).contains(&self.threshold) {
            return None;
        }
        let mut best = f64::NEG_INFINITY;
        let mut coords = None;
        for peak in peaks {
            let s = self
                .weights
                .iter()
                .zip(peak.features)
                .map(|(a, b)| a * b)
                .sum::<f64>()
                + self.bias;
            if !s.is_finite() {
                return None;
            }
            if s > best {
                best = s;
                coords = Some((peak.rpm, peak.tilt));
            }
        }
        let (rpm, tilt) = coords?;
        let quality = 1. / (1. + (-best.clamp(-50., 50.)).exp());
        (quality >= self.threshold).then_some([rpm, tilt, quality])
    }
}
fn axis(forward: V, yaw: f64, tilt: f64) -> V {
    let right = direction(yaw + 90., 0.);
    let (s, c) = tilt.to_radians().sin_cos();
    -c * right + s * forward.cross(right)
}
pub(crate) fn normals(pitch: f64, yaw: f64) -> Vec<V> {
    let forward = direction(yaw, pitch);
    let ring = std::array::from_fn::<_, N, _>(|i| (i as f64 * TAU / N as f64).sin_cos());
    let mut values = Vec::with_capacity(TILTS * MAP);
    for t in 0..TILTS {
        let a = axis(forward, yaw, t as f64 * 3. - 45.);
        let b = a.cross(forward);
        for i in -4..=4 {
            let z = i as f64 * 0.215;
            let r = (1. - z * z).sqrt();
            values.extend(ring.map(|(s, c)| a * z + r * (forward * c + b * s)));
        }
    }
    values
}
fn texture(frame: &[u8], [_, x, y, d, _]: Track, sphere: &[V]) -> Vec<f64> {
    let (s, c) = (-3_f64).to_radians().sin_cos();
    let ray = (677.27 * V::new(c, 0., s) + (x - 193.5) * V::Y + (340. - y) * V::new(-s, 0., c))
        .normalize();
    let ex = V::Z.cross(ray).normalize();
    let ey = ex.cross(ray);
    let x0 = x as usize - 9;
    let y0 = y as usize - 9;
    let detail: [f64; 361] = std::array::from_fn(|i| {
        let k = (y0 + i / 19) * W + x0 + i % 19;
        let adjacent =
            frame[k - 1] as u16 + frame[k + 1] as u16 + frame[k - W] as u16 + frame[k + W] as u16;
        (adjacent as f64 * 0.25 - frame[k] as f64).max(0.)
    });
    let mut values = vec![0.; sphere.len()];
    let mut weights = vec![0.; sphere.len()];
    let (mut sum, mut total) = (0., 0.);
    for (i, &normal) in sphere.iter().enumerate() {
        let weight = ((-normal.dot(ray) - 0.4) * 6.).min(1.);
        if weight <= 0. {
            continue;
        }
        let u = normal.dot(ex) * d / 2. + x - x0 as f64;
        let v = normal.dot(ey) * d / 2. + y - y0 as f64;
        let k = v as usize * 19 + u as usize;
        let mix = |j: usize| detail[j] * (1. - u.fract()) + detail[j + 1] * u.fract();
        values[i] = ((1. - v.fract()) * mix(k) + v.fract() * mix(k + 19)) * weight;
        weights[i] = weight;
        sum += values[i];
        total += weight;
    }
    for (a, b) in values.iter_mut().zip(weights) {
        *a -= b * (sum / total);
    }
    values
}

// Correlate the nine periodic rings directly. Accumulate one texture
// value across all shifts to keep contiguous reads and skip hidden pixels.
pub(crate) fn correlate(a: &[f64], b: &[f64]) -> [f64; N] {
    let mut out = [0.; N];
    for (left, right) in a.as_chunks::<N>().0.iter().zip(b.as_chunks::<N>().0) {
        let mut ring = [0.; 2 * N];
        ring[..N].copy_from_slice(right);
        ring[N..].copy_from_slice(right);
        for (k, &value) in left.iter().enumerate() {
            if value != 0. {
                for (x, y) in out.iter_mut().zip(&ring[k..k + N]) {
                    *x += value * y;
                }
            }
        }
    }
    out
}
fn search(maps: &[Vec<f64>], selected: &[Track], scan: f64, power: f64) -> Vec<Peak> {
    let n = selected.len();
    let times: Vec<_> = selected
        .iter()
        .map(|v| v[0] / 240. - v[1] * scan / 540.)
        .collect();
    let mut bands = vec![[0.; 6]; SIZE];
    let mut stationary = [0.; 6];
    let factor = (power * power * MAP as f64).recip();
    for lag in 1..n {
        for j in 0..n - lag {
            let dt = times[j + lag] - times[j];
            let shifts = std::array::from_fn::<_, RATES, _>(|i| {
                let shift = dt * (600. + 100. * i as f64) * N as f64 / 60.;
                let left = shift.floor();
                (left.rem_euclid(N as f64) as usize, shift - left)
            });
            for (t, (left, right)) in maps[j]
                .as_chunks::<MAP>()
                .0
                .iter()
                .zip(maps[j + lag].as_chunks::<MAP>().0)
                .enumerate()
            {
                let corr = correlate(left, right);
                stationary[lag - 1] += corr[0] * factor / ((n - lag) * TILTS) as f64;
                for (cell, (i, p)) in bands[t * RATES..(t + 1) * RATES].iter_mut().zip(shifts) {
                    cell[lag - 1] +=
                        (corr[i] * (1. - p) + corr[(i + 1) % N] * p) * factor / (n - 1) as f64;
                }
            }
        }
    }
    let total: Vec<f64> = bands.iter().map(|b| b.iter().sum()).collect();
    let mean = total.iter().sum::<f64>() / SIZE as f64;
    let sd = (total.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / SIZE as f64).sqrt() + 0.001;
    let mut peaks: Vec<_> = (0..SIZE)
        .filter(|&i| {
            let (r, c) = (i / RATES, i % RATES);
            (r.saturating_sub(1)..=(r + 1).min(TILTS - 1)).all(|j| {
                (c.saturating_sub(2)..=(c + 2).min(RATES - 1))
                    .all(|k| total[j * RATES + k] <= total[i])
            })
        })
        .collect();
    peaks.sort_by(|&a, &b| total[b].total_cmp(&total[a]));
    peaks.truncate(8);
    let first = total[peaks[0]];
    let second = peaks.get(1).map_or(0., |&j| total[j]);
    let diameter = selected.iter().map(|x| x[3]).sum::<f64>() / n as f64;
    peaks
        .into_iter()
        .map(|i| {
            let (r, c) = (i / RATES, i % RATES);
            let s = total[i];
            let col = total[c..].iter().step_by(RATES).sum::<f64>() / TILTS as f64;
            let row = total[r * RATES..(r + 1) * RATES].iter().sum::<f64>() / RATES as f64;
            let mut features = [0.; 27];
            features[..15].copy_from_slice(&[
                s,
                s - first,
                s - second,
                (s - mean) / sd,
                power.ln(),
                n as f64,
                diameter,
                f64::from(c == 0),
                f64::from(r == 0 || r == TILTS - 1),
                (s - col) / sd,
                (s - row) / sd,
                (s - total[r.saturating_sub(3) * RATES + c]) / sd,
                (s - total[(r + 3).min(TILTS - 1) * RATES + c]) / sd,
                stationary[0],
                stationary.iter().sum::<f64>() / 6.,
            ]);
            features[15..21].copy_from_slice(&bands[i]);
            features[21..].copy_from_slice(&bands[i]);
            features[21..].sort_by(f64::total_cmp);
            Peak {
                rpm: 600. + 100. * c as f64,
                tilt: 3. * r as f64 - 45.,
                features,
            }
        })
        .collect()
}
pub fn candidates(
    frames: &[u8],
    track: &[Track],
    launch: [f64; 3],
    scan: f64,
) -> Option<Vec<Peak>> {
    if frames.len() != COUNT
        || launch
            .iter()
            .chain(track.iter().flatten())
            .any(|x| !x.is_finite())
        || launch[0] <= 0.
        || launch[1].abs() > 90.
        || launch[2].abs() > 180.
        || !(0.0..=1. / 240.).contains(&scan)
        || track
            .iter()
            .any(|row| row[0].fract() != 0. || !(0.0..16.).contains(&row[0]))
        || track.windows(2).any(|p| p[1][0] <= p[0][0])
    {
        return None;
    }
    let selected: Vec<_> = track
        .iter()
        .copied()
        .filter(|&[k, x, y, d, p]| {
            k >= 6.
                && (0.18..=1.).contains(&p)
                && (11.0..453.).contains(&x)
                && (11.0..181.).contains(&y)
                && (6.0..=14.).contains(&d)
        })
        .take(7)
        .collect();
    let n = selected.len();
    if n < 5
        || selected.windows(2).any(|p| p[1][0] - p[0][0] > 2.)
        || selected[0][2] - selected[n - 1][2] < 8.
    {
        return None;
    }
    let sphere = normals(launch[1], launch[2]);
    let maps: Vec<_> = selected
        .iter()
        .map(|&hit| {
            let start = hit[0] as usize * FRAME;
            texture(&frames[start..start + FRAME], hit, &sphere)
        })
        .collect();
    let power =
        (maps.iter().flatten().map(|x| x * x).sum::<f64>() / (n * MAP * TILTS) as f64).sqrt();
    (power >= 1.2).then(|| search(&maps, &selected, scan, power))
}
