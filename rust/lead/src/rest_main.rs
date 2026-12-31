//! Independent resting scale check on native 1× Lead luma. Uses the setup
//! address to bound the search, never the in-flight track or reference labels.
//! The result is diagnostic only. It assumes a 42.67 mm ball and pinhole optics.
#[doc(hidden)]
pub mod outline;

use crate::{
    calibration::median,
    camera_main::{HEIGHT, PROFILE, WIDTH},
    field::Window,
};
use glam::DVec2;
use outline::Outline;
use serde_json::{json, Value};

const FRAME: usize = WIDTH * HEIGHT;
const TILE: usize = 160;
const COUNT: usize = 6;
const RADIUS: f64 = 0.021335;

/// Only accept six separately fitted, stationary, well-supported silhouettes.
/// Scale is the tangent minor diameter in pixels at focal sqrt(fx*fy).
pub fn inspect(w: &Window) -> Value {
    estimate(w).unwrap_or_else(|reason| {
        json!({
            "accepted":false, "reason":reason, "frame_count":0, "center_px":null, "quality":null,
            "measured_diameter_px":null,"expected_diameter_px":null,"depth_ratio":null,
            "measured_depth_m":null,"setup_depth_m":null,
        })
    })
}

fn estimate(w: &Window) -> Result<Value, &'static str> {
    let cam = &w.camera;
    if cam["profile"] != PROFILE
        || cam["lens"] != "main"
        || cam["view"] != "lead"
        || cam["width"] != WIDTH
        || cam["height"] != HEIGHT
        || cam["clock_hz"] != 240
        || w.times.len().checked_mul(FRAME) != Some(w.frames.len())
    {
        return Err("expected native Main 1080p240 Lead luma");
    }
    if !w.times.iter().all(|t| t.is_finite()) || w.times.windows(2).any(|t| t[1] <= t[0]) {
        return Err("invalid frame times");
    }
    let samples: Vec<_> = w
        .times
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, t)| (-0.052..=-0.019).contains(t))
        .take(COUNT)
        .collect();
    if samples.len() != COUNT
        || samples
            .windows(2)
            .any(|pair| !(0.003..=0.006).contains(&(pair[1].1 - pair[0].1)))
    {
        return Err("need six distinct pre-impact frames at 240 Hz");
    }

    let fx = cam["focal"].as_f64().ok_or("missing focal length")?;
    let fy = match cam.get("fy") {
        Some(v) => v.as_f64().ok_or("invalid vertical focal length")?,
        None => fx,
    };
    let pp = DVec2::new(
        cam["cx"].as_f64().ok_or("missing cx")?,
        cam["cy"].as_f64().ok_or("missing cy")?,
    );
    let [x, y, d] = w.address;
    let center = DVec2::new(x, y);
    let corner = center.floor() - DVec2::splat((TILE / 2) as f64);
    if !(1000.0..=2100.).contains(&fx)
        || !(0.975..=1.025).contains(&(fy / fx))
        || !(850.0..=1070.).contains(&pp.x)
        || !(480.0..=600.).contains(&pp.y)
        || !center.is_finite()
        || !(18.0..=80.).contains(&d)
        || corner.min_element() < 0.
        || corner.x > (WIDTH - TILE) as f64
        || corner.y > (HEIGHT - TILE) as f64
    {
        return Err("invalid intrinsics or unsafe address crop");
    }

    // Both field loaders record the setup approximation d=2fR/Z. The actual
    // tangent ellipse has minor diameter 2fR/sqrt(Z²-R²). Normalize anisotropy
    // only in ray geometry, leaving sensor samples and crop untouched.
    let f = (fx * fy).sqrt();
    let scale = DVec2::new(fx, fy) / f;
    let depth = 2. * f * RADIUS / d;
    let k = 1. - (RADIUS / depth).powi(2);
    let expected = d / k.sqrt();
    let radial = (center - pp) / scale;
    let axis = radial.try_normalize().unwrap_or(DVec2::X);
    let ratio = (1. + radial.length_squared() / (f * f * k)).sqrt();
    let radius = expected * 0.5;
    let seed = pp + (center - pp) / k - corner;
    let search = Outline::native(TILE, scale, radius);
    let mut tile = Vec::with_capacity(TILE * TILE);
    let mut centers = Vec::with_capacity(COUNT);
    let mut diameters = Vec::with_capacity(COUNT);
    let mut quality = 1_f64;
    let mut worst_rms = 0_f64;
    for &(i, _) in &samples {
        let offset = i * FRAME + (corner.y as usize) * WIDTH + corner.x as usize;
        tile.clear();
        for y in 0..TILE {
            let start = offset + y * WIDTH;
            tile.extend(w.frames[start..start + TILE].iter().copied().map(f64::from));
        }
        let (free, sphere) = search
            .measure(&tile, seed, radius, axis, ratio, 1.4)
            .ok_or("insufficient ball outline")?;
        // Reject occlusion and non-ball contours. Agreement between unconstrained
        // and pinhole fits ensures the prior cannot by itself supply the size.
        if sphere.quality < 0.75
            || sphere.rms > 0.9
            || free.quality < 0.75
            || (free.minor - sphere.minor).abs() > sphere.minor * 0.06
            || (free.major - sphere.major).abs() > sphere.major * 0.06
            || free.center.distance(sphere.center) > 1.
        {
            return Err("occluded or non-spherical ball outline");
        }
        let silhouette = center + (sphere.center - seed) * scale + (center - pp) * (1. / k - 1.);
        let magnification = 1. + (sphere.minor / (2. * f)).powi(2);
        centers.push(pp + (silhouette - pp) / magnification);
        diameters.push(sphere.minor);
        quality = quality.min(sphere.quality);
        worst_rms = worst_rms.max(sphere.rms);
    }
    let measured = median(diameters.clone());
    let position = DVec2::new(
        median(centers.iter().map(|p| p.x).collect()),
        median(centers.iter().map(|p| p.y).collect()),
    );
    let spread = diameters
        .iter()
        .map(|d| (d - measured).abs())
        .fold(0., f64::max);
    let drift = centers
        .iter()
        .map(|p| p.distance(position))
        .fold(0., f64::max);
    if spread > (measured * 0.03).max(0.8) || drift > 1. {
        return Err("unstable pre-impact center or diameter");
    }
    let measured_depth = RADIUS * (2. * f / measured).hypot(1.);
    Ok(json!({
        "accepted":true, "reason":null, "frame_count":COUNT,
        "frame_times_s":samples.iter().map(|(_,t)| t).collect::<Vec<_>>(),
        "frame_diameters_px":diameters, "center_px":position.to_array(),
        "quality":quality, "worst_inlier_rms_px":worst_rms, "max_center_deviation_px":drift,
        "max_diameter_deviation_px":spread, "measured_diameter_px":measured,
        "expected_diameter_px":expected, "measured_depth_m":measured_depth,
        "setup_depth_m":depth, "depth_ratio":measured_depth/depth,
    }))
}

#[cfg(test)]
mod tests;
