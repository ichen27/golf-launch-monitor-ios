//! Temporal smoothing with equality constraints for pinned observations.
use super::*;
use std::f64::consts::{PI, TAU};

/// Solve (I + lambda * D2^T D2) with exact clamped samples. Only three
/// Cholesky diagonals are needed regardless of the duration of the swing.
pub fn smooth_samples<const N: usize>(
    data: &[[f64; N]],
    fixed: &[bool],
    strength: f64,
) -> Result<Vec<[f64; N]>> {
    if data.len() != fixed.len() || !strength.is_finite() || strength < 0. {
        return Err("expected one pin per key and a nonnegative strength".into());
    }
    let n = data.len();
    let mut result = data.to_owned();
    let mut band = vec![[1., 0., 0.]; n];
    let d = [1., -2., 1.];
    for j in 0..n.saturating_sub(2) {
        for a in 0..3 {
            let i = j + a;
            if fixed[i] {
                continue;
            }
            for b in 0..3 {
                let value = strength * d[a] * d[b];
                if fixed[j + b] {
                    for (x, y) in result[i].iter_mut().zip(data[j + b]) {
                        *x -= value * y;
                    }
                } else if b <= a {
                    band[i][a - b] += value;
                }
            }
        }
    }
    cholesky(band, result)
}

pub(super) fn cholesky<const N: usize>(
    mut band: Vec<[f64; 3]>,
    mut result: Vec<[f64; N]>,
) -> Result<Vec<[f64; N]>> {
    let n = band.len();
    for i in 0..n {
        if i >= 2 {
            band[i][2] /= band[i - 2][0];
        }
        if i >= 1 {
            band[i][1] = (band[i][1] - band[i][2] * band[i - 1][1]) / band[i - 1][0];
        }
        band[i][0] = (band[i][0] - band[i][1].powi(2) - band[i][2].powi(2)).sqrt();
        if !band[i][0].is_finite() {
            return Err("ill-conditioned pin system".into());
        }
        for j in 1..=2.min(i) {
            let other = result[i - j];
            for (x, y) in result[i].iter_mut().zip(other) {
                *x -= band[i][j] * y;
            }
        }
        result[i] = result[i].map(|v| v / band[i][0]);
    }
    for i in (0..n).rev() {
        for j in 1..=2.min(n - i - 1) {
            let other = result[i + j];
            for (x, y) in result[i].iter_mut().zip(other) {
                *x -= band[i + j][j] * y;
            }
        }
        result[i] = result[i].map(|v| v / band[i][0]);
    }
    Ok(result)
}

pub fn smooth_twist(frames: &[M], fixed: &[bool], strength: f64) -> Result<Vec<M>> {
    let mut phase = vec![[0.]; frames.len()];
    for (i, pair) in frames.windows(2).enumerate() {
        let q = Q::from_mat3(&(pair[0].transpose() * pair[1]));
        if q.z.hypot(q.w) < 1e-8 {
            return Err("antipodal shaft axes cannot determine grip rotation".into());
        }
        phase[i + 1][0] = phase[i][0] + (2. * q.z.atan2(q.w) + PI).rem_euclid(TAU) - PI;
    }
    let target = smooth_samples(&phase, fixed, strength)?;
    Ok(frames
        .iter()
        .enumerate()
        .map(|(i, m)| *m * M::from_rotation_z(target[i][0] - phase[i][0]))
        .collect())
}
fn transport(a: V, b: V) -> (Q, f64) {
    let n = a.cross(b);
    let s = n.length();
    let angle = s.atan2(a.dot(b));
    (Q::from_scaled_axis(n * (angle / s.max(1e-9))), angle)
}

pub fn fit_spans(
    axes: &[M],
    view: &Value,
    rays: &[Value],
    length: f64,
    hit: usize,
    start: usize,
) -> Result<Vec<M>> {
    let mut marks = vec![];
    for ray in rays
        .iter()
        .filter(|r| r["source"] == "manual" && r.get("head_x").is_some())
    {
        let key = parse::<usize>(&ray["key"])?;
        if key >= axes.len() {
            return Err("shaft observation outside clip".into());
        }
        marks.push((key, ray));
    }
    if marks.len() < 6
        || !marks.iter().any(|(k, _)| *k < hit)
        || !marks.iter().any(|(k, _)| *k > hit)
    {
        return Ok(axes.to_owned());
    }
    let eye = vector(&view["toward"])?;
    let right = vector(&view["right"])?;
    let up = vector(&view["up"])?;
    let scale = number(&view["scale"])?;
    if length <= 0.075 || !length.is_finite() || scale <= 0. {
        return Err("invalid projected span scale".into());
    }
    let mut delta = vec![None; axes.len()];
    let mut fixed = vec![false; axes.len()];
    for (i, r) in marks {
        fixed[i] = true;
        if i <= start || i == hit {
            continue;
        }
        let pixels = (number(&r["head_x"])? - number(&r["hand_x"])?)
            .hypot(number(&r["head_y"])? - number(&r["hand_y"])?);
        let span = (pixels / (scale * (length - 0.075))).clamp(0.05, 0.997);
        let direction = number(&r["dx"])? * right - number(&r["dy"])? * up;
        let shaft = -axes[i].z_axis;
        let depth = (1. - span * span).sqrt().copysign(shaft.dot(eye));
        delta[i] = Some(span * direction + eye * depth - shaft);
    }
    let ids: Vec<_> = delta
        .iter()
        .enumerate()
        .filter_map(|(i, x)| x.map(|v| (i, v)))
        .collect();
    if ids.is_empty() {
        return Ok(axes.to_owned());
    }
    let mut directions = vec![];
    for (i, frame) in axes.iter().enumerate() {
        let mut d = -frame.z_axis;
        if i > start && i != hit {
            let j = ids.partition_point(|(key, _)| *key < i);
            let (a, x) = ids[j.saturating_sub(1)];
            let (b, y) = ids[j.min(ids.len() - 1)];
            let dist = i.abs_diff(a).min(i.abs_diff(b)) as f64;
            let correction = if a == b {
                x
            } else {
                x.lerp(y, (i - a) as f64 / (b - a) as f64)
            };
            d += correction * 0.77 * (-0.5 * (dist / 1.6).powi(2)).exp();
        }
        directions.push(unit(d)?);
    }
    for i in 1..axes.len().saturating_sub(1) {
        if i <= start || i == hit || fixed[i] || !fixed[i - 1] || !fixed[i + 1] {
            continue;
        }
        let (a, b) = (directions[i - 1], directions[i + 1]);
        if a.dot(b) - a.dot(eye) * b.dot(eye) < -0.47 && a.dot(b) > -0.99 {
            directions[i] = unit(a + b)?;
        }
    }
    Ok(axes
        .iter()
        .zip(directions)
        .map(|(&m, d)| M::from_quat(transport(-m.z_axis, d).0) * m)
        .collect())
}

pub fn smooth_hinge(links: &mut [[V; 3]], strength: f64) -> Result<()> {
    let axes = links
        .iter()
        .map(|p| unit(p[0] + p[1]))
        .collect::<Result<Vec<_>>>()?;
    let mut phase = vec![[0.]; links.len()];
    let mut fixed = vec![false; links.len()];
    for i in 1..links.len() {
        let (q, step) = transport(axes[i - 1], axes[i]);
        let a = q * links[i - 1][2];
        let b = links[i][2];
        phase[i][0] = phase[i - 1][0] + axes[i].dot(a.cross(b)).atan2(a.dot(b));
        if step > PI - 0.001 {
            fixed[i - 1] = true;
            fixed[i] = true;
        }
    }
    let target = smooth_samples(&phase, &fixed, strength)?;
    for (i, row) in links.iter_mut().enumerate() {
        let radius = axes[i].cross(row[0]).length();
        let limit = (0.065 / radius.max(1e-8)).min(0.94);
        let turn = Q::from_axis_angle(axes[i], (target[i][0] - phase[i][0]).clamp(-limit, limit));
        *row = row.map(|p| turn * p);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn curvature_and_pinned_samples() -> Result<()> {
        let data: Vec<_> = (0..10)
            .map(|i| [i as f64, (i % 2) as f64, (i * i) as f64])
            .collect();
        let fixed: Vec<_> = (0..10).map(|i| i < 2 || i == 7).collect();
        let out = smooth_samples(&data, &fixed, 2.)?;
        let curvature = |p: &[[f64; 3]]| {
            p.windows(3)
                .map(|r| {
                    let [a, b, c] = [r[0], r[1], r[2]].map(V::from_array);
                    (a - 2. * b + c).length_squared()
                })
                .sum::<f64>()
        };
        for (i, x) in out.iter().enumerate() {
            if fixed[i] {
                assert_eq!(x, &data[i]);
            }
            assert!((x[0] - i as f64).abs() < 1e-12);
        }
        assert!(curvature(&out) < curvature(&data));
        assert!(smooth_samples(&data, &fixed[..9], 1.).is_err());
        assert!(smooth_samples(&data, &fixed, -1.).is_err());
        assert!(smooth_samples(&data, &fixed, f64::NAN).is_err());
        Ok(())
    }
    #[test]
    fn roll_crosses_branch_cut_and_preserves_pins() -> Result<()> {
        let motion = [0_f64, 10., 20., 12., 4.].map(|d| M::from_rotation_y(d.to_radians()));
        let angles = [160_f64, 169., -163., -179., -160.];
        let frames: Vec<_> = motion
            .into_iter()
            .zip(angles)
            .map(|(m, d)| m * M::from_rotation_z(d.to_radians()))
            .collect();
        let mask = [true, false, true, false, false];
        let result = smooth_twist(&frames, &mask, 2.)?;
        let mut previous = None::<M>;
        for i in 0..frames.len() {
            if mask[i] {
                assert!(result[i].abs_diff_eq(frames[i], 1e-12));
            }
            assert!(result[i].z_axis.abs_diff_eq(frames[i].z_axis, 1e-12));
            assert!((result[i].determinant() - 1.).abs() < 1e-12);
            let local = motion[i].transpose() * result[i];
            if let Some(a) = previous {
                assert!(
                    Q::from_mat3(&(a.transpose() * local))
                        .to_scaled_axis()
                        .length()
                        .to_degrees()
                        < 26.
                );
            }
            previous = Some(local);
        }
        assert!(smooth_twist(&[M::IDENTITY, M::from_rotation_x(PI)], &[true, false], 1.).is_err());
        Ok(())
    }
    #[test]
    fn swivel_keeps_endpoints_and_bounds_motion() -> Result<()> {
        let old = [0., 0.06, 0.07, 1.55, 0.05, 0.04, 0.03].map(|t| {
            [V::new(0.25, 0.10, 0.), V::new(0.20, -0.10, 0.), V::Z]
                .map(|p| M::from_rotation_x(t) * p)
        });
        let mut new = old;
        smooth_hinge(&mut new, 2.)?;
        for (a, b) in old.iter().zip(new) {
            assert!((a[0] + a[1]).abs_diff_eq(b[0] + b[1], 1e-12));
            assert!(a
                .iter()
                .zip(b)
                .all(|(x, y)| (x.length() - y.length()).abs() < 1e-12));
            assert!(a[0].distance(b[0]) <= 0.065);
        }
        let change = |v: &[[V; 3]]| {
            v.windows(2)
                .map(|p| p[1][0].distance_squared(p[0][0]))
                .sum::<f64>()
        };
        assert!(change(&new) < change(&old));
        assert!(new[3][0].distance(old[3][0]) > 0.04);
        Ok(())
    }
    #[test]
    fn span_requires_both_sides_of_strike() -> Result<()> {
        let mut view = json!({"right":[1,0,0],"up":[0,1,0],"toward":[0,0,1],"scale":100});
        let axes = [M::IDENTITY; 10];
        let rays:Vec<_>=(0..10).map(|i|json!({"key":i,"source":"manual","dx":1,"dy":0,"hand_x":25,"hand_y":0,"head_x":95,"head_y":0})).collect();
        for count in [5, 7] {
            assert_eq!(fit_spans(&axes, &view, &rays[..count], 1., 6, 1)?, axes);
        }
        let fitted = fit_spans(&axes, &view, &rays, 1., 6, 1)?;
        for i in [0, 1, 6] {
            assert!(fitted[i].abs_diff_eq(axes[i], 1e-12));
        }
        assert!(fitted.iter().all(|m| (m.determinant() - 1.).abs() < 1e-10));
        assert!(-fitted[4].z_axis.x > 0.5 && fitted[4].z_axis.z > 0.);
        view["scale"] = json!(0);
        assert!(fit_spans(&axes, &view, &rays, 1., 6, 1).is_err());
        Ok(())
    }
}
