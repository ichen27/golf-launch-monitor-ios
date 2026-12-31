//! Project only the pre-contact arc onto the tangent plane at address.
//! Draw complete columns in order so both networks see identical tracks.
use super::*;
use glam::DVec3 as V;
use lead::impact::contact::random::Rng;
use lead::spin_evidence::simulation::direction;
pub type Track = [[f32; 9]; 12];

pub fn tracks(labels: &[[f64; 3]], seed: u64, batch: Option<&[Trial]>) -> Result<Vec<Track>> {
    let n = labels.len();
    if batch.is_some_and(|rows| rows.len() != n) || n == 0 {
        return Err("Mismatched track inputs".into());
    }
    let mut rng = Rng::new(seed);
    let mut draw = |lo: f64, hi: f64| {
        (0..n)
            .map(|_| lo + (hi - lo) * rng.uniform())
            .collect::<Vec<_>>()
    };
    let az = draw(-55., 55.);
    let distance = draw(1.4, 3.8);
    let height = draw(0.28, 1.25);
    let tilt = draw(18., 42.);
    let mut radius = draw(1.1, 1.75);
    let mut accel = draw(-60., 60.);
    if let Some(rows) = batch {
        let offsets = draw(0.37, 0.53);
        for (i, r) in rows.iter().enumerate() {
            radius[i] = r.length + offsets[i];
            accel[i] *= 0.27 / r.downswing;
            accel[i] *= (labels[i][0] / 18.).min(1.);
        }
    }
    let phase = draw(0.5, 1.5);
    let jitter: Vec<_> = (0..n).map(|_| 0.0009 * rng.normal()).collect();
    let offset: Vec<_> = (0..n)
        .map(|_| {
            V::new(
                -0.07 + 0.052 * rng.uniform(),
                -0.016 + 0.032 * rng.uniform(),
                -0.012 + 0.030 * rng.uniform(),
            )
        })
        .collect();
    let gain: Vec<_> = (0..n).map(|_| 1. + 0.025 * rng.normal()).collect();
    let sigma: Vec<_> = (0..n).map(|_| 0.003 + 0.019 * rng.uniform()).collect();
    let bias: Vec<_> = (0..n)
        .map(|_| [0.009 * rng.normal(), 0.009 * rng.normal()])
        .collect();
    let mut tracks = Vec::with_capacity(n);
    for (i, &[speed, path, attack]) in labels.iter().enumerate() {
        let (sin, cos) = az[i].to_radians().sin_cos();
        let mut eye = V::new(-distance[i] * cos, distance[i] * sin, height[i]);
        let mut offset = offset[i];
        let mut sigma = sigma[i];
        if let Some(rows) = batch {
            let r = &rows[i];
            eye.z -= r.tee + r.diameter / 2000.;
            offset.y -= r.side / 1000.;
            offset.z -= r.height / 1000.;
            sigma *= 1.
                + 0.45 * u8::from(r.assignment.light == "dim") as f64
                + 0.25 * u8::from(r.assignment.clutter) as f64;
        }
        let depth = eye.length();
        let view = -eye / depth;
        let h = V::Z.cross(view).normalize();
        let v = view.cross(h);
        let travel = direction(path, attack);
        let (sa, ca) = attack.to_radians().sin_cos();
        let (sp, cp) = path.to_radians().sin_cos();
        let rise = V::new(-sa * cp, -sa * sp, ca);
        let side = V::new(-sp, cp, 0.);
        let (st, ct) = tilt[i].to_radians().sin_cos();
        let arm = rise * ct - side * st;
        let mut track = [[0_f32; 9]; 12];
        let mut previous = [0.; 2];
        for (j, tick) in track.iter_mut().enumerate() {
            let t = (j as f64 - 11. - phase[i]) / 240.;
            let actual = t + jitter[i];
            let theta = (speed * 0.44704 * actual + accel[i] * actual.powi(2) / 2.) / radius[i];
            let pos = offset
                + (radius[i] * theta.sin()) * travel
                + (radius[i] * (1. - theta.cos())) * arm;
            let projection = depth / (depth + pos.dot(view)).max(0.35);
            let xy = std::array::from_fn::<_, 2, _>(|k| {
                pos.dot([h, v][k]) * projection * gain[i] + (bias[i][k] + rng.normal() * sigma)
            });
            *tick = [
                xy[0],
                xy[1],
                10. * (xy[0] - previous[0]),
                10. * (xy[1] - previous[1]),
                t * 20.,
                view.x,
                view.y,
                view.z,
                1.,
            ]
            .map(|x| x as f32);
            previous = xy;
        }
        tracks.push(track);
    }
    for track in &mut tracks {
        let first = rng.index(8);
        track[..first].fill([0.; 9]);
        track[first][2..4].fill(0.);
    }
    Ok(tracks)
}
pub fn control(data: &Panel) -> Value {
    let axis = direction(0., -3.);
    let mut total = 0.;
    let mut hits = 0;
    for (track, target) in data.tracks.iter().zip(&data.targets) {
        let last = &track[7..];
        let mean = last.iter().map(|r| r[4] / 20.).sum::<f32>() / 5.;
        let mut velocity = [0_f32; 2];
        let mut variance = 0_f32;
        for row in last {
            let t = row[4] / 20. - mean;
            velocity[0] += row[0] * t;
            velocity[1] += row[1] * t;
            variance += t * t;
        }
        let view = V::new(last[4][5] as f64, last[4][6] as f64, last[4][7] as f64);
        let h = V::Z.cross(view).normalize();
        let a = h.dot(axis);
        let b = view.cross(h).dot(axis);
        let speed = ((velocity[0] / variance) as f64 * a + (velocity[1] / variance) as f64 * b)
            / (a * a + b * b).max(1e-6)
            / 0.44704;
        let error = (speed - (target[0] * 25. + 70.) as f64).abs();
        total += error;
        hits += usize::from(error <= 3.);
    }
    let n = data.tracks.len() as f64;
    json!({"speed_mae":total/n,"within3":hits as f64/n})
}
