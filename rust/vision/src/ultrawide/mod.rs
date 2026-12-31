//! Original Ultra Wide Lead experiment, via the native LibTorch runtime.
//! It predicts image components. Launch remains the responsibility of the
//! native camera geometry solver. Nothing here installs or promotes a model.
use crate::Result;
use lead::venue::ultrawide::samples::{self, Data, Dataset, Examples, Input};
use serde_json::{json, Value};
use std::path::Path;
use tch::{
    nn::{self, OptimizerConfig},
    Device, Kind, Reduction, Tensor,
};

struct Layer {
    weight: Tensor,
    bias: Tensor,
}
impl Layer {
    fn new(p: nn::Path<'_>, shape: &[i64]) -> Self {
        // Match the original parameter order and fan-in bounds for both
        // convolution and affine layers, including the bias.
        let span = 1. / (shape[1..].iter().product::<i64>() as f64).sqrt();
        let init = nn::Init::Uniform {
            lo: -span,
            up: span,
        };
        Self {
            weight: p.var("weight", shape, init),
            bias: p.var("bias", &shape[..1], init),
        }
    }
    fn dense(&self, x: &Tensor) -> Tensor {
        x.linear(&self.weight, Some(&self.bias))
    }
    fn export(&self) -> Result<Value> {
        let w = if self.weight.dim() == 3 {
            self.weight.transpose(1, 2)
        } else {
            self.weight.shallow_clone()
        };
        Ok(
            json!({"weights":Vec::<f32>::try_from(w.flatten(0,-1))?,"bias":Vec::<f32>::try_from(&self.bias)?}),
        )
    }
}
struct Network {
    variables: nn::VarStore,
    temporal: Layer,
    first: Layer,
    second: Layer,
    output: Layer,
}
impl Network {
    fn new() -> Self {
        let variables = nn::VarStore::new(Device::Cpu);
        let root = variables.root();
        Self {
            temporal: Layer::new(&root / "temporal", &[12, 15, 3]),
            first: Layer::new(&root / "first", &[48, 64]),
            second: Layer::new(&root / "second", &[32, 48]),
            output: Layer::new(&root / "output", &[8, 32]),
            variables,
        }
    }
    fn predict(&self, x: &Tensor, training: bool) -> Tensor {
        let rays = x.narrow(1, 28, 75).reshape([-1, 5, 15]).transpose(1, 2);
        let features = rays
            .conv1d(
                &self.temporal.weight,
                Some(&self.temporal.bias),
                [1],
                [0],
                [1],
                1,
            )
            .relu()
            .transpose(1, 2)
            .flatten(1, -1);
        let combined = Tensor::cat(&[x.narrow(1, 0, 28), features], 1);
        let hidden = self.first.dense(&combined).relu().dropout(0.08, training);
        self.output.dense(&self.second.dense(&hidden).relu())
    }
    fn export(&self, mean: &Input, scale: &Input) -> Result<Value> {
        Ok(
            json!({"schema":"dimple-lead-temporal-1","mean":mean.as_slice(),"scale":scale.as_slice(),
            "temporal":self.temporal.export()?,"first":self.first.export()?,"second":self.second.export()?,"output":self.output.export()?,
            "ballThreshold":0.38,"clubThreshold":0.38}),
        )
    }
}

/// Tie the five 15-feature radial profiles to a shared physical scale.
pub fn normalize(x: &[Input]) -> Result<(Input, Input)> {
    if x.is_empty() || !x.iter().flatten().all(|v| v.is_finite()) {
        return Err("expected finite camera features".into());
    }
    let mut mean = [0f32; 103];
    let mut var = [0f32; 103];
    let index = |k: usize| if k < 28 { k } else { 28 + (k - 28) % 15 };
    let count = |j: usize| {
        if j < 28 {
            x.len() as f32
        } else {
            (x.len() * 5) as f32
        }
    };
    for row in x {
        for (k, &v) in row.iter().enumerate() {
            mean[index(k)] += v;
        }
    }
    for (k, v) in mean.iter_mut().enumerate() {
        *v /= count(k);
    }
    for row in x {
        for (k, &v) in row.iter().enumerate() {
            let j = index(k);
            var[j] += (v - mean[j]).powi(2);
        }
    }
    let scale = std::array::from_fn(|k| {
        let j = index(k);
        1. / (var[j] / count(j)).sqrt().max(1e-3)
    });
    Ok((std::array::from_fn(|k| mean[index(k)]), scale))
}

struct Batch {
    x: Tensor,
    y: Tensor,
    importance: Tensor,
}
impl Batch {
    fn new(examples: &Examples, mean: &Input, scale: &Input) -> Self {
        let Data { x, y, .. } = &examples.data;
        let x = Tensor::from_slice(x.as_flattened()).reshape([-1, 103]);
        let x = ((x - Tensor::from_slice(mean)) * Tensor::from_slice(scale)).clamp(-6., 6.);
        Self {
            x,
            y: Tensor::from_slice(y.as_flattened()).reshape([-1, 6]),
            importance: Tensor::from_slice(&examples.importance),
        }
    }
    fn select(&self, index: &Tensor) -> Self {
        Self {
            x: self.x.index_select(0, index),
            y: self.y.index_select(0, index),
            importance: self.importance.index_select(0, index),
        }
    }
    fn loss(&self, prediction: &Tensor, weights: &Tensor) -> Tensor {
        let which = self.y.select(1, 0).to_kind(Kind::Int64);
        let factors = &self.importance * weights.index_select(0, &which);
        let classification = prediction.narrow(1, 0, 3).cross_entropy_loss(
            &which,
            None::<&Tensor>,
            Reduction::None,
            -100,
            0.,
        );
        let mut loss = (classification * &factors).sum(Kind::Float) / factors.sum(Kind::Float);
        for (class, p, t, n, beta, factor) in [
            (1, 3, 1, 2, 1., 0.3),
            (1, 5, 3, 1, 0.2, 1.),
            (2, 6, 4, 2, 0.3, 0.5),
        ] {
            let indices = which.eq(class).nonzero().select(1, 0);
            let y = self.y.index_select(0, &indices).narrow(1, t, n);
            let x = prediction.index_select(0, &indices).narrow(1, p, n);
            let diff = x.smooth_l1_loss(&y, Reduction::None, beta).mean_dim(
                &[1i64][..],
                false,
                Kind::Float,
            );
            let importance = self.importance.index_select(0, &indices);
            let error =
                (&importance * diff).sum(Kind::Float) / importance.sum(Kind::Float).clamp_min(1e-6);
            loss += factor * error;
        }
        loss
    }
}

#[derive(Clone, Copy)]
pub struct Options {
    pub seed: i64,
    pub epochs: usize,
    pub scale_jitter: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            seed: 5391,
            epochs: 40,
            scale_jitter: false,
        }
    }
}
pub fn fit(mut data: Dataset, out: &Path, options: Options) -> Result<Value> {
    if options.epochs == 0 || options.seed < 0 || out.try_exists()? || out.is_symlink() {
        return Err("expected a new output, nonnegative seed and positive epochs".into());
    }
    if options.scale_jitter {
        samples::augment_scale(&mut data.train.data, options.seed as u64);
    }
    let (mean, scale) = normalize(&data.train.data.x)?;
    tch::set_num_threads(2);
    tch::manual_seed(options.seed);
    let network = Network::new();
    let mut optimizer = nn::AdamW::default()
        .wd(0.003)
        .build(&network.variables, 0.003)?;
    let counts = data.train.counts;
    let weights =
        Tensor::from_slice(&counts.map(|n| (counts[0] as f32 / n as f32).sqrt().clamp(0.5, 12.)));
    let train = Batch::new(&data.train, &mean, &scale);
    let valid = Batch::new(&data.dev, &mean, &scale);
    let mut history = Vec::new();
    let mut best_loss = f64::INFINITY;
    let mut best = Value::Null;
    for epoch in 1..=options.epochs {
        for indices in Tensor::randperm(train.x.size()[0], (Kind::Int64, Device::Cpu)).split(512, 0)
        {
            let batch = train.select(&indices);
            let loss = batch.loss(&network.predict(&batch.x, true), &weights);
            optimizer.backward_step_clip_norm(&loss, 5.);
        }
        let score = tch::no_grad(|| {
            let preds = valid
                .x
                .split(1024, 0)
                .iter()
                .map(|x| network.predict(x, false))
                .collect::<Vec<_>>();
            valid
                .loss(&Tensor::cat(&preds, 0), &weights)
                .double_value(&[])
        });
        if !score.is_finite() {
            return Err("non-finite dev score".into());
        }
        history.push(score);
        if score < best_loss {
            best_loss = score;
            data.receipt["epoch"] = json!(epoch);
            data.receipt["loss"] = json!(score);
            best = network.export(&mean, &scale)?;
        }
    }
    data.receipt["seed"] = json!(options.seed);
    data.receipt["dev_loss"] = json!(history);
    data.receipt["scale_jitter"] = json!(options.scale_jitter);
    samples::publish(&data.rows, &best, data.receipt, out)
}

pub fn run(args: &[String]) -> Result<()> {
    let [root, tool, cache, flags @ ..] = args else {
        return Err("expected lead-temporal-fit ROOT BRIDGE CACHE --output DIR [--epochs N] [--monitor FILE] [--scale-jitter] [--seed N]".into());
    };
    let mut output = None;
    let mut monitor = None;
    let mut opts = Options::default();
    let mut it = flags.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--output" => output = Some(Path::new(it.next().ok_or("missing output")?)),
            "--epochs" => opts.epochs = it.next().ok_or("missing epochs")?.parse()?,
            "--seed" => opts.seed = it.next().ok_or("missing seed")?.parse()?,
            "--monitor" => monitor = Some(Path::new(it.next().ok_or("missing monitor")?)),
            "--scale-jitter" => opts.scale_jitter = true,
            _ => return Err(format!("unknown option {flag}").into()),
        }
    }
    let out = output.ok_or("provide a new --output directory")?;
    let data = samples::prepare(Path::new(root), Path::new(tool), Path::new(cache), monitor)?;
    println!("{}", fit(data, out, opts)?);
    Ok(())
}

#[cfg(test)]
mod tests;
