//! Fit a moving projected rim. Named points are hypotheses conditional on
//! the template. The phone cannot see the whole face or its physical stamp.
use super::{timing::Event, Track, P};
use glam::DVec3 as V;
use lead::{
    camera::Camera,
    camera_main::{HEIGHT, WIDTH},
    field::Window,
};
use serde_json::{json, Value};
const AREA: usize = WIDTH * HEIGHT;

fn pixel(cam: &Camera, p: V) -> P {
    let [x, y, _] = cam.project(p.to_array());
    P::new(x, y)
}

struct Face {
    contact: P, // where an undeformed face tangent to the resting ball projects
    toe: P,
    high: P,    // sensor pixels per mm
    forward: P, // center of body to face
    half: P,
    yaw: f64,
    loft: f64,
}
impl Face {
    fn new(cam: &Camera, yaw: f64, loft: f64, wide: bool) -> Self {
        let (s, c) = yaw.to_radians().sin_cos();
        let (sl, cl) = loft.to_radians().sin_cos();
        let n = V::new(c * cl, s * cl, sl);
        let toe = V::new(-s, c, 0.);
        let high = n.cross(toe);
        let at = -0.021335 * n;
        let contact = pixel(cam, at);
        let axis = |v: V| (pixel(cam, at + v * 0.02) - pixel(cam, at - v * 0.02)) / 40.;
        // Approximate blade or broad front dimensions from the club proxies.
        // Backset is a prior for the visible body, not its mass center.
        let (half, back) = if wide {
            (P::new(48., 23.), 0.044)
        } else {
            (P::new(42., 24.), 0.006)
        };
        Self {
            contact,
            toe: axis(toe),
            high: axis(high),
            forward: contact - pixel(cam, at - n * back),
            half,
            yaw,
            loft,
        }
    }
    fn rim(&self, angle: f64) -> P {
        let (s, c) = angle.sin_cos();
        self.toe * (self.half.x * c) + self.high * (self.half.y * s)
    }
    fn socket(&self, center: P) -> P {
        center - self.toe * self.half.x + self.high * self.half.y * 0.5 - self.forward * 0.25
    }
    fn landmarks(&self, center: P) -> Value {
        let t = self.toe * self.half.x;
        let h = self.high * self.half.y;
        json!({"face_center":center.to_array(),"toe":(center+t).to_array(),"heel":(center-t).to_array(),
               "top":(center+h).to_array(),"leading_edge":(center-h).to_array(),
               "hosel":self.socket(center).to_array()})
    }
}

fn luma(w: &Window, i: usize, p: P) -> Option<f64> {
    let (x, y) = (p.x.round(), p.y.round());
    if !(1.0..(WIDTH - 1) as f64).contains(&x) || !(1.0..(HEIGHT - 1) as f64).contains(&y) {
        return None;
    }
    let k = i * AREA + y as usize * WIDTH + x as usize;
    let f = &w.frames;
    Some(
        (f[k] as f64 * 2.
            + f[k - 1] as f64
            + f[k + 1] as f64
            + f[k - WIDTH] as f64
            + f[k + WIDTH] as f64)
            / 6.,
    )
}
// Follow a narrow shaft in a strip above the moving body. Score both
// flanks against the center and reject static texture. The line is only
// a soft constraint on the hosel, which may itself be hidden.
#[derive(Clone, Copy)]
struct Shaft {
    base: P,
    slope: f64,
    strength: f64,
}
impl Shaft {
    fn at(&self, y: f64) -> P {
        P::new(self.base.x + (self.base.y - y) * self.slope, y)
    }
    fn find(w: &Window, i: usize, body: P, ball: Option<P>) -> Option<Self> {
        let d = w.address[2];
        let mut best: Option<Shaft> = None;
        for x in -3..=17 {
            for k in -5..=5 {
                let mut line = Shaft {
                    base: body + P::new(x as f64 * 0.08, -0.55) * d,
                    slope: k as f64 * 0.08,
                    strength: 0.,
                };
                let mut valid = 0;
                for j in 0..12 {
                    let p = line.at(body.y - d * (0.90 + j as f64 * 0.11));
                    if ball.is_some_and(|q| q.distance(p) < 0.75 * d) {
                        continue;
                    }
                    let r = P::X * d * 0.24;
                    if let (Some(mid), Some(left), Some(right), Some(background)) = (
                        luma(w, i, p),
                        luma(w, i, p - r),
                        luma(w, i, p + r),
                        luma(w, 27, p),
                    ) {
                        let contrast = (mid - left.max(right)).max(left.min(right) - mid);
                        line.strength += (contrast / 42.).clamp(0., 1.)
                            * ((mid - background).abs() / 36.).min(1.);
                        valid += 1;
                    }
                }
                if valid < 8 {
                    continue;
                }
                line.strength /= valid as f64;
                if best.is_none_or(|b| b.strength < line.strength) {
                    best = Some(line)
                }
            }
        }
        best.filter(|s| s.strength >= 0.32)
    }
}

struct Exposure {
    shaft: Option<Shaft>,
    i: usize,
    body: P,
    ball: Option<P>,
}
impl Exposure {
    fn edge(&self, w: &Window, p: P, normal: P, d: f64) -> Option<f64> {
        if self.ball.is_some_and(|b| b.distance(p) < 0.68 * d) {
            return None;
        }
        let a = p - normal * d * 0.1;
        let b = p + normal * d * 0.1;
        let inner = luma(w, self.i, a)?;
        let outer = luma(w, self.i, b)?;
        let change = |v: f64, q: P| -> Option<f64> {
            Some(((v - (luma(w, 27, q)? + luma(w, 36, q)?) * 0.5).abs() / 42.).min(1.))
        };
        // Reward a moving inside and a locally distinct outside. Static turf
        // edges are weak even when they have high contrast.
        let moving = change(inner, a)?;
        Some(
            moving
                * (0.65 * ((inner - outer).abs() / 38.).min(1.) + 0.35 * (1. - change(outer, b)?)),
        )
    }
}
struct Fit {
    face: Face,
    offset: P,
    edge: f64,
    score: f64,
}
fn fit(w: &Window, cam: &Camera, event: &Event, frames: &[Exposure], wide: bool) -> Option<Fit> {
    let d = w.address[2];
    let mut best: Option<Fit> = None;
    // Pose is weakly constrained by the single view. Search a small family
    // around a square face using the visible rim and initial image direction.
    let lofts = if wide {
        [7., 12., 17., 22.]
    } else {
        [15., 25., 35., 45.]
    };
    for yaw in [-16., -8., 0., 8., 16.] {
        for loft in lofts {
            let face = Face::new(cam, yaw, loft, wide);
            let ring: [P; 20] =
                std::array::from_fn(|j| face.rim(std::f64::consts::TAU * j as f64 / 20.));
            let launch = (pixel(cam, V::ZERO) - face.contact).normalize_or_zero();
            let heading = launch.perp_dot(event.direction);
            let mut local = None;
            for ix in -3..=3 {
                for iy in -3..=3 {
                    let shift = P::new(ix as f64, iy as f64) * d * 0.09;
                    let mut value = 0.;
                    let mut n = 0;
                    let mut supported = [0u8; 37];
                    for (j, &p) in ring.iter().enumerate() {
                        let tangent = ring[(j + 1) % 20] - ring[(j + 19) % 20];
                        let normal = (p - tangent * p.dot(tangent)
                            / tangent.length_squared().max(1e-6))
                        .normalize_or_zero();
                        for frame in frames {
                            let center = frame.body + face.forward + shift;
                            if let Some(v) = frame.edge(w, center + p, normal, d) {
                                value += v;
                                n += 1;
                                supported[frame.i] += u8::from(v >= 0.2);
                            }
                        }
                    }
                    // A strong feature in a single exposure cannot establish a moving rim.
                    if n < 20 || supported.iter().filter(|&&n| n >= 3).count() < 2 {
                        continue;
                    }
                    let edge = value / n as f64;
                    let shaft = frames
                        .iter()
                        .filter_map(|frame| {
                            let line = frame.shaft?;
                            let socket = face.socket(frame.body + face.forward + shift);
                            let residual = socket.distance(line.at(socket.y)) / d;
                            Some(line.strength / (1. + (residual / 0.26).powi(2)))
                        })
                        .sum::<f64>()
                        / frames.len() as f64;
                    let score = edge + 0.18 * shaft
                        - 0.62 * shift.length_squared() / (d * d)
                        - 0.028 * (yaw / 16.).powi(2)
                        - 0.018 * ((loft - lofts[1]) / 12.).powi(2)
                        - 0.10 * heading.powi(2);
                    if local.is_none_or(|(_, _, s)| score > s) {
                        local = Some((shift, edge, score))
                    }
                }
            }
            if let Some((offset, edge, score)) = local {
                if best.as_ref().is_none_or(|b| score > b.score) {
                    best = Some(Fit {
                        face,
                        offset,
                        edge,
                        score,
                    })
                }
            }
        }
    }
    best.filter(|b| b.edge >= 0.05)
}

// Weighted image-plane least squares with independent weak zero-centered
// priors. With an oblique view toe and height can project almost collinearly.
// Return signed displacements on the extended plane without clipping.
fn invert(t: P, h: P, residual: P, sigma: P) -> P {
    let (t, h, r) = (t / sigma, h / sigma, residual / sigma);
    let a = t.length_squared() + 1. / (20. * 20.);
    let b = t.dot(h);
    let c = h.length_squared() + 1. / (12. * 12.);
    let (x, y) = (t.dot(r), h.dot(r));
    P::new(c * x - b * y, a * y - b * x) / (a * c - b * b)
}

pub(super) fn estimate(
    w: &Window,
    cam: &Camera,
    event: &Event,
    head: &Track,
    ball: &Track,
) -> Option<(P, Value)> {
    let [x, y, d] = w.address;
    let frames = (8..=14)
        .filter_map(|i| {
            let dt = w.times[i] - event.time;
            if !(-0.009..=0.006).contains(&dt) {
                return None;
            }
            let body = P::from_array(head[i]?);
            let ball = if dt < 0. {
                Some(P::new(x, y))
            } else {
                ball[i].map(P::from_array)
            };
            Some(Exposure {
                i,
                body,
                ball,
                shaft: Shaft::find(w, i, body, ball),
            })
        })
        .collect::<Vec<_>>();
    if frames.len() < 2 {
        return None;
    }
    // Wide dark bodies require a different front offset from a thin blade.
    // Use repeated moving dark patches above the head, away from its shadow.
    let mut dark = 0;
    let mut seen = 0;
    for f in &frames {
        for j in -4..=4 {
            for k in 0..=3 {
                let p = f.body + P::new(j as f64 * 0.2, -k as f64 * 0.15) * d;
                if let (Some(a), Some(b)) = (luma(w, f.i, p), luma(w, 27, p)) {
                    dark += usize::from(a < 148. && b - a > 22.);
                    seen += 1;
                }
            }
        }
    }
    let wide = seen > 0 && dark as f64 / seen as f64 > 0.32 && event.speed / d > 420.;
    let fit = fit(w, cam, event, &frames, wide)?;
    let f = &fit.face;
    let origin = event.center + f.forward + fit.offset;
    let sigma = P::new((d * 0.21).hypot(event.speed * 0.00045), d * 0.17);
    let infer = |c: P| invert(f.toe, f.high, f.contact - c, sigma);
    let point = infer(origin);
    let variation = |dt: f64| infer(origin + event.velocity * dt).to_array();
    let windows = frames
        .iter()
        .map(|a| json!({"frame":a.i,
            "shaft_line_px":a.shaft.map(|s|[s.at(a.body.y-0.9*d).to_array(),s.at(a.body.y-2.11*d).to_array()]),
            "template_px":f.landmarks(a.body+f.forward+fit.offset)}))
        .collect::<Vec<_>>();
    Some((
        point,
        json!({
            "shape_prior":if wide{"broad"}else{"blade"},"face_yaw_hypothesis_deg":f.yaw,
            "loft_hypothesis_deg":f.loft,"edge_response":fit.edge,"body_px":event.center.to_array(),
            "face_fit_offset_px":fit.offset.to_array(),"template_px":f.landmarks(origin),
            "tangent_contact_px":f.contact.to_array(),"exposures":windows,
            "earlier_0_5ms_mm":variation(-0.0005),"later_0_5ms_mm":variation(0.0005),
            "projection_cross_px2_per_mm2":f.toe.perp_dot(f.high).abs()
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shaft_requires_contrast_and_motion_on_multiple_rows() {
        let mut w = Window {
            mode: "marked".into(),
            frames: vec![130; 37 * AREA],
            times: vec![],
            address: [500., 500., 40.],
            camera: Value::Null,
            trigger_s: 0.,
            trigger_confidence: 1.,
        };
        let p = P::new(500., 500.);
        let draw = |w: &mut Window, i: usize| {
            for y in 400..470 {
                let j = AREA * i + WIDTH * y + 516;
                w.frames[j - 4..j + 4].fill(210);
            }
        };
        assert!(Shaft::find(&w, 10, p, None).is_none());
        draw(&mut w, 10);
        let line = Shaft::find(&w, 10, p, None).unwrap();
        assert!((line.at(435.).x - 516.).abs() < 5.);
        draw(&mut w, 27);
        assert!(Shaft::find(&w, 10, p, None).is_none());
    }
    #[test]
    fn signed_projection_handles_skew_and_singular_views() {
        let t = P::new(-0.25, 0.62);
        let h = P::new(-0.45, -0.74);
        for q in [P::new(-12., 8.), P::new(57., -32.), P::new(-62., 5.)] {
            let fit = invert(t, h, t * q.x + h * q.y, P::splat(0.01));
            assert!(fit.distance(q) < 0.001);
        }
        assert!(invert(t, -t, t * 3., P::splat(6.)).is_finite());
        assert_eq!(invert(t, h, P::ZERO, P::splat(6.)), P::ZERO);
    }
}
