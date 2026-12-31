//! Local OpenGL inspection of the pinned Lead USD layers. This is an
//! uncalibrated visibility and capture check, separate from the RTX backend.
use crate::{
    camera::{number, xyz, SIGN},
    impact::contact::random::Rng,
    pilot::Scene,
};
use glam::{DMat4, DVec3, DVec4};
use serde_json::Value;
use std::path::Path;
pub mod geometry;
#[cfg(target_os = "macos")]
mod gl;
#[cfg(target_os = "macos")]
pub(crate) use gl::optics::Raster;

type Result<T> = std::result::Result<T, String>;

/// Weight a single sharp render by the overlap between its time bin and
/// each top-down sensor row's shutter interval.
pub struct Bin {
    pub offset: f64,
    pub weights: Vec<f32>,
}

pub fn schedule(height: usize, exposure: f64, readout: f64, samples: usize) -> Result<Vec<Bin>> {
    let span = exposure + readout.abs();
    if height == 0
        || samples == 0
        || !span.is_finite()
        || exposure <= 0.
        || span / samples as f64 > exposure * (1. + 1e-12)
    {
        return Err(
            "expected positive height and exposure, with each time bin no longer than the shutter"
                .into(),
        );
    }
    let edge = |i: usize| {
        if i == samples {
            span / 2.
        } else {
            (span / samples as f64) * i as f64 - span / 2.
        }
    };
    let mut bins = Vec::new();
    bins.try_reserve_exact(samples).map_err(|e| e.to_string())?;
    for j in 0..samples {
        let (start, end) = (edge(j), edge(j + 1));
        let mut weights = Vec::new();
        weights
            .try_reserve_exact(height)
            .map_err(|e| e.to_string())?;
        for y in 0..height {
            let center = readout * ((y as f64 + 0.5) / height as f64 - 0.5);
            let dt = (center + exposure / 2.).min(end) - (center - exposure / 2.).max(start);
            weights.push((dt.max(0.) / exposure) as f32);
        }
        bins.push(Bin {
            offset: (start + end) / 2.,
            weights,
        });
    }
    Ok(bins)
}

pub fn accumulate(total: &mut [[f32; 3]], rgb: &[[u8; 3]], weights: &[f32]) -> Result<()> {
    if weights.is_empty()
        || total.is_empty()
        || total.len() != rgb.len()
        || !total.len().is_multiple_of(weights.len())
        || weights.iter().any(|x| !x.is_finite() || *x < 0.)
    {
        return Err("expected aligned top-down pixels and nonnegative row weights".into());
    }
    let width = total.len() / weights.len();
    for ((row, src), &weight) in total
        .chunks_exact_mut(width)
        .zip(rgb.chunks_exact(width))
        .zip(weights)
    {
        if weight == 0. {
            continue;
        }
        for (dst, px) in row.iter_mut().zip(src) {
            for c in 0..3 {
                let x = px[c] as f32;
                dst[c] += x * x * weight;
            }
        }
    }
    Ok(())
}

pub fn integrated(pixel: [f32; 3]) -> [u8; 3] {
    pixel.map(|v| v.sqrt().round_ties_even() as u8)
}

/// Integrate a complete stack of sharp RGB frames. Streaming renderers can
/// feed the same accumulator directly as each sample is read back.
pub fn integrate<'a>(
    frames: impl IntoIterator<Item = &'a [[u8; 3]]>,
    bins: &[Bin],
) -> Result<Vec<[u8; 3]>> {
    let height = bins.first().ok_or("empty exposure")?.weights.len();
    if height == 0
        || bins.iter().any(|bin| bin.weights.len() != height)
        || (0..height)
            .any(|y| (bins.iter().map(|bin| bin.weights[y]).sum::<f32>() - 1.).abs() > 1e-6)
    {
        return Err("expected exposure weights summing to one per row".into());
    }
    let mut source = frames.into_iter();
    let mut total = Vec::new();
    for bin in bins {
        let image = source.next().ok_or("missing sharp frame")?;
        if total.is_empty() {
            total.resize(image.len(), [0.; 3]);
        }
        accumulate(&mut total, image, &bin.weights)?;
    }
    if source.next().is_some() {
        return Err("extra sharp frame".into());
    }
    Ok(total.into_iter().map(integrated).collect())
}

pub fn sensor_luma_with_noise(
    total: &[[f32; 3]],
    seed: u32,
    tick: u32,
    read_noise: f64,
) -> Vec<u8> {
    // The reference's view order is behind, trail, lead. Frame index here
    // starts at zero regardless of its signed capture tick relative to impact.
    sensor_codes(
        total,
        [seed, 2, tick + 2, 722],
        read_noise,
        0.018 * read_noise,
    )
}

/// Apply a seeded sensor response after accumulating all exposure bins.
pub(crate) fn sensor_codes(
    total: &[[f32; 3]],
    state: [u32; 4],
    read_noise: f64,
    shot_noise: f64,
) -> Vec<u8> {
    let mut rng = Rng::from_words(state);
    let read_variance = read_noise.powi(2) as f32;
    let shot = shot_noise as f32;
    total
        .iter()
        .map(|&pixel| {
            let [r, g, b] = integrated(pixel).map(f32::from);
            let mut y = r * 0.299 + g * 0.587 + b * 0.114;
            if read_noise != 0. {
                let sigma = (read_variance + y * shot).sqrt();
                y += sigma * rng.normal_f32();
            }
            y.round_ties_even().clamp(0., 255.) as u8
        })
        .collect()
}

pub fn sensor_luma(total: &[[f32; 3]], seed: u32, tick: u32) -> Vec<u8> {
    sensor_luma_with_noise(total, seed, tick, 1.)
}

/// Column-vector OpenGL lens. The sensor and USD spaces differ in Y.
pub fn lens(camera: &Value, origin: [f64; 3]) -> Result<DMat4> {
    let eye = DVec3::from_array(origin) + SIGN * xyz(&camera["eye"])?;
    let row = |i: usize| -> Result<DVec4> {
        let v = xyz(&camera["matrix"][i])? * SIGN;
        Ok(v.extend(-v.dot(eye)))
    };
    let (near, far) = (0.02, 650.);
    let focal = number(&camera["focal"])?;
    let depth = row(2)?;
    let z = depth * ((far + near) / (far - near)) - DVec4::W * (2. * near * far / (far - near));
    Ok(DMat4::from_cols(row(0)? * (focal / 480.), row(1)? * (focal / 270.), z, depth).transpose())
}

#[cfg(target_os = "macos")]
use crate::archive::{COUNT, HEIGHT, WIDTH};

#[cfg(target_os = "macos")]
pub fn render(scene: &Scene, stage: &Path) -> Result<(Vec<u8>, Vec<Value>)> {
    use geometry::{flatten, World};
    let spec = &scene.spec;
    let integer = |key: &str| spec[key].as_u64().ok_or_else(|| format!("invalid {key}"));
    let seed = u32::try_from(integer("seed")?).map_err(|e| e.to_string())?;
    let level = number(&spec["level"])? as f32;
    let samples = integer("samples")? as usize;
    if scene.frames.len() != COUNT
        || scene.clock.len() != COUNT
        || level <= 0.
        || !level.is_finite()
        || samples > 128
    {
        return Err("expected a complete Lead review capture and bounded exposure".into());
    }
    let bins = schedule(
        HEIGHT,
        number(&spec["exposure_s"])?,
        number(&spec["readout_s"])?,
        samples,
    )?;
    let world = World::parse(&flatten(stage)?)?;
    if !world.mount.abs_diff_eq(scene.mount, 1e-7) {
        return Err("USD golfer mount and scene differ".into());
    }
    let mut pass = gl::Pass::new(&world, lens(&scene.cam, scene.origin)?, level)?;
    let mut luma = Vec::with_capacity(WIDTH * HEIGHT * COUNT);
    let mut visible = Vec::with_capacity(COUNT);
    let mut rgba = vec![[0u8; 4]; WIDTH * HEIGHT];
    let mut rgb = vec![[0u8; 3]; WIDTH * HEIGHT];
    let mut total = vec![[0f32; 3]; WIDTH * HEIGHT];
    for (k, (&center, frame)) in scene.clock.iter().zip(&scene.frames).enumerate() {
        let mut flags = [false; 2];
        total.fill([0.; 3]);
        for bin in &bins {
            let t = center + bin.offset;
            let ball = DVec3::from_array(scene.origin) + SIGN * DVec3::from_array(scene.ball(t)?);
            pass.sharp(
                324. + 240. * t,
                scene.transform(t)?,
                DMat4::from_translation(ball),
                &mut rgba,
            )?;
            for (i, name) in ["ball", "club"].iter().enumerate() {
                if frame[format!("{name}_in_frame")] != true {
                    continue;
                }
                let px = &frame[format!("{name}_px")];
                let x = (number(&px[0])? + 0.5).floor() as usize;
                let y = (number(&px[1])? + 0.5).floor() as usize;
                if x >= WIDTH || y >= HEIGHT {
                    return Err("invalid in-frame landmark".into());
                }
                if bin.weights[y] <= 0. {
                    continue;
                }
                // Only the depth-tested instance ID is consulted here. The
                // alpha channel never enters the raster or sensor simulation.
                flags[i] |= (y.saturating_sub(1)..=(y + 1).min(HEIGHT - 1)).any(|v| {
                    (x.saturating_sub(1)..=(x + 1).min(WIDTH - 1))
                        .any(|u| rgba[(HEIGHT - 1 - v) * WIDTH + u][3] == (i + 1) as u8)
                });
            }
            for ((out, src), &weight) in rgb
                .as_chunks_mut::<WIDTH>()
                .0
                .iter_mut()
                .zip(rgba.as_chunks::<WIDTH>().0.iter().rev())
                .zip(&bin.weights)
            {
                if weight > 0. {
                    for (dst, &[r, g, b, _]) in out.iter_mut().zip(src) {
                        *dst = [r, g, b];
                    }
                }
            }
            accumulate(&mut total, &rgb, &bin.weights)?;
        }
        visible.push(flags);
        luma.extend(sensor_luma(&total, seed, k as u32));
    }
    Ok((luma, scene.labels(Some(&visible))?))
}

#[cfg(not(target_os = "macos"))]
pub fn render(_scene: &Scene, _stage: &Path) -> Result<(Vec<u8>, Vec<Value>)> {
    Err(
        "the local USD review requires macOS with native usdcat and an accelerated OpenGL context"
            .into(),
    )
}

#[cfg(test)]
mod tests;
