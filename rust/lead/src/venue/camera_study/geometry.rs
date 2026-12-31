//! Archived fixed-track geometry for regulation balls. Never promote a
//! rejected fit or let calibration consume labels from the renderer.
use super::*;
use crate::{
    impact::trust::{norm, Bounded, Quadratic},
    launch::{Air, Dynamics, INITIAL, RADIUS},
};
use glam::{DMat3 as M, DVec2 as P, DVec3 as V};

mod lead;
#[cfg(test)]
mod tests;

type Params = [f64; 4];
const FPS: f64 = 240.;
fn xyz(p: Params) -> V {
    V::new(p[0], p[1], p[2])
}
fn angles(v: V) -> [f64; 3] {
    [
        v.length() / 0.44704,
        v.z.atan2(v.x.hypot(v.y)).to_degrees(),
        v.y.atan2(v.x).to_degrees(),
    ]
}

/// Unconstrained trust-region least squares with a soft-L1 pixel loss. The
/// Lead time parameter and velocity are scaled by the Jacobian column norms.
fn fit(
    mut p: Params,
    scale: f64,
    limit: usize,
    adaptive: bool,
    residual: impl Fn(Params) -> Vec<f64>,
) -> Option<Params> {
    let cost = |r: &[f64]| {
        r.iter()
            .map(|v| scale * scale * ((v / scale).hypot(1.) - 1.))
            .sum::<f64>()
    };
    let mut r = residual(p);
    if r.is_empty() || r.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let mut loss = cost(&r);
    let mut radius = norm(&p);
    let mut inverse = [1.; 4];
    let mut alpha = 0.;
    let mut calls = 1;
    loop {
        let j: [Vec<f64>; 4] = std::array::from_fn(|i| {
            let mut q = p;
            q[i] += f64::EPSILON.sqrt() * q[i].abs().max(1.).copysign(q[i]);
            let mut v = residual(q);
            for (e, &b) in v.iter_mut().zip(&r) {
                *e = (*e - b) / (q[i] - p[i]);
            }
            v
        });
        let mut g = vec![0.; 4];
        let mut h = vec![vec![0.; 4]; 4];
        for (k, &e) in r.iter().enumerate() {
            let w = (e / scale).hypot(1.).recip();
            for i in 0..4 {
                g[i] += e * w * j[i][k];
                for a in 0..=i {
                    h[i][a] += w.powi(3) * j[i][k] * j[a][k];
                }
            }
        }
        if g.iter().all(|x| x.abs() < 1e-8) {
            return Some(p);
        }
        if calls >= limit {
            return None;
        }
        if adaptive {
            for i in 0..4 {
                let s = h[i][i].sqrt();
                inverse[i] = if calls == 1 {
                    if s == 0. {
                        1.
                    } else {
                        s
                    }
                } else {
                    s.max(inverse[i])
                };
            }
            if calls == 1 {
                radius = norm(&std::array::from_fn::<_, 4, _>(|i| p[i] * inverse[i]));
            }
            for i in 0..4 {
                g[i] /= inverse[i];
                for a in 0..=i {
                    h[i][a] /= inverse[i] * inverse[a];
                }
            }
        }
        if radius == 0. {
            radius = 1.;
        }
        let quad = Quadratic { g, h };
        while calls < limit {
            let (step, damping) = quad.step(radius, alpha).ok()?;
            let predicted = quad.reduction(&step);
            let delta: Params = std::array::from_fn(|i| step[i] / inverse[i]);
            let q = std::array::from_fn(|i| p[i] + delta[i]);
            let next = residual(q);
            calls += 1;
            let size = norm(&step);
            let new_loss = cost(&next);
            if !new_loss.is_finite() {
                radius = size * 0.25;
                continue;
            }
            let gain = loss - new_loss;
            let ratio = if predicted > 0. { gain / predicted } else { 0. };
            let previous = radius;
            if ratio < 0.25 {
                radius = 0.25 * size;
            } else if ratio > 0.75 && size > 0.95 * radius {
                radius *= 2.;
            }
            let converged =
                (gain < 1e-8 * loss && ratio > 0.25) || norm(&delta) < 1e-8 * (1e-8 + norm(&p));
            if gain > 0. {
                p = q;
                r = next;
                loss = new_loss;
            }
            if converged {
                return Some(p);
            }
            alpha = damping * previous / radius;
            if gain > 0. {
                break;
            }
        }
    }
}
fn vector<const N: usize>(v: &Value) -> Option<[f64; N]> {
    let a = v.as_array()?;
    if a.len() != N {
        return None;
    }
    let mut out = [0.; N];
    for (x, s) in out.iter_mut().zip(a) {
        *x = s.as_f64()?;
    }
    Some(out)
}
fn bounded(v: &Value, key: &str, lo: f64, hi: f64) -> Option<f64> {
    v[key].as_f64().filter(|x| (lo..=hi).contains(x))
}
struct Behind {
    focal: f64,
    rotation: M,
    origin: V,
    points: Vec<(f64, V, f64)>,
}
fn portrait(raw: &Value, m: &Value, tee: f64, centers: bool) -> Option<Behind> {
    let track = raw["track"].as_array()?;
    if !(4..=11).contains(&track.len())
        || m["mode"] != "portrait"
        || !m["foam"].is_null()
        || m["k1"].as_f64().unwrap_or(0.) != 0.
        || !(0.0..=0.102).contains(&tee)
    {
        return None;
    }
    let matrix = serde_json::from_value::<[[f64; 3]; 3]>(m["matrix"].clone()).ok()?;
    let rotation = M::from_cols_array_2d(&matrix).transpose();
    if !(rotation.transpose() * rotation).abs_diff_eq(M::IDENTITY, 1e-5) {
        return None;
    }
    let eye = V::from_array(vector(&m["eye"])?);
    let [u, v] = vector(&m["offset"])?;
    if !(0.0..=76.).contains(&u) || !(0.0..=768.).contains(&v) {
        return None;
    }
    let focal = bounded(m, "focal", 655., 700.)?;
    let scan = bounded(m, "scan", 0., 0.01)?;
    let origin = rotation * (V::Z * (RADIUS + tee) - eye);
    if centers {
        let yaw = matrix[2][1].atan2(matrix[2][0]);
        let across = eye.y * yaw.cos() - eye.x * yaw.sin();
        if (across + 0.48).abs() <= 0.08 {
            return None;
        }
    }
    if origin.z < 0.25 {
        return None;
    }
    let mut points = vec![];
    let mut last_frame = 4.;
    let mut last_tick = f64::NEG_INFINITY;
    for value in track {
        let [frame, x, y, size, confidence] = vector(value)?;
        let observed = V::new(x + u - 269.5, 479.5 - y - v, size);
        let tick = frame - FPS * scan * observed.x / 540.;
        if frame.fract() != 0.
            || frame > 15.
            || frame - last_frame < 1.
            || tick <= last_tick
            || !(0.0..464.).contains(&x)
            || !(0.0..192.).contains(&y)
            || size <= 0.
            || confidence <= 0.
            || confidence > 1.
        {
            return None;
        }
        last_frame = frame;
        last_tick = tick;
        let vertical = y.min(191. - y);
        let edge = if centers {
            vertical
        } else {
            x.min(463. - x).min(vertical)
        };
        let weight = (confidence * (0.5 + edge / size).clamp(0., 1.)).powi(2);
        points.push((tick, observed, weight));
    }
    Some(Behind {
        focal,
        rotation,
        origin,
        points,
    })
}
fn behind(raw: &Value, m: &Value) -> Option<Value> {
    let values = vector::<12>(&raw["values"])?;
    let station = vector::<128>(&raw["station"])?;
    if station[38] != 0. || station[39] != 0. || !(4.4..=7.6).contains(&station[15]) {
        return None;
    }
    let Behind {
        focal,
        rotation,
        origin,
        points,
    } = portrait(raw, m, station[36] / 1000., false)?;
    let law = Dynamics::new(
        [values[0], values[1], values[2], values[10], values[11]],
        Air::Regulation(INITIAL),
    )
    .ok()?;
    let v = law.initial().velocity;
    let accel = law.acceleration(v, 0.);
    let errors = |p: Params, weighted: bool| {
        let mut out = Vec::with_capacity(points.len() * 3);
        for &(tick, obs, weight) in &points {
            let dt = (tick - p[3]) / FPS;
            let pos = origin + rotation * (dt * (xyz(p) + 0.5 * dt * accel));
            let predicted = V::new(pos.x, pos.y, 2. * RADIUS) * focal / pos.z;
            out.extend(((predicted - obs) * if weighted { weight } else { 1. }).to_array());
        }
        out
    };
    let p = fit([v.x, v.y, v.z, station[15]], 0.15, 36, false, |p| {
        errors(p, true)
    })?;
    let [speed, elevation, direction] = angles(xyz(p));
    let residual = errors(p, false);
    if p[3] <= 4.4
        || p[3] >= 7.6
        || p[3] >= points[0].0
        || speed <= 0.
        || speed > 230.
        || elevation <= 0.
        || elevation >= 90.
        || direction.abs() >= 45.
        || residual.iter().map(|x| x.abs()).sum::<f64>() / residual.len() as f64 > 0.65
        || (speed - values[0]).abs() > 10.
        || (elevation - values[1]).abs() > 3.
        || (direction - values[2]).abs() > 2.
    {
        return None;
    }
    let mut output = raw.clone();
    for (i, value) in [speed, elevation, direction].into_iter().enumerate() {
        output["values"][i] = json!(value);
    }
    Some(output)
}
struct Sensor {
    center: V,
    rotation: M,
    focal: f64,
}
impl Sensor {
    fn from(m: &Value) -> Option<Self> {
        let up = V::from_array(vector(&m["up"])?).try_normalize()?;
        let f = m["focal"].as_f64()?;
        let height = m["height"].as_f64()?;
        let ball = m["tee"].as_f64()? + RADIUS;
        let ray = |point: &Value, h: f64| {
            let v = V::new(
                point["x"].as_f64()? - 479.5,
                269.5 - point["y"].as_f64()?,
                f,
            );
            (v.dot(up) < 0. && h > 0.).then(|| -h * v / v.dot(up))
        };
        let center = ray(&m["ball"], height - ball)?;
        let delta = ray(&m["target"], height)? - center + ball * up;
        if delta.length() < 0.01 {
            return None;
        }
        let forward = delta.normalize();
        Some(Self {
            center,
            rotation: M::from_cols(forward, up.cross(forward), up),
            focal: f,
        })
    }
    fn project(&self, offset: V) -> V {
        let p = self.center + self.rotation * offset;
        V::new(
            479.5 + self.focal * p.x / p.z,
            269.5 - self.focal * p.y / p.z,
            2. * RADIUS * self.focal / p.z,
        )
    }
}
fn trail_law(speed: f64, _ratio: f64) -> (f64, f64) {
    (
        0.23 + 0.12 / (1. + (speed / 32.).powi(6)),
        0.25 / (1. + (speed / 65.).powi(3)),
    )
}
fn trail(raw: &Value, m: &Value) -> Option<Value> {
    let launch = &raw["launch"];
    let track = raw["track"].as_array()?;
    if track.len() < 5
        || !m["foam"].is_null()
        || ["matStart", "screenEdge"]
            .iter()
            .any(|k| !m[k].is_null() && m[k] != false)
        || m["k1"].as_f64() != Some(0.)
    {
        return None;
    }
    let mut data = vec![];
    let mut last = None;
    for p in track {
        let time = p["time"].as_f64()?;
        let obs = V::new(
            p["pixel"]["x"].as_f64()?,
            p["pixel"]["y"].as_f64()?,
            p["diameter"].as_f64()?,
        );
        if obs.z <= 0. || last.is_some_and(|t| time <= t || time - t >= 0.03) {
            return None;
        }
        data.push((time, obs));
        last = Some(time);
    }
    let t0 = data[0].0;
    if !(0.015..=0.09).contains(&(last? - t0)) {
        return None;
    }
    let cam = Sensor::from(m)?;
    let shot = [
        launch["mph"].as_f64()?,
        launch["elevation"].as_f64()?,
        launch["direction"].as_f64()?,
    ];
    let law = Dynamics::new([shot[0], shot[1], shot[2], 0., 0.], Air::Law(&trail_law)).ok()?;
    let v = law.initial().velocity;
    let accel = law.acceleration(v, 0.);
    let lag = (t0 - launch["impactSeconds"].as_f64()?) * FPS;
    let errors = |p: Params| {
        let mut values = Vec::with_capacity(data.len() * 3);
        for &(time, obs) in &data {
            let dt = time - t0 + p[3] / FPS;
            let mut diff = cam.project(dt * (xyz(p) + 0.5 * dt * accel)) - obs;
            diff.z *= 0.55;
            values.extend(diff.to_array());
        }
        values
    };
    let p = fit([v.x, v.y, v.z, lag], 0.65, 14, false, errors)?;
    let [speed, elevation, direction] = angles(xyz(p));
    let impact = t0 - p[3] / FPS;
    let median = calibration::percentile(
        errors(p)
            .as_chunks::<3>()
            .0
            .iter()
            .map(|[x, y, _]| x.hypot(*y))
            .collect(),
        0.5,
    );
    if median > 1.5
        || p[3] <= 0.
        || p[3] >= 10.
        || impact < 0.
        || !(3.0..=205.).contains(&speed)
        || !(0.1..=60.).contains(&elevation)
        || direction.abs() >= 30.
        || (speed - shot[0]).abs() > 6.
        || (elevation - shot[1]).abs() > 3.
        || (direction - shot[2]).abs() > 3.
    {
        return None;
    }
    let mut output = raw.clone();
    for (k, v) in [
        ("mph", speed),
        ("elevation", elevation),
        ("direction", direction),
        ("impactSeconds", impact),
        ("medianPixelError", median),
    ] {
        output["launch"][k] = json!(v);
    }
    Some(output)
}
/// Refit archived observations. Only a fully missing Lead launch can read its
/// associated grayscale burst. No scorer or label document is consulted.
pub fn refit(folder: &Path, view: &str, raw: &Value) -> Result<Value> {
    let read = || load(&folder.join(format!("{view}.json")));
    let updated = match view {
        "Behind" => behind(raw, &read()?),
        "Trail" => trail(raw, &read()?),
        "Lead" => lead::recover(raw, || {
            Ok((read()?, lead::frames(&folder.join("Lead.npz"))?))
        })?,
        _ => return Err("unsupported position".into()),
    };
    Ok(updated.unwrap_or_else(|| raw.clone()))
}

/// Optional off-station sensitivity check. Preserve the native offset by
/// applying only the difference between the two center-only fits.
pub fn speed_check(raw: &Value, m: &Value) -> Value {
    speed_difference(raw, m).unwrap_or_else(|| raw.clone())
}
fn speed_difference(raw: &Value, m: &Value) -> Option<Value> {
    if !raw["station"].is_null() {
        if vector::<128>(&raw["station"])?[38] != 1. {
            return None;
        }
    } else if raw.get("centersOnly").unwrap_or(&raw["inferred"]) != true {
        return None;
    }
    let values = vector::<12>(&raw["values"])?;
    let Behind {
        origin,
        rotation,
        focal,
        points,
    } = portrait(raw, m, m["tee"].as_f64()?, true)?;
    let v = Dynamics::new(
        [values[0], values[1], values[2], 0., 0.],
        Air::Regulation(INITIAL),
    )
    .ok()?
    .initial()
    .velocity;
    let p = [v.x, v.y, v.z, 6.];
    let fit = Bounded {
        low: [0.01, -40., -9., 4.4],
        high: [110., 40., 70., 7.6],
        units: [1.; 4],
        delta: None,
        ftol: 1e-8,
    };
    if (0..4).any(|i| !(fit.low[i]..=fit.high[i]).contains(&p[i])) {
        return None;
    }
    let speed = |weighted: bool| {
        let result = fit
            .fit_with_limit(p, 36, |x| {
                let v = xyz(x);
                let accel = -9.80665 * V::Z - 0.006 * v.length() * v;
                let mut errors = vec![];
                for &(tick, obs, weight) in &points {
                    let dt = (tick - x[3]) / FPS;
                    let pos = origin + rotation * (dt * (v + 0.5 * dt * accel));
                    let error = focal * pos.truncate() / pos.z - obs.truncate();
                    let w = if weighted { weight } else { 1. };
                    errors.extend((error * w / 0.65).to_array());
                }
                errors.push(0.045 * x[1] / 0.65);
                Ok(errors)
            })
            .ok()?;
        if result[3] >= points[0].0
            || (0..4).any(|i| {
                result[i] - fit.low[i] <= 1e-8 * fit.low[i].abs().max(1.)
                    || fit.high[i] - result[i] <= 1e-8 * fit.high[i].abs().max(1.)
            })
        {
            return None;
        }
        Some(xyz(result).length() / 0.44704)
    };
    let delta = speed(true)? - speed(false)?;
    let corrected = values[0] + delta;
    if delta.abs() > 10. || corrected <= 0. || corrected > 230. {
        return None;
    }
    let mut updated = raw.clone();
    updated["values"][0] = json!(corrected);
    Some(updated)
}
