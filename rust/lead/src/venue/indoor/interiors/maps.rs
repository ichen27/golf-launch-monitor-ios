//! Periodic physical-scale material maps. The row coordinates of wood grain
//! are perturbed before resampling, including the high-frequency channels.
use super::*;
use crate::impact::contact::random::Rng;
use std::f32::consts::TAU;
pub(super) fn wood(name: &str) -> bool {
    ["Brushed ash", "Wenge veneer", "Desk oak"]
        .iter()
        .any(|s| name.starts_with(s))
}
pub(super) fn carpet(name: &str) -> bool {
    matches!(
        name,
        "Forest green tufts" | "Run-out turf" | "Olive hitting carpet"
    )
}
fn kernel(x: f32, size: usize) -> [(usize, f32); 4] {
    let t = (x * size as f32 * 32.).round_ties_even() / 32.;
    let i = t.floor() as i32;
    let p = t - i as f32;
    let q = 1. - p;
    let a = -0.75;
    let outer = |u: f32| ((a * u - 5. * a) * u + 8. * a) * u - 4. * a;
    let inner = |u: f32| ((a + 2.) * u - (a + 3.)) * u * u + 1.;
    let l = outer(p + 1.);
    let m = inner(p);
    let n = inner(q);
    let vals = [l, m, n, 1. - l - m - n];
    std::array::from_fn(|k| ((i + k as i32 - 1).rem_euclid(size as i32) as usize, vals[k]))
}
fn noise(rng: &mut Rng, size: usize, [w, h]: [usize; 2], v: &[f32]) -> Vec<f32> {
    let values = (0..w * h).map(|_| rng.normal_f32()).collect::<Vec<_>>();
    let u = (0..size)
        .map(|x| kernel(x as f32 / size as f32, w))
        .collect::<Vec<_>>();
    v.iter()
        .enumerate()
        .map(|(i, &p)| {
            let mut sum = 0.;
            for (y, wy) in kernel(p, h) {
                let mut row = 0.;
                for (x, wx) in u[i % size] {
                    row += values[y * w + x] * wx;
                }
                sum += wy * row;
            }
            sum
        })
        .collect()
}
fn write(path: &Path, n: usize, pixels: &[[u8; 3]]) -> Result<()> {
    let mut png = png::Encoder::new(
        std::io::BufWriter::new(fs::File::create_new(path)?),
        n as u32,
        n as u32,
    );
    png.set_color(png::ColorType::Rgb);
    let mut out = png.write_header()?;
    out.write_image_data(pixels.as_flattened())?;
    Ok(out.finish()?)
}
pub(super) fn make(
    folder: &Path,
    name: &str,
    id: &str,
    seed: u64,
    [lo, hi]: [[f32; 3]; 2],
) -> Result<()> {
    let mut rng = Rng::new(seed);
    let n = if carpet(name) || wood(name) { 768 } else { 384 };
    let mut v = (0..n * n)
        .map(|i| (i / n) as f32 / n as f32)
        .collect::<Vec<_>>();
    let mut grain = vec![0.; n * n];
    let (strength, layers): (f32, &[(f32, [usize; 2])]) = if wood(name) {
        let a = noise(&mut rng, n, [3, 5], &v);
        let b = noise(&mut rng, n, [6, 12], &v);
        for (k, x) in v.iter_mut().enumerate() {
            *x += 0.004 * a[k] + 0.0014 * b[k];
        }
        (
            0.54,
            &[(0.11, [7, 92]), (0.09, [17, 405]), (0.046, [61, 674])],
        )
    } else if carpet(name) {
        (
            1.7,
            &[
                (0.057, [6, 3]),
                (0.076, [56, 36]),
                (0.102, [176, 115]),
                (0.175, [710, 576]),
            ],
        )
    } else {
        (0.84, &[(0.08, [82, 49]), (0.12, [342, 362])])
    };
    for &(amp, shape) in layers {
        for (g, a) in grain.iter_mut().zip(noise(&mut rng, n, shape, &v)) {
            *g += amp * a;
        }
    }
    if wood(name) {
        for (i, k) in noise(&mut rng, n, [5, 19], &v).into_iter().enumerate() {
            grain[i] += 0.042 * (TAU * (v[i] * 137. + k)).cos();
        }
    } else if !carpet(name) {
        for (i, g) in grain.iter_mut().enumerate() {
            *g +=
                0.046 * ((i % n) as f32 / n as f32 * TAU * 166.).sin() * (v[i] * TAU * 144.).sin();
        }
    }
    let to_byte = |x: f32| (255. * x).round_ties_even() as u8;
    let mut pixels = vec![[0u8; 3]; n * n];
    for (i, rgb) in pixels.iter_mut().enumerate() {
        *rgb = std::array::from_fn(|k| {
            let value = lo[k] + (hi[k] - lo[k]) * (0.5 + grain[i]).clamp(0., 1.);
            to_byte(if value < 0.0031308 {
                12.92 * value
            } else {
                1.055 * value.powf(1. / 2.4) - 0.055
            })
        });
    }
    write(&folder.join(format!("{id}.png")), n, &pixels)?;
    for (i, rgb) in pixels.iter_mut().enumerate() {
        let slope = |index: usize, step: usize| {
            let a = usize::from(index > 0);
            let b = usize::from(index + 1 < n);
            (grain[i + b * step] - grain[i - a * step]) / (a + b) as f32
        };
        let normal = glam::Vec3::new(-strength * slope(i % n, 1), strength * slope(i / n, n), 1.)
            .normalize();
        *rgb = normal.to_array().map(|x| to_byte(0.5 + 0.5 * x));
    }
    write(&folder.join(format!("{id}_normal.png")), n, &pixels)
}
