//! Trail seven-iron estimates. The speed fit uses a circular pre-impact arc.
//! Face offsets are inferred on a generic head from its moving outline.
use super::{
    fit,
    image::{blur, islands},
    json, parse, pose,
    rotation::{arc, geometry, read_burst, Burst},
    BurstCamera, Path, Result, Value, FLIP, P, V,
};
use crate::{impact::kernel::solve, spin_evidence::simulation::direction};
use std::array::from_fn;
const SEED: [f64; 7] = [80., 0., -3., 1.5, 57., 0., 0.];
const SCALE: [f64; 7] = [100., 4., 3., 0.2, 6., 10., 8.];
const LOW: [f64; 7] = [20., -20., -15., 0.8, 25., -60., -30.];
const HIGH: [f64; 7] = [130., 20., 15., 3., 89., 60., 35.];

fn lip(img: &[u8], bg: &[u8], width: usize, origin: P, center: P, scale: f64) -> Option<[f64; 3]> {
    let mask = img
        .iter()
        .zip(bg)
        .map(|(&a, &b)| a > 217 && a > b.saturating_add(20))
        .collect();
    let mut candidates = vec![];
    islands(mask, width, |pixels, w, h| {
        let area = pixels.len() as f64;
        if area < 10.
            || w as f64 / (h as f64) < 0.75
            || w as f64 > 0.08 * scale
            || h as f64 > 0.02 * scale
        {
            return;
        }
        let p = origin
            + pixels
                .iter()
                .map(|i| P::new((i % width) as f64, (i / width) as f64))
                .sum::<P>()
                / area;
        let delta = (p - center).abs() / scale;
        if delta.x <= 0.17 && delta.y <= 0.14 {
            candidates.push((p, area));
        }
    });
    let (mut best, mut chosen) = (0., None);
    for (i, &(left, a)) in candidates.iter().enumerate() {
        for &(right, b) in &candidates[i..] {
            let sep = left.distance(right) / scale;
            if sep > 0.052 || (left.y - right.y).abs() > 0.017 * scale {
                continue;
            }
            let middle = 0.5 * (left + right);
            let dist = (middle - center) / (0.08 * scale);
            let mut score = if sep > 0. { a + b } else { a } * (-0.5 * dist.length_squared()).exp();
            if sep >= 0.018 {
                score *= 3.;
            }
            if score > best {
                best = score;
                chosen = Some([middle.x, middle.y, sep]);
            }
        }
    }
    chosen.filter(|_| best >= 15.)
}

fn projected(
    t: f64,
    cam: BurstCamera,
    center: V,
    [speed, path, attack, radius, incline, lateral, vertical]: [f64; 7],
) -> P {
    let tangent = direction(path, attack);
    let (sin, cos) = incline.to_radians().sin_cos();
    let normal = V::new(0., -cos, sin)
        .reject_from_normalized(tangent)
        .normalize();
    let (s, c) = (t * speed * 0.44704 / radius).sin_cos();
    let offset = radius * (s * tangent + (1. - c) * normal)
        + V::new(-0.036, lateral * 0.001, vertical * 0.001);
    let point = center + cam.rotation * offset;
    point.truncate() / point.z.max(0.1) * FLIP * (2. * cam.focal) + P::new(959.5, 539.5)
}

pub fn fit_edges(cam: BurstCamera, ball: P, points: &[[f64; 4]]) -> Result<Value> {
    if points.is_empty() {
        return Ok(json!({"clubSpeed":null,"frames":0,"reason":"missing edge"}));
    }
    if points.iter().flatten().any(|v| !v.is_finite())
        || points.windows(2).any(|w| w[1][0] <= w[0][0])
        || points.iter().any(|a| a[0] >= 0. || a[3] < 0.)
    {
        return Err("expected finite, ordered pre-impact edges".into());
    }
    let last = points.last().unwrap()[0];
    let span = last - points[0][0];
    let paired = points.iter().filter(|p| p[3] > 0.015).count();
    let mut report =
        json!({"clubSpeed":null,"frames":points.len(),"paired":paired,"span_ms":span*1000.});
    if points.len() < 4 || span < 0.011 || last < -0.006 || paired < 2 {
        report["reason"] = json!("insufficient motion");
        return Ok(report);
    }
    let center = geometry(cam, ball)?;
    let errors = |p| {
        points
            .iter()
            .map(|&[t, x, y, _]| projected(t, cam, center, p) - P::new(x, y))
            .collect::<Vec<_>>()
    };
    let residual = |q: [f64; 7]| {
        let mut out = vec![];
        for (e, p) in errors(q).iter().zip(points) {
            out.extend((*e / if p[3] > 0.015 { 4. } else { 9. }).to_array());
        }
        out.extend((0..7).map(|i| (q[i] - SEED[i]) / SCALE[i]));
        out
    };
    let Some((q, r)) = fit(SEED, LOW, HIGH, 1., 700, residual) else {
        report["reason"] = json!("unstable geometry");
        return Ok(report);
    };
    // Use the curvature of the soft-L1 objective for local sensitivity.
    // This is a nuisance-scale diagnostic, not a confidence interval.
    let jac: [Vec<_>; 7] = from_fn(|i| {
        let mut x = q;
        let step = (1. + q[i].abs()) * 1e-7;
        x[i] += step;
        residual(x)
            .iter()
            .zip(&r)
            .map(|(y, b)| (y - b) / step)
            .collect()
    });
    let mut gram = vec![vec![0.; 7]; 7];
    for (i, row) in gram.iter_mut().enumerate() {
        for (j, item) in row.iter_mut().enumerate().take(i + 1) {
            *item = r
                .iter()
                .enumerate()
                .map(|(k, y)| jac[i][k] * jac[j][k] / y.hypot(1.).powi(3))
                .sum();
        }
    }
    let mut rhs = [[0.]; 7];
    rhs[0][0] = 1.;
    solve(gram, &mut rhs)?;
    let sensitivity = rhs[0][0].sqrt();
    let err = errors(q);
    let rms = (err.iter().map(|v| v.length_squared()).sum::<f64>() / err.len() as f64).sqrt();
    report["rms_px"] = json!(rms);
    report["sensitivity_mph"] = json!(sensitivity);
    if (0..7)
        .any(|i| q[i] <= LOW[i] + 1e-8 * LOW[i].abs() || q[i] >= HIGH[i] - 1e-8 * HIGH[i].abs())
        || sensitivity > 9.
        || rms > 12.
        || err.iter().any(|v| v.length() > 25.)
    {
        report["reason"] = json!("unstable geometry");
    } else {
        report["clubSpeed"] = json!(q[0]);
    }
    Ok(report)
}
pub fn measure(burst: &Burst) -> Result<Value> {
    if burst.camera.k1 != 0. || burst.camera.readout != 0. {
        return Err("requires undistorted, mid-scan timestamps".into());
    }
    if !burst.valid() {
        return Err("expected a timed grayscale byte burst".into());
    }
    if burst.times.len() < 5 {
        return Ok(json!({"clubSpeed":null,"frames":0,"reason":"short burst"}));
    }
    let background = burst.background(false);
    let mut points = vec![];
    for (img, &t) in burst.images.iter().zip(&burst.times) {
        if !(t > -5. / 240. && t < -0.0004) {
            continue;
        }
        let (center, scale, _) = arc(burst.camera, burst.ball, t, SEED[0], false)?;
        if let Some([x, y, sep]) = lip(img, &background, burst.width, burst.origin, center, scale) {
            points.push([t, x, y, sep]);
        }
    }
    fit_edges(burst.camera, burst.ball, &points)
}
pub fn replay(movie: &Path, cfg: &Value) -> Result<Value> {
    match read_burst(movie, cfg)? {
        None => Ok(json!({"clubSpeed":null,"frames":0,"reason":"missing burst"})),
        Some(burst) => measure(&burst),
    }
}

#[derive(Clone, Copy)]
struct Edge {
    t: f64,
    derivative: P,
    shift: f64,
    weight: f64,
}
fn shift(points: &[Edge]) -> Result<(P, P)> {
    let mut z = [0.; 6];
    let mut spread = P::ZERO;
    for _ in 0..5 {
        let mut gram = vec![vec![0.; 6]; 6];
        let mut rhs = [[0.; 3]; 6];
        rhs[0][1] = 1.;
        rhs[1][2] = 1.;
        for i in 0..6 {
            gram[i][i] = 1. / [6_f64, 5., 13., 13., 13., 13.][i].powi(2);
        }
        for p in points {
            let j = p.derivative;
            let pre = j * p.t.min(0.) / 0.01;
            let post = j * p.t.max(0.) / 0.01;
            let design = [j.x, j.y, pre.x, pre.y, post.x, post.y];
            let error = p.shift - design.iter().zip(z).map(|(a, b)| a * b).sum::<f64>();
            let weight = p.weight / (error.abs() / 3.).max(1.) / 9.;
            for i in 0..6 {
                rhs[i][0] += weight * design[i] * p.shift;
                for k in 0..=i {
                    gram[i][k] += weight * design[i] * design[k];
                }
            }
        }
        solve(gram, &mut rhs)?;
        z = rhs.map(|r| r[0]);
        spread = P::new(rhs[0][1].sqrt(), rhs[1][2].sqrt());
    }
    Ok((P::new(z[0], z[1]), spread))
}

fn profile(img: &[f64], w: usize, p: P, normal: P) -> (f64, f64) {
    let extent = P::new(w as f64 - 2., (img.len() / w) as f64 - 2.);
    for side in [-14., 14.] {
        let at = p + normal * side;
        if at.min_element() <= 1. || at.cmpge(extent).any() {
            return (0., 0.);
        }
    }
    let sample = |xy: P| {
        let x = (xy.x as f32 * 32.).round_ties_even() as usize;
        let y = (xy.y as f32 * 32.).round_ties_even() as usize;
        let a = x % 32;
        let b = y % 32;
        let row =
            |j: usize| (32 - a) as f64 * img[j * w + x / 32] + a as f64 * img[j * w + x / 32 + 1];
        ((32 - b) as f64 * row(y / 32) + b as f64 * row(y / 32 + 1)) / 1024.
    };
    let values: [f64; 29] = from_fn(|i| sample(p + normal * (i as f64 - 14.)));
    let (mut peak, mut total, mut moment) = (0_f64, 0_f64, 0.);
    for i in 4..25 {
        let distance = i as f64 - 14.;
        let gradient = (values[i + 2] - values[i - 2]).abs();
        let step = values[i - 4].abs() - values[i + 4].abs();
        let score = (gradient + 0.4 * step - 10.).max(0.);
        let mass = score.powi(2) * (-0.5 * (distance / 6.).powi(2)).exp();
        peak = peak.max(score);
        total += mass;
        moment += mass * distance;
    }
    (moment / total.max(1e-8), ((peak - 3.) / 24.).clamp(0., 1.))
}

pub fn refine(burst: &Burst, launch: [f64; 3], delivery: &Value) -> Result<Option<Value>> {
    let shape = P::new(burst.width as f64, burst.height as f64);
    let ball = burst.ball * 2. + 0.5 - burst.origin;
    if !burst.valid()
        || burst.origin.min_element() < 0.
        || (burst.origin + shape).cmpgt(P::new(1920., 1080.)).any()
        || ball.min_element() < 0.
        || ball.cmpge(shape).any()
    {
        return Err("expected timed undistorted sensor crop containing resting ball".into());
    }
    if !launch.iter().all(|x| x.is_finite()) || launch[0] <= 0. || delivery["club"] != "7 Iron" {
        return Err("expected a valid seven-iron launch".into());
    }
    let mut q = [0.; 8];
    for (i, k) in [
        "side",
        "height",
        "face",
        "dynamicLoft",
        "",
        "clubSpeed",
        "attack",
        "path",
    ]
    .iter()
    .enumerate()
    {
        if !k.is_empty() {
            q[i] = parse(&delivery[*k])?;
        }
    }
    if q[5] <= 0. {
        return Err("invalid club speed".into());
    }
    let use_frames: Vec<_> = burst
        .times
        .iter()
        .enumerate()
        .filter_map(|(i, &t)| (0.0015..=0.013).contains(&t.abs()).then_some((i, t)))
        .collect();
    let times: Vec<_> = use_frames.iter().map(|&(_, t)| t).collect();
    let before = times.partition_point(|v| *v < 0.);
    if before < 2 || times.len() - before < 2 {
        return Ok(None);
    }
    let ctx = pose::setup(burst.camera, burst.ball, launch, q[5], false, 1.)?;
    let mut params = ctx.prior;
    q[0] /= 1000.;
    q[1] /= 1000.;
    params[..8].copy_from_slice(&q);
    let project = |q| pose::project(burst.camera, &ctx, &times, &q);
    let pixels = project(params);
    let moved: [Vec<P>; 2] = from_fn(|i| {
        let mut step = params;
        step[i] += 0.001;
        project(step)
    });
    let mut scratch = Vec::with_capacity(burst.times.len());
    let background: Vec<_> = (0..burst.width * burst.height)
        .map(|i| {
            scratch.clear();
            scratch.extend(burst.images.iter().map(|img| img[i]));
            scratch.sort_unstable();
            let n = scratch.len();
            (scratch[(n - 1) / 2] as f64 + scratch[n / 2] as f64) * 0.5
        })
        .collect();
    let mut counts = [0usize; 2];
    let mut points = vec![];
    for (j, &(frame, t)) in use_frames.iter().enumerate() {
        let diff: Vec<_> = burst.images[frame]
            .iter()
            .zip(&background)
            .map(|(&a, b)| a as f64 - b)
            .collect();
        let img = blur(&diff, burst.width, 1.25, 3, false);
        let mut support = [0.; 4];
        let mut edges = vec![];
        for (group, (indices, expected)) in [
            (2..15, -P::Y),
            (21..32, P::Y),
            (36..44, P::X),
            (46..51, -P::X),
        ]
        .into_iter()
        .enumerate()
        {
            let length = indices.len() as f64;
            for index in indices {
                let i = j * ctx.points.len() + index;
                let tangent = pixels[i + 1] - pixels[i - 1];
                let mut normal = tangent.perp() / tangent.length().max(1e-8);
                if normal.dot(expected) < 0. {
                    normal = -normal;
                }
                let (target, weight) = profile(&img, burst.width, pixels[i] - burst.origin, normal);
                support[group] += weight / length;
                edges.push(Edge {
                    t,
                    derivative: P::from_array(from_fn(|k| (moved[k][i] - pixels[i]).dot(normal))),
                    shift: target,
                    weight: weight / length,
                });
            }
        }
        if support[0].max(support[1]) > 0.16 && support[2].max(support[3]) > 0.16 {
            counts[usize::from(t > 0.)] += 1;
            points.extend(edges);
        }
    }
    if counts.iter().any(|&n| n < 2) {
        return Ok(None);
    }
    let (delta, scale) = shift(&points)?;
    let offset = P::new(q[0], q[1]) * 1000. + delta;
    let fraction = offset / P::new(32., 17.);
    if fraction.abs().max_element() > 1. || fraction.length() > 1.04 {
        return Ok(None);
    }
    Ok(Some(
        json!({"side":offset.x,"height":offset.y,"frames":counts.iter().sum::<usize>(),"side_scale_mm":scale.x,"height_scale_mm":scale.y}),
    ))
}

pub fn run(args: &[String], face: bool) -> Result<()> {
    let result = match (face, args) {
        (true, [movie, config, inputs]) => {
            let cfg = super::read(Path::new(config))?;
            let values = super::read(Path::new(inputs))?;
            let phone = &values["phone"];
            let launch = [&phone["speed"], &phone["loft"], &phone["direction"]];
            match read_burst(Path::new(movie), &cfg)? {
                Some(burst) if !launch.iter().any(|v| v.is_null()) => {
                    let [speed, elevation, direction] = launch.map(parse);
                    refine(
                        &burst,
                        [speed?, elevation?, direction?],
                        &values["delivery"],
                    )?
                    .unwrap_or_default()
                }
                _ => Value::Null,
            }
        }
        (false, [movie, config]) => replay(Path::new(movie), &super::read(Path::new(config))?)?,
        (true, _) => return Err("iron-face MOVIE CONFIG CAMERA-INPUT".into()),
        _ => return Err("iron-speed MOVIE CONFIG".into()),
    };
    println!("{result}");
    Ok(())
}

#[cfg(test)]
mod tests;
