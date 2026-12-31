//! Historical optical controls. They remain isolated from current training.
//! Geometry, exposure and seed order follow the dated experiment. Drawing
//! and noise use the native rasterizer and yield different pixels from cv2.
use super::{
    proposal::blur, proposals, sample, uniform, Projection, Result, Rng, Sample, Sensor, P, VIEWS,
};
use std::f64::consts::TAU;

fn cubic(x: f64) -> f64 {
    let d = x.abs();
    if d <= 1. {
        1. + (1.25 * d - 2.25) * d * d
    } else if d < 2. {
        -0.75 * (((d - 5.) * d + 8.) * d - 4.)
    } else {
        0.
    }
}
fn weights(i: usize, count: usize, n: usize) -> [(usize, f64); 4] {
    let p = (i as f64 + 0.5) * n as f64 / count as f64 - 0.5;
    std::array::from_fn(|k| {
        let j = p.floor() - 1. + k as f64;
        (j.clamp(0., (n - 1) as f64) as usize, cubic(j - p))
    })
}

struct Raster {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}
impl Raster {
    fn background(rng: &mut Rng, width: usize, height: usize) -> Self {
        let mean = uniform(rng, 43., 190.);
        let grid: [f32; 45] = std::array::from_fn(|_| (mean + 17. * rng.normal()) as f32);
        let xweights = (0..width).map(|i| weights(i, width, 9)).collect::<Vec<_>>();
        let noise = (0..width * height)
            .map(|_| rng.normal_f32())
            .collect::<Vec<_>>();
        let grain = uniform(rng, 1., 17.) as f32;
        let mut image = Self {
            width,
            height,
            pixels: Vec::with_capacity(width * height),
        };
        for y in 0..height {
            let row = weights(y, height, 5);
            for (x, col) in xweights.iter().enumerate() {
                let mut level = 0.;
                for (v, a) in row {
                    for &(u, b) in col {
                        level += a * b * grid[v * 9 + u] as f64;
                    }
                }
                image
                    .pixels
                    .push((level as f32 + grain * noise[y * width + x]) as u8);
            }
        }
        if rng.uniform() < 0.55 {
            let value = uniform(rng, 172., 244.) as u8;
            let height = (height as f64 * uniform(rng, 0.15, 0.55)) as usize;
            image.pixels[..height * width].fill(value);
        }
        for _ in 0..9 {
            let mut xy = || P::new(rng.index(width) as f64, rng.index(height) as f64);
            let (start, end) = (xy(), xy());
            image.line(
                start,
                end,
                uniform(rng, 43., 230.) as u8,
                rng.index(3) + 1,
                false,
            );
        }
        image
    }
    fn draw(&mut self, start: P, end: P, value: u8, coverage: impl Fn(P) -> f64) {
        let lo = start.max(P::ZERO).floor().as_uvec2();
        let hi = end
            .min(P::new(self.width as f64, self.height as f64))
            .ceil()
            .as_uvec2();
        for y in lo.y as usize..hi.y as usize {
            for x in lo.x as usize..hi.x as usize {
                let amount = coverage(P::new(x as f64, y as f64)).clamp(0., 1.);
                let pixel = &mut self.pixels[y * self.width + x];
                *pixel =
                    (*pixel as f64 * (1. - amount) + value as f64 * amount).round_ties_even() as u8;
            }
        }
    }
    fn line(&mut self, start: P, end: P, value: u8, width: usize, smooth: bool) {
        let r = if width == 1 {
            0.5
        } else {
            width.div_ceil(2) as f64
        };
        let axis = end - start;
        self.draw(
            start.min(end) - r - 1.,
            start.max(end) + r + 1.,
            value,
            |p| {
                let t = ((p - start).dot(axis) / axis.length_squared().max(1.)).clamp(0., 1.);
                let d = p.distance(start + t * axis);
                if smooth {
                    r + 0.5 - d
                } else {
                    f64::from(u8::from(d <= r))
                }
            },
        );
    }

    /// Integrate the five shutter positions, including diffuse shading and
    /// the fractional coverage of boundary pixels.
    fn paint(&mut self, path: &[Projection], value: f64) {
        if path.iter().any(|p| p.radius > 45.) {
            return;
        }
        let lo = path
            .iter()
            .map(|p| p.pixel - p.radius)
            .fold(P::splat(f64::INFINITY), P::min)
            - 2.;
        let hi = path
            .iter()
            .map(|p| p.pixel + p.radius)
            .fold(P::splat(f64::NEG_INFINITY), P::max)
            + 3.;
        for y in lo.y as usize..(hi.y as usize).min(self.height) {
            for x in lo.x as usize..(hi.x as usize).min(self.width) {
                let pixel = &mut self.pixels[y * self.width + x];
                let base = *pixel as f64;
                let change = path
                    .iter()
                    .map(|p| {
                        let q = (P::new(x as f64, y as f64) - p.pixel) / p.radius;
                        let d = q.length_squared();
                        let mask = (0.5 + p.radius * (1. - d.sqrt())).clamp(0., 1.);
                        let shade =
                            (0.74 + 0.3 * (1. - d).max(0.).sqrt() - 0.11 * q.y - 0.06 * q.x)
                                .clamp(0.5, 1.);
                        mask * (value * shade - base)
                    })
                    .sum::<f64>();
                *pixel = (base + change / path.len() as f64).round_ties_even() as u8;
            }
        }
    }
    fn clutter(&mut self, rng: &mut Rng, center: P, scale: f64) {
        let start = center.map(f64::round_ties_even);
        let angle = uniform(rng, 0., TAU);
        let direction = P::new(angle.cos(), angle.sin());
        let color = (uniform(rng, 27., 252.) * scale) as u8;
        let end = (start + uniform(rng, 11., 90.) * direction).map(f64::round_ties_even);
        self.line(start, end, color, rng.index(5) + 1, true);
        let width = (rng.index(13) + 3) as f64;
        let height = (rng.index(5) + 1) as f64;
        let extent = width.max(height) + 1.;
        self.draw(start - extent, start + extent, color, |p| {
            let offset = p - start;
            let r = (offset.dot(direction) / width).hypot(offset.dot(direction.perp()) / height);
            0.5 + (1. - r) * width.min(height)
        });
    }
}

fn view_index(view: &str) -> Result<u32> {
    VIEWS
        .iter()
        .position(|name| *name == view)
        .map(|i| i as u32)
        .ok_or_else(|| "unknown camera".into())
}

/// Paired, off-centre local patches for the retired optical diagnostic.
pub struct LocalPair {
    pub base: Vec<u8>,
    pub frame: Vec<u8>,
    pub target: Option<Projection>,
}
pub fn local_pair(seed: u32, view: &str, index: usize, light: &str) -> Result<Option<LocalPair>> {
    let shot = sample(seed, view, false)?;
    let view = view_index(view)?;
    let mut rng = Rng::from_words([seed, view, index as u32, 0]);
    let mut path = shot
        .shutter
        .get(index)
        .ok_or("invalid shutter index")?
        .map(|p| shot.camera.project(p));
    let center = path[2].pixel;
    if !(0. ..960.).contains(&center.x) || !(0. ..540.).contains(&center.y) {
        return Ok(None);
    }
    let offset = P::new(uniform(&mut rng, 17., 63.), uniform(&mut rng, 17., 63.)) - center;
    for p in &mut path {
        p.pixel += offset;
    }
    let mut current = Raster::background(&mut rng, 80, 80);
    let base = current.pixels.clone();
    for _ in 0..2 {
        let pos = P::new(uniform(&mut rng, 1., 79.), uniform(&mut rng, 1., 79.));
        current.clutter(&mut rng, pos, 1.);
    }
    let target = (rng.uniform() > 0.23).then_some(path[2]);
    if target.is_some() {
        current.paint(&path, uniform(&mut rng, 170., 255.));
    }
    let sigma = uniform(&mut rng, 0.32, 1.18);
    let mut sensor = Sensor::new(seed, view as usize, light)?;
    sensor.rng = rng;
    Ok(Some(LocalPair {
        base: sensor.apply(&blur(&base, 80, sigma)),
        frame: sensor.apply(&blur(&current.pixels, 80, sigma)),
        target,
    }))
}

pub type Example = ([f64; 17], Option<[f64; 3]>);
#[derive(Default)]
pub struct Groups {
    pub day: Vec<Example>,
    pub mixed: Vec<Example>,
}

/// Describe the original paired exposures. No classifier is trained here.
pub fn optical_groups(seeds: impl IntoIterator<Item = u32>) -> Result<Groups> {
    let mut groups = Groups::default();
    for seed in seeds {
        for (view_index, view) in VIEWS.iter().enumerate() {
            for index in [3, 5, 7, 9, 12, 16, 21, 26] {
                let light = ["day", "dim", "dark"][(seed as usize + index + view_index) % 3];
                for exposure in std::collections::BTreeSet::from(["day", light]) {
                    let Some(pair) = local_pair(seed, view, index, exposure)? else {
                        continue;
                    };
                    for p in proposals(&pair.base, &pair.frame, 80)? {
                        let label = pair.target.and_then(|target| {
                            let offset = target.pixel - p.pixel;
                            let diameter = target.radius * 2.;
                            (offset.length() <= 3f64.min(0.29 * diameter)).then_some([
                                offset.x,
                                offset.y,
                                diameter / p.diameter,
                            ])
                        });
                        let example = (p.features, label);
                        if exposure == "day" {
                            groups.day.push(example);
                        }
                        if exposure == light {
                            groups.mixed.push(example);
                        }
                    }
                }
            }
        }
    }
    Ok(groups)
}

pub struct Burst {
    pub sample: Sample,
    pub control: bool,
    raster: Raster,
    rng: Rng,
    noise: Rng,
    gain: f64,
    sigma: f64,
    blur: f64,
    offset: P,
    drift: P,
    intensity: f64,
    index: usize,
}
pub fn burst(seed: u32, view: &str, light: &str, control: bool) -> Result<Burst> {
    let sample = sample(seed, view, control)?;
    let view = view_index(view)?;
    let mut rng = Rng::from_words([seed, view, 99, 0]);
    let mut raster = Raster::background(&mut rng, 960, 540);
    let room = if light == "lit" { "dim" } else { light };
    let response = Sensor::new(seed, view as usize, room)?;
    for p in &mut raster.pixels {
        *p = response.table[*p as usize].0 as u8;
    }
    let code = 180 + rng.index(76);
    let intensity = if light == "lit" {
        code as f64
    } else {
        response.table[code].0 as f64
    };
    let drift = P::new(uniform(&mut rng, 8., 42.), uniform(&mut rng, -31., 32.));
    let offset = P::new(uniform(&mut rng, -30., 30.), uniform(&mut rng, -30., 30.));
    let blur = uniform(&mut rng, 0.38, 0.96);
    let gain = match room {
        "day" => 1.,
        "dim" => 0.25f64.powf(0.45),
        _ => 0.0625f64.powf(0.45),
    };
    Ok(Burst {
        sample,
        control,
        raster,
        rng,
        noise: Rng::from_words([seed, view, 17, 0]),
        gain,
        sigma: if light == "day" { 2.1 } else { 3.1 },
        blur,
        offset,
        drift,
        intensity,
        index: 0,
    })
}
impl Iterator for Burst {
    type Item = Vec<u8>;
    fn next(&mut self) -> Option<Self::Item> {
        let path = self
            .sample
            .shutter
            .get(self.index)?
            .map(|p| self.sample.camera.project(p));
        let address = self.sample.camera.project(self.sample.shutter[0][2]).pixel;
        let center = address + self.offset + self.drift * (self.index as f64 - 2.);
        let mut image = Raster {
            width: 960,
            height: 540,
            pixels: self.raster.pixels.clone(),
        };
        image.paint(&path, self.intensity);
        image.clutter(&mut self.rng, center, self.gain);
        let mut output = blur(&image.pixels, 960, self.blur);
        let mut noise = Rng::new((1 + self.noise.index(2_147_483_646)) as u64);
        for p in &mut output {
            let n = (noise.normal() * self.sigma).round_ties_even();
            *p = (*p as f64 + n) as u8;
        }
        self.index += 1;
        Some(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changed_light_is_local_to_the_ball_and_controls_keep_their_address() -> Result<()> {
        let mut dim = burst(112, "behind", "dim", false)?;
        let mut lit = burst(112, "behind", "lit", false)?;
        assert_eq!(dim.sample.shutter, lit.sample.shutter);
        for _ in 0..3 {
            let a = dim.next().unwrap();
            let b = lit.next().unwrap();
            let n = a.iter().zip(&b).filter(|(a, b)| a != b).count();
            assert!((11..600).contains(&n), "{n}");
        }
        let control = burst(112, "behind", "dim", true)?;
        assert_eq!(control.sample.shutter, [[super::super::REST; 5]; 27]);
        Ok(())
    }
    #[test]
    fn local_plates_share_ground_truth_position_and_noise_seed() -> Result<()> {
        let a = local_pair(112, "behind", 3, "day")?.unwrap();
        let b = local_pair(112, "behind", 3, "day")?.unwrap();
        let dim = local_pair(112, "behind", 3, "dim")?.unwrap();
        assert_eq!(a.base.len(), 80 * 80);
        assert_eq!(a.frame, b.frame);
        assert_ne!(a.frame, dim.frame);
        assert_eq!(a.target.map(|t| t.pixel), dim.target.map(|t| t.pixel));
        assert!(local_pair(112, "behind", 30, "day").is_err());
        let groups = optical_groups([112])?;
        for rows in [groups.day, groups.mixed] {
            assert!(rows.iter().any(|(_, label)| label.is_some()));
            assert!(rows.iter().any(|(_, label)| label.is_none()));
        }
        Ok(())
    }
}

pub mod fast;
