//! Offline projected highlight orientation. A bright ridge is not a 3D pose.
use super::{
    image::{blur, gray},
    json, parse, read,
    video::{decode, validate_times},
    BurstCamera, Path, Result, Value, CENTER, FLIP, P, RADIUS, V,
};
use serde::Serialize;
use std::sync::OnceLock;

#[derive(Clone, Copy, Serialize)]
pub struct Edge {
    pub seconds: f64,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub score: f64,
}

#[derive(Clone, Copy, Serialize)]
pub struct Rotation {
    pub before_deg: f64,
    pub before_deg_ms: f64,
    pub after_deg: f64,
    pub after_deg_ms: f64,
}
impl Rotation {
    pub fn change(self) -> f64 {
        self.after_deg_ms - self.before_deg_ms
    }
    pub fn excess(self) -> f64 {
        self.after_deg - self.before_deg + 8. * self.change()
    }
}

#[derive(Clone)]
pub struct Burst {
    pub camera: BurstCamera,
    pub ball: P,
    pub times: Vec<f64>,
    pub origin: P,
    pub images: Vec<Vec<u8>>,
    pub width: usize,
    pub height: usize,
}
impl Burst {
    pub(super) fn valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.images.len() == self.times.len()
            && self.times.iter().all(|v| v.is_finite())
            && self.times.windows(2).all(|p| p[0] < p[1])
            && self
                .images
                .iter()
                .all(|v| self.width.checked_mul(self.height) == Some(v.len()))
            && self.ball.is_finite()
            && self.origin.is_finite()
            && self.camera.k1 == 0.
    }
    pub(super) fn background(&self, window: bool) -> Vec<u8> {
        let frames: Vec<_> = self
            .images
            .iter()
            .zip(&self.times)
            .filter(|&(_, &t)| !window || (-0.024 < t && t < 0.030))
            .map(|(r, _)| r)
            .collect();
        if frames.is_empty() {
            return vec![];
        }
        let n = frames.len();
        let mut work = Vec::<u8>::with_capacity(n);
        (0..self.width * self.height)
            .map(|i| {
                work.clear();
                work.extend(frames.iter().map(|f| f[i]));
                work.sort_unstable();
                ((work[(n - 1) / 2] as u16 + work[n / 2] as u16) / 2) as u8
            })
            .collect()
    }
}

pub fn read_burst(movie: &Path, config: &Value) -> Result<Option<Burst>> {
    let camera = BurstCamera::from_config(config)?;
    if camera.k1 != 0. {
        return Err("club rotation requires undistorted frames".into());
    }
    let ball = P::from_array(parse(&config["ball"])?);
    if !(0.0..960.).contains(&ball.x) || !(0.0..540.).contains(&ball.y) {
        return Err("resting ball outside frame".into());
    }
    let mut times: Vec<f64> = parse(&config["times"])?;
    let contact: f64 = parse(&config["impact_seconds"])?;
    for t in &mut times {
        *t -= contact;
    }
    validate_times(&times)?;
    let first = times.partition_point(|t| *t <= -0.024);
    let end = times.partition_point(|t| *t < 0.030);
    if end - first < 4 {
        return Ok(None);
    }
    let x = ((2. * ball.x + 0.5).round_ties_even() - 470.).clamp(0., 980.) as usize;
    let y = ((2. * ball.y + 0.5).round_ties_even() - 330.).clamp(0., 550.) as usize;
    let mut images = vec![];
    decode(movie, times.len(), first, end, |_, frame| {
        let crop = frame.crop([x, y, x + 940, y + 530])?;
        images.push(crop.as_chunks::<3>().0.iter().copied().map(gray).collect());
        Ok(())
    })?;
    Ok(Some(Burst {
        camera,
        ball,
        images,
        times: times[first..end].to_vec(),
        origin: P::new(x as f64, y as f64),
        width: 940,
        height: 530,
    }))
}

pub fn geometry(camera: BurstCamera, ball: P) -> Result<V> {
    let ray = camera.ray(ball);
    let dot = ray.dot(camera.rotation.z_axis);
    if dot >= -0.005 {
        return Err("ball must be below the horizon".into());
    }
    Ok(ray * ((RADIUS - camera.height) / dot))
}

/// Metric scale in native pixels per metre. Iterate the row clock for each
/// projected head center. Use the weak swing prior only to position crops.
pub fn arc(
    camera: BurstCamera,
    ball: P,
    time: f64,
    speed: f64,
    wood: bool,
) -> Result<(P, f64, f64)> {
    let center = geometry(camera, ball)?;
    let mut dt = time;
    let mut pixel = P::ZERO;
    let mut scale = 0.;
    for _ in 0..3 {
        let u = dt * speed * 0.44704 * if dt < 0. { 1. } else { 0.73 };
        let p = V::new(
            u - if wood { 0.062 } else { 0.032 },
            -0.22 * u * u - 0.03 * u,
            0.34 * u * u + if wood { 0.02 } else { -0.035 } * u,
        );
        let xyz = camera.rotation * p + center;
        if xyz.z <= 0.1 {
            return Err("predicted head leaves the camera view".into());
        }
        pixel = xyz.truncate() / xyz.z * FLIP * camera.focal + CENTER;
        scale = 2. * camera.focal / xyz.z;
        dt = time + camera.readout * ((pixel.y + 0.5) / 540. - 0.5);
    }
    Ok((2. * pixel + 0.5, scale, dt))
}

pub(super) fn sample(image: &[u8], w: usize, p: P) -> f64 {
    let h = image.len() / w;
    let x = (p.x * 32.)
        .round_ties_even()
        .clamp(0., ((w - 1) * 32) as f64) as usize;
    let y = (p.y * 32.)
        .round_ties_even()
        .clamp(0., ((h - 1) * 32) as f64) as usize;
    let x0 = x / 32;
    let x1 = (x0 + 1).min(w - 1);
    let y0 = y / 32;
    let u = x % 32;
    let v = y % 32;
    let line = |j: usize| (32 - u) * image[j * w + x0] as usize + u * image[j * w + x1] as usize;
    (((32 - v) * line(y0) + v * line((y0 + 1).min(h - 1)) + 512) / 1024) as f64
}

fn kernels() -> &'static [Vec<f32>] {
    static FILTERS: OnceLock<Vec<Vec<f32>>> = OnceLock::new();
    FILTERS.get_or_init(|| {
        (-60..=45)
            .step_by(3)
            .map(|angle| {
                let (s, c) = (angle as f64).to_radians().sin_cos();
                let mut fg = vec![];
                let mut bg = vec![];
                for y in -18..=18 {
                    for x in -18..=18 {
                        let u = x as f64 * c + y as f64 * s;
                        let v = y as f64 * c - x as f64 * s;
                        let window = (15.5 - u.abs()).clamp(0., 1.);
                        fg.push((-0.5 * (v / 2.).powi(2)).exp() * window);
                        bg.push((-0.5 * ((v.abs() - 7.) / 2.).powi(2)).exp() * window);
                    }
                }
                let a = fg.iter().sum::<f64>();
                let b = bg.iter().sum::<f64>();
                fg.into_iter()
                    .zip(bg)
                    .map(|(x, y)| (x / a - y / b) as f32)
                    .collect()
            })
            .collect()
    })
}

fn edge(im: &[u8], bg: &[u8], w: usize, pos: P, scale: f64) -> Option<(P, f64, f64)> {
    let step = scale / 500.;
    let patch: Vec<_> = (0..121 * 121)
        .map(|k| {
            let p = pos + (P::new((k % 121) as f64, (k / 121) as f64) - 60.) * step;
            let v = sample(im, w, p);
            (v - sample(bg, w, p) - 6.).min(v - 180.).clamp(0., 75.)
        })
        .collect();
    if !patch.iter().any(|&v| v > 0.) {
        return None;
    }
    // Flatten the active pixels in the 121x121 common metric grid. Accumulate
    // each nonzero pixel through the 37x37 kernel into the 81x81 search area.
    let pixels: Vec<_> = blur(&patch, 121, 0.8, 2, false)
        .into_iter()
        .enumerate()
        .filter(|&(_, v)| v > 0.)
        .map(|(i, v)| (i % 121, i / 121, v as f32))
        .collect();
    let mut peaks = [0.; 36];
    let mut best = 0;
    let mut point = P::ZERO;
    let prior: Vec<_> = (0..81 * 81)
        .map(|i| {
            let dx = (i % 81) as f64 - 40.;
            let dy = (i / 81) as f64 - 36.;
            (-0.5 * ((dx / 32.).powi(2) + (dy / 24.).powi(2))).exp() as f32
        })
        .collect();
    for (k, kernel) in kernels().iter().enumerate() {
        let mut response = vec![0_f32; 81 * 81];
        for &(x, y, v) in &pixels {
            if !(2..=118).contains(&x) || !(2..=118).contains(&y) {
                continue;
            }
            let left = x.saturating_sub(38);
            let right = (x - 2).min(80);
            for row in y.saturating_sub(38)..=(y - 2).min(80) {
                let at = (y - row - 2) * 37 + x - 2 - right;
                let dst = &mut response[row * 81 + left..=row * 81 + right];
                for (p, u) in dst.iter_mut().rev().zip(&kernel[at..]) {
                    *p += v * u;
                }
            }
        }
        let mut high = 0.;
        let mut at = 0;
        for (i, (v, w)) in response.iter().zip(&prior).enumerate() {
            if v * w > high {
                high = v * w;
                at = i;
            }
        }
        if high > peaks[best] {
            best = k;
            point = P::new((at % 81) as f64, (at / 81) as f64) - 40.;
        }
        peaks[k] = high;
    }
    if peaks[best] <= 0. {
        return None;
    }
    let mut angle = -60. + 3. * best as f64;
    if best > 0 && best < 35 {
        let (l, m, r) = (peaks[best - 1], peaks[best], peaks[best + 1]);
        angle += 1.5 * ((r - l) / (2. * m - l - r).max(1e-6)) as f64;
    }
    Some((pos + point * step, angle, peaks[best] as f64))
}

pub fn track(burst: &Burst, background: &[u8], speed: f64, wood: bool) -> Result<Vec<Edge>> {
    if !burst.valid()
        || background.len() != burst.width * burst.height
        || !(speed > 0. && speed <= 160.)
    {
        return Err("expected ordered grayscale frames and a calibrated swing".into());
    }
    let mut out = vec![];
    for (&t, image) in burst.times.iter().zip(&burst.images) {
        if t.abs() >= 0.021 {
            continue;
        }
        let (position, scale, time) = arc(burst.camera, burst.ball, t, speed, wood)?;
        if !(0.001..=0.018).contains(&time.abs()) {
            continue;
        }
        let local = position - burst.origin;
        if local.min_element() < 0.1 * scale
            || local.x + 0.1 * scale >= burst.width as f64
            || local.y + 0.1 * scale >= burst.height as f64
        {
            continue;
        }
        if let Some((p, angle, score)) = edge(image, background, burst.width, local, scale) {
            out.push(Edge {
                seconds: time,
                x: p.x + burst.origin.x,
                y: p.y + burst.origin.y,
                angle,
                score,
            });
        }
    }
    Ok(out)
}

pub(super) fn line(rows: &[(f64, f64)]) -> [f64; 2] {
    let n = rows.len() as f64;
    let a = rows.iter().map(|v| v.0).sum::<f64>() / n;
    let b = rows.iter().map(|v| v.1).sum::<f64>() / n;
    let slope = rows.iter().map(|(x, y)| (x - a) * (y - b)).sum::<f64>()
        / rows.iter().map(|(x, _)| (x - a).powi(2)).sum::<f64>();
    [b - a * slope, slope]
}

pub fn rotation(edges: &[Edge]) -> Result<Option<Rotation>> {
    if edges
        .iter()
        .any(|r| ![r.seconds, r.angle, r.score].iter().all(|v| v.is_finite()))
        || edges.windows(2).any(|r| r[0].seconds >= r[1].seconds)
    {
        return Err("need ordered finite observations".into());
    }
    let mut fits = [[0.; 2]; 2];
    for (fit, side) in fits.iter_mut().zip([-1., 1.]) {
        let good: Vec<_> = edges
            .iter()
            .filter(|e| {
                e.score >= 6.
                    && e.angle.abs() < 45.
                    && (2.75..=16.5).contains(&(side * e.seconds * 1000.))
            })
            .map(|e| (e.seconds * 1000., e.angle))
            .collect();
        if good.len() < 2
            || good.last().unwrap().0 - good[0].0 < 3.4
            || good.iter().all(|(t, _)| t.abs() > 9.)
        {
            return Ok(None);
        }
        let [a, b] = line(&good);
        if b.abs() > 2.5
            || good
                .iter()
                .map(|(t, u)| (a + t * b - u).powi(2))
                .sum::<f64>()
                > 9. * good.len() as f64
        {
            return Ok(None);
        }
        *fit = [a, b];
    }
    let [[before_deg, before_deg_ms], [after_deg, after_deg_ms]] = fits;
    Ok(Some(Rotation {
        before_deg,
        before_deg_ms,
        after_deg,
        after_deg_ms,
    }))
}

pub fn replay(movie: &Path, config: &Value) -> Result<(Vec<Edge>, Option<Rotation>)> {
    let Some(burst) = read_burst(movie, config)? else {
        return Ok((vec![], None));
    };
    let edges = track(
        &burst,
        &burst.background(false),
        parse(&config["club_mph"])?,
        config.get("wood").map(parse).transpose()?.unwrap_or(false),
    )?;
    let fit = rotation(&edges)?;
    Ok((edges, fit))
}

pub fn run(args: &[String]) -> Result<()> {
    let [movie, setup] = args else {
        return Err("club-rotation MOVIE SETUP".into());
    };
    let (edges, fit) = replay(Path::new(movie), &read(Path::new(setup))?)?;
    let projected = fit.map(|v| {
        let mut result = json!(v);
        result["change_deg_ms"] = json!(v.change());
        result["excess_deg"] = json!(v.excess());
        result
    });
    println!("{}", json!({"observations":edges,"projected":projected}));
    Ok(())
}
