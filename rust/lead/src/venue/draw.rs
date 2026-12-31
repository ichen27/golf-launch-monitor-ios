//! Review overlays only. Compute coverage in continuous pixel coordinates.
use super::{
    depth::Face,
    media::{blend, Frame, Rgb},
    Camera, Projection, Result, Stage, IMPACT, P, V,
};
use crate::{
    flight::{HOME_WALL_CENTER, HOME_WALL_SIZE},
    impact::contact::random::Rng,
};

fn apply(f: &mut Frame, a: P, b: P, mut draw: impl FnMut(&mut Rgb, P)) {
    let start = a.floor().max(P::ZERO);
    let end = b.ceil().min(P::new(f.width as f64, f.height as f64));
    for y in start.y as usize..end.y as usize {
        for x in start.x as usize..end.x as usize {
            draw(&mut f.pixels[y * f.width + x], P::new(x as f64, y as f64));
        }
    }
}

pub fn sphere(f: &mut Frame, center: P, radius: f64, venue: &str) {
    if !(radius > 0. && radius.is_finite() && center.is_finite()) {
        return;
    }
    let color = match venue {
        "Home" => [244., 109., 23.],
        "Bay" => [248., 237., 45.],
        _ => [244.; 3],
    };
    apply(
        f,
        center - radius - 2.,
        center + radius + 3.,
        |pixel, xy| {
            let p = (xy - center) / radius;
            let z = (1. - p.length_squared()).clamp(0., 1.).sqrt();
            let light = (0.72 * z - 0.6 * p.y - 0.35 * p.x).clamp(0., 1.);
            let alpha = (0.5 + radius * (1. - p.length())).clamp(0., 1.);
            for (c, k) in pixel.iter_mut().zip(color) {
                let rgb = (k * (0.48 + 0.55 * light) + 48. * light.powi(18)).clamp(0., 255.);
                *c = (*c as f64 * (1. - alpha) + rgb * alpha) as u8;
            }
        },
    );
}

pub fn shadow(f: &mut Frame, center: P, radius: f64, clearance: f64) {
    if clearance > 0.34 || radius < 1. || !center.is_finite() {
        return;
    }
    let p = center.round();
    if p.min_element() < 0. || p.x >= f.width as f64 || p.y >= f.height as f64 {
        return;
    }
    let r = (radius * 1.5).round_ties_even();
    let extent = P::new(r, (r / 3.).floor().max(1.));
    apply(f, p - extent - 1., p + extent + 2., |px, xy| {
        let inside = (1. - ((xy - p) / extent).length()) * extent.y;
        blend(
            px,
            [12, 12, 14],
            0.42 * (1. - clearance / 0.34).max(0.) * (inside + 0.5).clamp(0., 1.),
        );
    });
}

pub fn ring(f: &mut Frame, p: Projection) {
    let r = (p.radius + 3.).round_ties_even().max(4.);
    let center = p.pixel.round();
    apply(f, center - r - 2., center + r + 3., |px, xy| {
        let d = (xy.distance(center) - r).abs();
        blend(px, [60, 47, 32], (1.5 - d).clamp(0., 1.));
        blend(px, [253, 255, 244], (1. - d).clamp(0., 1.));
    });
}

pub fn trace(f: &mut Frame, path: &[Projection], tick: usize, indoor: bool) {
    let start = IMPACT.max(tick.saturating_sub(if indoor { 38 } else { 960 }));
    let Some(points) = path.get(start..=tick) else {
        return;
    };
    // Never bridge a span where the ball is hidden. Blend the finished
    // overlay once so overlapping segments don't accumulate opacity.
    let mut overlay = f.clone();
    for run in points.split(|p| !p.inside).filter(|run| run.len() >= 2) {
        let color = if indoor {
            [255, 248, 205]
        } else {
            [255, 173, 50]
        };
        for (width, c) in [(2., [39, 30, 26]), (1., color)] {
            for pair in run.windows(2) {
                let a = (pair[0].pixel * 16.).round() / 16.;
                let b = (pair[1].pixel * 16.).round() / 16.;
                let delta = b - a;
                apply(&mut overlay, a.min(b) - 3., a.max(b) + 4., |px, p| {
                    let t = ((p - a).dot(delta) / delta.length_squared().max(1e-16)).clamp(0., 1.);
                    blend(
                        px,
                        c,
                        (width + 0.5 - p.distance(a + t * delta)).clamp(0., 1.),
                    );
                });
            }
        }
    }
    for (a, b) in f.pixels.iter_mut().zip(overlay.pixels) {
        if *a != b {
            blend(a, b, if indoor { 0.42 } else { 0.74 });
        }
    }
}

// Mask the upholstered wall against the original room and moving player.
fn silhouette(triangles: &[Face], cam: &Camera, size: [usize; 2], mask: &mut [bool]) {
    let [w, h] = size;
    for &face in triangles {
        if face
            .iter()
            .any(|&p| cam.inverse.transform_point3(p).z >= -0.01)
        {
            continue;
        }
        let [a, b, c] = face.map(|p| cam.project(p).pixel.round());
        let lo = a.min(b).min(c);
        let hi = a.max(b).max(c);
        if lo.x >= w as f64 || lo.y >= h as f64 || hi.min_element() < 0. {
            continue;
        }
        for y in lo.y as usize..=(hi.y as usize).min(h - 1) {
            for x in lo.x as usize..=(hi.x as usize).min(w - 1) {
                let p = P::new(x as f64, y as f64);
                let signs = [(a, b), (b, c), (c, a)].map(|(u, v)| (v - u).perp_dot(p - u));
                if signs.iter().all(|&s| s >= 0.) || signs.iter().all(|&s| s <= 0.) {
                    mask[y * w + x] = true;
                }
            }
        }
    }
}

fn fabric(u: f64, v: f64, w: f64, h: f64, rng: &mut Rng) -> Rgb {
    let edge = u.min(v).min(w - u).min(h - v);
    let seam = ((u + w / 8.).rem_euclid(w / 4.) - w / 8.).abs();
    let side = edge.min(seam);
    let mut light = 0.75 + 0.32 * v / h + 0.08 * (u * 2.1).cos();
    light *= 1. - 0.42 * (-side / 0.016).exp() - 0.18 * (-v / 0.12).exp();
    light += 0.08 * (-((side - 0.028) / 0.016).powi(2)).exp() + rng.normal() * 0.024;
    let color = if edge < 0.027 || v < 0.075 {
        [38., 48., 41.]
    } else {
        [47., 77., 62.]
    };
    color.map(|c| (c * light) as u8)
}

pub(super) struct Wall {
    camera: Camera,
    paint: Vec<Rgb>,
    alpha: Vec<f64>,
    blocked: Vec<bool>,
}

impl Wall {
    pub fn new(stage: &Stage, camera: Camera, [w, h]: [usize; 2]) -> Option<Self> {
        let mut paint = vec![[0; 3]; w * h];
        let mut alpha = vec![0.; w * h];
        let mut rng = Rng::new(324);
        let mut visible = false;
        let size = V::from_array(HOME_WALL_SIZE);
        let corner = V::from_array(HOME_WALL_CENTER) - size * 0.5;
        let eye = camera.world.w_axis.truncate();
        let center = camera.half - 0.5;
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let ray = camera.world.transform_vector3(V::new(
                    x as f64 - center.x,
                    center.y - y as f64,
                    -camera.focal.x,
                ));
                let t = (corner.x - eye.x) / ray.x.max(1e-8);
                let p = eye - corner + t * ray;
                if (0.0..=size.y).contains(&p.y) && (0.0..=size.z).contains(&p.z) {
                    alpha[i] = 1.;
                    paint[i] = fabric(p.y, p.z, size.y, size.z, &mut rng);
                    visible = true;
                } else if ray.z < 0. {
                    let r = eye - corner + (eye.z - corner.z) / (-ray.z).max(1e-8) * ray;
                    if (0.0..0.19).contains(&-r.x) && (0.0..=size.y).contains(&r.y) {
                        alpha[i] = 0.46 * (r.x / 0.047).exp();
                    }
                }
            }
        }
        if !visible {
            return None;
        }
        let mut blocked = vec![false; w * h];
        silhouette(&stage.wall_mask, &camera, [w, h], &mut blocked);
        Some(Self {
            camera,
            paint,
            alpha,
            blocked,
        })
    }

    pub fn apply(&self, frame: &mut Frame, stage: &Stage, tick: usize) -> Result<()> {
        let mut mask = self.blocked.clone();
        silhouette(
            &stage.player_faces(tick)?,
            &self.camera,
            frame.size(),
            &mut mask,
        );
        let [w, h] = frame.size();
        let k = (-0.5_f64 / 0.48_f64.powi(2)).exp();
        let weights = [k, 1., k].map(|a| a / (1. + 2. * k));
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if self.alpha[i] == 0.
                    && self.alpha[i.saturating_sub(1)] == 0.
                    && self.alpha[(i + 1).min(w * h - 1)] == 0.
                    && self.alpha[i.saturating_sub(w)] == 0.
                    && self.alpha[(i + w).min(w * h - 1)] == 0.
                {
                    continue;
                }
                let mut a = 0.;
                for (dy, wy) in weights.into_iter().enumerate() {
                    for (dx, wx) in weights.into_iter().enumerate() {
                        let j = (y + dy).saturating_sub(1).min(h - 1) * w
                            + (x + dx).saturating_sub(1).min(w - 1);
                        if !mask[j] {
                            a += self.alpha[j] * wx * wy;
                        }
                    }
                }
                blend(&mut frame.pixels[i], self.paint[i], a);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subpixel_sphere_fades_and_stays_local() {
        let energy = [0.9, 0.25].map(|r| {
            let mut f = Frame::blank([20, 20], [0; 3]);
            sphere(&mut f, P::splat(10.), r, "Fairway");
            assert!(f
                .pixels
                .iter()
                .enumerate()
                .filter(|(i, _)| *i / 20 < 9 || *i % 20 >= 12)
                .all(|(_, p)| *p == [0; 3]));
            f.pixels
                .iter()
                .flatten()
                .map(|&c| c as usize)
                .sum::<usize>()
        });
        assert!(energy[0] > energy[1] && energy[1] > 0);
    }
    #[test]
    fn guide_does_not_bridge_occlusion() {
        let mut f = Frame::blank([70, 30], [0; 3]);
        let mut path = vec![
            Projection {
                pixel: P::ZERO,
                radius: 1.,
                inside: true
            };
            IMPACT
        ];
        path.extend([5., 15., 31., 45., 55.].map(|x| Projection {
            pixel: P::new(x, 15.),
            radius: 1.,
            inside: x != 31.,
        }));
        trace(&mut f, &path, IMPACT + 4, false);
        let lit = |x: std::ops::Range<usize>| {
            f.pixels
                .iter()
                .enumerate()
                .any(|(i, p)| x.contains(&(i % 70)) && *p != [0; 3])
        };
        assert!(lit(0..20) && lit(40..70) && !lit(25..35));
    }
}
