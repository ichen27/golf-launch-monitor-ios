//! Regularized nonlinear least squares. Use the same trust-region solve for
//! the fairway hybrids and architecture study, with their original losses.
use super::{Basis, Input};
use crate::impact::trust::{norm, Quadratic};

type Sample = (Input, f64);

#[derive(Clone, Copy)]
enum Loss {
    Linear,
    Soft(f64),
    Cauchy,
}

impl Loss {
    fn cost(self, e: f64) -> f64 {
        match self {
            Self::Linear => e * e / 2.,
            Self::Soft(s) => s * s * ((e / s).hypot(1.) - 1.),
            Self::Cauchy => 0.5 * (e * e).ln_1p(),
        }
    }
    // J' W r and J' C J. Clip the indefinite part of the Cauchy Hessian
    // to the least-squares curvature floor before regularization.
    fn scale(self, e: f64) -> (f64, f64) {
        match self {
            Self::Linear => (1., 1.),
            Self::Soft(s) => {
                let w = (e / s).hypot(1.).recip();
                (w, w.powi(3).max(f64::EPSILON))
            }
            Self::Cauchy => {
                let w = 1. / (1. + e * e);
                (w, (w * (2. * w - 1.)).max(f64::EPSILON))
            }
        }
    }
}

struct Problem<'a> {
    basis: &'a Basis<'a>,
    rows: &'a [Sample],
    loss: Loss,
    shrink: f64,
    ftol: f64,
    budget: usize,
}

impl Problem<'_> {
    fn quadratic(&self, w: &[f64]) -> Result<Quadratic, String> {
        let mut h: Vec<_> = (0..w.len()).map(|i| vec![0.; i + 1]).collect();
        let mut g = vec![0.; w.len()];
        let mut j = vec![0.; w.len()];
        for (x, y) in self.rows {
            let error = self.basis.model(x, w, Some(&mut j))? - y;
            let (weight, curvature) = self.loss.scale(error);
            for (i, row) in h.iter_mut().enumerate() {
                g[i] += j[i] * error * weight;
                let rate = j[i] * curvature;
                for (v, d) in row.iter_mut().zip(&j) {
                    *v += rate * d;
                }
            }
        }
        for (i, v) in w.iter().enumerate() {
            let e = self.shrink * v;
            let (weight, curvature) = self.loss.scale(e);
            g[i] += self.shrink * e * weight;
            h[i][i] += self.shrink.powi(2) * curvature;
        }
        Ok(Quadratic { h, g })
    }

    fn cost(&self, w: &[f64]) -> Result<f64, String> {
        let mut cost = 0.;
        for (x, y) in self.rows {
            cost += self.loss.cost(self.basis.model(x, w, None)? - y);
        }
        for v in w {
            cost += self.loss.cost(v * self.shrink);
        }
        if !cost.is_finite() {
            return Err("nonfinite ground objective".into());
        }
        Ok(cost)
    }

    // Global L2 follows the scaled Levenberg–Marquardt stopping rules. Each
    // coordinate uses the largest column norm of its augmented Jacobian.
    fn least_squares(&self, w: &mut [f64]) -> Result<(usize, bool), String> {
        let mut old = self.cost(w)?;
        let mut calls = 1;
        let mut scale = vec![1_f64; w.len()];
        let mut radius = 100.;
        let mut alpha = 0.;
        let mut first = true;
        while calls < self.budget {
            let mut q = self.quadratic(w)?;
            for (i, row) in q.h.iter_mut().enumerate() {
                scale[i] = scale[i].max(row[i].sqrt());
                q.g[i] /= scale[i];
                for (v, d) in row.iter_mut().zip(&scale) {
                    *v /= scale[i] * d;
                }
            }
            if q.g.iter().all(|g| g.abs() <= 1e-8 * (2. * old).sqrt()) {
                return Ok((calls, true));
            }
            while calls < self.budget {
                let (step, lambda) = q.lm_step(radius, alpha)?;
                let length = norm(&step);
                if first {
                    radius = radius.min(length);
                }
                let trial: Vec<_> = w
                    .iter()
                    .zip(&step)
                    .zip(&scale)
                    .map(|((&v, s), d)| v + s / d)
                    .collect();
                let next = self.cost(&trial)?;
                calls += 1;
                let gain = if next >= 100. * old {
                    -1.
                } else {
                    1. - next / old
                };
                let predicted = q.reduction(&step) / old;
                let ratio = if predicted > 0. { gain / predicted } else { 0. };
                if ratio <= 0.25 {
                    let slope = 0.5 * (lambda * length * length / old - predicted * 2.);
                    let factor = if next >= 100. * old {
                        0.1
                    } else if gain >= 0. {
                        0.5
                    } else {
                        (0.5 * slope / (slope + 0.5 * gain)).max(0.1)
                    };
                    radius = factor * radius.min(length * 10.);
                    alpha = lambda / factor;
                } else if lambda == 0. || ratio >= 0.75 {
                    radius = 2. * length;
                    alpha = 0.5 * lambda;
                } else {
                    alpha = lambda;
                }
                if ratio >= 1e-4 {
                    w.copy_from_slice(&trial);
                    old = next;
                    first = false;
                }
                let size = w
                    .iter()
                    .zip(&scale)
                    .map(|(v, d)| (v * d).powi(2))
                    .sum::<f64>()
                    .sqrt();
                if (gain.abs() <= self.ftol && predicted <= self.ftol && ratio <= 2.)
                    || radius <= 1e-8 * size
                {
                    return Ok((calls, true));
                }
                if ratio >= 1e-4 {
                    break;
                }
            }
        }
        Ok((calls, false))
    }

    fn optimize(&self, w: &mut [f64]) -> Result<(usize, bool), String> {
        if matches!(self.loss, Loss::Linear) {
            return self.least_squares(w);
        }
        let mut old = self.cost(w)?;
        let mut calls = 1;
        let mut radius = if norm(w) > 0. { norm(w) } else { 1. };
        let mut alpha = 0.;
        while calls < self.budget {
            let q = self.quadratic(w)?;
            if q.g.iter().all(|x| x.abs() < 1e-8) {
                return Ok((calls, true));
            }
            while calls < self.budget {
                let (step, damping) = q.step(radius, alpha)?;
                let trial: Vec<_> = w.iter().zip(&step).map(|(&v, s)| v + s).collect();
                let loss = self.cost(&trial)?;
                calls += 1;
                let gain = old - loss;
                let predicted = q.reduction(&step);
                let ratio = if predicted > 0. { gain / predicted } else { 0. };
                let length = norm(&step);
                let done =
                    (gain < self.ftol * old && ratio > 0.25) || length < 1e-8 * (1e-8 + norm(w));
                if gain > 0. {
                    w.copy_from_slice(&trial);
                    old = loss;
                }
                if done {
                    return Ok((calls, true));
                }
                let previous = radius;
                if ratio < 0.25 {
                    radius = 0.25 * length;
                } else if ratio > 0.75 && length > 0.95 * radius {
                    radius *= 2.;
                }
                alpha = damping * previous / radius;
                if gain > 0. {
                    break;
                }
            }
        }
        Ok((calls, false))
    }
}

pub(super) fn fit(basis: &Basis, rows: &[Sample], w: &mut [f64]) -> Result<(usize, bool), String> {
    let name = basis.name;
    let architecture = name.starts_with("turf_");
    let roll = name.starts_with("conditioned_");
    let loss = match name {
        "global_l2" => Loss::Linear,
        _ if architecture || name.ends_with("_soft") || name.ends_with("_cauchy") => Loss::Soft(1.),
        _ if roll => Loss::Soft(2.),
        _ => Loss::Soft(1.5),
    };
    let mut p = Problem {
        basis,
        rows,
        loss,
        shrink: if matches!(name, "turf_experts" | "turf_skip") {
            3.
        } else {
            2.
        },
        ftol: if architecture { 2e-4 } else { 2e-5 },
        budget: if architecture {
            320
        } else if roll {
            350
        } else {
            175
        },
    };
    let (calls, done) = p.optimize(w)?;
    if name == "conditioned_turf_cauchy" && done {
        p.loss = Loss::Cauchy;
        p.budget = 200;
        let (extra, done) = p.optimize(w)?;
        return Ok((calls + extra, done));
    }
    Ok((calls, done))
}
