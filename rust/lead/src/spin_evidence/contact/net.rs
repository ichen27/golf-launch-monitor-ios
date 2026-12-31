//! Original two-hidden-layer regressor, with a shuffled minibatch Adam step.
//! Use the MT19937 stream for the same initial weights and permutations.
use super::{model::Features, Pair, Result};
use crate::impact::contact::forest::Mt19937;
use std::array::from_fn;

struct Layer<const IN: usize, const OUT: usize> {
    weights: [[f64; OUT]; IN],
    bias: [f64; OUT],
}

impl<const IN: usize, const OUT: usize> Layer<IN, OUT> {
    fn new(rng: &mut Mt19937) -> Self {
        let bound = (6. / (IN + OUT) as f64).sqrt();
        let mut draw = || {
            let x = ((rng.draw() >> 5) as u64) << 26;
            let y = (rng.draw() >> 6) as u64;
            -bound + 2. * bound * ((x | y) as f64 / 9007199254740992.)
        };
        Self {
            weights: from_fn(|_| from_fn(|_| draw())),
            bias: from_fn(|_| draw()),
        }
    }
    fn zero() -> Self {
        Self {
            weights: [[0.; OUT]; IN],
            bias: [0.; OUT],
        }
    }
    fn predict(&self, x: &[f64; IN]) -> [f64; OUT] {
        let mut out = [0.; OUT];
        for (&v, row) in x.iter().zip(&self.weights) {
            for (a, &w) in out.iter_mut().zip(row) {
                *a += v * w;
            }
        }
        for (v, b) in out.iter_mut().zip(self.bias) {
            *v += b;
        }
        out
    }
    fn gradient(&mut self, x: &[f64; IN], delta: &[f64; OUT]) {
        for (w, &v) in self.weights.iter_mut().zip(x) {
            for (g, &d) in w.iter_mut().zip(delta) {
                *g += v * d;
            }
        }
        for (g, &d) in self.bias.iter_mut().zip(delta) {
            *g += d;
        }
    }
    fn relu_backward(&self, x: &[f64; IN], delta: &[f64; OUT]) -> [f64; IN] {
        from_fn(|i| {
            if x[i] <= 0. {
                0.
            } else {
                self.weights[i]
                    .iter()
                    .zip(delta)
                    .map(|(a, b)| a * b)
                    .sum::<f64>()
            }
        })
    }
    fn step(&mut self, gradient: &Self, m: &mut Self, v: &mut Self, n: f64, rate: f64) -> f64 {
        let mut norm = 0.;
        for i in 0..IN {
            for j in 0..OUT {
                let weight = &mut self.weights[i][j];
                norm += *weight * *weight;
                let g = (gradient.weights[i][j] + 0.0001 * *weight) / n;
                adam(weight, &mut m.weights[i][j], &mut v.weights[i][j], g, rate);
            }
        }
        for i in 0..OUT {
            adam(
                &mut self.bias[i],
                &mut m.bias[i],
                &mut v.bias[i],
                gradient.bias[i] / n,
                rate,
            );
        }
        norm
    }
}

fn adam(weight: &mut f64, m: &mut f64, v: &mut f64, g: f64, rate: f64) {
    *m = 0.9 * *m + (1. - 0.9) * g;
    *v = 0.999 * *v + (1. - 0.999) * g * g;
    *weight -= rate * *m / (v.sqrt() + 1e-8);
}

pub(super) struct Network {
    first: Layer<15, 48>,
    second: Layer<48, 24>,
    output: Layer<24, 2>,
}

impl Network {
    fn zero() -> Self {
        Self {
            first: Layer::zero(),
            second: Layer::zero(),
            output: Layer::zero(),
        }
    }
    fn forward(&self, x: &Features) -> ([f64; 48], [f64; 24], Pair) {
        let a = self.first.predict(x).map(|v| v.max(0.));
        let b = self.second.predict(&a).map(|v| v.max(0.));
        (a, b, self.output.predict(&b))
    }
    pub(super) fn predict(&self, x: &Features) -> Pair {
        self.forward(x).2
    }
    pub(super) fn fit(x: &[Features], y: &[Pair], seed: u32) -> Result<Self> {
        let mut rng = Mt19937::new(seed);
        let mut model = Self {
            first: Layer::new(&mut rng),
            second: Layer::new(&mut rng),
            output: Layer::new(&mut rng),
        };
        let mut order = (0..x.len()).collect::<Vec<_>>();
        let (mut m, mut v) = (Self::zero(), Self::zero());
        let (mut best, mut stale, mut t) = (f64::INFINITY, 0, 0);
        for _ in 0..65 {
            rng.permute(&mut order);
            let mut loss = 0.;
            for batch in order.chunks(512) {
                let mut g = Self::zero();
                for &i in batch {
                    let (a, b, prediction) = model.forward(&x[i]);
                    let d: Pair = from_fn(|j| prediction[j] - y[i][j]);
                    loss += 0.25 * (d[0] * d[0] + d[1] * d[1]);
                    let db = model.output.relu_backward(&b, &d);
                    let da = model.second.relu_backward(&a, &db);
                    g.output.gradient(&b, &d);
                    g.second.gradient(&a, &db);
                    g.first.gradient(&x[i], &da);
                }
                t += 1;
                let rate = 0.003 * (1. - 0.999_f64.powi(t)).sqrt() / (1. - 0.9_f64.powi(t));
                let n = batch.len() as f64;
                let norm = model
                    .first
                    .step(&g.first, &mut m.first, &mut v.first, n, rate)
                    + model
                        .second
                        .step(&g.second, &mut m.second, &mut v.second, n, rate)
                    + model
                        .output
                        .step(&g.output, &mut m.output, &mut v.output, n, rate);
                loss += 0.00005 * norm;
            }
            loss /= x.len() as f64;
            if !loss.is_finite() {
                return Err("non-finite neural contact fit".into());
            }
            stale = if loss > best - 0.00002 { stale + 1 } else { 0 };
            best = best.min(loss);
            if stale > 7 {
                break;
            }
        }
        Ok(model)
    }
}
