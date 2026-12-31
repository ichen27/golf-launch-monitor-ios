use super::{appearance, edge, json, luma, number, region, Frame, Result, Value, P, V};
use crate::{
    impact::contact::random::Rng,
    venue::{media::Rgb, point},
};

fn curve(source: &Value, target: &Value) -> Result<[Rgb; 256]> {
    let x = [
        point(&source["background_rgb"])?,
        point(&source["ball_rgb"])?,
    ];
    let y = [
        point(&target["background_rgb"])?,
        point(&target["ball_rgb"])?,
    ];
    if x.iter()
        .chain(&y)
        .any(|p| p.min_element() < 0. || p.max_element() > 255.)
    {
        return Err("RGB anchors must lie in 0 to 255".into());
    }
    let mut table = [[0; 3]; 256];
    for c in 0..3 {
        let mut knots = vec![(0., 0.)];
        let n = if x[1][c] - x[0][c] < 8. { 1 } else { 2 };
        for i in 0..n {
            let v = x[i][c];
            if v > 0. && v < 255. {
                let mapped = v + (y[i][c] - v).clamp(-64., 64.);
                knots.push((v, mapped.max(knots.last().unwrap().1)));
            }
        }
        knots.push((255., 255.));
        for (i, values) in table.iter_mut().enumerate() {
            let v = i as f64;
            let j = knots.partition_point(|&(x, _)| x < v).max(1);
            let (a, b) = knots[j - 1];
            let (d, e) = knots[j];
            values[c] = (b + (v - a) * (e - b) / (d - a)).round_ties_even() as u8;
        }
    }
    Ok(table)
}

/// Gaussian filtering in sensor space with mirrored boundaries. Use the
/// wider floating-point kernel for correlated noise, integer weights for RGB.
fn filter(data: &mut [f32], w: usize, h: usize, channels: usize, sigma: f64, quantize: bool) {
    let support = if quantize { 6. } else { 8. };
    let radius = ((sigma * support + 1.).round_ties_even() as usize) / 2;
    let mut kernel = (0..=2 * radius)
        .map(|i| (-0.5 * (i.abs_diff(radius) as f64 / sigma).powi(2)).exp())
        .collect::<Vec<_>>();
    let total = kernel.iter().sum::<f64>();
    for v in &mut kernel {
        *v /= total;
    }
    if quantize {
        let mut carry = 0.;
        let mut used = 0.;
        for i in 0..radius {
            let x = kernel[i] * 256. + carry;
            let count = x.round_ties_even();
            carry = x - count;
            used += count;
            kernel[i] = count / 256.;
            kernel[2 * radius - i] = count / 256.;
        }
        kernel[radius] = 1. - used / 128.;
    }
    let kernel = kernel.into_iter().map(|v| v as f32).collect::<Vec<_>>();
    let mut intermediate = vec![0.; data.len()];
    let mirror = |i: usize, n: usize| {
        let j = i.abs_diff(radius);
        if j < n {
            j
        } else {
            2 * n - 2 - j
        }
    };
    let stride = w * channels;
    for (src, dst) in data
        .chunks_exact(stride)
        .zip(intermediate.chunks_exact_mut(stride))
    {
        for (k, &weight) in kernel.iter().enumerate() {
            for x in 0..w {
                let pos = channels * mirror(x + k, w);
                for c in 0..channels {
                    dst[x * channels + c] += weight * src[pos + c];
                }
            }
        }
    }
    data.fill(0.);
    for y in 0..h {
        let dst = &mut data[y * stride..(y + 1) * stride];
        for (k, &weight) in kernel.iter().enumerate() {
            let start = mirror(y + k, h) * stride;
            for (v, &x) in dst.iter_mut().zip(&intermediate[start..start + stride]) {
                *v += weight * x;
            }
        }
    }
}
fn detail(frame: &mut Frame, gain: f64) {
    let luma = frame
        .pixels
        .iter()
        .map(|&[r, g, b]| {
            ((9798 * r as u32 + 19235 * g as u32 + 3735 * b as u32 + 16384) >> 15) as f32
        })
        .collect::<Vec<_>>();
    let mut blurred = luma.clone();
    filter(&mut blurred, frame.width, frame.height, 1, 1.4, true);
    for ((pixel, a), b) in frame.pixels.iter_mut().zip(luma).zip(blurred) {
        let diff = a - b.round();
        if diff.abs() >= 3. {
            let adjustment = (gain * f64::from(diff.clamp(-12., 12.))).round_ties_even();
            *pixel = pixel.map(|v| (v as f64 + adjustment) as u8);
        }
    }
}
fn parameters(target: &Value) -> Result<(f64, f64, f64)> {
    let sigma = number(&target["noise_sigma"])?;
    let rho = number(&target["noise_correlation"])?;
    let flicker = target
        .get("alternating_luma")
        .map(number)
        .transpose()?
        .unwrap_or_default();
    if !(0. ..=64.).contains(&sigma)
        || !(0. ..=1.).contains(&rho)
        || !(0. ..=32.).contains(&flicker)
    {
        return Err("invalid measured response".into());
    }
    Ok((sigma, rho, flicker))
}
pub fn fit_response(frame: &Frame, center: P, target: &Value) -> Result<Value> {
    parameters(target)?;
    let expected = number(&target["edge_width_px"])?;
    if expected <= 0. || expected > 22. {
        return Err("invalid measured edge width".into());
    }
    let crop = region(frame, center)?;
    let source = appearance(&crop)?;
    let lut = curve(&source, target)?;
    let w = super::side(crop.len());
    let pixels = crop
        .iter()
        .map(|v| std::array::from_fn(|k| lut[v[k] as usize][k]))
        .collect();
    let mapped = Frame {
        width: w,
        height: w,
        pixels,
    };
    let measure = |f: &Frame| {
        edge(
            &f.pixels
                .iter()
                .map(|p| luma(V::from_array(p.map(f64::from))))
                .collect::<Vec<_>>(),
        )
        .map(|p| p.1)
    };
    let width = measure(&mapped)?;
    let blur = ((expected * expected - width * width).max(0.).sqrt() / 1.683).min(3.);
    let mut gain = 0.;
    if width > expected + 0.15 {
        let mut best = (width - expected).abs();
        for amount in [0.25, 0.5, 0.75, 1.] {
            let mut trial = mapped.clone();
            detail(&mut trial, amount);
            let score = (measure(&trial)? - expected).abs();
            if score < best {
                gain = amount;
                best = score;
            }
        }
    }
    Ok(json!({"source":source,"target":target,"blur_sigma_px":blur,"detail_gain":gain}))
}

pub fn apply_response(frame: &Frame, profile: &Value, seed: u32, tick: i32) -> Result<Frame> {
    if frame.width < 96
        || frame.height < 96
        || frame.width.checked_mul(frame.height) != Some(frame.pixels.len())
    {
        return Err("expected RGB sensor frame".into());
    }
    let target = &profile["target"];
    let (sigma, rho, flicker) = parameters(target)?;
    let blur = number(&profile["blur_sigma_px"])?;
    let gain = profile
        .get("detail_gain")
        .map(number)
        .transpose()?
        .unwrap_or_default();
    if !(0. ..=3.).contains(&blur) || !(0. ..=1.).contains(&gain) {
        return Err("invalid response profile".into());
    }
    let mut lut = curve(&profile["source"], target)?;
    if flicker >= 0.5 {
        let shift = flicker.round_ties_even()
            * if (seed ^ tick as u32) & 1 == 0 {
                1.
            } else {
                -1.
            };
        for row in &mut lut {
            *row = row.map(|v| (v as f64 + shift) as u8);
        }
    }
    let mut result = frame.clone();
    for p in &mut result.pixels {
        *p = std::array::from_fn(|k| lut[p[k] as usize][k]);
    }
    if blur > 0.15 {
        let mut data = result
            .pixels
            .as_flattened()
            .iter()
            .map(|&v| v as f32)
            .collect::<Vec<_>>();
        filter(&mut data, frame.width, frame.height, 3, blur, true);
        for (dst, v) in result.pixels.as_flattened_mut().iter_mut().zip(data) {
            *dst = v.round() as u8;
        }
    } else if gain > 0. {
        detail(&mut result, gain);
    }
    if sigma < 0.08 {
        return Ok(result);
    }
    let mut rng = Rng::from_words([seed, tick.unsigned_abs(), u32::from(tick < 0), 0]);
    let mut delta = (0..frame.pixels.len())
        .map(|_| rng.normal_f32())
        .collect::<Vec<_>>();
    if rho > 0.05 {
        let scale = (0.5 / (-rho.min(0.999).ln()).sqrt()).min(2.);
        filter(&mut delta, frame.width, frame.height, 1, scale, false);
        let n = delta.len() as f64;
        let mean = delta.iter().map(|&x| x as f64).sum::<f64>() / n;
        let std = (delta
            .iter()
            .map(|&x| (x as f64 - mean).powi(2))
            .sum::<f64>()
            / n)
            .sqrt()
            .max(1e-5) as f32;
        for v in &mut delta {
            *v /= std;
        }
    }
    for (pixel, n) in result.pixels.iter_mut().zip(delta) {
        *pixel = pixel.map(|v| (v as f32 + n * sigma as f32).round_ties_even() as u8);
    }
    Ok(result)
}

pub(crate) fn softened(mut frame: Frame, sigma: f64) -> Frame {
    let mut values = frame
        .pixels
        .as_flattened()
        .iter()
        .map(|&v| v as f32)
        .collect::<Vec<_>>();
    filter(&mut values, frame.width, frame.height, 3, sigma, true);
    for (dst, v) in frame.pixels.as_flattened_mut().iter_mut().zip(values) {
        *dst = v.round() as u8;
    }
    frame
}
