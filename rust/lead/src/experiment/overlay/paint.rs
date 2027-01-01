//! Small anti-aliased primitives shared by the camera and face charts.
use glam::Vec2 as V;
use lead::venue::media::{blend, Frame, Rgb, BG};

pub(super) struct Brush<'a>(pub &'a mut Frame);
impl Brush<'_> {
    pub fn line(&mut self, a: V, b: V, width: f32, col: Rgb, opacity: f32) {
        let delta = b - a;
        let (unit, len) = (delta.normalize_or_zero(), delta.length());
        let r = width * 0.5;
        let min = a.min(b) - V::splat(r + 1.);
        let max = a.max(b) + V::splat(r + 1.);
        let w = self.0.width;
        let h = self.0.height;
        for y in min.y as usize..(max.y as usize).min(h) {
            for x in min.x as usize..(max.x as usize).min(w) {
                let v = V::new(x as f32, y as f32) - a;
                let d = (v - unit * v.dot(unit).clamp(0., len)).length();
                let alpha = (r + 0.5 - d).clamp(0., 1.) * opacity;
                if alpha > 0. {
                    blend(&mut self.0.pixels[y * w + x], col, alpha as f64);
                }
            }
        }
    }
    pub fn mark(&mut self, a: V, b: V, width: f32, col: Rgb) {
        self.line(a, b, width + 3., BG, 0.77);
        self.line(a, b, width, col, 1.);
    }
    pub fn dot(&mut self, p: V, r: f32, col: Rgb) {
        self.mark(p, p, r * 2., col);
    }
    pub fn ring(&mut self, p: V, r: f32, col: Rgb) {
        let mut last = p + V::X * r;
        for i in 1..=44 {
            let next = p + V::from_angle(i as f32 * std::f32::consts::TAU / 44.) * r;
            self.line(last, next, 6., BG, 0.86);
            last = next;
        }
        for i in 1..=44 {
            let next = p + V::from_angle(i as f32 * std::f32::consts::TAU / 44.) * r;
            self.line(last, next, 3., col, 1.);
            last = next;
        }
    }
    pub fn dash(&mut self, a: V, b: V, width: f32, step: f32, col: Rgb) {
        let dir = (b - a).normalize_or_zero();
        let len = a.distance(b);
        let mut l = 0.;
        while l < len {
            self.mark(
                a + l * dir,
                a + (l + step * 0.56).min(len) * dir,
                width,
                col,
            );
            l += step;
        }
    }
}
