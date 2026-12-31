//! Geometry and club silhouette measurements from a localized impact window.
use super::{station, Features};
use crate::{
    impact::trust::Bounded,
    launch::RADIUS,
    spin_evidence::{delivery::median, Pair, Result},
};
use glam::{DMat3, DVec2 as P, DVec3 as V};
use serde::Deserialize;
use serde_json::Value;

const W: usize = 464;
const H: usize = 192;
const T: usize = 16;
const SIZE: usize = W * H;
pub type Candidate = [f64; 4];
pub type Track = [f64; 5];

#[derive(Deserialize)]
struct Metadata {
    mode: String,
    station: Option<String>,
    club: String,
    eye: [f64; 3],
    matrix: [[f64; 3]; 3],
    offset: Pair,
    focal: f64,
    address: Pair,
    scan: f64,
    exposure: f64,
}

pub fn candidate_path(rows: &[Vec<Candidate>], address: Pair, size: f64) -> Option<Vec<Track>> {
    let pos = |x: f64, y: f64| P::new(x, y);
    let address = P::from_array(address);
    let rest = rows
        .iter()
        .take(5)
        .filter_map(|frame| {
            frame
                .iter()
                .find(|&&[x, y, _, p]| p > 0.18 && pos(x, y).distance(address) < 5.)
        })
        .collect::<Vec<_>>();
    let center = if rest.is_empty() {
        address
    } else {
        P::from_array(std::array::from_fn(|j| {
            median(rest.iter().map(|r| r[j]).collect()).unwrap()
        }))
    };
    let mut paths: Vec<(Vec<Track>, f64)> = vec![];
    let mut still = 0;
    for (i, frame) in rows.iter().enumerate().skip(5) {
        if i + 4 >= rows.len()
            && frame
                .iter()
                .any(|&[x, y, _, p]| p > 0.32 && pos(x, y).distance(center) < 2.5)
        {
            still += 1;
        }
        let mut extra = vec![];
        for &[x, y, d, p] in frame {
            let delta = pos(x, y) - center;
            let r = delta.length();
            if !(d > 0.4 * size
                && d < 1.53 * size
                && p >= 0.18
                && r > (0.52 * size).max(3.)
                && delta.y < 0.35 * r)
            {
                continue;
            }
            let (mut history, mut weight) = (&[][..], 0.);
            for (chain, score) in &paths {
                let &[j, u, v, _, _] = chain.last()?;
                let gap = i as f64 - j;
                let prev = pos(u, v) - center;
                let leg = prev.length();
                if gap > 3.
                    || leg >= r - 0.4
                    || r - leg > 130. * gap
                    || *score <= weight
                    || delta.dot(prev) < 0.
                    || prev.perp_dot(delta).abs() / r > 4.25
                {
                    continue;
                }
                if chain.len() > 1 {
                    let [k, a, b, _, _] = chain[chain.len() - 2];
                    let error = ((pos(x, y) - pos(u, v)) / gap - (pos(u, v) - pos(a, b)) / (j - k))
                        .length();
                    if error > 6_f64.max((r - leg) * 0.38) {
                        continue;
                    }
                }
                history = chain;
                weight = *score;
            }
            let mut chain = history.to_vec();
            chain.push([i as f64, x, y, d, p]);
            extra.push((chain, weight + p + 0.25));
        }
        paths.extend(extra);
    }
    let (best, _) = paths.into_iter().rev().max_by(|a, b| a.1.total_cmp(&b.1))?;
    (still < 3 && best.len() >= 2 && best[0][0] <= 9.).then_some(best)
}

fn fit(start: [f64; 4], residual: impl Fn([f64; 4]) -> Vec<f64>) -> Result<([f64; 4], Vec<f64>)> {
    // Match the camera study's bounded trust-region solve. A fit at the
    // evaluation cap still provides the original study's last iterate.
    let solver = Bounded {
        low: [0.01, -40., -9., 4.4],
        high: [110., 40., 70., 7.6],
        units: [1.; 4],
        delta: None,
        ftol: 1e-8,
    };
    let (x, _) = solver.fit_status(start, 17, |p| {
        Ok(residual(p).into_iter().map(|r| r / 0.65).collect())
    })?;
    Ok((x, residual(x)))
}

fn launch(meta: &Metadata, path: &[Track]) -> Result<[f64; 13]> {
    let portrait = meta.mode == "portrait";
    let screen = if portrait {
        P::new(540., 960.)
    } else {
        P::new(960., 540.)
    };
    let focal = meta.focal;
    let matrix = DMat3::from_cols_array_2d(&meta.matrix).transpose();
    let ball = V::Z * (RADIUS + if meta.club == "Driver" { 0.035 } else { 0. });
    let start = matrix * (ball - V::from_array(meta.eye));
    if start.z <= 0. || path.len() < 2 {
        return Err("invalid dual camera geometry".into());
    }
    let initial = start.truncate() * focal / start.z;
    let mut times = Vec::new();
    let mut offsets = Vec::new();
    for &[i, x, y, ..] in path {
        let uv = P::new(x, y) + P::from_array(meta.offset) + P::splat(0.5);
        let scan = if portrait {
            0.5 - uv.x / screen.x
        } else {
            uv.y / screen.y - 0.5
        };
        times.push(i + 240. * meta.scan * scan);
        offsets.push((uv - 0.5 * screen) * P::new(1., -1.));
    }
    let end = times.len() - 1;
    let d0 = offsets[0].distance(initial);
    let d1 = offsets[end].distance(initial);
    let rate = (d1 - d0) / (times[end] - times[0]);
    let frame = (times[0] - d0 / rate.max(1.)).clamp(4.6, 7.4);
    let last = (times[end] - frame).max(0.45) / 240.;
    let speed = (offsets[end] - initial) / focal * start.z / last;
    let vel = matrix.transpose() * speed.extend(0.);
    let vx = if portrait {
        vel.x
    } else {
        (vel.x * 2.5).max(10.)
    };
    let guess = [vx.clamp(2., 95.), 0., vel.z.clamp(-6., 60.), frame];
    let residual = |[x, y, z, when]: [f64; 4]| {
        let v = V::new(x, y, z);
        let mut errors = Vec::with_capacity(path.len() * 3 + 1);
        let mut diameters = Vec::with_capacity(path.len());
        for (i, &t) in times.iter().enumerate() {
            let dt = (t - when) / 240.;
            let pos = v * (dt * (1. - 0.003 * v.length() * dt)) - V::Z * (4.903325 * dt * dt);
            let view = start + matrix * pos;
            let delta = focal * view.truncate() / view.z - offsets[i];
            errors.extend([delta.x, delta.y]);
            diameters.push((2. * RADIUS * focal / view.z - path[i][3]) * 0.88);
        }
        errors.extend(diameters);
        errors.push(y * 0.045);
        errors
    };
    let ([x, y, z, when], err) = fit(guess, residual)?;
    let delta = (offsets[end] - initial) / last;
    Ok([
        V::new(x, y, z).length() / 0.44704,
        z.atan2(x.hypot(y)).to_degrees(),
        y.atan2(x).to_degrees(),
        when,
        err.iter().map(|r| r.abs()).sum::<f64>() / err.len() as f64,
        path.len() as f64,
        rate,
        delta.x,
        delta.y,
        d1,
        path.iter().map(|p| p[4]).sum::<f64>() / path.len() as f64,
        path[0][3],
        path[end][3],
    ])
}

fn neighbors(index: usize, h: usize, mut visit: impl FnMut(usize)) {
    let (x, y) = (index % W, index / W);
    for b in y.saturating_sub(1)..=(y + 1).min(h - 1) {
        for a in x.saturating_sub(1)..=(x + 1).min(W - 1) {
            visit(b * W + a);
        }
    }
}

fn silhouette(mask: &[bool], h: usize, center: P, radius: f64) -> Vec<usize> {
    let mut eroded = vec![false; mask.len()];
    for (i, &b) in mask.iter().enumerate() {
        if b {
            let mut keep = true;
            neighbors(i, h, |j| keep &= mask[j]);
            eroded[i] = keep;
        }
    }
    let mut live = vec![false; mask.len()];
    for (i, &b) in eroded.iter().enumerate() {
        if b {
            neighbors(i, h, |j| live[j] = true);
        }
    }
    for (i, b) in live.iter_mut().enumerate() {
        if *b && P::new((i % W) as f64, (i / W) as f64).distance_squared(center) <= radius * radius
        {
            *b = false;
        }
    }
    let mut best = vec![];
    for i in 0..live.len() {
        if !live[i] {
            continue;
        }
        let mut region = vec![i];
        live[i] = false;
        let mut cursor = 0;
        while cursor < region.len() {
            neighbors(region[cursor], h, |j| {
                if live[j] {
                    live[j] = false;
                    region.push(j);
                }
            });
            cursor += 1;
        }
        if region.len() > best.len() {
            best = region;
        }
    }
    best
}

fn club_pixels(frames: &[u8], [x, y]: Pair, diameter: f64) -> Result<[f64; 80]> {
    let top = (y - 5. * diameter).max(0.) as usize;
    let base = ((y + 2.8 * diameter) as usize).min(H);
    if base <= top {
        return Err("invalid address crop".into());
    }
    let h = base - top;
    let image = |i: usize| &frames[i * SIZE + top * W..i * SIZE + base * W];
    let bg = (0..h * W)
        .map(|i| {
            let mut samples = [0, 1, 14, 15].map(|j| image(j)[i]);
            samples.sort_unstable();
            samples[1].midpoint(samples[2])
        })
        .collect::<Vec<_>>();
    let mut out = [0.; 80];
    let center = P::new(x.round_ties_even(), (y - top as f64).round_ties_even());
    let radius = (0.55 * diameter).round_ties_even().max(2.);
    for (i, stats) in out.as_chunks_mut::<10>().0.iter_mut().enumerate() {
        let data = image(2 + i);
        let mask = data
            .iter()
            .zip(&bg)
            .map(|(&a, &b)| a.abs_diff(b) > 27)
            .collect::<Vec<_>>();
        let pixels = silhouette(&mask, h, center, radius);
        let Some(edge) = pixels.iter().map(|k| k / W).max() else {
            continue;
        };
        let mut a = vec![];
        let mut b = vec![];
        let mut light = 0.;
        for &k in &pixels {
            light += data[k] as f64;
            if (k / W) as f64 > edge as f64 - 1.45 * diameter {
                a.push(((k % W) as f64 - x) / diameter);
                b.push(((k / W + top) as f64 - y) / diameter);
            }
        }
        let n = a.len() as f64;
        let u = a.iter().sum::<f64>() / n;
        let v = b.iter().sum::<f64>() / n;
        let spread =
            |s: &[f64], m: f64| (s.iter().map(|x| (x - m).powi(2)).sum::<f64>() / n).sqrt();
        *stats = [
            u,
            v,
            spread(&a, u),
            spread(&b, v),
            a.iter()
                .zip(&b)
                .map(|(x, y)| (x - u) * (y - v))
                .sum::<f64>()
                / n,
            a.iter().copied().fold(f64::INFINITY, f64::min),
            a.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            b.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            n / diameter.powi(2),
            light / pixels.len() as f64 / 255.,
        ];
    }
    Ok(out)
}

/// Pixel-only track and launch for the independent portrait spin reader.
pub fn tracked_launch(
    meta: &Value,
    candidates: &[Vec<Candidate>],
) -> Result<Option<(Vec<Track>, [f64; 3])>> {
    let meta: Metadata = serde_json::from_value(meta.clone()).map_err(|e| e.to_string())?;
    if meta.mode != "portrait"
        || meta.station.as_deref() != Some("trailArm")
        || candidates.len() != T
    {
        return Err("expected a complete trail-arm portrait window".into());
    }
    let diameter = meta.focal * 2. * RADIUS / V::from_array(meta.eye).length();
    if !diameter.is_finite() || diameter <= 0. {
        return Err("invalid camera diameter".into());
    }
    let Some(path) = candidate_path(candidates, meta.address, diameter) else {
        return Ok(None);
    };
    let values = launch(&meta, &path)?;
    Ok(Some((path, [values[0], values[1], values[2]])))
}

pub fn extract(
    meta: &Value,
    frames: &[u8],
    candidates: &[Vec<Candidate>],
) -> Result<Option<Features>> {
    let meta: Metadata = serde_json::from_value(meta.clone()).map_err(|e| e.to_string())?;
    if frames.len() != T * SIZE || candidates.len() != T {
        return Err("expected a complete upright grayscale window and 16 detection lists".into());
    }
    if meta.station.as_deref().unwrap_or("rear") != station(&meta.mode)? {
        return Err("wrong camera station".into());
    }
    let [loft, _, length, mass] = crate::portrait::clubs()
        .into_iter()
        .find(|(name, _)| *name == meta.club)
        .ok_or("unknown club")?
        .1;
    let diameter = meta.focal * 2. * RADIUS / V::from_array(meta.eye).length();
    if !diameter.is_finite() || diameter <= 0. || meta.scan.abs() > 0.00417 {
        return Err("invalid camera measurements".into());
    }
    let Some(path) = candidate_path(candidates, meta.address, diameter) else {
        return Ok(None);
    };
    let mut values = [0.; 99];
    values[..13].copy_from_slice(&launch(&meta, &path)?);
    values[13..19].copy_from_slice(&[loft, length, mass, meta.scan, meta.exposure, diameter]);
    values[19..].copy_from_slice(&club_pixels(frames, meta.address, diameter)?);
    if values.iter().any(|v| !v.is_finite()) {
        return Err("nonfinite camera feature".into());
    }
    Ok(Some(values))
}
