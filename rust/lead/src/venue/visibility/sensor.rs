//! The original paired linear-light sensor model. Preserve draw order across
//! the whole strip, including overlapping background probes.
use super::{Result, Rng, H, P, W};
use std::sync::OnceLock;

pub(super) const ALBEDO: f64 = 0.8;
pub(super) const SIGMA: f64 = 0.55;
pub(super) const ELECTRONS: usize = 4096;
pub(super) const READ_NOISE: f64 = 2.5;

pub(in crate::venue) fn linear(luma: u8) -> f64 {
    let value = luma as f64 / 255.;
    if value < 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn log_factorial(k: usize) -> f64 {
    static TABLE: OnceLock<Vec<f64>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut sums = vec![0.0; 2 * ELECTRONS];
        for i in 2..sums.len() {
            sums[i] = sums[i - 1] + (i as f64).ln();
        }
        sums
    });
    if k < table.len() {
        table[k]
    } else {
        (table.len()..=k).fold(table[table.len() - 1], |s, i| s + (i as f64).ln())
    }
}

// Inversion for dark pixels and Hörmann's transformed rejection for
// brighter ones. Uniform draws use the shared PCG64 stream.
fn poisson(lambda: f64, rng: &mut Rng) -> f64 {
    if lambda == 0. {
        return 0.;
    }
    if lambda < 10. {
        let limit = (-lambda).exp();
        let mut product = 1.;
        let mut n = 0.;
        loop {
            product *= rng.uniform();
            if product <= limit {
                return n;
            }
            n += 1.;
        }
    }
    let b = 0.931 + 2.53 * lambda.sqrt();
    let a = -0.059 + 0.02483 * b;
    let inv_alpha = 1.1239 + 1.1328 / (b - 3.4);
    let vr = 0.9277 - 3.6224 / (b - 2.);
    loop {
        let u = rng.uniform() - 0.5;
        let v = rng.uniform();
        let us = 0.5 - u.abs();
        let k = ((2. * a / us + b) * u + lambda + 0.43).floor();
        if us >= 0.07 && v <= vr {
            return k;
        }
        if k < 0. || (us < 0.013 && v > us) {
            continue;
        }
        if v.ln() + inv_alpha.ln() - (a / (us * us) + b).ln()
            <= -lambda + k * lambda.ln() - log_factorial(k as usize)
        {
            return k;
        }
    }
}

pub(super) fn expose(light: &[f64], gain: f64, rng: &mut Rng, n: usize) -> Vec<u8> {
    let counts = (0..n)
        .flat_map(|_| light.iter())
        .map(|x| poisson(x * gain * ELECTRONS as f64, rng))
        .collect::<Vec<_>>();
    counts
        .into_iter()
        .map(|n| {
            let y = ((n + READ_NOISE * rng.normal()) / ELECTRONS as f64).clamp(0., 1.);
            let out = if y < 0.0031308 {
                y * 12.92
            } else {
                1.055 * y.powf(1. / 2.4) - 0.055
            };
            (255. * out).round_ties_even() as u8
        })
        .collect()
}

pub(super) fn coverage(path: &[(P, f64)]) -> Result<[(f64, f64); 289]> {
    let mut map = [(0., 0.); 289];
    if path.is_empty() {
        return Err("empty shutter".into());
    }
    let w = 1. / (16 * 16 * path.len()) as f64;
    for &(xy, r) in path {
        if !xy.is_finite() || !r.is_finite() || r <= 0. || xy.abs().max_element() + r > 8.5 {
            return Err("unexpected projected ball footprint".into());
        }
        for y in 0..17 * 16 {
            let v = ((y as f64 + 0.5) / 16. - 8.5 - xy.y) / r;
            if v.abs() > 1. {
                continue;
            }
            for x in 0..17 * 16 {
                let u = ((x as f64 + 0.5) / 16. - 8.5 - xy.x) / r;
                let rr = u * u + v * v;
                if rr <= 1. {
                    let z = (1. - rr).sqrt();
                    let diffuse = (-0.36 * u - 0.48 * v + 0.8 * z).clamp(0., 1.);
                    let (alpha, radiance) = &mut map[y / 16 * 17 + x / 16];
                    *alpha += w;
                    *radiance += w * ALBEDO * (0.5 + 0.5 * diffuse);
                }
            }
        }
    }
    Ok(map)
}

/// Separable five-tap Gaussian with a reflected boundary omitting the
/// boundary pixel, as used for the unmarked plate.
pub(super) fn blur(light: &[f64]) -> Vec<f64> {
    let mut k = [-2., -1., 0., 1., 2.].map(|d: f64| (-0.5 * (d / SIGMA).powi(2)).exp());
    let sum = k.iter().sum::<f64>();
    k = k.map(|w| w / sum);
    let filter = |i: usize, n: usize, sample: &dyn Fn(usize) -> f64| {
        k.iter()
            .enumerate()
            .map(|(j, &w)| {
                let t = (i + j).abs_diff(2);
                w * sample(if t < n { t } else { 2 * n - 2 - t })
            })
            .sum::<f64>()
    };
    let first = (0..W * H)
        .map(|i| filter(i % W, W, &|x| light[(i / W) * W + x]))
        .collect::<Vec<_>>();
    (0..W * H)
        .map(|i| filter(i / W, H, &|y| first[y * W + i % W]))
        .collect()
}
