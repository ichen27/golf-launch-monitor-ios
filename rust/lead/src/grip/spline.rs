//! Interpolate translation with not-a-knot end conditions. For orientation,
//! interpolate short relative rotations in each interval's local frame and
//! match body angular velocity and acceleration at interior knots.
use super::{Result, Sample, Q, V};
use glam::DMat3 as Matrix;

const I: Matrix = Matrix::IDENTITY;
const ZERO: Matrix = Matrix::ZERO;

#[derive(Clone, Copy)]
struct Row {
    left: Matrix,
    center: Matrix,
    right: Matrix,
    rhs: V,
}

fn solve(mut rows: Vec<Row>) -> Result<Vec<V>> {
    // Block-tridiagonal elimination keeps memory and arithmetic linear.
    let mut previous = Row {
        left: ZERO,
        center: I,
        right: ZERO,
        rhs: V::ZERO,
    };
    for row in &mut rows {
        let inv = (row.center - row.left * previous.right).inverse();
        row.right = inv * row.right;
        row.rhs = inv * (row.rhs - row.left * previous.rhs);
        previous = *row;
    }
    let mut next = V::ZERO;
    for row in rows.iter_mut().rev() {
        row.rhs -= row.right * next;
        next = row.rhs;
        if !next.is_finite() {
            return Err("Singular grip interpolation".into());
        }
    }
    Ok(rows.into_iter().map(|row| row.rhs).collect())
}

fn translation(h: &[f64], p: &[V]) -> Result<Vec<V>> {
    let secant: Vec<_> = p
        .windows(2)
        .zip(h)
        .map(|(pair, &dt)| (pair[1] - pair[0]) / dt)
        .collect();
    // The end segments each share their neighbor's third derivative.
    let end = |i: usize, j: usize| {
        let span = h[i] + h[j];
        (((h[i] + 2.0 * span) * h[j]) * secant[i] + h[i].powi(2) * secant[j]) / span
    };
    let mut rows = vec![Row {
        left: ZERO,
        center: h[1] * I,
        right: (h[0] + h[1]) * I,
        rhs: end(0, 1),
    }];
    let last = h.len() - 1;
    for i in 1..=last {
        let (a, b) = (h[i - 1], h[i]);
        rows.push(Row {
            left: b * I,
            center: 2.0 * (a + b) * I,
            right: a * I,
            rhs: 3.0 * (b * secant[i - 1] + a * secant[i]),
        });
    }
    rows.push(Row {
        left: (h[last - 1] + h[last]) * I,
        center: h[last - 1] * I,
        right: ZERO,
        rhs: end(last, last - 1),
    });
    solve(rows)
}

// Right Jacobian of the rotation exponential, and its derivative along
// velocity applied to that velocity. Use series near the identity.
fn rotation_rate(r: V, v: V) -> (Matrix, V) {
    let s = r.length_squared();
    let (a, b, da, db) = if s < 0.01 {
        (
            0.5 + s * (-1.0 / 24.0 + s * (1.0 / 720.0 - s / 40320.0)),
            1.0 / 6.0 + s * (-1.0 / 120.0 + s * (1.0 / 5040.0 - s / 362880.0)),
            -1.0 / 12.0 + s * (1.0 / 180.0 - s / 6720.0),
            -1.0 / 60.0 + s * (1.0 / 1260.0 - s / 60480.0),
        )
    } else {
        let x = s.sqrt();
        let (sin, cos) = x.sin_cos();
        let a = (1.0 - cos) / s;
        let b = (x - sin) / (x * s);
        (a, b, (sin / x - 2.0 * a) / s, (a - 3.0 * b) / s)
    };
    let k = Matrix::from_cols(r.cross(V::X), r.cross(V::Y), r.cross(V::Z));
    let cross = r.cross(v);
    let correction = r.dot(v) * (db * r.cross(cross) - da * cross) + b * v.cross(cross);
    (I - a * k + b * k * k, correction)
}

fn body_rates(h: &[f64], rot: &[V], jac: &[Matrix], inv: &[Matrix]) -> Result<Vec<V>> {
    let mut w: Vec<_> = rot.iter().zip(h).map(|(&r, &dt)| r / dt).collect();
    w.push(*w.last().unwrap());
    let fixed = |v| Row {
        left: ZERO,
        center: I,
        right: ZERO,
        rhs: v,
    };
    for _ in 0..20 {
        let mut rows = vec![fixed(w[0])];
        for i in 1..h.len() {
            let (a, b) = (h[i - 1].recip(), h[i].recip());
            let (_, correction) = rotation_rate(rot[i - 1], inv[i - 1] * w[i]);
            rows.push(Row {
                left: 2.0 * a * jac[i - 1],
                center: 4.0 * (a + b) * I,
                right: 2.0 * b * inv[i],
                rhs: 6.0 * (a * a * rot[i - 1] + b * b * rot[i]) - correction,
            });
        }
        rows.push(fixed(w[h.len()]));
        let next = solve(rows)?;
        if next
            .iter()
            .zip(&w)
            .all(|(x, y)| x.distance(*y) <= 1e-10 * (1.0 + x.length()))
        {
            return Ok(next);
        }
        w = next;
    }
    Err("Grip rotation interpolation did not converge".into())
}

pub(super) struct Segment {
    pub h: f64,
    pub start: V,
    pub end: V,
    q: Q,
    rate: V,
    quadratic: V,
    cubic: V,
    a0: V,
    a1: V,
}

impl Segment {
    // Fraction of this sample interval, body to world rotation, world
    // angular velocity, and the grip's translational acceleration.
    pub fn at(&self, u: f64) -> (Q, V, V) {
        let r = u * (self.rate + u * (self.quadratic + u * self.cubic));
        let v = (self.rate + u * (2.0 * self.quadratic + 3.0 * u * self.cubic)) / self.h;
        let q = self.q * Q::from_scaled_axis(r);
        let omega = q * (rotation_rate(r, v).0 * v);
        (q, omega, self.a0.lerp(self.a1, u))
    }
}

pub(super) fn segments(data: &[Sample]) -> Result<Vec<Segment>> {
    let h: Vec<_> = data.windows(2).map(|s| s[1][0] - s[0][0]).collect();
    let positions: Vec<_> = data.iter().map(|s| V::from_slice(&s[1..4])).collect();
    let q: Vec<_> = data
        .iter()
        .map(|s| Q::from_slice(&s[4..]).normalize())
        .collect();
    let rot: Vec<_> = q
        .windows(2)
        .map(|pair| {
            let relative = pair[0].conjugate() * pair[1];
            let short = if relative.w < 0.0 {
                -relative
            } else {
                relative
            };
            short.to_scaled_axis()
        })
        .collect();
    let velocity = translation(&h, &positions)?;
    let jac: Vec<_> = rot.iter().map(|r| rotation_rate(*r, V::ZERO).0).collect();
    let inv: Vec<_> = jac.iter().map(|m| m.inverse()).collect();
    let w = body_rates(&h, &rot, &jac, &inv)?;
    Ok(h.into_iter()
        .enumerate()
        .map(|(i, h)| {
            let (start, end) = (velocity[i], velocity[i + 1]);
            let slope = (positions[i + 1] - positions[i]) / h;
            let rate = h * w[i];
            let out = h * (inv[i] * w[i + 1]);
            Segment {
                h,
                start,
                end,
                q: q[i],
                rate,
                quadratic: 3.0 * rot[i] - 2.0 * rate - out,
                cubic: rate + out - 2.0 * rot[i],
                a0: (6.0 * slope - 4.0 * start - 2.0 * end) / h,
                a1: (-6.0 * slope + 2.0 * start + 4.0 * end) / h,
            }
        })
        .collect())
}
