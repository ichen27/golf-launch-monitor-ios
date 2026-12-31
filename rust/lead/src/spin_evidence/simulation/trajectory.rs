//! Calibrated 240 Hz reconstruction for the original RGB trajectory study.
//! The first pass follows outward motion without an impact time or ball mass.
//! A separate fit may use the fixed seven-gram practice-ball setting.
use super::{images::Lens, Result};
use crate::{impact::trust::Bounded, launch::RADIUS, spin_evidence::delivery::median};
use glam::{DVec2 as P, DVec3 as V};
use std::f64::consts::PI;
pub mod score;
#[cfg(test)]
mod tests;
#[derive(Debug, Clone, Copy)]
pub struct Point {
    pub frame: usize,
    pub image: V,
    pub confidence: f64,
    pub uncertainty: Option<V>,
}
impl Point {
    pub fn from_row(i: usize, row: &[f64]) -> Result<Self> {
        if !matches!(row.len(), 4 | 7) || row.iter().any(|v| !v.is_finite()) {
            return Err("expected four or seven finite proposal components".into());
        }
        Ok(Self {
            frame: i,
            image: V::from_slice(row),
            confidence: row[3],
            uncertainty: (row.len() == 7).then(|| V::from_slice(&row[4..])),
        })
    }
    pub fn row(self) -> Vec<f64> {
        let mut values = vec![
            self.frame as f64,
            self.image.x,
            self.image.y,
            self.image.z,
            self.confidence,
        ];
        if let Some(v) = self.uncertainty {
            values.extend(v.to_array());
        }
        values
    }
}
pub type Detections = Vec<Vec<Vec<f64>>>;
#[derive(Default)]
pub struct Track {
    pub rest: Option<V>,
    /// Full-width stationary measurement, including confidence and any
    /// uncertainty channels carried forward in the temporal study cache.
    pub origin: Vec<f64>,
    pub points: Vec<Point>,
}
pub fn moving_points(cam: &Lens, frames: &[Vec<Vec<f64>>]) -> Result<Track> {
    let ground = V::from_array(cam.project(V::Z * RADIUS));
    let rows = frames
        .iter()
        .enumerate()
        .map(|(i, row)| {
            row.iter()
                .map(|x| Point::from_row(i, x))
                .collect::<Result<Vec<_>>>()
        })
        .collect::<Result<Vec<_>>>()?;
    let rest = rows
        .iter()
        .take(5)
        .filter_map(|row| {
            row.iter()
                .rev()
                .filter(|r| {
                    let d = r.image - ground;
                    d.x.abs() < 7.
                        && d.y > -27.
                        && d.y < 5.
                        && r.confidence > 0.22
                        && d.z.abs() < 5.
                })
                .max_by(|a, b| a.confidence.total_cmp(&b.confidence))
        })
        .collect::<Vec<_>>();
    if rest.is_empty() {
        return Ok(Track::default());
    }
    let center = V::from_array(std::array::from_fn(|k| {
        median(rest.iter().map(|p| p.image[k]).collect()).unwrap()
    }));
    let mut result = Track {
        rest: Some(center),
        origin: center.to_array().to_vec(),
        points: vec![],
    };
    result
        .origin
        .push(median(rest.iter().map(|p| p.confidence).collect()).unwrap());
    if rest.iter().all(|p| p.uncertainty.is_some()) {
        for k in 0..3 {
            result
                .origin
                .push(median(rest.iter().map(|p| p.uncertainty.unwrap()[k]).collect()).unwrap());
        }
    }
    let delta = |p: &Point| (p.image - center).truncate();
    let mut paths: Vec<Vec<Point>> = vec![];
    let mut stationary = 0;
    for (i, row) in rows.iter().enumerate() {
        let mut additions = vec![];
        let mut still = false;
        for p in row {
            let d = p.image.z;
            if !(0.4 * ground.z < d && d < 1.45 * ground.z) || p.confidence < 0.18 {
                continue;
            }
            let v = delta(p);
            let r = v.length();
            if r < 1.1 && p.confidence > 0.45 && (d - center.z).abs() < 0.85 {
                still = true;
            }
            if r < 1. || v.y > 2_f64.max(r * 0.35) || i < 2 {
                continue;
            }
            let mut best: &[Point] = &[];
            for sequence in &paths {
                if sequence.len() <= best.len() {
                    continue;
                }
                let last = sequence.last().unwrap();
                let gap = (i - last.frame) as f64;
                if !(1.0..=5.).contains(&gap) {
                    continue;
                }
                let old = delta(last);
                if r < old.length() + 0.25
                    || (d - last.image.z).abs() > 3.5
                    || r - old.length() > gap * 170.
                    || old.perp_dot(v).abs() / r > 3.5
                    || old.dot(v) <= 0.
                {
                    continue;
                }
                if sequence.len() > 1 {
                    let prev = &sequence[sequence.len() - 2];
                    let ratio = gap / (last.frame - prev.frame) as f64;
                    let step = (old - delta(prev)) * ratio;
                    if (v - old - step).length() > 4_f64.max(0.42 * step.length()) * gap {
                        continue;
                    }
                }
                best = sequence;
            }
            let mut extension = best.to_vec();
            extension.push(*p);
            additions.push(extension);
        }
        if still && i + 4 >= frames.len() {
            stationary += 1;
        }
        paths.extend(additions);
    }
    if stationary >= 3 {
        return Ok(result);
    }
    let value = |items: &[Point]| items.iter().map(|p| p.confidence + 0.15).sum::<f64>();
    if let Some(path) = paths
        .into_iter()
        .rev()
        .max_by(|a, b| value(a).total_cmp(&value(b)))
    {
        if path.len() >= 4 && delta(path.last().unwrap()).length() >= 3. {
            result.points = path;
        }
    }
    Ok(result)
}
pub fn fit(
    cam: &Lens,
    origin: V,
    track: &[Point],
    foam_grams: Option<f64>,
) -> Result<Option<[f64; 5]>> {
    if foam_grams.is_some_and(|m| !(3.0..=14.).contains(&m)) {
        return Err("expected a configured foam mass in grams".into());
    }
    if track.len() < 4 || track.windows(2).any(|p| p[1].frame <= p[0].frame) || !origin.is_finite()
    {
        return Err("need four ordered trajectory samples and a resting observation".into());
    }
    let c = &cam.camera;
    let ground = V::from_array(cam.project(V::Z * RADIUS));
    let slope = cam.project(V::Z * (RADIUS + 0.05))[1] - ground.y;
    let z = (RADIUS + 0.05 * (origin.y - ground.y) / slope).clamp(RADIUS, 0.085);
    let ticks =
        |p: &Point| p.frame as f64 + c.readout * 240. * ((p.image.y + 0.5) / c.height as f64 - 0.5);
    let travel = |p: &Point| (p.image - origin).truncate().length();
    let n = track.len();
    let avg = track.iter().map(ticks).sum::<f64>() / n as f64;
    let slope = track
        .iter()
        .map(|p| (ticks(p) - avg) * travel(p))
        .sum::<f64>()
        / track.iter().map(|p| (ticks(p) - avg).powi(2)).sum::<f64>();
    let start = ticks(&track[0]);
    let imp = start - (travel(&track[0]) / slope.max(0.1)).clamp(0.1, 10.);
    let dist = c.eye.length();
    let last = track[n - 1];
    let v = (last.image - origin).truncate() * P::new(1., -1.) / c.focal;
    let ray = c.matrix.transpose() * v.extend(0.);
    let diameter = track[n - 3..].iter().map(|p| p.image.z).sum::<f64>() / 3.;
    let vz = ((ground.z / diameter - 1.) * dist * 240. / (ticks(&track[n - 2]) - imp).max(0.5))
        .clamp(0., 95.);
    let dt = ticks(&last) - imp;
    let vel = ray * (dist + vz * dt / 240.) * 240. / dt.max(0.5) + vz * c.matrix.row(2);
    let init = [
        vel.x.clamp(0.01, 109.),
        vel.y.clamp(-99., 99.),
        vel.z.clamp(0., 105.),
        imp.clamp(-0.49, start),
        z,
    ];
    let bounded = Bounded {
        low: [0., -110., 0., -0.5, RADIUS],
        high: [115., 110., 115., ticks(&track[n - 4]) + 0.25, 0.09],
        units: [30., 20., 20., 2., 0.01],
        delta: None,
        ftol: 1e-8,
    };
    let errors = |q: [f64; 5], rolling: bool| {
        let velocity = V::from_slice(&q);
        let speed = velocity.length();
        let horizontal = velocity.truncate().length().max(1e-6);
        let normal = (velocity.truncate() * (-velocity.z) / horizontal).extend(horizontal);
        let drag = 0.23 + 0.12 / (1. + (speed / 32.).powi(6));
        let lift = 0.25 / (1. + (speed / 65.).powi(3));
        let force = 0.5 * 1.184 * PI * RADIUS * RADIUS / 0.04593;
        let acc = force * speed * (lift * normal - drag * velocity) - 9.80665 * V::Z;
        let mut diff = Vec::with_capacity(3 * n + 2);
        for p in track {
            let t = (ticks(p) - q[3]).max(0.) / 240.;
            let mut xyz = if let Some(grams) = foam_grams {
                let rate = 0.5 * 1.184 * 0.35 * PI * 0.0213_f64.powi(2) * 1000. / grams * speed;
                (rate * t).ln_1p() / rate.max(1e-12) * velocity - 4.903325 * t * t * V::Z
            } else {
                t * (velocity + 0.5 * t * acc)
            };
            xyz.z += q[4];
            if rolling && acc.z < 0. {
                let g = -acc.z;
                let landing =
                    (velocity.z + (velocity.z.powi(2) + 2. * g * (q[4] - RADIUS)).sqrt()) / g;
                let elapsed = (t - landing).max(0.);
                let travel = -(-2.88 * elapsed).exp_m1() / 2.88;
                xyz -= (elapsed - travel) * velocity.truncate().extend(0.);
                xyz.z = xyz.z.max(RADIUS);
            }
            let weight = p.confidence.clamp(0.2, 1.).powf(1.5);
            let scale = p.uncertainty.map_or(V::new(0.28, 0.28, 0.45), |v| {
                (v * 1.6).max(V::new(0.095, 0.095, 0.16))
            });
            let delta = (V::from_array(cam.project(xyz)) - p.image) * weight / scale;
            diff.extend(delta.to_array());
        }
        let rest = V::from_array(cam.project(V::Z * q[4]));
        diff.extend(((rest - origin).truncate() / 0.15).to_array());
        diff
    };
    let solve = |mut p: [f64; 5], roll: bool| -> Result<_> {
        for (j, v) in p.iter_mut().enumerate() {
            *v = v.clamp(
                bounded.low[j] + 1e-10 * bounded.low[j].abs().max(1.),
                bounded.high[j] - 1e-10 * bounded.high[j].abs().max(1.),
            );
        }
        let (q, ok) = bounded.fit_status(p, 100, |x| Ok(errors(x, roll)))?;
        let residual = errors(q, roll);
        let cost = residual.iter().map(|v| v.hypot(1.) - 1.).sum::<f64>();
        Ok((q, ok, cost, residual))
    };
    let mut best = solve(init, false)?;
    if foam_grams.is_none() && best.0[2] < 0.9 {
        let mut guess = best.0;
        guess[2] = guess[2].clamp(0.08, 0.4);
        let other = solve(guess, true)?;
        if other.1 && other.2 < best.2 {
            best = other;
        }
    }
    let ([x, y, z, impact, _], ok, _, residual) = best;
    let speed = V::new(x, y, z).length() / 0.44704;
    let err = median(residual.into_iter().map(f64::abs).collect()).ok_or("no errors")?;
    Ok((ok && err <= 4. && speed <= 245.).then(|| {
        [
            speed,
            z.atan2(x.hypot(y)).to_degrees(),
            y.atan2(x).to_degrees(),
            impact,
            err,
        ]
    }))
}
pub fn measure(
    cam: &Lens,
    frames: &[Vec<Vec<f64>>],
    foam_grams: Option<f64>,
) -> Result<(Track, Option<[f64; 5]>)> {
    let track = moving_points(cam, frames)?;
    let estimate = if let (Some(rest), false) = (track.rest, track.points.is_empty()) {
        fit(cam, rest, &track.points, foam_grams)?
    } else {
        None
    };
    Ok((track, estimate))
}
