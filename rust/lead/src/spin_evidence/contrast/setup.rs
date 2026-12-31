//! Setup uses static frames only, independent of the fitted flight.
use super::{fit, from_fn, image::blur, median, Bgr, BurstCamera, Result, P, RADIUS};

pub fn align_screen(camera: BurstCamera, frame: Bgr<'_>, [a, b]: [P; 2]) -> Result<BurstCamera> {
    if !a.is_finite()
        || !b.is_finite()
        || a.x < 0.
        || b.x >= 960.
        || b.x - a.x < 100.
        || a.y.min(b.y) < 11.
        || a.y.max(b.y) > 526.
    {
        return Err("select a wide edge inside the frame from left to right".into());
    }
    let img = blur(&frame.analysis()?, 960, 0.65, 3, true);
    let x0 = a.x.round_ties_even() as usize;
    let x1 = b.x.round_ties_even() as usize;
    let mut points = vec![];
    for x in x0..x1 {
        let t = (x - x0) as f64 / (x1 - x0 - 1) as f64;
        let y = (a.y + (b.y - a.y) * t).round_ties_even() as usize;
        let samples: [f64; 25] = from_fn(|j| img[(y - 11 + j) * 960 + x]);
        let threshold = samples[20..].iter().sum::<f64>() / 5. + 5.;
        if let Some(j @ 1..=23) = samples.iter().position(|&v| v < threshold) {
            points.push((x as f64 - a.x, (y - 11 + j) as f64));
        }
    }
    if points.len() * 5 < (x1 - x0) * 3 {
        return Err("insufficient screen edge contrast".into());
    }
    let ([base, slope], r) = fit(
        [a.y, 0.],
        [f64::NEG_INFINITY; 2],
        [f64::INFINITY; 2],
        0.75,
        200,
        |[c, m]| points.iter().map(|&(x, y)| c + m * x - y).collect(),
    )
    .ok_or("screen fit did not converge")?;
    if median(r.into_iter().map(f64::abs).collect()).is_none_or(|v| v > 1.5) {
        return Err("screen edge is not straight enough".into());
    }
    let rotation = camera.transverse(P::new(a.x, base), P::new(b.x, base + slope * (b.x - a.x)))?;
    Ok(BurstCamera { rotation, ..camera })
}

#[derive(Clone, Copy)]
struct Line {
    n: usize,
    m: f64,
    b: f64,
    left: f64,
    right: f64,
}
impl Line {
    fn y(self, x: f64) -> f64 {
        self.m * x + self.b
    }
}

fn support(points: &[Vec<usize>], mut m: f64, mut b: f64) -> Option<Line> {
    let mut columns = vec![];
    for tol in [5., 3.] {
        let (mut sx, mut sy, mut xx, mut xy) = (0., 0., 0., 0.);
        columns.clear();
        for (i, rows) in points.iter().enumerate() {
            let x = i as f64;
            if let Some(&j) = rows.iter().find(|&&y| (y as f64 - m * x - b).abs() < tol) {
                let y = j as f64;
                sx += x;
                sy += y;
                xx += x * x;
                xy += x * y;
                columns.push(x);
            }
        }
        if columns.len() < 220 {
            return None;
        }
        let n = columns.len() as f64;
        m = (xy - sx * sy / n) / (xx - sx * sx / n);
        b = (sy - m * sx) / n;
    }
    let pct = |p: f64| {
        let x = p * (columns.len() - 1) as f64;
        let lo = columns[x.floor() as usize];
        lo + (columns[x.ceil() as usize] - lo) * x.fract()
    };
    let (left, right) = (pct(0.03), pct(0.97));
    let n = columns.len();
    (right - left >= 245. && n as f64 >= 0.60 * (right - left)).then_some(Line {
        n,
        m,
        b,
        left,
        right,
    })
}

/// Vote in slope/intercept space over the original 0.25 degree angle bins.
/// Extend each supported segment through small occlusions, then count
/// each image column once. Reject a second, comparably supported seam.
pub fn propose_screen(frame: Bgr<'_>, center: P) -> Result<[P; 2]> {
    if !(0.0..960.).contains(&center.x) || !(0.0..540.).contains(&center.y) {
        return Err("expected resting ball in analysis pixels".into());
    }
    let gray = blur(&frame.analysis()?, 960, 0.75, 2, false);
    let mut horizontal = vec![0.; gray.len()];
    for y in 0..540 {
        for x in 0usize..960 {
            let i = y * 960 + x;
            horizontal[i] = gray[y * 960 + x.abs_diff(1)]
                + gray[i]
                + gray[if x == 959 { i - 1 } else { i + 1 }];
        }
    }
    let mut points = vec![vec![]; 960];
    let mut edges = vec![];
    for y in 16usize..526 {
        for (x, rows) in points.iter_mut().enumerate() {
            let i = y * 960 + x;
            if gray[i - 1920] - gray[i] <= 6. {
                continue;
            }
            let avg = |r: usize| {
                (r..r + 9)
                    .map(|j| horizontal[960 * j.abs_diff(4) + x])
                    .sum::<f64>()
                    / 27.
            };
            let above = avg(y - 16);
            let below = avg(y + 10);
            if above > 50.
                && below < 94.
                && above - below > 24.
                && gray[i] < below + 7.
                && gray[i - 960] >= below + 7.
            {
                rows.push(y);
                edges.push(P::new(x as f64, y as f64));
            }
        }
    }
    let mut lines = vec![];
    let mut bins = vec![0usize; 1536];
    for step in -77..=77 {
        let angle = (step as f64 * 0.25).to_radians();
        let (s, c) = angle.sin_cos();
        bins.fill(0);
        for p in &edges {
            bins[((p.y * c - p.x * s).round() + 400.) as usize] += 1;
        }
        for (i, &n) in bins.iter().enumerate() {
            if n < 75 {
                continue;
            }
            let offset = i as f64 - 400.;
            if let Some(line) = support(&points, s / c, offset / c) {
                if line.y(center.x) < center.y - 30. {
                    lines.push(line);
                }
            }
        }
    }
    let best = lines
        .iter()
        .copied()
        .max_by(|a, b| {
            a.n.cmp(&b.n)
                .then(a.m.total_cmp(&b.m))
                .then(a.b.total_cmp(&b.b))
        })
        .ok_or("no continuous bright screen above a dark floor")?;
    let limits = [best.left, best.right];
    if lines.iter().any(|line| {
        line.n * 4 >= best.n * 3 && limits.iter().any(|&x| (line.y(x) - best.y(x)).abs() > 6.)
    }) {
        return Err("competing screen edges".into());
    }
    Ok(limits.map(|x| P::new(x, best.y(x))))
}

pub fn heading(frame: Bgr<'_>, camera: BurstCamera, center: P) -> Option<[f64; 3]> {
    let edge = propose_screen(frame, center).ok()?;
    Some(
        align_screen(camera, frame, edge)
            .ok()?
            .rotation
            .x_axis
            .to_array(),
    )
}

fn sample(image: &[f64], width: usize, p: P) -> f64 {
    let x = p.x.floor() as isize;
    let y = p.y.floor() as isize;
    if x < 1 || y < 1 || x as usize + 2 >= width || y as usize + 2 >= width {
        return 0.;
    }
    let cubic = |[a, b, c, d]: [f64; 4], t: f64| {
        b + 0.5 * t * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a)))
    };
    let rows = from_fn(|j| {
        let at = (y as usize + j - 1) * width + x as usize - 1;
        cubic(from_fn(|k| image[at + k]), p.x.fract())
    });
    cubic(rows, p.y.fract())
}

fn sphere(
    camera: BurstCamera,
    image: &[f64],
    half: usize,
    corner: P,
    radius: f64,
    upper: bool,
) -> Result<(BurstCamera, P)> {
    let origin = P::splat(half as f64);
    let guess = origin
        + if upper {
            P::new(1., 4.)
        } else {
            P::new(0., 2.)
        };
    let mut guess = [guess.x, guess.y, radius];
    let angles = if upper { 165..375 } else { 0..360 };
    let directions = angles
        .step_by(2)
        .map(|i| P::from_angle((i as f64).to_radians()))
        .collect::<Vec<_>>();
    let mut edge = vec![];
    for span in [60, 30, 20] {
        edge.clear();
        let center = P::new(guess[0], guess[1]);
        for &d in &directions {
            let at = |j: i32| center + d * (guess[2] + j as f64 / 10.);
            let intensities = (-span..=span)
                .map(|i| sample(image, half * 2 + 1, at(i)))
                .collect::<Vec<_>>();
            let mut idx = 0;
            let mut best = 12.;
            for j in 0..intensities.len() {
                let a = j.saturating_sub(1);
                let b = (j + 1).min(intensities.len() - 1);
                let grad = (intensities[a] - intensities[b]) * 10. / (b - a) as f64;
                if grad > best {
                    best = grad;
                    idx = j;
                }
            }
            if idx > 0 && idx + 1 < intensities.len() {
                edge.push(at(idx as i32 - span));
            }
        }
        if edge.len() * 5 < directions.len() * 3 {
            return Err("insufficient ball outline".into());
        }
        guess = fit(
            guess,
            [f64::NEG_INFINITY; 3],
            [f64::INFINITY; 3],
            0.4,
            300,
            |[x, y, r]| edge.iter().map(|p| p.distance(P::new(x, y)) - r).collect(),
        )
        .ok_or("circle fit did not converge")?
        .0;
        if P::new(guess[0], guess[1]).distance(origin) > 8. || (guess[2] - radius).abs() > 6. {
            return Err("ball outline inconsistent with marker".into());
        }
    }
    let unit = |p: P| camera.ray((p + corner - 0.5) / 2.).normalize();
    let rays: Vec<_> = edge.iter().map(|&p| unit(p)).collect();
    let focal = 2. * camera.focal;
    let ([x, y, r], errors) = fit(
        guess,
        [f64::NEG_INFINITY; 3],
        [f64::INFINITY; 3],
        0.4,
        300,
        |[x, y, r]| {
            let axis = unit(P::new(x, y));
            rays.iter()
                .map(|p| p.cross(axis).length() * focal - r)
                .collect()
        },
    )
    .ok_or("sphere fit did not converge")?;
    let center = P::new(x, y);
    let sine = r / focal;
    if errors.iter().map(|v| v * v).sum::<f64>() > errors.len() as f64 * 0.75_f64.powi(2)
        || center.distance(origin) > 8.
        || !(sine > 0. && sine < 1.)
    {
        return Err("unreliable ball geometry".into());
    }
    let height = RADIUS * (1. - unit(center).dot(camera.rotation.z_axis) / sine);
    let next = BurstCamera::new(
        camera.focal,
        camera.rotation,
        height,
        camera.readout,
        camera.k1,
    )?;
    Ok((next, (center + corner - 0.5) / 2.))
}

pub fn ball_height(
    camera: BurstCamera,
    frames: &[Bgr<'_>],
    center: P,
    radius: f64,
) -> Result<(BurstCamera, P)> {
    if !(4.0..=20.).contains(&radius) || !center.is_finite() || frames.is_empty() {
        return Err("missing pre-impact frames or incorrect ball marker".into());
    }
    let half = 40usize.max((2. * radius).ceil() as usize + 16);
    let x = (center.x * 2. + 0.5).round_ties_even() as usize;
    let y = (center.y * 2. + 0.5).round_ties_even() as usize;
    if !(half..1920 - half).contains(&x) || !(half..1080 - half).contains(&y) {
        return Err("ball too close to the border".into());
    }
    let width = 2 * half + 1;
    let mut mean = vec![0.; width * width];
    for frame in frames {
        if frame.width != 1920 || frame.height != 1080 {
            return Err("expected full-resolution resting frames".into());
        }
        for (i, v) in mean.iter_mut().enumerate() {
            let j = (y - half + i / width) * 1920 + x - half + i % width;
            *v += frame.data[j * 3] as f64 / frames.len() as f64;
        }
    }
    let img = blur(&mean, width, 0.75, 3, true);
    let corner = P::new((x - half) as f64, (y - half) as f64);
    sphere(camera, &img, half, corner, 2. * radius, false)
        .or_else(|_| sphere(camera, &img, half, corner, 2. * radius, true))
}
