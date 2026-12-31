//! Frozen 25–48–32–7 fitting protocol. MT19937 initializes the weights,
//! holds out 10% of training examples and shuffles each epoch. Neither
//! development nor phone data participate in model selection.
use super::*;
use crate::impact::contact::forest::Mt19937;
const SIZE: [usize; 4] = [25, 48, 32, 7];
type Matrix = Vec<Vec<f64>>;
#[derive(Clone)]
struct Block {
    weights: Matrix,
    bias: Vec<f64>,
}
impl Block {
    fn zeros(a: usize, b: usize) -> Self {
        Self {
            weights: vec![vec![0.; b]; a],
            bias: vec![0.; b],
        }
    }
    fn init(a: usize, b: usize, rng: &mut Mt19937) -> Self {
        let width = (6. / (a + b) as f64).sqrt();
        let mut block = Self::zeros(a, b);
        for value in block.weights.iter_mut().flatten().chain(&mut block.bias) {
            let u = ((rng.draw() >> 5) as u64 * 67_108_864 + (rng.draw() >> 6) as u64) as f64
                / 9_007_199_254_740_992.;
            *value = 2. * width * u - width;
        }
        block
    }
    fn forward(&self, batch: &Matrix, activate: bool) -> Matrix {
        batch
            .iter()
            .map(|x| {
                let mut output = self.bias.clone();
                for (row, &a) in self.weights.iter().zip(x) {
                    for (&w, y) in row.iter().zip(&mut output) {
                        *y += a * w;
                    }
                }
                if activate {
                    for y in &mut output {
                        *y = y.max(0.)
                    }
                }
                output
            })
            .collect()
    }
    fn gradient(&self, x: &Matrix, delta: &Matrix) -> Self {
        let mut grad = Self::zeros(self.weights.len(), self.bias.len());
        for (row, d) in x.iter().zip(delta) {
            for (g, &v) in grad.bias.iter_mut().zip(d) {
                *g += v;
            }
            for (out, &v) in grad.weights.iter_mut().zip(row) {
                for (g, &e) in out.iter_mut().zip(d) {
                    *g += v * e;
                }
            }
        }
        for (g, &w) in grad
            .weights
            .iter_mut()
            .flatten()
            .zip(self.weights.iter().flatten())
        {
            *g = (*g + 0.0001 * w) / x.len() as f64;
        }
        for g in &mut grad.bias {
            *g /= x.len() as f64
        }
        grad
    }
    fn backward(&self, x: &Matrix, delta: &Matrix) -> Matrix {
        x.iter()
            .zip(delta)
            .map(|(row, d)| {
                self.weights
                    .iter()
                    .zip(row)
                    .map(|(w, &z)| {
                        if z > 0. {
                            w.iter().zip(d).map(|(x, y)| x * y).sum()
                        } else {
                            0.
                        }
                    })
                    .collect()
            })
            .collect()
    }
    fn all(&mut self) -> impl Iterator<Item = &mut f64> {
        self.weights.iter_mut().flatten().chain(&mut self.bias)
    }
    fn update(&mut self, grad: &mut Self, m: &mut Self, v: &mut Self, step: i32) {
        let rate = 0.001 * (1. - 0.999f64.powi(step)).sqrt() / (1. - 0.9f64.powi(step));
        for (((x, g), m), v) in self.all().zip(grad.all()).zip(m.all()).zip(v.all()) {
            *m = 0.9 * *m + (1. - 0.9) * *g;
            *v = 0.999 * *v + (1. - 0.999) * *g * *g;
            *x -= rate * *m / (v.sqrt() + 1e-8);
        }
    }
}
fn scale<const N: usize>(x: &[[f64; N]]) -> ([f64; N], [f64; N], Matrix) {
    let avg = std::array::from_fn(|j| x.iter().map(|r| r[j]).sum::<f64>() / x.len() as f64);
    let std = std::array::from_fn(|j| {
        let variance = x.iter().map(|r| (r[j] - avg[j]).powi(2)).sum::<f64>() / x.len() as f64;
        if variance < 1e-24 {
            1.
        } else {
            variance.sqrt()
        }
    });
    let z = x
        .iter()
        .map(|r| (0..N).map(|i| (r[i] - avg[i]) / std[i]).collect())
        .collect();
    (avg, std, z)
}
fn subset(x: &Matrix, ids: &[usize]) -> Matrix {
    ids.iter().map(|&i| x[i].clone()).collect()
}
fn quality(truth: &Matrix, pred: &Matrix) -> f64 {
    (0..7)
        .map(|j| {
            let mean = truth.iter().map(|v| v[j]).sum::<f64>() / truth.len() as f64;
            let ss = truth.iter().map(|v| (v[j] - mean).powi(2)).sum::<f64>();
            let err = truth
                .iter()
                .zip(pred)
                .map(|(v, p)| (v[j] - p[j]).powi(2))
                .sum::<f64>();
            if ss > 0. {
                1. - err / ss
            } else {
                f64::from(err == 0.)
            }
        })
        .sum::<f64>()
        / 7.
}
pub(super) fn fit(raw: &[(Input, Output)]) -> Result<(Network, usize)> {
    if raw.len() < 20 {
        return Err("insufficient qualified strikes".into());
    }
    let (input_mean, input_scale, x) = scale(&raw.iter().map(|r| r.0).collect::<Vec<_>>());
    let (output_mean, output_scale, y) = scale(&raw.iter().map(|r| r.1).collect::<Vec<_>>());
    let mut rng = Mt19937::new(22);
    let mut layers: Vec<_> = SIZE
        .windows(2)
        .map(|s| Block::init(s[0], s[1], &mut rng))
        .collect();
    let mut first: Vec<_> = SIZE.windows(2).map(|s| Block::zeros(s[0], s[1])).collect();
    let mut second = first.clone();
    let mut split: Vec<_> = (0..x.len()).collect();
    rng.permute(&mut split);
    let (hold, train) = split.split_at(x.len().div_ceil(10));
    let (vx, vy) = (subset(&x, hold), subset(&y, hold));
    let mut ids = train.to_vec();
    let (mut best, mut score, mut stale, mut steps, mut epochs) =
        (layers.clone(), f64::NEG_INFINITY, 0, 0, 0);
    for epoch in 1..=250 {
        rng.permute(&mut ids);
        for chunk in ids.chunks(200) {
            let mut inputs = vec![subset(&x, chunk)];
            for (k, w) in layers.iter().enumerate() {
                inputs.push(w.forward(&inputs[k], k < 2));
            }
            let mut delta = inputs.pop().unwrap();
            for (r, &i) in delta.iter_mut().zip(chunk) {
                for (e, &actual) in r.iter_mut().zip(&y[i]) {
                    *e -= actual;
                }
            }
            steps += 1;
            for k in (0..3).rev() {
                let mut grad = layers[k].gradient(&inputs[k], &delta);
                if k > 0 {
                    delta = layers[k].backward(&inputs[k], &delta);
                }
                layers[k].update(&mut grad, &mut first[k], &mut second[k], steps);
            }
        }
        let mut pred = vx.clone();
        for (k, w) in layers.iter().enumerate() {
            pred = w.forward(&pred, k < 2)
        }
        let q = quality(&vy, &pred);
        if !q.is_finite() {
            return Err("nonfinite early-stopping score".into());
        }
        epochs = epoch;
        stale = if q < score + 0.0001 { stale + 1 } else { 0 };
        if q > score {
            score = q;
            best.clone_from(&layers);
        }
        if stale > 10 {
            break;
        }
    }
    let (weights, biases) = best.into_iter().map(|b| (b.weights, b.bias)).unzip();
    Ok((
        Network {
            weights,
            biases,
            input_mean,
            input_scale,
            output_mean,
            output_scale,
        },
        epochs,
    ))
}
pub fn fit_archived(root: &Path, destination: &Path) -> Result<Value> {
    let mut seen = BTreeSet::new();
    let training = examples(root, "train", &mut seen)?;
    let dev = examples(root, "dev", &mut seen)?;
    let families: BTreeSet<String> = parse(&read(&root.join("cnn/fit.json"))?["families"])?;
    if families != seen {
        return Err("locator and delivery training partitions disagree".into());
    }
    let (network, epochs) = fit(&training)?;
    let mut median = [0.; 7];
    for (j, d) in median.iter_mut().enumerate() {
        *d = percentile(training.iter().map(|r| r.1[j]).collect(), 0.5)?;
    }
    let mut dev_mae = [0.; 7];
    let mut median_mae = [0.; 7];
    for (x, y) in &dev {
        let p = network.predict(x)?;
        for j in 0..7 {
            dev_mae[j] += (p[j] - y[j]).abs() / dev.len() as f64;
            median_mae[j] += (median[j] - y[j]).abs() / dev.len() as f64;
        }
    }
    fs::create_dir(destination).map_err(error)?;
    let model = destination.join("ClubDelivery.json");
    fs::write(&model, serde_json::to_vec(&network).map_err(error)?).map_err(error)?;
    let report = json!({"train":training.len(),"development":dev.len(),"epochs":epochs,"fields":DELIVERY,
        "median":median,"devMAE":dev_mae,"medianMAE":median_mae,"families":seen,"sha256":rig::pose::digest(&model)?});
    save_json(&destination.join("fit.json"), &report)?;
    Ok(report)
}
