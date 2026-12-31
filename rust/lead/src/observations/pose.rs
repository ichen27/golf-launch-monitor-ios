//! Single-camera geometric upper bound. Only image measurements and
//! independent calibration cross into the estimator. The simulator and
//! contact labels live in evaluate. All positions are in camera space.
mod evaluate;
mod pnp;
mod report;
use super::{
    surface::{Club, Contact},
    truth::sweep,
};
use crate::camera::SIGN;
pub use evaluate::trials;
use glam::{DQuat as Q, DVec2 as P, DVec3 as V};
pub use report::summary;

// Three exposures at a fixed rate, latest first. No absolute timestamp,
// event phase, second camera, delivery or ball-flight observations.
const K: usize = 9; // Four rim, hosel, shaft base, three optional shaft marks.
type Frame = [Option<P>; K];
type Track = [Frame; 3];

// Three hypothetical, identifiable shaft bands at known distances from
// the socket. These are masked from all but the extended-shaft control.
fn extend([a, b, c, d, h, s]: [V; 6]) -> [V; K] {
    let marker = |distance: f64| s + V::Z * (distance - 0.035);
    [a, b, c, d, h, s, marker(0.12), marker(0.24), marker(0.36)]
}

#[derive(Clone, Copy, Debug)]
struct Pose {
    t: V,
    q: Q,
}

impl Pose {
    fn ball_local(self, center: V, ball: V) -> V {
        center + (self.q.conjugate() * (ball - self.t)) * SIGN
    }

    fn fit(model: &[V; K], observed: &Frame) -> Option<Self> {
        if observed[..4].iter().any(Option::is_none) {
            return None;
        }
        let points: Vec<_> = model
            .iter()
            .zip(observed)
            .filter_map(|(&p, &u)| Some((p, u?)))
            .collect();
        let (r, t) = pnp::fit(&points)?;
        let q = Q::from_mat3(&r).normalize();
        (q.is_finite() && t.is_finite() && t.z > 0.).then_some(Self { t, q })
    }
}

// q and -q describe the same physical attitude. Use the shorter arc even
// when successive matrix decompositions chose different quaternion signs.
fn delta(a: Q, b: Q) -> V {
    let d = a.conjugate() * b;
    (if d.w < 0. { -d } else { d }).to_scaled_axis()
}

struct Motion {
    last: Pose,
    prev: Pose,
    older: Option<Pose>,
}
impl Motion {
    fn estimate(shape: &[V; K], track: &Track) -> Option<Self> {
        Some(Self {
            last: Pose::fit(shape, &track[0])?,
            prev: Pose::fit(shape, &track[1])?,
            older: Pose::fit(shape, &track[2]),
        })
    }
    // Second-order backward differences in metres and local rotation
    // vectors. A clipped third frame reduces to constant velocity.
    fn at(&self, frames: f64) -> Pose {
        let d = |p: Pose| delta(self.last.q, p.q);
        let extrapolate = |b: V, c: Option<V>| {
            -frames * b + c.map_or(V::ZERO, |c| (c - 2. * b) * (frames * (frames + 1.) / 2.))
        };
        Pose {
            t: self.last.t
                + extrapolate(
                    self.prev.t - self.last.t,
                    self.older.map(|p| p.t - self.last.t),
                ),
            q: (self.last.q * Q::from_scaled_axis(extrapolate(d(self.prev), self.older.map(d))))
                .normalize(),
        }
    }
    // Fixed horizon, one camera interval plus a quarter-frame margin.
    // A slightly late forecast at the last phase should still be scored.
    fn first_touch(&self, club: &Club, ball: V) -> Result<Option<(f64, Contact)>, String> {
        let local = |u: f64| self.at(u).ball_local(club.face_center(), ball);
        let mut a = local(0.);
        if club.nearest(a)?.separation_m < 0. {
            return Ok(None);
        }
        for i in 0..5 {
            let b = local((i + 1) as f64 / 4.);
            if let Some((s, c)) = sweep(club, a, b)? {
                return Ok(Some(((i as f64 + s) / 4., c)));
            }
            a = b;
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forecast_has_no_timestamp_and_preserves_rigid_acceleration() {
        let at = |u: f64| Pose {
            t: V::new(0.1 * u, 0.02 * u * u, 1.5),
            q: Q::from_rotation_y(0.1 * u + 0.01 * u * u),
        };
        let m = Motion {
            last: at(0.),
            prev: at(-1.),
            older: Some(at(-2.)),
        };
        for u in [0.25, 0.5, 0.75, 1.] {
            assert!(m.at(u).t.abs_diff_eq(at(u).t, 1e-12));
            assert!(m.at(u).q.abs_diff_eq(at(u).q, 1e-12));
        }
        let mut flipped = m;
        flipped.prev.q = -flipped.prev.q;
        let older = flipped.older.as_mut().unwrap();
        older.q = -older.q;
        assert!(delta(flipped.at(0.75).q, -at(0.75).q).length() < 1e-10);
        assert!(Motion::estimate(&[V::ZERO; K], &[[None; K]; 3]).is_none());
    }
    #[test]
    fn reconstructs_off_center_contact_without_an_impact_frame() {
        use crate::observations::{surface::RADIUS_M, truth::shape};
        for id in ["pro241", "stealth_plus"] {
            let club = Club::new(id).unwrap();
            let model = extend(shape(id).unwrap()).map(|p| (p - club.face_center()) * SIGN);
            let q = Q::from_rotation_y(-0.83) * Q::from_rotation_x(0.25);
            let into_camera = |v: V| q * ((club.face_axes() * v) * SIGN);
            let t = V::new(-0.24, 0.01, 1.62);
            let ball = t + into_camera(V::new(RADIUS_M, -0.012, 0.006));
            // Move straight along the face normal, 120 mm per camera interval.
            // No point on the observed rim coincides with first contact.
            for lag in [0.25, 0.5, 0.75, 1.] {
                let track = [0., 1., 2.].map(|age| {
                    model.map(|p| {
                        let v = t + q * p - into_camera(V::X) * (0.12 * (age + lag));
                        Some(v.truncate() / v.z)
                    })
                });
                let m = Motion::estimate(&model, &track).unwrap();
                let (time, c) = m.first_touch(&club, ball).unwrap().unwrap();
                assert_eq!(c.surface, "face");
                assert!((time - lag).abs() < 1e-4);
                assert!((c.toe_mm - 12.).hypot(c.high_mm - 6.) < 0.01);
            }
        }
    }
    #[test]
    fn grip_transform_recovers_the_local_ball() {
        let p = Pose {
            t: V::new(0.3, -0.2, 1.51),
            q: Q::from_rotation_x(1.21),
        };
        let c = V::new(0.02, 0.01, -0.84);
        let b = V::new(-0.02, 0.04, -0.85);
        assert!(p
            .ball_local(c, p.t + p.q * ((b - c) * SIGN))
            .abs_diff_eq(b, 1e-12));
    }
}
