//! Unconstrained limited-memory BFGS for the hidden layer. The output weights
//! are re-solved at every objective evaluation, including line search probes.
use super::Result;
use std::collections::VecDeque;

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn add_scaled(x: &mut [f64], a: f64, d: &[f64]) {
    for (v, delta) in x.iter_mut().zip(d) {
        *v += a * delta;
    }
}

struct Pair {
    step: Vec<f64>,
    change: Vec<f64>,
    curvature: f64,
}

fn direction(g: &[f64], history: &VecDeque<Pair>) -> Vec<f64> {
    let mut d = g.to_vec();
    let mut alpha = Vec::with_capacity(history.len());
    for pair in history.iter().rev() {
        let a = dot(&pair.step, &d) / pair.curvature;
        add_scaled(&mut d, -a, &pair.change);
        alpha.push(a);
    }
    if let Some(p) = history.back() {
        let scale = p.curvature / dot(&p.change, &p.change);
        for x in &mut d {
            *x *= scale;
        }
    }
    for (pair, a) in history.iter().zip(alpha.into_iter().rev()) {
        let b = dot(&pair.change, &d) / pair.curvature;
        add_scaled(&mut d, a - b, &pair.step);
    }
    for x in &mut d {
        *x = -*x;
    }
    d
}

#[derive(Clone, Copy)]
struct Point {
    t: f64,
    loss: f64,
    slope: f64,
}

impl Point {
    // A cubic interpolant and a lower-order safeguard between the current
    // minimum and the probe. The interval may be traversed in either direction.
    fn interpolate(self, probe: Point) -> f64 {
        let dt = probe.t - self.t;
        let rise = (probe.loss - self.loss) / dt;
        let theta = self.slope + probe.slope - 3. * rise;
        let gamma = (theta * theta - self.slope * probe.slope).max(0.).sqrt();
        let cubic = (theta + gamma - self.slope) / (2. * gamma + probe.slope - self.slope);
        let fraction = if probe.loss > self.loss {
            let quadratic = 0.5 * self.slope / (self.slope - rise);
            if cubic.abs() < quadratic.abs() {
                cubic
            } else {
                (cubic + quadratic) * 0.5
            }
        } else {
            let secant = self.slope / (self.slope - probe.slope);
            if (1. - cubic).abs() > (1. - secant).abs() {
                cubic
            } else {
                secant
            }
        };
        self.t
            + dt * if fraction.is_finite() {
                fraction.clamp(0.001, 0.999)
            } else {
                0.5
            }
    }
}

/// Match the study budget of 25 updates, 10 correction pairs and 20 line
/// search evaluations. Reaching the update budget is an accepted fit.
pub(super) fn minimize(
    initial: &[f64],
    objective: impl Fn(&[f64]) -> Result<(f64, Vec<f64>)>,
) -> Result<Vec<f64>> {
    minimize_with_limits(initial, 25, 1e-5, 1e7 * f64::EPSILON, objective)
}

pub(crate) fn minimize_with_limits(
    initial: &[f64],
    updates: usize,
    gradient_tolerance: f64,
    loss_tolerance: f64,
    objective: impl Fn(&[f64]) -> Result<(f64, Vec<f64>)>,
) -> Result<Vec<f64>> {
    let mut x = initial.to_vec();
    let (mut value, mut g) = objective(&x)?;
    let mut history = VecDeque::new();
    for i in 0..updates {
        if g.iter().all(|v| v.abs() <= gradient_tolerance) {
            break;
        }
        let d = direction(&g, &history);
        let slope = dot(&d, &g);
        if !slope.is_finite() || slope >= 0. {
            return Err("optimizer lost its descent direction".into());
        }
        let mut t = if i == 0 {
            dot(&d, &d).sqrt().recip()
        } else {
            1.
        };
        let mut low = Point {
            t: 0.,
            loss: value,
            slope,
        };
        let mut other = None;
        let mut accepted = None;
        for _ in 0..20 {
            let mut candidate = x.clone();
            add_scaled(&mut candidate, t, &d);
            let (loss, gradient) = objective(&candidate)?;
            let probe = Point {
                t,
                loss,
                slope: dot(&gradient, &d),
            };
            let sufficient = loss <= value + 1e-3 * t * slope;
            if sufficient && probe.slope.abs() <= -0.9 * slope {
                accepted = Some((candidate, loss, gradient));
                break;
            }
            if !sufficient || loss > low.loss || probe.slope * low.slope < 0. {
                other = Some(probe);
                t = low.interpolate(probe);
            } else if let Some(end) = other {
                low = probe;
                t = low.interpolate(end);
            } else {
                t += 4. * (t - low.t);
                low = probe;
            }
        }
        let Some((next, loss, gradient)) = accepted else {
            return Err("optimizer line search did not converge".into());
        };
        if value - loss <= loss_tolerance * value.abs().max(loss.abs()).max(1.) {
            return Ok(next);
        }
        let step: Vec<_> = next.iter().zip(&x).map(|(a, b)| a - b).collect();
        let change: Vec<_> = gradient.iter().zip(&g).map(|(a, b)| a - b).collect();
        let curvature = dot(&step, &change);
        if curvature > -f64::EPSILON * slope * t {
            if history.len() == 10 {
                history.pop_front();
            }
            history.push_back(Pair {
                step,
                change,
                curvature,
            });
        }
        x = next;
        value = loss;
        g = gradient;
    }
    Ok(x)
}
