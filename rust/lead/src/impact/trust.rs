//! Positive definite trust-region subproblems shared by air and ground calibration.
use super::kernel;
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
pub(crate) fn norm(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

pub(crate) struct Quadratic {
    pub(crate) h: Vec<Vec<f64>>,
    pub(crate) g: Vec<f64>,
}
impl Quadratic {
    fn solve(&self, alpha: f64, rhs: &[f64]) -> Result<Vec<f64>, String> {
        let mut matrix = self.h.clone();
        for (i, row) in matrix.iter_mut().enumerate() {
            row[i] += alpha;
        }
        let mut b = rhs.iter().map(|&v| [v]).collect::<Vec<_>>();
        kernel::solve(matrix, &mut b)?;
        Ok(b.into_iter().map(|v| v[0]).collect())
    }

    // Moré's trust-region step. A shifted solve gives both the step and
    // the derivative of its length, without storing the full Jacobian.
    pub(crate) fn step(&self, radius: f64, mut alpha: f64) -> Result<(Vec<f64>, f64), String> {
        let rhs: Vec<_> = self.g.iter().map(|v| -v).collect();
        let mut step = self.solve(0., &rhs)?;
        let mut length = norm(&step);
        if length <= radius {
            return Ok((step, 0.));
        }
        let mut hi = norm(&rhs) / radius;
        let derivative = dot(&step, &self.solve(0., &step)?) / length;
        let mut lo = (length - radius) / derivative;
        for _ in 0..10 {
            if alpha < lo || alpha > hi {
                alpha = (0.001 * hi).max((lo * hi).sqrt());
            }
            step = self.solve(alpha, &rhs)?;
            length = norm(&step);
            let difference = length - radius;
            let derivative = dot(&step, &self.solve(alpha, &step)?) / length;
            if difference < 0. {
                hi = alpha;
            }
            let correction = difference / derivative;
            lo = lo.max(alpha + correction);
            alpha += length * correction / radius;
            if difference.abs() < 0.01 * radius {
                break;
            }
        }
        step = self.solve(alpha, &rhs)?;
        length = norm(&step);
        for v in &mut step {
            *v = *v * radius / length;
        }
        Ok((step, alpha))
    }

    pub(crate) fn reduction(&self, step: &[f64]) -> f64 {
        let mut value = dot(&self.g, step);
        for (i, row) in self.h.iter().enumerate() {
            let cross = dot(&row[..i], step);
            value += step[i] * (cross + 0.5 * step[i] * row[i]);
        }
        -value
    }

    // The legacy squared-loss fit uses the looser Levenberg–Marquardt
    // boundary criterion and carries its multiplier between iterations.
    pub(super) fn lm_step(&self, radius: f64, mut lambda: f64) -> Result<(Vec<f64>, f64), String> {
        let rhs: Vec<_> = self.g.iter().map(|v| -v).collect();
        let mut p = self.solve(0., &rhs)?;
        let length = norm(&p);
        if length <= radius * 1.1 {
            return Ok((p, 0.));
        }
        let correction = |p: &[f64], alpha: f64| -> Result<f64, String> {
            let len = norm(p);
            Ok((len - radius) * len.powi(2) / (radius * dot(p, &self.solve(alpha, p)?)))
        };
        let mut low = correction(&p, 0.)?;
        let mut high = norm(&rhs) / radius;
        lambda = lambda.max(low).min(high);
        for iter in 0..10 {
            p = self.solve(lambda, &rhs)?;
            let excess = norm(&p) - radius;
            if excess.abs() <= radius * 0.1 || iter == 9 {
                break;
            }
            if excess > 0. {
                low = low.max(lambda);
            } else {
                high = high.min(lambda);
            }
            lambda = (lambda + correction(&p, lambda)?).max(low).min(high);
        }
        Ok((p, lambda))
    }
}

/// Bounded regression for flight, delivery and camera calibration. The
/// archivable seven-parameter study has a fixed finite-difference step.
/// The five-parameter control uses a bounded, relative two-point difference.
pub(crate) struct Bounded<const N: usize> {
    pub(crate) low: [f64; N],
    pub(crate) high: [f64; N],
    pub(crate) units: [f64; N],
    pub(crate) delta: Option<f64>,
    pub(crate) ftol: f64,
}

fn objective(r: &[f64]) -> f64 {
    r.iter().map(|x| x.hypot(1.) - 1.).sum()
}

impl<const N: usize> Bounded<N> {
    fn bound(&self, p: [f64; N], step: [f64; N]) -> [f64; N] {
        std::array::from_fn(|i| {
            if step[i] > 0. {
                (self.high[i] - p[i]) / step[i]
            } else if step[i] < 0. {
                (self.low[i] - p[i]) / step[i]
            } else {
                f64::INFINITY
            }
        })
    }

    fn first(bounds: [f64; N]) -> f64 {
        bounds.into_iter().fold(f64::INFINITY, f64::min)
    }

    // Minimize the local quadratic on a line segment in scaled coordinates.
    fn line_minimum(
        q: &Quadratic,
        origin: [f64; N],
        direction: [f64; N],
        lo: f64,
        hi: f64,
    ) -> [f64; N] {
        let mut slope = 0.;
        let mut curvature = 0.;
        for (i, row) in q.h.iter().enumerate() {
            slope += direction[i] * (q.g[i] + row[i] * origin[i]);
            curvature += row[i] * direction[i] * direction[i];
            for j in 0..i {
                slope += row[j] * (direction[i] * origin[j] + origin[i] * direction[j]);
                curvature += 2. * row[j] * direction[i] * direction[j];
            }
        }
        let t = (-slope / curvature).clamp(lo, hi);
        std::array::from_fn(|i| origin[i] + t * direction[i])
    }

    fn constrained_step(
        &self,
        q: &Quadratic,
        p: [f64; N],
        scale: [f64; N],
        step: [f64; N],
        radius: f64,
        theta: f64,
    ) -> [f64; N] {
        let unscale = |d: [f64; N]| -> [f64; N] { std::array::from_fn(|i| d[i] * scale[i]) };
        let bounds = self.bound(p, unscale(step));
        let hit = Self::first(bounds);
        if hit >= 1. {
            return step;
        }
        let edge = step.map(|d| d * hit);
        let mut best = edge.map(|d| d * theta);
        let edge_position = std::array::from_fn(|i| p[i] + edge[i] * scale[i]);
        // Compare a shortened step, the reflection at the first physical bound,
        // and scaled steepest descent. Clipping each coordinate changes the fit.
        let reflect: [f64; N] =
            std::array::from_fn(|i| if bounds[i] == hit { -step[i] } else { step[i] });
        let a = reflect.iter().map(|d| d * d).sum::<f64>();
        let b = reflect.iter().zip(edge).map(|(d, x)| x * d).sum::<f64>();
        let c = edge.iter().map(|d| d * d).sum::<f64>() - radius * radius;
        let disk = ((b * b - a * c).max(0.).sqrt() - b) / a;
        let limit = Self::first(self.bound(edge_position, unscale(reflect)));
        let stride = limit.min(disk);
        if stride > 0. {
            let lo = (1. - theta) * hit / stride;
            let hi = if stride == limit { theta * limit } else { disk };
            if lo <= hi {
                let candidate = Self::line_minimum(q, edge, reflect, lo, hi);
                if q.reduction(&candidate) > q.reduction(&best) {
                    best = candidate;
                }
            }
        }
        let descent: [f64; N] = std::array::from_fn(|i| -q.g[i]);
        let disk = radius / norm(&descent);
        let limit = Self::first(self.bound(p, unscale(descent)));
        let hi = if limit < disk { theta * limit } else { disk };
        let candidate = Self::line_minimum(q, [0.; N], descent, 0., hi);
        if q.reduction(&candidate) > q.reduction(&best) {
            candidate
        } else {
            best
        }
    }

    // Soft-L1 trust-region Gauss-Newton, scaled by distance to the active
    // parameter bounds. The numerical Jacobian differentiates the actual
    // integrator, including its first-contact interpolation and peak search.
    pub(super) fn fit(
        &self,
        p: [f64; N],
        residual: impl Fn([f64; N]) -> Result<Vec<f64>, String>,
    ) -> Result<[f64; N], String> {
        self.fit_with_limit(p, 45, residual)
    }

    pub(crate) fn fit_with_limit(
        &self,
        p: [f64; N],
        max_evaluations: usize,
        residual: impl Fn([f64; N]) -> Result<Vec<f64>, String>,
    ) -> Result<[f64; N], String> {
        let (result, converged) = self.fit_status(p, max_evaluations, residual)?;
        if converged {
            Ok(result)
        } else {
            Err("air coefficient fit exhausted its evaluation budget".into())
        }
    }

    /// A low trajectory can still test a ground-contact hypothesis after
    /// the initial airborne fit exhausts its budget.
    pub(crate) fn fit_status(
        &self,
        p: [f64; N],
        max_evaluations: usize,
        residual: impl Fn([f64; N]) -> Result<Vec<f64>, String>,
    ) -> Result<([f64; N], bool), String> {
        self.fit_loss(p, max_evaluations, residual, false)
    }

    /// Ordinary least squares for the manually weighted portrait landmarks.
    /// Keep the historic robust flight loss on its separate entry point.
    pub(crate) fn fit_linear(
        &self,
        p: [f64; N],
        max_evaluations: usize,
        residual: impl Fn([f64; N]) -> Result<Vec<f64>, String>,
    ) -> Result<[f64; N], String> {
        let (answer, done) = self.fit_loss(p, max_evaluations, residual, true)?;
        if done {
            Ok(answer)
        } else {
            Err("least squares exhausted its evaluation budget".into())
        }
    }

    fn fit_loss(
        &self,
        mut p: [f64; N],
        max_evaluations: usize,
        residual: impl Fn([f64; N]) -> Result<Vec<f64>, String>,
        linear: bool,
    ) -> Result<([f64; N], bool), String> {
        let cost_of = |r: &[f64]| {
            if linear {
                0.5 * dot(r, r)
            } else {
                objective(r)
            }
        };
        let mut r = residual(p)?;
        if r.is_empty() || r.iter().any(|x| !x.is_finite()) {
            return Err("expected finite flight residuals".into());
        }
        let mut cost = cost_of(&r);
        let mut radius = 0.;
        let mut alpha = 0.;
        let mut evaluations = 1;
        while evaluations < max_evaluations {
            let mut jac = Vec::with_capacity(N);
            for i in 0..N {
                let mut probe = p;
                let increment = if let Some(h) = self.delta {
                    probe[i] += h;
                    h
                } else {
                    let h = f64::EPSILON.sqrt() * p[i].abs().max(1.);
                    probe[i] += if p[i] + h > self.high[i] { -h } else { h };
                    probe[i] - p[i]
                };
                let mut values = residual(probe)?;
                for (v, b) in values.iter_mut().zip(&r) {
                    *v = (*v - b) / increment;
                }
                jac.push(values);
            }
            let mut normal = [[0.; N]; N];
            let mut gradient = [0.; N];
            for (k, &e) in r.iter().enumerate() {
                let w = if linear { 1. } else { e.hypot(1.).recip() };
                let curvature = w.powi(3);
                for i in 0..N {
                    gradient[i] += e * w * jac[i][k];
                    for j in 0..=i {
                        normal[i][j] += curvature * jac[i][k] * jac[j][k];
                    }
                }
            }
            let scale: [f64; N] = std::array::from_fn(|i| {
                let distance = if gradient[i] < 0. {
                    self.high[i] - p[i]
                } else {
                    p[i] - self.low[i]
                };
                (self.units[i] * distance.max(1e-14)).sqrt()
            });
            let g: [f64; N] = std::array::from_fn(|i| scale[i] * gradient[i]);
            let mut h: Vec<_> = (0..N)
                .map(|i| {
                    (0..=i)
                        .map(|j| scale[i] * normal[i][j] * scale[j])
                        .collect::<Vec<_>>()
                })
                .collect();
            for i in 0..N {
                h[i][i] += gradient[i].abs() * self.units[i];
                // With no spin every lift derivative vanishes. Pin unobserved
                // directions at their initial values so the rest can still fit.
                if h[i][i] == 0. {
                    h[i][i] = 1.;
                }
            }
            let optimality = (0..N)
                .map(|i| gradient[i].abs() * scale[i].powi(2) / self.units[i])
                .fold(0., f64::max);
            if optimality < 1e-8 {
                return Ok((p, true));
            }
            if evaluations == 1 {
                radius = norm(&std::array::from_fn::<_, N, _>(|i| p[i] / scale[i]));
            }
            let theta = 0.995_f64.max(1. - optimality);
            let q = Quadratic { h, g: g.to_vec() };
            while evaluations < max_evaluations {
                let (proposed, damping) = q.step(radius, alpha)?;
                let step = self.constrained_step(
                    &q,
                    p,
                    scale,
                    proposed.try_into().unwrap(),
                    radius,
                    theta,
                );
                let size = norm(&step);
                let reduction = q.reduction(&step);
                let candidate: [f64; N] = std::array::from_fn(|i| {
                    (p[i] + scale[i] * step[i])
                        .clamp(self.low[i].next_up(), self.high[i].next_down())
                });
                let displacement: [f64; N] = std::array::from_fn(|i| candidate[i] - p[i]);
                let next = residual(candidate)?;
                evaluations += 1;
                let updated = cost_of(&next);
                let gain = cost - updated;
                let ratio = if reduction > 0. { gain / reduction } else { 0. };
                let done = (gain < self.ftol * cost && ratio > 0.25)
                    || norm(&displacement) < 1e-8 * (1e-8 + norm(&p));
                let previous = radius;
                if ratio < 0.25 {
                    radius = 0.25 * size;
                } else if ratio > 0.75 && size > 0.95 * radius {
                    radius *= 2.;
                }
                alpha = damping * previous / radius;
                if gain > 0. {
                    p = candidate;
                    cost = updated;
                    r = next;
                }
                if done {
                    return Ok((p, true));
                }
                if gain > 0. {
                    break;
                }
            }
        }
        Ok((p, false))
    }
}

#[test]
fn linear_mean_and_robust_outlier_control() -> Result<(), String> {
    let b = Bounded {
        low: [-10.],
        high: [20.],
        units: [1.],
        delta: None,
        ftol: 1e-10,
    };
    let residual = |[x]: [f64; 1]| Ok(vec![x, x, x - 9.]);
    let [mean] = b.fit_linear([2.], 50, residual)?;
    let [robust] = b.fit_with_limit([2.], 50, residual)?;
    assert!((mean - 3.).abs() < 1e-6);
    // Soft-L1 stationarity: sum e/sqrt(1+e^2) = 0.
    assert!(
        (2. * robust / robust.hypot(1.) + (robust - 9.) / (robust - 9.).hypot(1.)).abs() < 1e-5
    );
    Ok(())
}
