//! Historical 2D matched-filter control. Sign conventions are for the image
//! plane, except that a lateral head shift implies an opposite toe offset.
use super::{
    image::{blur, islands},
    rotation::{geometry, sample, Burst},
    Result, FLIP, P, V,
};
use std::sync::OnceLock;
pub const FEATURES: [&str; 15] = [
    "toe_offset_mm",
    "height_mm",
    "tilt_deg",
    "dx",
    "dy",
    "dtilt",
    "prex",
    "prey",
    "pretilt",
    "postx",
    "posty",
    "posttilt",
    "shiftx",
    "shifty",
    "shifttilt",
];

fn resize(src: &[f64], w: usize, tw: usize, th: usize) -> Vec<f32> {
    let h = src.len() / w;
    let spans = |n: usize, target: usize| {
        (0..target)
            .map(|k| {
                let a = k * n;
                let b = (k + 1) * n;
                (a / target..b.div_ceil(target))
                    .map(|i| {
                        let area = b.min((i + 1) * target) - a.max(i * target);
                        (i, area as f64 / n as f64)
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    let cols = spans(w, tw);
    let rows = spans(h, th);
    let mut out = Vec::with_capacity(tw * th);
    for row in &rows {
        for col in &cols {
            let mut v = 0.;
            for &(i, wy) in row {
                for &(j, wx) in col {
                    v += wy * wx * src[i * w + j];
                }
            }
            out.push(v as f32);
        }
    }
    out
}
struct Template {
    angle: f64,
    taps: Vec<(usize, f32)>,
}
fn templates(wood: bool) -> &'static [Template] {
    static IRON: OnceLock<Vec<Template>> = OnceLock::new();
    static WOOD: OnceLock<Vec<Template>> = OnceLock::new();
    let cache = if wood { &WOOD } else { &IRON };
    cache.get_or_init(|| {
        (-49..30)
            .step_by(4)
            .map(|a| {
                let angle = a as f64;
                let (s, c) = angle.to_radians().sin_cos();
                let mut data = Vec::with_capacity(181 * 141);
                for y in -70..=70 {
                    for x in -90..=90 {
                        let (x, y) = (x as f64, y as f64);
                        let (u, v) = (x * c + y * s, y * c - x * s);
                        let mask = |flag: bool| f64::from(u8::from(flag));
                        let value = if wood {
                            -0.76 * mask((u / 51.).powi(2) + (v / 33.).powi(2) < 1.)
                                + 1.42
                                    * (-0.5
                                        * (((u - 15.) / 17.).powi(2) + ((v + 3.) / 18.).powi(2)))
                                    .exp()
                                - 0.35
                                    * mask((u + 0.63 * v + 43.).abs() < 6. && v < -6. && v > -45.)
                        } else {
                            let top = mask(u > -34. && u < 39. && (-17.0..-9.).contains(&v));
                            -0.65 * mask((u / 38.).powi(4) + ((v - 2.) / 13.).powi(4) < 1.)
                                + 1.2 * top
                                + 0.33 * top * mask(u.abs() > 20.)
                                - 0.4
                                    * mask((x + 0.50 * y + 39.).abs() < 5. && y < -22. && y > -65.)
                                + 0.13 * mask(u.abs() < 36. && v < -18. && v > -24.)
                        };
                        data.push(value);
                    }
                }
                let kernel = resize(&blur(&data, 181, 3.2, 7, false), 181, 90, 70);
                let norm = kernel
                    .iter()
                    .map(|&x| (x as f64).powi(2))
                    .sum::<f64>()
                    .sqrt() as f32;
                let taps = kernel
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, x)| (x != 0.).then_some(((i / 90) * 150 + i % 90, x / norm)))
                    .collect();
                Template { angle, taps }
            })
            .collect()
    })
}

/// Normalized cross correlation on a grid of 2 mm displacements. The padded
/// image is 150 × 116. Each 90 × 70 kernel has 61 × 47 valid translations.
fn matched(frame: &[u8], bg: &[u8], wood: bool) -> [f64; 4] {
    let mut padded = vec![0.; 309 * 231];
    let mut mask = vec![];
    for (i, (&v, &b)) in frame.iter().zip(bg).enumerate() {
        let d = v as f64 - b as f64;
        let c = if wood { d / 75. } else { (d - 5.) / 38. };
        padded[(i / 251 + 40) * 309 + i % 251 + 29] = c.clamp(-1.15, 1.25);
        mask.push(v >= 225 && d > 20.);
    }
    if !wood {
        islands(mask, 251, |pixels, w, h| {
            if (24..=62).contains(&w) && h >= 28 && pixels.len() > 500 {
                for &i in pixels {
                    padded[(i / 251 + 40) * 309 + i % 251 + 29] = 0.;
                }
            }
        });
    }
    let reduced = resize(&padded, 309, 150, 116);
    let mut sum = vec![0.; 151 * 117];
    for (y, row) in reduced.as_chunks::<150>().0.iter().enumerate() {
        let mut current = 0.;
        for (x, &v) in row.iter().enumerate() {
            current += (v as f64).powi(2);
            sum[(y + 1) * 151 + x + 1] = sum[y * 151 + x + 1] + current;
        }
    }
    let mut factors = Vec::with_capacity(61 * 47);
    for i in 0..61 * 47 {
        let (x, y) = (i % 61, i / 61);
        let (dx, dy) = ((x as f64 - 30.) * 2., (y as f64 - 23.) * 2.);
        let norm = sum[(y + 70) * 151 + x + 90] + sum[y * 151 + x]
            - sum[(y + 70) * 151 + x]
            - sum[y * 151 + x + 90];
        let prior = (-0.5 * ((dx / 85.).powi(2) + (dy / 55.).powi(2))).exp();
        factors.push(if norm > 1e-12 {
            prior / norm.sqrt()
        } else {
            0.
        });
    }
    let mut peaks = vec![];
    let mut best = 0;
    for template in templates(wood) {
        let mut peak = [0., 0., template.angle, f64::NEG_INFINITY];
        for y in 0..47 {
            let mut corr = [0_f32; 61];
            for &(offset, weight) in &template.taps {
                let pos = offset + y * 150;
                for (score, &v) in corr.iter_mut().zip(&reduced[pos..pos + 61]) {
                    *score += v * weight;
                }
            }
            for (x, correlation) in corr.into_iter().enumerate() {
                let score = correlation as f64 * factors[y * 61 + x];
                if score > peak[3] {
                    peak = [
                        (x as f64 - 30.) * 2.,
                        (y as f64 - 23.) * 2.,
                        template.angle,
                        score,
                    ];
                }
            }
        }
        peaks.push(peak);
        if peak[3] > peaks[best][3] {
            best = peaks.len() - 1;
        }
    }
    let mut out = peaks[best];
    if best > 0 && best + 1 < peaks.len() {
        let l = peaks[best - 1][3];
        let r = peaks[best + 1][3];
        out[2] += 2. * (r - l) / (2. * out[3] - l - r).max(1e-6);
    }
    out
}

fn line(rows: &[[f64; 5]]) -> (V, V) {
    let mut center = V::ZERO;
    let mut slope = V::ZERO;
    for step in 0..5 {
        let (mut w, mut wt, mut tt) = (0., 0., 0.);
        let (mut p, mut pt) = (V::ZERO, V::ZERO);
        for &[t, x, y, angle, score] in rows {
            let value = V::new(x, y, angle);
            let mut weight = score.powi(2) * (-0.5 * (t / 7.).powi(2)).exp();
            if step > 0 {
                let delta = (center + t * slope - value) / V::new(7., 5., 7.);
                weight /= (1. + delta.length_squared()).sqrt();
            }
            w += weight;
            wt += t * weight;
            tt += t * t * weight;
            p += weight * value;
            pt += weight * t * value;
        }
        let det = w * tt - wt * wt;
        center = (tt * p - wt * pt) / det;
        slope = (w * pt - wt * p) / det;
    }
    (center, slope)
}

pub fn features(rows: &[[f64; 5]]) -> [f64; 15] {
    let ok: Vec<_> = rows
        .iter()
        .copied()
        .filter(|p| p[4] > 0.28 && p[0].abs() < 12.5)
        .collect();
    if ok.len() < 3
        || !ok.iter().any(|p| p[0] < 0.)
        || !ok.iter().any(|p| p[0] > 0.)
        || !ok.iter().any(|p| p[0].abs() <= 4.5)
    {
        return [f64::NAN; 15];
    }
    let (mut center, slope) = line(&ok);
    center.x = -center.x;
    let [pre, post] = [-1., 1.].map(|sign| {
        let side: Vec<_> = ok.iter().copied().filter(|p| p[0] * sign > 1.4).collect();
        if side.len() < 2 {
            return V::NAN;
        }
        let (p, v) = line(&side);
        p + v * (sign * 6.)
    });
    let values = [center, slope, pre, post, post - pre];
    std::array::from_fn(|i| values[i / 3][i % 3])
}

pub fn estimate(burst: &Burst, speed: f64, wood: bool) -> Result<[f64; 15]> {
    if !burst.valid() || !(speed > 0. && speed <= 160.) {
        return Err("expected ordered grayscale frames and valid calibration".into());
    }
    let size = P::new(burst.width as f64, burst.height as f64);
    let ball = 2. * burst.ball + 0.5;
    let local = ball - burst.origin;
    if burst.origin.min_element() < 0.
        || (burst.origin + size).cmpgt(P::new(1920., 1080.)).any()
        || local.min_element() < 0.
        || local.cmpge(size).any()
    {
        return Err("expected crop containing resting ball".into());
    }
    let camera = burst.camera;
    let ray = camera.ray(burst.ball);
    let center = geometry(camera, burst.ball)?;
    let keep: Vec<_> = burst
        .times
        .iter()
        .zip(&burst.images)
        .filter(|&(&t, _)| t > -0.024 && t < 0.030)
        .collect();
    if keep.len() < 3 || keep.iter().all(|(_, img)| *img == keep[0].1) {
        return Ok(features(&[]));
    }
    let bg = burst.background(true);
    let mut rows = vec![];
    for (&t, frame) in keep {
        let initial = t + camera.readout * ((ball.y + 0.5) / 1080. - 0.5);
        if initial.abs() > 0.016 {
            continue;
        }
        let mut foreground = Vec::with_capacity(251 * 151);
        let mut back = Vec::with_capacity(251 * 151);
        let mut mid = 0.;
        for y in -75..=75 {
            for x in -125..=125 {
                let mut dt = initial;
                let mut shift = P::ZERO;
                for _ in 0..4 {
                    let u = dt * speed * 0.44704 * if dt < 0. { 1. } else { 0.73 };
                    let p = V::new(
                        u - if wood { 0.062 } else { 0.032 },
                        -0.22 * u * u - 0.03 * u + x as f64 * 0.001,
                        0.34 * u * u + if wood { 0.02 } else { -0.035 } * u - y as f64 * 0.001,
                    );
                    let xyz = camera.rotation * p + center;
                    if xyz.z <= 0.1 {
                        return Err("head plane outside camera view".into());
                    }
                    shift = (xyz.truncate() / xyz.z - ray.truncate()) * FLIP * (2. * camera.focal);
                    dt = t + camera.readout * ((ball.y + shift.y + 0.5) / 1080. - 0.5);
                }
                if x == 0 && y == 0 {
                    mid = dt;
                }
                let pos = (shift + local).as_vec2().as_dvec2();
                foreground.push(sample(frame, burst.width, pos) as u8);
                back.push(sample(&bg, burst.width, pos) as u8);
            }
        }
        let [x, y, a, score] = matched(&foreground, &back, wood);
        rows.push([mid * 1000., x, y, a, score]);
    }
    Ok(features(&rows))
}

#[cfg(test)]
mod tests {
    use super::super::{BurstCamera, CENTER, M};
    use super::*;
    #[test]
    fn signs_and_missing_tracks() {
        let mut rows = vec![];
        for t in [-9., -5., 0., 4., 8.] {
            rows.push([t, -7. + t, 3. - t, 10. + 0.5 * t, 0.8]);
        }
        rows.push([10., 57., -41., 20., 0.1]);
        let result = features(&rows);
        assert_eq!(result.len(), FEATURES.len());
        for (&a, b) in result[..6]
            .iter()
            .chain(&result[12..])
            .zip([7., 3., 10., 1., -1., 0.5, 12., -12., 6.])
        {
            assert!((a - b).abs() < 1e-9);
        }
        let rows = [-6., -2., 3.].map(|t| [t, 1., 0., 0., 0.6]);
        let result = features(&rows);
        assert!(result[..9].iter().all(|x| x.is_finite()));
        assert!(result[9..].iter().all(|x| x.is_nan()));
        assert!(features(&rows[..2]).iter().all(|x| x.is_nan()));
    }
    #[test]
    fn shifted_lip_on_rectified_plane() {
        let bg = vec![134; 251 * 151];
        for angle in [-25_f64, 0., 12.] {
            let (s, c) = angle.to_radians().sin_cos();
            let mut img = bg.clone();
            for (i, gray) in img.iter_mut().enumerate() {
                let (x, y) = ((i % 251) as f64 - 143., (i / 251) as f64 - 65.);
                let (u, v) = (x * c + y * s, y * c - x * s);
                if u.abs() < 34. && (-17.0..-10.).contains(&v) {
                    *gray = 220;
                }
                if u.abs() < 35. && (-10.0..14.).contains(&v) {
                    *gray = 65;
                }
            }
            let [dx, dy, a, score] = matched(&img, &bg, false);
            assert!(
                (dx - 18.).abs() <= 5.
                    && (dy + 10.).abs() <= 3.
                    && (a - angle).abs() <= 2.
                    && score > 0.5,
                "{angle} => {dx} {dy} {a} {score}"
            );
        }
    }
    #[test]
    fn static_crop_and_invalid_clock() -> Result<()> {
        let (s, c) = 20_f64.to_radians().sin_cos();
        let up = V::new(0., c, -s);
        let forward = V::new(0., s, c);
        let camera = BurstCamera::new(
            700.,
            M::from_cols(forward, up.cross(forward), up),
            0.9,
            0.002,
            0.,
        )?;
        let mut burst = Burst {
            camera,
            ball: CENTER,
            width: 480,
            height: 440,
            origin: P::new(720., 320.),
            times: (-3..=3).map(|i| i as f64 / 240.).collect(),
            images: vec![vec![160; 480 * 440]; 7],
        };
        for wood in [true, false] {
            assert!(estimate(&burst, 80., wood)?.iter().all(|x| x.is_nan()));
        }
        burst.origin = P::ZERO;
        assert!(estimate(&burst, 80., false).is_err());
        burst.origin = P::new(720., 320.);
        burst.times.reverse();
        assert!(estimate(&burst, 80., false).is_err());
        Ok(())
    }
}
