//! Calibrated object pose from one frame of named 2D correspondences.
//! Inputs are local points in metres and normalized image coordinates (x/z, y/z).
//! The first four points go around the front rim. Additional points can be
//! off the face plane, and participate in the same reprojection fit.
use crate::impact::kernel;
use glam::{DMat3 as M, DQuat, DVec2 as P, DVec3 as V};

type Pair = (V, P);
type Pose = (M, V);

fn basis(a: V, b: V) -> Option<M> {
    let x = a.try_normalize()?;
    let z = x.cross(b).try_normalize()?;
    Some(M::from_cols(x, z.cross(x), z))
}

// Projective basis for four homogeneous points. The first three become
// the columns, scaled so their sum maps to the fourth.
fn quad([a, b, c, d]: [V; 4]) -> Option<M> {
    let m = M::from_cols(a, b, c);
    if m.determinant().abs() < 1e-15 {
        return None;
    }
    let scale = m.inverse() * d;
    (scale.abs().min_element() > 1e-12).then(|| m * M::from_diagonal(scale))
}

fn homography(local: [V; 4], rays: [V; 4]) -> Option<Pose> {
    let q = quad(local.map(|p| p.truncate().extend(1.)))?;
    let h = quad(rays)? * q.inverse();
    let s = 2. * h.z_axis.z.signum() / (h.x_axis.length() + h.y_axis.length());
    Some((basis(h.x_axis * s, h.y_axis * s)?, h.z_axis * s))
}

// With pixel noise a small planar patch can have two plausible tilts.
// Rectify around the mean viewing ray, estimate a scaled orthographic
// projection from the rim diagonals, and try both signs of out-of-plane tilt.
fn tilts(local: [V; 4], rays: [V; 4]) -> Option<[Pose; 2]> {
    let ray = rays.iter().sum::<V>().try_normalize()?;
    let view = M::from_quat(DQuat::from_rotation_arc(V::Z, ray));
    let xy = rays.map(|r| {
        let v = view.transpose() * r;
        v.truncate() / v.z
    });
    let u = local[0] - local[2];
    let v = local[1] - local[3];
    let a = (xy[0] - xy[2]) / u.x;
    let b = (xy[1] - xy[3] - a * v.x) / v.y;
    // Largest singular value of this 2x2 projection is inverse range.
    let (aa, ab, bb) = (a.length_squared(), a.dot(b), b.length_squared());
    let depth = (0.5 * (aa + bb + (aa - bb).hypot(2. * ab))).sqrt().recip();
    if !depth.is_finite() {
        return None;
    }
    let (a, b) = (a * depth, b * depth);
    let az = (1. - a.length_squared()).max(0.).sqrt();
    let bz = (1. - b.length_squared()).max(0.).sqrt().copysign(-a.dot(b));
    let seed = |sign: f64| {
        Some((
            view * basis(a.extend(sign * az), b.extend(sign * bz))?,
            ray * depth,
        ))
    };
    Some([seed(1.)?, seed(-1.)?])
}

fn cost(points: &[Pair], (r, t): Pose) -> f64 {
    let mut sum = 0.;
    for &(p, xy) in points {
        let q = r * p + t;
        if q.z <= 0. {
            return f64::INFINITY;
        }
        sum += (q.truncate() / q.z).distance_squared(xy);
    }
    sum
}

// Damped Gauss-Newton, rotating the local object about its origin.
// Jacobian of a projected component with gradient g is [Rp × g, g].
fn refine(points: &[Pair], (mut r, mut t): Pose) -> Option<(f64, Pose)> {
    let mut error = cost(points, (r, t));
    if !error.is_finite() {
        return None;
    }
    let mut damping = 1e-5;
    for _ in 0..32 {
        if error <= 1e-26 {
            break;
        }
        let mut h = vec![vec![0.; 6]; 6];
        let mut rhs = [[0.]; 6];
        for &(p, xy) in points {
            let offset = r * p;
            let q = offset + t;
            let uv = q.truncate() / q.z;
            for (grad, residual) in [
                (V::new(1., 0., -uv.x), xy.x - uv.x),
                (V::new(0., 1., -uv.y), xy.y - uv.y),
            ] {
                let g = grad / q.z;
                let v = offset.cross(g);
                let row = [v.x, v.y, v.z, g.x, g.y, g.z];
                for i in 0..6 {
                    rhs[i][0] += row[i] * residual;
                    for j in 0..=i {
                        h[i][j] += row[i] * row[j];
                    }
                }
            }
        }
        for (i, row) in h.iter_mut().enumerate() {
            row[i] += damping * row[i].max(1e-15);
        }
        kernel::solve(h, &mut rhs).ok()?;
        let [a, b, c, x, y, z] = rhs.map(|[s]| s);
        let next = (
            M::from_quat(DQuat::from_scaled_axis(V::new(a, b, c))) * r,
            t + V::new(x, y, z),
        );
        let new_error = cost(points, next);
        if new_error < error {
            (r, t) = next;
            let gain = error - new_error;
            error = new_error;
            if gain <= 1e-12 * error {
                break;
            }
            damping = (damping * 0.25).max(1e-12);
        } else {
            damping *= 10.;
            if damping > 1e6 {
                break;
            }
        }
    }
    Some((error, (r, t)))
}

/// Returns a proper rotation and translation into the camera frame. No other
/// frames, world poses, ball positions or contact annotations enter this fit.
pub(super) fn fit(points: &[Pair]) -> Option<Pose> {
    if points.len() < 4 || points.iter().any(|(p, u)| !p.is_finite() || !u.is_finite()) {
        return None;
    }
    let rim: [Pair; 4] = points[..4].try_into().ok()?;
    let origin = rim.iter().map(|(p, _)| *p).sum::<V>() * 0.25;
    let frame = basis(rim[0].0 - rim[2].0, rim[1].0 - rim[3].0)?;
    let local = rim.map(|(p, _)| frame.transpose() * (p - origin));
    let rays = rim.map(|(_, u)| u.extend(1.));
    let attempt = |(axes, center): Pose| {
        let r = axes * frame.transpose();
        refine(points, (r, center - r * origin))
    };
    let mut best = homography(local, rays).and_then(attempt);
    if best.is_none_or(|(error, _)| error > 1e-26) {
        for seed in tilts(local, rays).into_iter().flatten() {
            if let Some(trial) = attempt(seed) {
                if best.is_none_or(|(error, _)| trial.0 < error) {
                    best = Some(trial);
                }
            }
        }
    }
    best.map(|(_, pose)| pose)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(r: M, t: V) -> Vec<Pair> {
        [
            V::new(0.045, 0.002, 0.),
            V::new(0., 0.031, 0.),
            V::new(-0.045, 0., 0.),
            V::new(0., -0.019, 0.),
            V::new(0.042, 0.019, -0.012),
            V::new(0.061, 0.045, -0.025),
        ]
        .into_iter()
        .map(|p| {
            let q = r * p + t;
            (p, q.truncate() / q.z)
        })
        .collect()
    }

    #[test]
    fn pose_from_planar_and_extra_points() {
        let t = V::new(-0.27, 0.14, 1.2);
        for r in [
            M::IDENTITY,
            M::from_rotation_y(-1.27) * M::from_rotation_z(2.5),
            M::from_rotation_z(-0.6) * M::from_rotation_x(2.4),
        ] {
            let obs = sample(r, t);
            for count in [4, 6] {
                let (rotation, position) = fit(&obs[..count]).unwrap();
                assert!(rotation.abs_diff_eq(r, 1e-8));
                assert!(position.abs_diff_eq(t, 1e-8));
                assert!((rotation.determinant() - 1.).abs() < 1e-10);
            }
        }
    }

    #[test]
    fn reprojection_with_pixel_error_and_invalid_inputs() {
        let r = M::from_rotation_x(-0.83) * M::from_rotation_y(0.41);
        let t = V::new(0.31, -0.06, 1.4);
        let mut obs = sample(r, t);
        for (i, (_, p)) in obs.iter_mut().enumerate() {
            *p += P::new((i as f64).cos(), (i as f64).sin()) * 0.00025;
        }
        let pose = fit(&obs).unwrap();
        assert!(cost(&obs, pose) <= cost(&obs, (r, t)));
        assert!(pose.1.distance(t) < 0.03);
        assert!(fit(&obs[..3]).is_none());
        assert!(fit(&[obs[0]; 4]).is_none());
        obs[5].1.x = f64::NAN;
        assert!(fit(&obs).is_none());
    }
}
