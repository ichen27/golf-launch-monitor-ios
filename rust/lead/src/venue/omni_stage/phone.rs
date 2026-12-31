//! Blind RGB acquisition for historical synthetic camera experiments.
//! Inputs are top-down RGB8. Exposure is integrated in linear light, then
//! sensor noise, white balance and display response are applied once.
use super::reference::median;
use crate::{
    impact::contact::random::Rng,
    local::{self, Bin},
};
use dimple_ios_tools::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
mod codec;
pub use codec::{h264_roundtrip, process_folder};
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub width: usize,
    pub height: usize,
    pub focal_px: f64,
    pub exposure_s: f64,
    pub readout_s: f64,
    pub samples: usize,
    pub scan_axis: String,
    pub fps: f64,
    pub iso: Option<f64>,
    pub k1: f64,
    pub blur_sigma_px: f64,
    pub gamma: f64,
    pub rgb_gain: [f64; 3],
    pub shot_sigma: f64,
    pub read_sigma: f64,
    pub observation_count: usize,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            focal_px: 0.,
            exposure_s: 0.001,
            readout_s: 0.0025,
            samples: 8,
            scan_axis: "y".into(),
            fps: 240.,
            iso: None,
            k1: -0.015,
            blur_sigma_px: 0.6,
            gamma: 2.2,
            rgb_gain: [1.02, 1., 0.98],
            shot_sigma: 0.008,
            read_sigma: 0.001,
            observation_count: 0,
        }
    }
}
impl Profile {
    pub fn from_observations(rows: &[Value], width: usize, height: usize) -> Result<Self> {
        if rows.is_empty() || width == 0 || height == 0 || width as u128 * 9 != height as u128 * 16
        {
            return Err("expected development metadata for one 16:9 mode".into());
        }
        let mut values: [Vec<f64>; 4] = std::array::from_fn(|_| Vec::new());
        for r in rows {
            let cap = &r["capture"];
            if !matches!(r["split"].as_str(), Some("dev" | "private development"))
                || cap["width"] != 1920
                || cap["height"] != 1080
                || cap["demo"] == true
            {
                return Err("expected recorded 1920x1080 development capture".into());
            }
            for (list, key) in values.iter_mut().zip([
                &cap["exposure"],
                &cap["iso"],
                &r["calibration"]["focal"],
                &cap["fps"],
            ]) {
                list.push(
                    key.as_f64()
                        .filter(|&x| x > 0.)
                        .ok_or("invalid capture observation")?,
                )
            }
        }
        let [exposure, iso, focal, rate] = values;
        let fps = rate[0];
        if rate.iter().any(|&x| x != fps) || exposure.iter().any(|&x| x > 1. / fps) {
            return Err("expected one frame rate and valid exposure".into());
        }
        Ok(Self {
            width,
            height,
            focal_px: median(focal.into_iter()) * width as f64 / 960.,
            fps,
            exposure_s: median(exposure.into_iter()),
            iso: Some(median(iso.into_iter())),
            observation_count: rows.len(),
            ..Self::default()
        })
    }
    pub fn sources(&self) -> Value {
        let mut m = serde_json::to_value(self).expect("serializable camera");
        for (key, v) in m.as_object_mut().unwrap() {
            *v = json!(match key.as_str() {
                "width" | "height" => "output raster",
                "samples" => "quadrature",
                "observation_count" => "development record count",
                "fps" | "exposure_s" | "iso" if self.observation_count > 0 =>
                    "development capture metadata median",
                "focal_px" if self.observation_count > 0 =>
                    "development setup focal median scaled from 960px width",
                _ => "illustrative or caller supplied",
            })
        }
        m
    }
}
pub struct Camera {
    pub profile: Profile,
    pub bins: Vec<Bin>,
    rng: Rng,
    center: [f64; 2],
    lut: [f32; 256],
    inverse: Vec<[f32; 2]>,
    kernel: Vec<f32>,
}
impl Camera {
    pub fn new(p: Profile, seed: u64) -> Result<Self> {
        if p.width == 0
            || p.height == 0
            || p.width
                .checked_mul(p.height)
                .and_then(|n| n.checked_mul(3))
                .is_none()
            || p.rgb_gain
                .into_iter()
                .chain([p.focal_px, p.gamma, p.fps, p.iso.unwrap_or(1.)])
                .any(|v| !v.is_finite() || v <= 0.)
            || [p.shot_sigma, p.read_sigma, p.blur_sigma_px]
                .iter()
                .any(|&v| !v.is_finite() || v < 0.)
            || !p.k1.is_finite()
            || !matches!(p.scan_axis.as_str(), "x" | "y")
            || p.exposure_s > 1. / p.fps
        {
            return Err("invalid phone camera parameters".into());
        }
        let bins = local::schedule(
            if p.scan_axis == "x" {
                p.width
            } else {
                p.height
            },
            p.exposure_s,
            p.readout_s,
            p.samples,
        )?;
        let center = [(p.width - 1) as f64 * 0.5, (p.height - 1) as f64 * 0.5];
        let lut = std::array::from_fn(|i| (i as f32 / 255.).powf(p.gamma as f32));
        let mut inverse = Vec::new();
        if p.k1 != 0. {
            inverse.try_reserve_exact(p.width * p.height)?;
            let [cx, cy] = center.map(|v| v as f32);
            let k = (p.k1 / p.focal_px.powi(2)) as f32;
            for i in 0..p.width * p.height {
                let (x, y) = ((i % p.width) as f32 - cx, (i / p.width) as f32 - cy);
                let a = k * (x * x + y * y);
                if a <= -4. / 27. {
                    return Err("distortion folds inside output".into());
                }
                let mut s = 1.;
                for _ in 0..10 {
                    let q = a * s * s;
                    s -= (s * (1. + q) - 1.) / (1. + 3. * q)
                }
                if !s.is_finite() || (s * (1. + a * s * s) - 1.).abs() > 1.1e-5 {
                    return Err("distortion inversion failed".into());
                }
                inverse.push([x * s + cx, y * s + cy]);
            }
        }
        let mut kernel = Vec::new();
        if p.blur_sigma_px > 0. {
            let radius = ((p.blur_sigma_px * 8. + 1.).round_ties_even() as usize) / 2;
            kernel.try_reserve_exact(2 * radius + 1)?;
            let g =
                |i: usize| (-0.5 * ((i as f64 - radius as f64) / p.blur_sigma_px).powi(2)).exp();
            let sum = (0..=2 * radius).map(g).sum::<f64>();
            kernel.extend((0..=2 * radius).map(|i| (g(i) / sum) as f32));
        }
        Ok(Self {
            profile: p,
            bins,
            rng: Rng::new(seed),
            center,
            lut,
            inverse,
            kernel,
        })
    }
    pub fn map_points(&self, xy: [f64; 2]) -> Result<[f64; 2]> {
        if !xy.iter().all(|v| v.is_finite()) {
            return Err("expected finite pixel pair".into());
        }
        let d = [xy[0] - self.center[0], xy[1] - self.center[1]];
        let r2 = d
            .iter()
            .map(|v| (v / self.profile.focal_px).powi(2))
            .sum::<f64>();
        Ok(std::array::from_fn(|j| {
            self.center[j] + d[j] * (1. + self.profile.k1 * r2)
        }))
    }
    fn pixels(&self, rgb: &[u8]) -> Result<Vec<[f32; 3]>> {
        let p = &self.profile;
        if rgb.len() != 3 * p.width * p.height {
            return Err("expected one complete RGB8 image per offset".into());
        }
        let input = rgb.as_chunks::<3>().0;
        let sample = |i: usize| input[i].map(|x| self.lut[x as usize]);
        let mut out = if self.inverse.is_empty() {
            (0..input.len()).map(sample).collect::<Vec<_>>()
        } else {
            // OpenCV's linear remap uses 5 table bits and replicated borders.
            self.inverse
                .iter()
                .map(|&[x, y]| {
                    let coord = |v: f32, n: usize| {
                        let q =
                            (v * 32.).round_ties_even().clamp(0., ((n - 1) * 32) as f32) as usize;
                        (q / 32, (q / 32 + 1).min(n - 1), (q % 32) as f32 / 32.)
                    };
                    let (x0, x1, du) = coord(x, p.width);
                    let (y0, y1, dv) = coord(y, p.height);
                    let [a, b, c, d] = [
                        y0 * p.width + x0,
                        y0 * p.width + x1,
                        y1 * p.width + x0,
                        y1 * p.width + x1,
                    ]
                    .map(sample);
                    std::array::from_fn(|k| {
                        a[k] * (1. - du) * (1. - dv)
                            + b[k] * du * (1. - dv)
                            + c[k] * (1. - du) * dv
                            + d[k] * du * dv
                    })
                })
                .collect()
        };
        if self.kernel.len() > 1 {
            let mut temp = vec![[0.; 3]; out.len()];
            for (stride, length) in [(1, p.width), (p.width, p.height)] {
                for (i, v) in temp.iter_mut().enumerate() {
                    *v = [0.; 3];
                    let d = i / stride % length;
                    let start = i - d * stride;
                    for (k, &w) in self.kernel.iter().enumerate() {
                        let position = (d + k) as isize - (self.kernel.len() / 2) as isize;
                        let period = (2 * (length - 1)).max(1);
                        let j = position.rem_euclid(period as isize) as usize;
                        let j = j.min(period - j);
                        for (dst, value) in v.iter_mut().zip(out[start + j * stride]) {
                            *dst += w * value
                        }
                    }
                }
                std::mem::swap(&mut temp, &mut out)
            }
        }
        Ok(out)
    }
    pub fn frame(&mut self, images: &[&[u8]]) -> Result<Vec<u8>> {
        if images.len() != self.bins.len() {
            return Err("wrong number of sharp frames".into());
        }
        self.integrate(|i| Ok(images[i].to_vec()))
    }
    fn integrate(&mut self, mut read: impl FnMut(usize) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
        let p = &self.profile;
        let mut values = vec![[0_f32; 3]; p.width * p.height];
        for (k, bin) in self.bins.iter().enumerate() {
            let sample = self.pixels(&read(k)?)?;
            for (i, (dst, rgb)) in values.iter_mut().zip(sample).enumerate() {
                let w = bin.weights[if p.scan_axis == "x" {
                    i % p.width
                } else {
                    i / p.width
                }];
                for (n, x) in dst.iter_mut().zip(rgb) {
                    *n += w * x
                }
            }
        }
        let mut codes = Vec::with_capacity(3 * values.len());
        let shot = p.shot_sigma.powi(2) as f32;
        let read = p.read_sigma.powi(2) as f32;
        for pixel in values {
            for (mut light, gain) in pixel.into_iter().zip(p.rgb_gain) {
                if shot != 0. || read != 0. {
                    light += (light * shot + read).sqrt() * self.rng.normal_f32()
                }
                let v = (light * gain as f32)
                    .clamp(0., 1.)
                    .powf((1. / p.gamma) as f32);
                codes.push((v * 255.).round_ties_even() as u8);
            }
        }
        Ok(codes)
    }
}
#[cfg(test)]
mod tests;
