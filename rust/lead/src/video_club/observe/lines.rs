//! Region-growing line segment detector. Fit the gradient-weighted
//! principal axis of each coherent edge and drop sparse rectangles.
use super::*;
use std::f64::consts::{PI, TAU};
const PREC: f64 = PI / 8.;
fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}
fn scale_image(src: &Gray, scale: f64) -> Gray {
    if scale == 1. {
        return src.clone();
    }
    let sigma = 0.6 / scale;
    let k = (sigma * (6. * 10_f64.ln()).sqrt()).ceil() as isize;
    let raw: Vec<_> = (-k..=k)
        .map(|i| (-0.5 * (i as f64 / sigma).powi(2)).exp())
        .collect();
    let norm = raw.iter().sum::<f64>();
    let reflect = |i: isize, n: usize| {
        let j = i.rem_euclid(2 * n as isize - 2) as usize;
        j.min(2 * n - 2 - j)
    };
    let mut data = src.data.iter().map(|&v| v as f64).collect::<Vec<_>>();
    for horizontal in [true, false] {
        let mut out = vec![0.; data.len()];
        for (i, value) in out.iter_mut().enumerate() {
            let x = i % src.w;
            let y = i / src.w;
            for (j, &weight) in raw.iter().enumerate() {
                let d = j as isize - k;
                let id = if horizontal {
                    y * src.w + reflect(x as isize + d, src.w)
                } else {
                    reflect(y as isize + d, src.h) * src.w + x
                };
                *value += weight * data[id];
            }
            *value /= norm;
        }
        data = out;
    }
    let mut blurred = src.clone();
    blurred.data = data.iter().map(|v| v.round_ties_even() as u8).collect();
    let w = (src.w as f64 * scale).round_ties_even() as usize;
    let h = (src.h as f64 * scale).round_ties_even() as usize;
    let data = (0..w * h)
        .map(|i| {
            let point = P::new((i % w) as f64 + 0.5, (i / w) as f64 + 0.5) / scale - P::splat(0.5);
            blurred.sample(point, false) as u8
        })
        .collect();
    Gray { w, h, data }
}
struct Edge {
    points: Vec<usize>,
    angle: f64,
}
struct Rectangle {
    ends: [P; 2],
    width: f64,
}
impl Rectangle {
    fn dense(&self, count: usize) -> bool {
        count as f64 >= 0.7 * self.width * self.ends[0].distance(self.ends[1])
    }
}
struct Field {
    w: usize,
    h: usize,
    angle: Vec<f64>,
    weight: Vec<f64>,
    used: Vec<bool>,
}
impl Field {
    fn at(&self, i: usize) -> P {
        P::new((i % self.w) as f64, (i / self.w) as f64)
    }
    fn compute(src: &Gray) -> Self {
        let n = src.w * src.h;
        let mut field = Self {
            w: src.w,
            h: src.h,
            angle: vec![f64::NAN; n],
            weight: vec![0.; n],
            used: vec![false; n],
        };
        for y in 0..src.h - 1 {
            for x in 0..src.w - 1 {
                let i = y * src.w + x;
                let d1 = src.data[i + src.w + 1] as f64 - src.data[i] as f64;
                let d2 = src.data[i + 1] as f64 - src.data[i + src.w] as f64;
                let gx = d1 + d2;
                let gy = d1 - d2;
                let v = gx.hypot(gy) / 2.;
                if v > 2. / PREC.sin() {
                    field.angle[i] = gx.atan2(-gy);
                    field.weight[i] = v;
                }
            }
        }
        field
    }
    fn grow(&mut self, seed: usize, tolerance: f64) -> Edge {
        let mut points = vec![seed];
        self.used[seed] = true;
        let mut angle = self.angle[seed];
        let (mut s, mut c) = angle.sin_cos();
        let mut at = 0;
        while at < points.len() {
            let p = points[at];
            at += 1;
            let x = p % self.w;
            let y = p / self.w;
            for yy in y.saturating_sub(1)..=(y + 1).min(self.h - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(self.w - 1) {
                    let i = yy * self.w + xx;
                    if !self.used[i] && wrap(self.angle[i] - angle).abs() <= tolerance {
                        points.push(i);
                        self.used[i] = true;
                        let (u, v) = self.angle[i].sin_cos();
                        s += u;
                        c += v;
                        angle = s.atan2(c);
                    }
                }
            }
        }
        Edge { points, angle }
    }
    fn fit(&self, edge: &Edge) -> Rectangle {
        let mut sum = 0.;
        let mut center = P::ZERO;
        for &i in &edge.points {
            sum += self.weight[i];
            center += self.weight[i] * self.at(i);
        }
        center /= sum;
        let (mut xx, mut xy, mut yy) = (0., 0., 0.);
        for &i in &edge.points {
            let p = self.at(i) - center;
            let w = self.weight[i];
            xx += w * p.x * p.x;
            xy += w * p.x * p.y;
            yy += w * p.y * p.y;
        }
        let mut theta = 0.5 * (2. * xy).atan2(xx - yy);
        if wrap(theta - edge.angle).abs() > PREC {
            theta += PI;
        }
        let axis = P::from_angle(theta);
        let (mut lo, mut hi) = (P::ZERO, P::ZERO);
        for &i in &edge.points {
            let p = self.at(i) - center;
            let rel = P::new(p.dot(axis), axis.perp_dot(p));
            lo = lo.min(rel);
            hi = hi.max(rel);
        }
        Rectangle {
            ends: [lo.x, hi.x].map(|v| center + v * axis),
            width: (hi.y - lo.y).max(1.),
        }
    }
    fn refine(&mut self, mut edge: Edge) -> Option<Rectangle> {
        let mut rect = self.fit(&edge);
        if rect.dense(edge.points.len()) {
            return Some(rect);
        }
        let first = edge.points[0];
        let p = self.at(first);
        let (mut sum, mut squares, mut n) = (0., 0., 0.);
        for i in edge.points {
            self.used[i] = false;
            if p.distance(self.at(i)) < rect.width {
                let d = wrap(self.angle[i] - self.angle[first]);
                sum += d;
                squares += d * d;
                n += 1.;
            }
        }
        let tau = 2. * ((squares - sum * sum / n) / n).max(0.).sqrt();
        edge = self.grow(first, tau);
        if edge.points.len() < 2 {
            return None;
        }
        rect = self.fit(&edge);
        let [a, b] = rect.ends;
        let mut radius = p.distance(a).max(p.distance(b));
        while !rect.dense(edge.points.len()) {
            radius *= 0.75;
            edge.points.retain(|&i| {
                let keep = p.distance(self.at(i)) <= radius;
                if !keep {
                    self.used[i] = false;
                }
                keep
            });
            if edge.points.len() < 2 {
                return None;
            }
            rect = self.fit(&edge);
        }
        Some(rect)
    }
}
pub(super) fn segments(image: &Gray, torso: f64) -> Vec<[P; 2]> {
    let scale = (80. / torso).min(1.);
    if image.w.min(image.h) as f64 * scale < 3. {
        return vec![];
    }
    let mut field = Field::compute(&scale_image(image, scale));
    let max = field.weight.iter().copied().fold(0., f64::max);
    if max == 0. {
        return vec![];
    }
    let mut bins = vec![vec![]; 1024];
    for (i, &w) in field.weight.iter().enumerate() {
        if w > 0. {
            bins[((w * 1023. / max) as usize).min(1023)].push(i);
        }
    }
    let log_tests = 11_f64.log10() + 2.5 * ((field.w * field.h) as f64).log10();
    let min_points = (-log_tests / 0.125_f64.log10()) as usize;
    let mut found = vec![];
    for i in bins.into_iter().rev().flatten() {
        if field.used[i] {
            continue;
        }
        let edge = field.grow(i, PREC);
        if edge.points.len() < min_points {
            continue;
        }
        let Some(rect) = field.refine(edge) else {
            continue;
        };
        found.push(
            rect.ends
                .map(|p| ((p + P::splat(0.5)) / scale).as_vec2().as_dvec2()),
        );
    }
    found
}
