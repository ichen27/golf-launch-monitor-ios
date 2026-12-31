//! Five-output residual networks. The final input column of each affine
//! map is the intercept. Backpropagation masks each unobserved coordinate.
use super::*;

pub(super) type Network = [Matrix; 3];
const H: usize = 32;

fn dims(name: &str) -> [(usize, usize); 3] {
    if name == "impulse_experts" {
        [(18, 4), (18, 20), (18, 5)]
    } else {
        [(18, H), (H + 1, H), (H + 1, 5)]
    }
}
pub(super) fn validate(name: &str, p: &Network) -> Result<()> {
    for (w, (r, c)) in p.iter().zip(dims(name)) {
        if w.len() != r || w.iter().any(|row| row.len() != c) {
            return Err("invalid contact network shape".into());
        }
    }
    Ok(())
}

fn product<const N: usize>(x: &[f64], w: &Matrix) -> [f64; N] {
    let mut out = [0.; N];
    for (v, row) in x.iter().zip(w) {
        for (o, b) in out.iter_mut().zip(row) {
            *o += v * b;
        }
    }
    out
}

fn outer(x: &[f64], d: &[f64], grad: &mut Matrix) {
    for (v, row) in x.iter().zip(grad) {
        for (o, b) in row.iter_mut().zip(d) {
            *o += v * b;
        }
    }
}

fn propagate(w: &[f64], d: &[f64]) -> f64 {
    w.iter().zip(d).map(|(a, b)| a * b).sum()
}

fn forward(
    name: &str,
    [a, b, c]: &Network,
    x: &Features,
    gradient: Option<&mut Network>,
    loss: impl FnOnce(Launch) -> Launch,
) -> Launch {
    if name == "impulse_experts" {
        let mut gate = product::<4>(x, a);
        let high = gate.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        gate = gate.map(|v| (v - high).exp());
        let sum = gate.iter().sum::<f64>();
        gate = gate.map(|v| v / sum);
        let experts = product::<20>(x, b);
        let mut mixed = [0.; 5];
        for (g, row) in gate.iter().zip(experts.as_chunks::<5>().0) {
            for (m, y) in mixed.iter_mut().zip(row) {
                *m += g * y;
            }
        }
        let shared = product::<5>(x, c);
        let y = from_fn(|j| shared[j] + mixed[j]);
        if let Some([da, db, dc]) = gradient {
            let d = loss(y);
            let dg: [f64; 4] = from_fn(|k| {
                gate[k]
                    * (0..5)
                        .map(|j| d[j] * (experts[k * 5 + j] - mixed[j]))
                        .sum::<f64>()
            });
            let de: [f64; 20] = from_fn(|j| gate[j / 5] * d[j % 5]);
            outer(x, &dg, da);
            outer(x, &de, db);
            outer(x, &d, dc);
        }
        return y;
    }
    let skip = name == "impulse_resnet";
    let mut h = [1.; H + 1];
    h[..H].copy_from_slice(&product::<H>(x, a).map(f64::tanh));
    let g = product::<H>(&h, b).map(f64::tanh);
    let mut out = [1.; H + 1];
    for j in 0..H {
        out[j] = g[j] + if skip { h[j] } else { 0. };
    }
    let y = product::<5>(&out, c);
    if let Some([da, db, dc]) = gradient {
        let error = loss(y);
        let d: [f64; H] = from_fn(|i| propagate(&c[i], &error));
        let dg: [f64; H] = from_fn(|i| d[i] * (1. - g[i] * g[i]));
        let dh: [f64; H] = from_fn(|i| {
            (propagate(&b[i], &dg) + if skip { d[i] } else { 0. }) * (1. - h[i] * h[i])
        });
        outer(x, &dh, da);
        outer(&h, &dg, db);
        outer(&out, &error, dc);
    }
    y
}

pub(super) fn predict(name: &str, p: &Network, x: &Features) -> Launch {
    forward(name, p, x, None, |v| v)
}

fn init(name: &str, rng: &mut random::Rng) -> Network {
    dims(name).map(|(r, c)| {
        let scale = 0.5 / (r as f64).sqrt();
        (0..r)
            .map(|_| (0..c).map(|_| rng.normal() * scale).collect())
            .collect()
    })
}

fn zeros(name: &str) -> Network {
    dims(name).map(|(r, c)| vec![vec![0.; c]; r])
}

pub(super) fn fit(name: &str, x: &[Features], y: &[Launch], seed: u64) -> Network {
    let mut rng = random::Rng::new(seed);
    let (epochs, penalty) = if name == "impulse_experts" {
        (100, 0.04)
    } else {
        (200, 0.004)
    };
    let mut params = init(name, &mut rng);
    let mut mean = zeros(name);
    let mut square = zeros(name);
    let mut grad = zeros(name);
    let mut step = 0;
    for epoch in 0..epochs {
        let rate = 0.009 / (1. + epoch as f64 / 50.);
        for batch in rng.permutation(x.len()).chunks(256) {
            for row in grad.iter_mut().flatten() {
                row.fill(0.);
            }
            for &i in batch {
                forward(name, &params, &x[i], Some(&mut grad), |pred| {
                    from_fn(|j| {
                        if !y[i][j].is_finite() {
                            return 0.;
                        }
                        let err = pred[j] - y[i][j];
                        err / (0.16 + err * err).sqrt() / batch.len() as f64
                    })
                });
            }
            step += 1;
            let m_scale = 1. - 0.9f64.powi(step);
            let v_scale = 1. - 0.999f64.powi(step);
            for (((pr, mr), vr), gr) in params
                .iter_mut()
                .flatten()
                .zip(mean.iter_mut().flatten())
                .zip(square.iter_mut().flatten())
                .zip(grad.iter().flatten())
            {
                for (((p, m), v), g) in pr.iter_mut().zip(mr).zip(vr).zip(gr) {
                    let d = g + penalty * *p;
                    *m = 0.9 * *m + 0.1 * d;
                    *v = 0.999 * *v + 0.001 * d * d;
                    *p -= rate * (*m / m_scale) / ((*v / v_scale).sqrt() + 1e-8);
                }
            }
        }
    }
    params
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gradients_match_directional_derivatives() {
        let mut rng = random::Rng::new(91);
        let x: Vec<_> = (0..7).map(|_| from_fn(|_| rng.normal())).collect();
        let d: Vec<Launch> = (0..7).map(|_| from_fn(|_| rng.normal())).collect();
        for name in ["impulse_mlp", "impulse_resnet", "impulse_experts"] {
            let p = init(name, &mut rng);
            let mut grad = zeros(name);
            for (f, &e) in x.iter().zip(&d) {
                forward(name, &p, f, Some(&mut grad), |_| e);
            }
            for i in 0..3 {
                let dir = init(name, &mut rng);
                let step = |a: f64| {
                    let mut moved = p.clone();
                    for (v, t) in moved[i].iter_mut().flatten().zip(dir[i].iter().flatten()) {
                        *v += a * t;
                    }
                    x.iter()
                        .zip(&d)
                        .map(|(f, e)| propagate(&predict(name, &moved, f), e))
                        .sum::<f64>()
                };
                let actual = (step(1e-6) - step(-1e-6)) / 2e-6;
                let expected = grad[i]
                    .iter()
                    .zip(&dir[i])
                    .map(|(a, b)| propagate(a, b))
                    .sum::<f64>();
                assert!((expected - actual).abs() < 1e-7, "{name} layer {i}");
            }
        }
    }
}
