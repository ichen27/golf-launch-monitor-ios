//! Shared robust subpixel outline fit. All edge searches sample native luma.
use glam::DVec2;
const RAYS: usize = 120;

pub struct Outline {
    width: usize,
    scale: DVec2,
    steps: i32,
    max_minor: f64,
    max_major: f64,
}

/// Keep the archived 80×80 crop, 5.75 px search and diameter gates unchanged.
pub const LEGACY: Outline = Outline {
    width: 80,
    scale: DVec2::ONE,
    steps: 23,
    max_minor: 48.,
    max_major: 55.,
};

impl Outline {
    pub(super) fn native(width: usize, scale: DVec2, radius: f64) -> Self {
        // Larger Main balls need extra room for setup error and seed offset.
        Self {
            width,
            scale,
            steps: (radius * 1.2).ceil().clamp(24., 48.) as i32,
            max_minor: 100.,
            max_major: 135.,
        }
    }
}
fn sample(width: usize, tile: &[f64], p: DVec2) -> f64 {
    let x = p.x.floor() as usize;
    let y = p.y.floor() as usize;
    let a = p.x - x as f64;
    let b = p.y - y as f64;
    let row = |j| tile[j * width + x] * (1. - a) + tile[j * width + x + 1] * a;
    row(y) * (1. - b) + row(y + 1) * b
}
#[derive(Clone, Copy)]
pub struct Edge {
    pub p: DVec2,
    w: f64,
}
impl Outline {
    pub fn edges(
        &self,
        tile: &[f64],
        seed: DVec2,
        r: f64,
        axis: DVec2,
        ratio: f64,
        span: f64,
    ) -> Vec<Edge> {
        // Locate the steepest local transition from ball to background. The
        // estimated radius bounds only a wide search annulus, not the fit.
        let mut out = vec![];
        let step = 0.25;
        let half_width = step * f64::from(self.steps);
        let margin = (r * ratio.max(1.) + half_width + span + step) * self.scale.max_element();
        if tile.len() != self.width * self.width
            || !seed.is_finite()
            || !axis.is_normalized()
            || !(r > 0. && ratio > 0. && span > 0. && margin.is_finite())
            || seed.min_element() < margin
            || seed.max_element() + margin >= (self.width - 1) as f64
        {
            return out;
        }
        for i in 0..RAYS {
            let unit = DVec2::from_angle(std::f64::consts::TAU * i as f64 / RAYS as f64);
            let expected = r / (1. - unit.dot(axis).powi(2) * (1. - 1. / ratio.powi(2))).sqrt();
            let value = |t| sample(self.width, tile, seed + (unit * t) * self.scale);
            let gradient = |t: f64| value(t - span) - value(t + span);
            let mut peak = 0.;
            let mut radius = 0.;
            for j in -self.steps..=self.steps {
                let t = expected + step * f64::from(j);
                let g = gradient(t);
                if g > peak {
                    peak = g;
                    radius = t;
                }
            }
            if peak < 18. || (radius - expected).abs() >= half_width {
                continue;
            }
            let (left, right) = (gradient(radius - step), gradient(radius + step));
            radius += 0.5 * step * (right - left) / (2. * peak - left - right).max(1e-8);
            out.push(Edge {
                p: (seed + radius * unit),
                w: (peak / 50.).min(1.),
            });
        }
        out
    }
}
fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for j in 0..N {
        let pivot = a[j][j];
        if !pivot.is_finite() || pivot < 1e-9 {
            return None;
        }
        for x in &mut a[j] {
            *x /= pivot;
        }
        b[j] /= pivot;
        let row = a[j];
        for i in 0..N {
            if i == j {
                continue;
            }
            let s = a[i][j];
            for (t, v) in a[i].iter_mut().zip(row) {
                *t -= s * v;
            }
            b[i] -= s * b[j];
        }
    }
    Some(b)
}

pub struct Shape {
    pub center: DVec2,
    pub minor: f64,
    pub major: f64,
    pub quality: f64,
    pub rms: f64,
}
impl Outline {
    pub fn fit(
        &self,
        points: &[Edge],
        seed: DVec2,
        r: f64,
        axis: DVec2,
        ratio: f64,
        free: bool,
    ) -> Option<Shape> {
        if points.len() < RAYS / 2 {
            return None;
        }
        // Express each point in an orthogonal radial/tangential frame. Under
        // pinhole projection of a sphere the major axis lies on the radial line.
        // Divide out the predicted aspect ratio for the constrained circle.
        let transform =
            |p: DVec2| DVec2::new(axis.dot(p - seed) / ratio, axis.perp_dot(p - seed)) / r;
        let features = |u: DVec2| {
            [
                u.length_squared(),
                u.x,
                u.y,
                if free { u.x * u.x - u.y * u.y } else { 0. },
                if free { 2. * u.x * u.y } else { 0. },
            ]
        };
        let mut coef = [1., 0., 0., 0., 0.];
        let residual = |coef: [f64; 5], f: [f64; 5]| {
            (f.into_iter().zip(coef).map(|(a, b)| a * b).sum::<f64>() - 1.) * r / 2.
        };
        for pass in 0..7 {
            let mut normal = [[0.; 5]; 5];
            let mut rhs = [0.; 5];
            for e in points {
                let f = features(transform(e.p));
                let err = residual(coef, f);
                let width = if pass == 0 { 2.5 } else { 0.9 };
                let w = e.w / (1. + (err / width).powi(2));
                for (j, &a) in f.iter().enumerate() {
                    rhs[j] += w * a;
                    for (v, &b) in normal[j].iter_mut().zip(&f) {
                        *v += w * a * b;
                    }
                }
            }
            if !free {
                normal[3][3] = 1.;
                normal[4][4] = 1.;
            }
            coef = solve(normal, rhs)?;
        }
        let [s, bx, by, u, v] = coef;
        let (a, b, c) = ((s + u) / (ratio * ratio), v / ratio, s - u);
        let determinant = a * c - b * b;
        if determinant < 1e-5 || a <= 0. {
            return None;
        }
        let linear = DVec2::new(bx / ratio, by);
        let off = -0.5 * DVec2::new(c * linear.x - b * linear.y, a * linear.y - b * linear.x)
            / determinant;
        let height = 1. - linear.dot(off) * 0.5;
        let spread = (a - c).hypot(2. * b);
        let minor = 2. * r * (2. * height / (a + c + spread)).sqrt();
        let major = 2. * r * (2. * height / (a + c - spread)).sqrt();
        let center = seed + (axis * off.x + axis.perp() * off.y) * r;
        let mut n = 0;
        let mut sum = 0.;
        for edge in points {
            let err = residual(coef, features(transform(edge.p)));
            if err.abs() < 1.6 {
                n += 1;
                sum += err * err;
            }
        }
        if n < RAYS / 2
            || !(18.0..=self.max_minor).contains(&minor)
            || !(18.0..=self.max_major).contains(&major)
            || seed.distance(center) > 6.
        {
            return None;
        }
        Some(Shape {
            center,
            minor,
            major,
            quality: n as f64 / RAYS as f64,
            rms: (sum / n as f64).sqrt(),
        })
    }
    pub fn measure(
        &self,
        tile: &[f64],
        seed: DVec2,
        r: f64,
        axis: DVec2,
        ratio: f64,
        span: f64,
    ) -> Option<(Shape, Shape)> {
        let p = self.edges(tile, seed, r, axis, ratio, span);
        Some((
            self.fit(&p, seed, r, axis, 1., true)?,
            self.fit(&p, seed, r, axis, ratio, false)?,
        ))
    }
}
