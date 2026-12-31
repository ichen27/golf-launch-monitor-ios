//! Original seven-sample, three-camera study. These 192-square rendered
//! zones do not contain the native Main-lens measurements.
use crate::{
    npz::{Reader, Writer},
    venue::flight_study::{digest, movie::rtx, write, VIEWS},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const SIDE: usize = 192;
pub const SIZE: usize = SIDE * SIDE * 3;
pub const TICKS: [i32; 7] = [-5, -2, -1, 0, 1, 2, 3];
pub type Vector = [f64; 41];

/// The float32 prefix sums run down columns first to preserve the order
/// used to break nearly equal scores on pale or uniform backgrounds.
pub fn locate(image: &[u8]) -> Result<(f64, usize, usize, usize)> {
    if image.len() != SIZE {
        return Err("expected 192x192 RGB zone".into());
    }
    const W: usize = SIDE + 1;
    let mut integral = vec![0f32; W * W];
    for (i, &[r, g, b]) in image.as_chunks::<3>().0.iter().enumerate() {
        let [r, g, b] = [r, g, b].map(|v| v as f32 / 255.);
        let value = 0.78 * r + 0.22 * b - 0.48 * (g - r).max(0.);
        let p = (i / SIDE + 1) * W + i % SIDE + 1;
        integral[p] = integral[p - W] + value;
    }
    for row in integral.as_chunks_mut::<W>().0 {
        for i in 1..W {
            row[i] += row[i - 1];
        }
    }
    let mean = |x: usize, y: usize, r: usize| {
        let a = (y - r) * W + x - r;
        let n = 2 * r + 1;
        let b = a + n * W;
        (integral[b + n] - integral[a + n] - integral[b] + integral[a]) / (n * n) as f32
    };
    let mut best = (f32::NEG_INFINITY, 0, 0, 0);
    for radius in [4, 6, 8] {
        let frac = (2 * radius + 1) as f64 / (2 * radius + 11) as f64;
        let denom = (1. - frac * frac) as f32;
        for y in 43..150 {
            for x in 43..150 {
                let inside = mean(x, y, radius);
                let score = (inside - mean(x, y, radius + 5)) / denom + 0.12 * inside;
                if score > best.0 {
                    best = (score, x, y, radius);
                }
            }
        }
    }
    Ok((best.0.into(), best.1, best.2, best.3))
}

pub fn extract(frames: &[&[u8]]) -> Result<(Vector, [f64; 4])> {
    if frames.len() != 7 || frames.iter().any(|x| x.len() != SIZE) {
        return Err("expected seven RGB zones".into());
    }
    let (score, x, y, r) = locate(frames[0])?;
    let mut values = [0.; 41];
    let mut base = [0f32; 3];
    let mut contrast = 0.;
    for (index, frame) in frames.iter().enumerate() {
        let mut sums = [[0f32; 3]; 2];
        let mut delta = [0f32; 2];
        let mut counts = [0usize; 2];
        let mut changed = 0;
        for j in y - 15..=y + 15 {
            for i in x - 15..=x + 15 {
                let d = x.abs_diff(i).pow(2) + y.abs_diff(j).pow(2);
                let region = if (d as f64) <= (0.87 * r as f64).powi(2) {
                    0
                } else if d > (r + 3).pow(2) && d <= (r + 7).pow(2) {
                    1
                } else {
                    continue;
                };
                let at = (j * SIDE + i) * 3;
                let mut diff = 0.;
                for (k, sum) in sums[region].iter_mut().enumerate() {
                    let v = frame[at + k] as f32 / 255.;
                    *sum += v;
                    diff += (v - frames[0][at + k] as f32 / 255.).abs();
                }
                diff /= 3.;
                delta[region] += diff;
                counts[region] += 1;
                changed += usize::from(region == 0 && diff > 0.1);
            }
        }
        let [center, ring] = std::array::from_fn(|k| sums[k].map(|v| v / counts[k] as f32));
        let color = center
            .iter()
            .zip(ring)
            .map(|(c, v)| (c - v).powi(2))
            .sum::<f32>()
            .sqrt();
        if index == 0 {
            base = center;
            contrast = color;
            continue;
        }
        let i = index - 1;
        let a = delta[0] / counts[0] as f32;
        let b = delta[1] / counts[1] as f32;
        values[i] = a.into();
        values[i + 6] = b.into();
        values[i + 12] = (a - b).into();
        values[i + 18] = (color / (contrast + 0.05)).into();
        values[i + 24] = changed as f64 / counts[0] as f64;
        values[i + 30] = center
            .iter()
            .zip(base)
            .map(|(c, v)| (c - v).abs())
            .fold(0., f32::max)
            .into();
    }
    let min = |x: &[f64]| x.iter().copied().fold(f64::INFINITY, f64::min);
    values[36] = min(&values[3..6]);
    values[37] = values[3..6].iter().map(|&v| v as f32).sum::<f32>() as f64 / 3.;
    values[38] = min(&values[27..30]);
    values[39] = min(&values[33..36]);
    values[40] = values[21..24].iter().copied().fold(0., f64::max);
    Ok((values, [x as f64, y as f64, r as f64, score]))
}

pub fn aligned(rgb: &[u8], indoor: bool) -> Result<Vector> {
    let (count, zero) = if indoor { (176, 128) } else { (27, 18) };
    if rgb.len() != count * SIZE {
        return Err("invalid aligned RGB input".into());
    }
    let frames = TICKS.map(|tick| {
        let at = (zero + tick) as usize * SIZE;
        &rgb[at..at + SIZE]
    });
    Ok(extract(&frames)?.0)
}

pub fn features(source: &Path, destination: &Path) -> Result<()> {
    let mut input = Reader::open(source)?;
    let ids = input.strings("ids")?;
    let (shape, pixels) = input.bytes("pixels")?;
    if shape != [22, 2, 7, 3, SIDE, SIDE, 3]
        || ids.len() != 22
        || ids.iter().collect::<BTreeSet<_>>().len() != 22
    {
        return Err("incomplete paired registration capture".into());
    }
    let mut values = vec![];
    let mut candidates = vec![];
    let mut hashes = vec![];
    for sequence in pixels.as_chunks::<{ 21 * SIZE }>().0 {
        for view in 0..3 {
            let frames: [&[u8]; 7] = std::array::from_fn(|t| {
                let at = (3 * t + view) * SIZE;
                &sequence[at..at + SIZE]
            });
            let (v, point) = extract(&frames)?;
            values.extend(v);
            candidates.extend(point);
            let mut hash = Sha256::new();
            for f in frames {
                hash.update(f);
            }
            hashes.push(format!("{:x}", hash.finalize()));
        }
    }
    let tmp = destination.with_extension("pending");
    let mut out = Writer::create(&tmp)?;
    out.strings("ids", &ids)?;
    out.float_array("values", &[22, 2, 3, 41], &values)?;
    out.float_array("candidates", &[22, 2, 3, 4], &candidates)?;
    out.string_array("asset_hashes", &[22, 2, 3], &hashes)?;
    out.string("source", &digest(source)?)?;
    out.finish()?;
    fs::hard_link(&tmp, destination)?;
    fs::remove_file(tmp)?;
    Ok(())
}

pub mod disk;
pub mod register;
