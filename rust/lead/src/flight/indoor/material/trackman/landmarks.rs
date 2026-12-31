//! Playback constrained by reported landmarks. Times between takeoff,
//! inferred apex and first touchdown are reconstruction, never prediction.
use super::*;
fn clock(x: f64, slope: f64) -> f64 {
    let offset = (slope - 1.) * x * (1. - x);
    (x + offset) / (1. + offset)
}
fn hermite(a: V, b: V, da: V, db: V, dt: f64, s: f64) -> (V, V) {
    let c = 3. * (b - a) - (db + 2. * da) * dt;
    let d = 2. * (a - b) + (da + db) * dt;
    (
        a + s * (dt * da + s * (c + s * d)),
        da + s * (2. * c + 3. * s * d) / dt,
    )
}

// Cubic first derivatives with a known launch derivative and the final
// two intervals on the same cubic (not-a-knot at the penultimate sample).
fn spline(t: &[f64], p: &[V], v: V) -> Vec<V> {
    let h = t.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>();
    let slope = p
        .windows(2)
        .zip(&h)
        .map(|(w, h)| (w[1] - w[0]) / *h)
        .collect::<Vec<_>>();
    let n = t.len();
    let mut upper = vec![0.; n];
    let mut rhs = vec![v; n];
    for i in 1..n - 1 {
        let den = 2. * (h[i - 1] + h[i]) - h[i] * upper[i - 1];
        upper[i] = h[i - 1] / den;
        rhs[i] = (3. * (slope[i - 1] * h[i] + slope[i] * h[i - 1]) - h[i] * rhs[i - 1]) / den;
    }
    let (a, b) = (h[n - 3], h[n - 2]);
    let d = a + b;
    let last = (b * b * slope[n - 3] + (2. * d + b) * a * slope[n - 2]) / d;
    rhs[n - 1] = (last - d * rhs[n - 2]) / (a - d * upper[n - 2]);
    for i in (0..n - 1).rev() {
        rhs[i] = rhs[i] - upper[i] * rhs[i + 1]
    }
    rhs
}
pub fn reconstruct(t: &[f64], p: &[V], v: V, target: &Value) -> Result<Vec<(f64, V)>> {
    let n = t.len();
    if n < 3
        || p.len() != n
        || t[0] != 0.
        || t.iter().any(|x| !x.is_finite())
        || t.windows(2).any(|w| w[0] >= w[1])
        || p[0] != V::ZERO
        || p.iter().any(|q| !q.is_finite())
        || p[n - 1].z.abs() > 1e-8
        || p.windows(2).any(|w| w[0].x >= w[1].x)
        || p[1..n - 1].iter().any(|q| q.z <= 0.)
        || !v.is_finite()
        || v.x <= 0.
        || v.z <= 0.
    {
        return Err("expected an airborne, level flight with a forward launch".into());
    }
    let landing = V::new(number(&target["forward"])?, number(&target["right"])?, 0.);
    let (peak, hang, descent) = (
        number(&target["peak"])?,
        number(&target["hang"])?,
        number(&target["descent"])?,
    );
    if !(landing.x > 0. && peak > 0. && hang > 0. && hang <= 90. && descent > 0. && descent < 90.) {
        return Err("impossible first-flight landmarks".into());
    }
    let slopes = spline(t, p, v);
    let path = |x: f64| {
        let i = t.partition_point(|&k| k <= x).clamp(1, n - 1) - 1;
        let dt = t[i + 1] - t[i];
        hermite(
            p[i],
            p[i + 1],
            slopes[i],
            slopes[i + 1],
            dt,
            (x - t[i]) / dt,
        )
    };
    let duration = t[n - 1];
    let terminal = slopes[n - 1];
    if terminal.x <= 0. || terminal.z >= 0. {
        return Err("expected a descending forward landing".into());
    }
    let (mut lo, mut hi) = (0., duration);
    for _ in 0..60 {
        let mid = (lo + hi) * 0.5;
        if path(mid).1.z > 0. {
            lo = mid
        } else {
            hi = mid
        }
    }
    let top = (lo + hi) * 0.5;
    let apex = hang * (top / duration);
    let scale = peak / path(top).0.z;
    let end = terminal.with_z(-terminal.truncate().length() * descent.to_radians().tan());
    let step = 1e-5_f64.min(apex / 8.).min((hang - apex) / 8.);
    let mut keys = (1..=(hang * FPS) as usize)
        .map(|i| i as f64 / FPS)
        .filter(|&k| k < hang - 1e-9 && (k - apex).abs() > 1e-9)
        .collect::<Vec<_>>();
    if keys.last().is_none_or(|k| hang - k > 2. * step) {
        keys.push(hang - step)
    }
    keys.extend([0., step, apex, hang]);
    keys.sort_by(f64::total_cmp);
    let rate = duration / hang;
    let mut out = Vec::new();
    for (i, &x) in keys.iter().enumerate() {
        let offset = hermite(
            V::ZERO,
            landing - p[n - 1],
            (1. - rate) * v,
            (1. - rate) * end,
            hang,
            x / hang,
        )
        .0;
        let mut q = path(x * rate).0 + offset;
        let z_time = if x <= apex {
            top * clock(x / apex, 1. / (scale * rate))
        } else {
            duration
                - (duration - top)
                    * clock(
                        (hang - x) / (hang - apex),
                        end.z / (terminal.z * scale * rate),
                    )
        };
        q.z = if x == apex {
            peak
        } else {
            path(z_time).0.z * scale
        };
        if i == 0 {
            q = V::ZERO
        } else if i == 1 {
            q = v * x
        } else if i + 1 == keys.len() {
            q = landing
        } else if i + 2 == keys.len() {
            q = landing - end * (hang - x)
        }
        if !q.is_finite() || q.z > peak || ((1..keys.len() - 1).contains(&i) && q.z <= 0.) {
            return Err("inconsistent flight shape and landmarks".into());
        }
        out.push((x, q));
    }
    if out.windows(2).any(|w| {
        let ((a, x), (b, y)) = (w[0], w[1]);
        a >= b || y.x <= x.x || (b <= apex && y.z < x.z) || (a > apex && y.z > x.z)
    }) {
        return Err("inconsistent flight shape and landmarks".into());
    }
    Ok(out)
}
