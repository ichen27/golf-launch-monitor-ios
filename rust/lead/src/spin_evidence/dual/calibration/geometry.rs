use super::{json, Result, Value, M, P, V};
use crate::{impact::kernel, spin_evidence::delivery::wrap};
use glam::DQuat;
use std::array::from_fn;

pub type Mark = [f64; 4];

/// Symmetric Jacobi rotations for the small 9-column homography and 3-column
/// illumination systems. Each returned eigenvector is stored as a row.
pub(crate) fn eigen<const N: usize>(mut a: [[f64; N]; N]) -> [(f64, [f64; N]); N] {
    let mut vectors: [[f64; N]; N] = from_fn(|i| from_fn(|j| if i == j { 1. } else { 0. }));
    for _ in 0..64 {
        let mut done = true;
        for i in 0..N {
            for j in i + 1..N {
                let q = a[i][j];
                if q.abs() <= f64::EPSILON * (a[i][i].abs() + a[j][j].abs() + 1.) {
                    continue;
                }
                done = false;
                let delta = (a[j][j] - a[i][i]) / (2. * q);
                let t = 1. / (delta + delta.hypot(1.).copysign(delta));
                let c = 1. / t.hypot(1.);
                let s = t * c;
                a[i][i] -= t * q;
                a[j][j] += t * q;
                a[i][j] = 0.;
                a[j][i] = 0.;
                for k in 0..N {
                    if k != i && k != j {
                        let (x, y) = (a[i][k], a[j][k]);
                        a[i][k] = c * x - s * y;
                        a[j][k] = s * x + c * y;
                        a[k][i] = a[i][k];
                        a[k][j] = a[j][k];
                    }
                    let (x, y) = (vectors[i][k], vectors[j][k]);
                    vectors[i][k] = c * x - s * y;
                    vectors[j][k] = s * x + c * y;
                }
            }
        }
        if done {
            break;
        }
    }
    let mut result = from_fn(|i| (a[i][i], vectors[i]));
    result.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    result
}

fn world(m: Mark) -> P {
    P::new(m[0], m[1])
}
fn image(m: Mark) -> P {
    P::new(m[2], m[3])
}
fn ray(m: Mark, f: f64, center: P) -> V {
    ((image(m) - center) / P::new(f, -f)).extend(1.)
}
pub fn project(xy: P, eye: V, r: M, f: f64, center: P) -> P {
    let local = r * (xy.extend(0.) - eye);
    center + local.truncate() / local.z * P::new(f, -f)
}

fn homography(marks: &[Mark], f: f64, center: P) -> Result<(V, M)> {
    let mut gram = [[0.; 9]; 9];
    for &m in marks {
        let [x, y, _, _] = m;
        let [u, v, _] = ray(m, f, center).to_array();
        for row in [
            [x, y, 1., 0., 0., 0., -u * x, -u * y, -u],
            [0., 0., 0., x, y, 1., -v * x, -v * y, -v],
        ] {
            for (i, r) in gram.iter_mut().enumerate() {
                for (a, b) in r.iter_mut().zip(row) {
                    *a += row[i] * b;
                }
            }
        }
    }
    let eig = eigen(gram);
    if eig[1].0 < 1e-10 {
        return Err("degenerate camera geometry".into());
    }
    let m = M::from_cols_array(&eig[0].1).transpose();
    let m = m * (2_f64.copysign(m.z_axis.z) / (m.x_axis.length() + m.y_axis.length()));
    let mut r = M::from_cols(m.x_axis, m.y_axis, m.x_axis.cross(m.y_axis));
    if !(r.determinant() > 1e-12 && r.is_finite()) {
        return Err("invalid floor projection".into());
    }
    for _ in 0..20 {
        let next = (r + r.inverse().transpose()) * 0.5;
        let done = r.abs_diff_eq(next, 1e-14);
        r = next;
        if done {
            break;
        }
    }
    Ok((-r.transpose() * m.z_axis, r))
}

fn fit(marks: &[Mark], f: f64, center: P) -> Result<(V, M)> {
    let (mut eye, mut rotation) = homography(marks, f, center)?;
    let loss = |eye: V, r: M| {
        marks
            .iter()
            .map(|&m| {
                let d = project(world(m), eye, r, f, center) - image(m);
                d.x.hypot(1.) + d.y.hypot(1.) - 2.
            })
            .sum::<f64>()
    };
    let mut cost = loss(eye, rotation);
    let mut lambda = 1e-5;
    for _ in 0..150 {
        let mut gram = vec![vec![0.; 6]; 6];
        let mut rhs = [[0.; 1]; 6];
        for &m in marks {
            let local = rotation * (world(m).extend(0.) - eye);
            let d = project(world(m), eye, rotation, f, center) - image(m);
            let dx = V::new(1., 0., -local.x / local.z) * (f / local.z);
            let dy = V::new(0., 1., -local.y / local.z) * (-f / local.z);
            for (v, residual) in [(dx, d.x), (dy, d.y)] {
                let translation = -rotation.transpose() * v;
                let angular = local.cross(v);
                let j = [
                    translation.x,
                    translation.y,
                    translation.z,
                    angular.x,
                    angular.y,
                    angular.z,
                ];
                let weight = 1. / residual.hypot(1.);
                for (i, &ji) in j.iter().enumerate() {
                    rhs[i][0] -= weight * ji * residual;
                    for (a, jk) in gram[i].iter_mut().zip(j) {
                        *a += weight * ji * jk;
                    }
                }
            }
        }
        for (i, row) in gram.iter_mut().enumerate() {
            row[i] += lambda * row[i].max(1.);
        }
        kernel::solve(gram, &mut rhs).map_err(|_| "degenerate pose fit")?;
        let [x, y, z, a, b, c] = rhs.map(|v| v[0]);
        let delta = V::new(x, y, z);
        let angles = V::new(a, b, c);
        if delta.length() + angles.length() < 1e-11 {
            return Ok((eye, rotation));
        }
        let next_eye = eye + delta;
        let next_rotation = M::from_quat(DQuat::from_scaled_axis(angles)) * rotation;
        let next = loss(next_eye, next_rotation);
        if next < cost {
            let decrease = cost - next;
            (eye, rotation, cost) = (next_eye, next_rotation, next);
            if decrease < 1e-12 * (1. + cost) {
                return Ok((eye, rotation));
            }
            lambda = (lambda * 0.25).max(1e-12);
        } else {
            lambda *= 10.;
        }
    }
    Err("camera pose did not converge".into())
}

pub fn geometry(size: [usize; 2], focal: f64, marks: &[Mark], checks: &[Mark]) -> Result<Value> {
    if size.contains(&0) || !focal.is_finite() || focal <= 0. {
        return Err("invalid image dimensions or focal length".into());
    }
    let size = P::from_array(size.map(|x| x as f64));
    let center = (size - P::ONE) / 2.;
    if marks.len() < 6
        || checks.len() < 2
        || marks.iter().chain(checks).any(|&m| {
            m.iter().any(|v| !v.is_finite())
                || !image(m).cmpge(P::ZERO).all()
                || !image(m).cmplt(size).all()
        })
    {
        return Err("expected visible floor marks and independent checks".into());
    }
    let all = marks
        .iter()
        .chain(checks)
        .map(|&m| world(m))
        .collect::<Vec<_>>();
    let mean = all[..marks.len()].iter().sum::<P>() / marks.len() as f64;
    let mut scatter = [[0.; 2]; 2];
    for &q in &all[..marks.len()] {
        let d = q - mean;
        for i in 0..2 {
            for j in 0..2 {
                scatter[i][j] += d[i] * d[j];
            }
        }
    }
    if all.iter().enumerate().any(|(i, v)| all[..i].contains(v))
        || world(checks[0]).distance(world(checks[1])) < 0.5
        || eigen(scatter)[0].0 < 0.04
    {
        return Err("use distinct, widely distributed marks and checks".into());
    }
    let (eye, r) = fit(marks, focal, center)?;
    let rms = |set: &[Mark]| {
        (set.iter()
            .map(|&m| project(world(m), eye, r, focal, center).distance_squared(image(m)))
            .sum::<f64>()
            / set.len() as f64)
            .sqrt()
    };
    let (train, check) = (rms(marks), rms(checks));
    if !eye.is_finite() || !r.is_finite() || eye.z <= 0. || !(train <= 3. && check <= 4.) {
        return Err("poor pose fit or inconsistent check marks".into());
    }
    let mut recovered = vec![];
    let mut squared = 0.;
    for &m in checks {
        let d = r.transpose() * ray(m, focal, center);
        if d.z >= 0. {
            return Err("check ray above horizon".into());
        }
        let p = eye.truncate() - d.truncate() * eye.z / d.z;
        recovered.push(p);
        squared += p.distance_squared(world(m));
    }
    let heading = |d: P| d.y.atan2(d.x).to_degrees();
    let angle =
        wrap(heading(recovered[1] - recovered[0]) - heading(world(checks[1]) - world(checks[0])));
    if angle.abs() > 1. {
        return Err("held-out line misses intended direction by more than one degree".into());
    }
    Ok(
        json!({"eyeMeters":eye.to_array(),"rotation":r.transpose().to_cols_array_2d(),"headingDeg":heading(r.row(2).truncate()),
      "fitRmsPx":train,"checkRmsPx":check,"checkRmsMm":1000.*(squared/checks.len() as f64).sqrt(),"checkLineDeg":angle}),
    )
}
