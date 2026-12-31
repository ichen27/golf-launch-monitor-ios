//! Latitude-band rotation evidence on the historical 112-pixel camera.
//! Reuse the spherical grid and circular correlation of the portrait study.
//! Input timing, camera, contrast, and the 14 ranker features differ.
use super::*;
use crate::portrait::optical::{correlate, normals};
use glam::Vec3;

const WIDTH: usize = 112;
const PIXELS: usize = WIDTH * WIDTH;
const N: usize = 72;
const TILTS: usize = 31;
const RATES: usize = 95;
const SIZE: usize = TILTS * RATES;
const MAP: usize = 9 * N;
#[derive(Debug)]
pub struct Peak {
    pub coordinate: [f64; 2],
    pub hints: [f64; 14],
}
fn detail(image: &[u8], diameter: f64) -> Vec<f32> {
    let sigma = (0.06 * diameter).max(0.8);
    let radius = (((8. * sigma + 1.).round_ties_even() as usize) | 1) / 2;
    let weights: Vec<_> = (0..=2 * radius)
        .map(|i| (-0.5 * (i.abs_diff(radius) as f64 / sigma).powi(2)).exp())
        .collect();
    let sum = weights.iter().sum::<f64>();
    let w = weights.iter().map(|v| (v / sum) as f32).collect::<Vec<_>>();
    let reflect = |x: usize| {
        let t = x.abs_diff(radius) % (2 * WIDTH - 2);
        t.min(2 * WIDTH - 2 - t)
    };
    let kernel = |at: &dyn Fn(usize) -> f32| {
        let mut value = w[radius] * at(radius);
        for j in 1..=radius {
            value = w[radius + j].mul_add(at(radius - j) + at(radius + j), value);
        }
        value
    };
    let x: Vec<_> = (0..PIXELS)
        .map(|i| kernel(&|j| image[i / WIDTH * WIDTH + reflect(i % WIDTH + j)] as f32))
        .collect();
    (0..PIXELS)
        .map(|i| kernel(&|j| x[reflect(i / WIDTH + j) * WIDTH + i % WIDTH]) - image[i] as f32)
        .collect()
}
fn bilinear(image: &[f32], x: f32, y: f32) -> f32 {
    // Preserve the original floating-point remap weights. Quantizing the
    // fractions to 1/32 pixel changes a competing spin-axis peak.
    let dx = x - x.floor();
    let dy = y - y.floor();
    let (x, y) = (x.floor() as i32, y.floor() as i32);
    let at = |u: i32, v: i32| {
        if (0..WIDTH as i32).contains(&u) && (0..WIDTH as i32).contains(&v) {
            image[v as usize * WIDTH + u as usize]
        } else {
            0.
        }
    };
    at(x, y) * (1. - dx) * (1. - dy)
        + at(x + 1, y) * dx * (1. - dy)
        + at(x, y + 1) * (1. - dx) * dy
        + at(x + 1, y + 1) * dx * dy
}
fn texture(frame: &[u8], camera: &Camera, [x, y, d, u, v]: [f64; 5], sphere: &[Vec3]) -> Vec<f64> {
    let p = V::new(
        (x + 0.5 - camera.width as f64 / 2.) / camera.focal,
        (camera.height as f64 / 2. - y - 0.5) / camera.focal,
        1.,
    );
    let w = (camera.matrix.transpose() * p).normalize();
    let ex = V::Z.cross(w).normalize();
    let ey = w.cross(ex);
    let [ex, ey, f] = [ex, -ey, -w].map(|a| a.as_vec3());
    let d2 = (d / 2.) as f32;
    let image = detail(frame, d);
    sphere
        .iter()
        .map(|&normal| {
            // Accumulate in single precision up to the texture lookup.
            let dot = |a: Vec3| normal.z.mul_add(a.z, normal.y.mul_add(a.y, normal.x * a.x));
            let weight = ((dot(f) - 0.39) * 4.).clamp(0., 1.);
            if weight == 0. {
                return 0.;
            }
            let value = bilinear(&image, dot(ex) * d2 + u as f32, dot(ey) * d2 + v as f32);
            (weight * value) as f64
        })
        .collect()
}
fn offset(left: f32, center: f32, right: f32) -> f64 {
    let [a, b, c] = [left, center, right].map(f64::from);
    let curvature = 2. * b - a - c;
    if !curvature.is_finite() || curvature <= 1e-9 {
        0.
    } else {
        (0.5 * (c - a) / curvature).clamp(-0.5, 0.5)
    }
}

fn rank(
    scores: &[[f32; 6]],
    power: f64,
    n: usize,
    rate: usize,
    diameter: f64,
    refine: bool,
) -> Vec<Peak> {
    let totals: Vec<f32> = scores.iter().map(|bands| bands.iter().sum()).collect();
    let mean = totals.iter().map(|&v| v as f64).sum::<f64>() / SIZE as f64;
    let std = (totals
        .iter()
        .map(|&v| (v as f64 - mean).powi(2))
        .sum::<f64>()
        / SIZE as f64)
        .sqrt()
        + 0.001;
    let mut maxima: Vec<_> = (0..SIZE)
        .filter(|&k| {
            let (r, c) = (k / RATES, k % RATES);
            (r.saturating_sub(1)..=(r + 1).min(TILTS - 1)).all(|a| {
                (c.saturating_sub(2)..=(c + 2).min(RATES - 1))
                    .all(|b| totals[a * RATES + b] <= totals[k])
            })
        })
        .collect();
    maxima.sort_by(|&a, &b| totals[b].total_cmp(&totals[a]));
    let best = totals[maxima[0]];
    let second = maxima.get(1).map(|&i| totals[i]).unwrap_or(0.);
    maxima
        .into_iter()
        .take(16)
        .map(|k| {
            let (r, c) = (k / RATES, k % RATES);
            let mut coordinate = [600. + 100. * c as f64, 3. * r as f64 - 45.];
            let value = totals[k];
            if refine && c > 0 && c + 1 < RATES {
                coordinate[0] += 100. * offset(totals[k - 1], value, totals[k + 1]);
            }
            if refine && r > 0 && r + 1 < TILTS {
                coordinate[1] += 3. * offset(totals[k - RATES], value, totals[k + RATES]);
            }
            let mut hints = [0.; 14];
            hints[..8].copy_from_slice(&[
                value as f64,
                (value - best) as f64,
                (value - second) as f64,
                value as f64 / std,
                power.ln(),
                n as f64,
                rate as f64 / 240.,
                diameter,
            ]);
            hints[8..].copy_from_slice(&scores[k].map(f64::from));
            Peak { coordinate, hints }
        })
        .collect()
}

pub fn evidence(
    burst: &SpinBurst,
    pose: [f64; 3],
    rate: usize,
    scale: usize,
    refine: bool,
) -> Result<Vec<Peak>> {
    let n = burst.times.len();
    if !(4..=7).contains(&n)
        || burst.images.len() != n * PIXELS
        || burst.track.len() != n
        || !burst
            .times
            .iter()
            .chain(burst.track.iter().flatten())
            .chain(&burst.angles)
            .all(|v| v.is_finite())
        || burst.times.windows(2).any(|t| t[1] <= t[0])
        || burst
            .track
            .iter()
            .any(|p| p[2] < 8. || p[2] > 2. * WIDTH as f64)
    {
        return Ok(vec![]);
    }
    let c = camera(pose, scale, rate)?.camera;
    let times: Vec<_> = burst
        .times
        .iter()
        .zip(&burst.track)
        .map(|(t, track)| t + c.readout * ((track[1] + 0.5) / c.height as f64 - 0.5))
        .collect();
    if times.windows(2).any(|t| t[1] <= t[0]) {
        return Ok(vec![]);
    }
    let [yaw, pitch] = burst.angles;
    let sphere = normals(pitch, yaw)
        .into_iter()
        .map(|v| v.as_vec3())
        .collect::<Vec<_>>();
    let maps = burst
        .images
        .as_chunks::<PIXELS>()
        .0
        .iter()
        .zip(&burst.track)
        .map(|(image, &track)| texture(image, &c, track, &sphere))
        .collect::<Vec<_>>();
    let power =
        (maps.iter().flatten().map(|v| v * v).sum::<f64>() / (n * TILTS * MAP) as f64).sqrt();
    if power < 0.05 || !power.is_finite() {
        return Ok(vec![]);
    }
    let mut scores = vec![[0.; 6]; SIZE];
    let norm = (power * power * MAP as f64 * (n - 1) as f64).recip();
    for lag in 1..n {
        let mut plane = vec![0.; SIZE];
        for j in 0..n - lag {
            let dt = times[j + lag] - times[j];
            let shifts = std::array::from_fn::<_, RATES, _>(|i| {
                let s = dt * (600. + 100. * i as f64) * N as f64 / 60.;
                (s.floor().rem_euclid(N as f64) as usize, s.fract())
            });
            for (k, (a, b)) in maps[j]
                .as_chunks::<MAP>()
                .0
                .iter()
                .zip(maps[j + lag].as_chunks::<MAP>().0)
                .enumerate()
            {
                // Circular correlation is the same dot product as the inverse
                // cross spectrum, accumulated without a complex FFT backend.
                let corr = correlate(a, b);
                for (cell, (start, p)) in plane[k * RATES..(k + 1) * RATES].iter_mut().zip(shifts) {
                    *cell += (corr[start] * (1. - p) + corr[(start + 1) % N] * p) * norm;
                }
            }
        }
        for (row, value) in scores.iter_mut().zip(plane) {
            row[lag - 1] = value as f32;
        }
    }
    let diameter = crate::spin_evidence::dual::study::percentile(
        burst.track.iter().map(|v| v[2]).collect(),
        0.5,
    )?;
    Ok(rank(&scores, power, n, rate, diameter, refine))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subpixel_texture_preserves_floating_weights_and_zero_border() {
        let mut input = vec![0.; PIXELS];
        input[0] = 1.;
        input[1] = 8.;
        assert!((bilinear(&input, 0.1, 0.) - 1.7).abs() < 1e-6);
        assert!((bilinear(&input, -0.1, 0.) - 0.9).abs() < 1e-6);
    }
    #[test]
    fn rejects_blank_and_non_monotone_bursts() -> Result<()> {
        let mut burst = SpinBurst {
            images: vec![0; PIXELS * 7],
            times: (0..7).map(|i| i as f64 / 240.).collect(),
            angles: [0., 15.],
            track: vec![[900., 600., 28., 55., 55.]; 7],
        };
        assert!(evidence(&burst, POSES[2], 240, 2, false)?.is_empty());
        burst.times.reverse();
        assert!(evidence(&burst, POSES[2], 240, 2, false)?.is_empty());
        burst.times.reverse();
        burst.track[0][2] = f64::NAN;
        assert!(evidence(&burst, POSES[2], 240, 2, false)?.is_empty());
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "macOS CGL synthetic spin burst"]
    fn known_rotation_from_pixels() -> Result<()> {
        let seed = 420001;
        let d = crate::spin_evidence::dual::scene::impact::Delivery::new(seed, false)?;
        let renderer = Renderer::new(112, 112, true)?;
        let setup = Config {
            pose: POSES[2],
            rate: 240,
            scale: 4,
            mode: 3,
            shutter: 0.0002,
        };
        let c = Capture {
            renderer: &renderer,
            swing: &d.swing,
            setup,
            frame: Frame {
                indoor: true,
                seed,
                ..Frame::default()
            },
        };
        let burst = c.spin(&mut Rng::new(seed as u64 + 1))?;
        let peaks = evidence(&burst, setup.pose, 240, 4, false)?;
        let [rpm, axis] = peaks.first().ok_or("no visible rotation")?.coordinate;
        assert!(
            (rpm - d.launch[3]).abs() <= 300. && (axis - d.launch[4]).abs() <= 5.,
            "{rpm} {axis} versus {:?}",
            d.launch
        );
        Ok(())
    }
}
