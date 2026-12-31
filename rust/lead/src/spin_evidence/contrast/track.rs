use super::{fit, json, median, BurstCamera, Result, Value, CENTER, FLIP, M, P, RADIUS, V};

pub type Track = Vec<[f64; 6]>;
struct Observation {
    row: [f64; 6],
    t: f64,
    u: P,
    radius: f64,
    quality: f64,
    starts: bool,
}

fn select(data: &[Observation], margin: f64, position: impl Fn(f64) -> P) -> (f64, Vec<usize>) {
    let mut total = 0.;
    let mut hits = Vec::with_capacity(18);
    let mut offset = 0;
    while offset < data.len() {
        let time = data[offset].t;
        let xy = position(time);
        let mut best = 0.;
        let mut at = offset;
        while offset < data.len() && data[offset].t == time {
            let a = &data[offset];
            let w = (1. - xy.distance_squared(a.u) / margin.powi(2)) * a.quality;
            if w > best {
                best = w;
                at = offset;
            }
            offset += 1;
        }
        total += best;
        if best > 0.1 {
            hits.push(at);
        }
    }
    (total, hits)
}

/// At most one vote per exposure. A bright departure can be followed by a
/// darker silhouette against the screen. Clock gaps are preserved throughout.
pub fn link(frames: &[Vec<[f64; 7]>], times: &[f64], origin: P) -> Result<Track> {
    if times.len() != frames.len()
        || times.iter().any(|v| !v.is_finite())
        || times.windows(2).any(|p| p[1] <= p[0])
    {
        return Err("expected strictly increasing timestamps".into());
    }
    let mut data = vec![];
    for (j, frame) in frames.iter().take(18).enumerate() {
        let t = (times[j] - times[0]) * 240.;
        for &[x, y, diam, extent, contrast, green, level] in frame {
            let u = P::new(x, y) - origin;
            let radius = u.length();
            if !(diam > 3.1
                && diam < 19.
                && extent < diam * 2.45
                && contrast.abs() >= 21.
                && radius >= 13.
                && u.y < 2.)
            {
                continue;
            }
            let starts = t <= 9. && radius < 220. && contrast > 0. && diam > 6. && green > 122.;
            let quality = (contrast.abs() / 55.).clamp(0.5, 1.)
                * (diam / 9.).clamp(0.55, 1.)
                * if level > 30. { 0.84 } else { 1. };
            data.push(Observation {
                row: [j as f64, x, y, diam, extent, contrast],
                t,
                u,
                radius,
                quality,
                starts,
            });
        }
    }
    let start: Vec<_> = data.iter().filter(|a| a.starts).collect();
    if !(4..=500).contains(&data.len()) || !(1..=80).contains(&start.len()) {
        return Ok(vec![]);
    }
    let (mut best, mut onset, mut chosen) = (0., 0., vec![]);
    for step in 0..33 {
        let t0 = -1.2 + 0.2 * step as f64;
        for &first in &start {
            if first.t <= t0 + 0.1 {
                continue;
            }
            for rate in [0.021, 0.038, 0.055, 0.072, 0.09, 0.11] {
                let dt = |t: f64| (t - t0) / (1. + rate * (t - t0));
                let v = first.u / dt(first.t);
                let speed = v.length();
                if speed <= 5. || speed >= 100. {
                    continue;
                }
                let (score, idx) = select(&data, 6., |t| v * dt(t));
                if score > best {
                    best = score;
                    onset = t0;
                    chosen = idx;
                }
            }
        }
    }
    if chosen.len() < 4 || best < 2.6 {
        return Ok(vec![]);
    }
    for _ in 0..2 {
        let mut gram = M::ZERO;
        let mut rhs = V::ZERO;
        let mut direction = P::ZERO;
        let mut mean = P::ZERO;
        for &i in &chosen {
            let a = &data[i];
            let t = a.t - onset;
            let p = V::new(1., t, -t * a.radius);
            gram += M::from_cols(p, p * p.y, p * p.z);
            rhs += p * a.radius;
            mean += a.u;
            direction += P::new(a.u.x * a.u.x - a.u.y * a.u.y, 2. * a.u.x * a.u.y);
        }
        if gram.determinant().abs() < 1e-12 {
            return Ok(vec![]);
        }
        let poly = gram.inverse() * rhs;
        // The major eigenvector of the uncentered 2D moment matrix.
        let mut unit = P::from_angle(0.5 * direction.y.atan2(direction.x));
        if unit.dot(mean) < 0. {
            unit = -unit;
        }
        let (_, indices) = select(&data, 5., |t| {
            let lag = t - onset;
            unit * ((poly.x + poly.y * lag) / (1. + poly.z.clamp(0., 0.18) * lag))
        });
        if indices.len() < 4 {
            return Ok(vec![]);
        }
        chosen = indices;
    }
    Ok(chosen.into_iter().map(|i| data[i].row).collect())
}

/// Launch speed in mph, elevation and direction in degrees, impact seconds
/// and median pixel error. Blurred diameters are excluded from the depth fit.
pub fn estimate(
    camera: BurstCamera,
    origin: P,
    track: &[[f64; 6]],
    times: &[f64],
) -> Option<[f64; 5]> {
    if track.len() < 5 {
        return None;
    }
    let ray = camera.ray(origin);
    let up = ray.dot(camera.rotation.z_axis);
    if up >= -0.005 {
        return None;
    }
    let rest = ray * ((RADIUS - camera.height) / up);
    let t0 = *times.get(track[0][0] as usize)?;
    let mut dt = Vec::with_capacity(track.len());
    for r in track {
        if r[0] < 0. || r[0].fract() != 0. {
            return None;
        }
        let t = *times.get(r[0] as usize)? - t0 + camera.readout * (r[2] - track[0][2]) / 540.;
        if !t.is_finite() || dt.last().is_some_and(|&a| a >= t) {
            return None;
        }
        dt.push(t);
    }
    if !(0.015..=0.09).contains(dt.last()?) {
        return None;
    }
    let residual = |[x, y, z, lag]: [f64; 4]| {
        let v = V::new(x, y, z);
        let speed = v.length();
        let horizontal = x.hypot(y);
        let normal = V::new(-x * z / horizontal, -y * z / horizontal, horizontal);
        let drag = 0.23 + 0.12 / (1. + (speed / 32.).powi(6));
        let lift = 0.25 / (1. + (speed / 65.).powi(3));
        let scale = 0.5 * 1.184 * std::f64::consts::PI * RADIUS.powi(2) / 0.04593;
        let accel = scale * speed * (normal * lift - drag * v) - V::Z * 9.80665;
        dt.iter()
            .zip(track)
            .flat_map(|(t, p)| {
                let tau = t + lag / 240.;
                let projected = rest + camera.rotation * (tau * (v + 0.5 * tau * accel));
                let xy = projected.truncate() / projected.z.max(0.05);
                let uv = CENTER + FLIP * xy * camera.focal * (1. + camera.k1 * xy.length_squared());
                [uv.x - p[1], uv.y - p[2]]
            })
            .collect()
    };
    let ([x, y, z, lag], r) = fit(
        [42., 0., 13., 1.],
        [1., -80., -5., -0.5],
        [110., 80., 100., 8.],
        0.65,
        45,
        residual,
    )?;
    let speed = V::new(x, y, z).length() / 0.44704;
    let elevation = z.atan2(x.hypot(y)).to_degrees();
    let direction = y.atan2(x).to_degrees();
    let error = median(r.into_iter().map(f64::abs).collect())?;
    if error > 1.2
        || !(3.0..=245.).contains(&speed)
        || !(0.0..=75.).contains(&elevation)
        || direction.abs() > 60.
        || !(0.0..=6.).contains(&lag)
    {
        return None;
    }
    let impact = t0 + camera.readout * ((track[0][2] + 0.5) / 540. - 0.5) - lag / 240.;
    Some([speed, elevation, direction, impact, error])
}

/// Report one fixed track under all signed scan assumptions. Never choose a
/// timing by comparing to the reference launch.
pub fn profile(camera: BurstCamera, origin: P, track: &[[f64; 6]], times: &[f64]) -> Value {
    let scans = std::iter::once(-1. / 240.)
        .chain((-8..=8).map(|j| j as f64 * 0.0005))
        .chain(std::iter::once(1. / 240.));
    Value::Array(scans.map(|readout|json!({"ms":readout*1000.,"launch":estimate(BurstCamera{readout,..camera},origin,track,times)})).collect())
}
