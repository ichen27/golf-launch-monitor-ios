//! Five-frame BallNet localization study. These frozen models predict
//! bounded corrections to existing proposals. They cannot create a read.
use crate::{weights, Result};
use std::path::Path;
use tch::{nn, Device, Kind, Tensor};

pub const NAMES: [&str; 7] = ["A", "B", "C1", "C", "D", "E", "F"];

fn uniform(n: i64) -> nn::Init {
    let bound = (n as f64).sqrt().recip();
    nn::Init::Uniform {
        lo: -bound,
        up: bound,
    }
}
fn linear(p: nn::Path, input: i64, output: i64) -> nn::Linear {
    nn::Linear {
        ws: p.var("weight", &[output, input], uniform(input)),
        bs: Some(p.var("bias", &[output], uniform(input))),
    }
}
fn down(p: nn::Path, input: i64, out: i64) -> nn::SequentialT {
    let conv = nn::ConvConfig {
        stride: 2,
        padding: 1,
        bias: false,
        ws_init: uniform(input * 9),
        ..Default::default()
    };
    let norm = nn::BatchNormConfig {
        ws_init: nn::Init::Const(1.),
        ..Default::default()
    };
    nn::seq_t()
        .add(nn::conv2d(&p / 0, input, out, 3, conv))
        .add(nn::batch_norm2d(&p / 1, out, norm))
        .add_fn(Tensor::silu)
}
fn residual(p: nn::Path, width: i64, k: i64) -> impl nn::ModuleT {
    let p = p / "body";
    let conv = nn::ConvConfig {
        padding: k / 2,
        bias: false,
        ws_init: uniform(k * k * width),
        ..Default::default()
    };
    let norm = nn::BatchNormConfig {
        ws_init: nn::Init::Const(1.),
        ..Default::default()
    };
    let body = nn::seq_t()
        .add(nn::conv2d(&p / 0, width, width, k, conv))
        .add(nn::batch_norm2d(&p / 1, width, norm))
        .add_fn(Tensor::silu)
        .add(nn::conv2d(&p / 3, width, width, k, conv))
        .add(nn::batch_norm2d(&p / 4, width, norm));
    nn::func_t(move |x, t| (x + x.apply_t(&body, t)).silu())
}
fn multiscale(p: nn::Path) -> nn::SequentialT {
    let fine = nn::seq_t()
        .add(down(&p / "fine" / 0, 3, 32))
        .add(down(&p / "fine" / 1, 32, 48))
        .add(down(&p / "fine" / 2, 48, 32));
    let coarse =
        nn::seq_t()
            .add(down(&p / "coarse" / 1, 3, 32))
            .add(down(&p / "coarse" / 2, 32, 32));
    nn::seq_t()
        .add_fn_t(move |x, t| {
            let center = x.select(1, 2);
            Tensor::cat(
                &[
                    center.apply_t(&fine, t),
                    center
                        .avg_pool2d([2, 2], [2, 2], [0, 0], false, true, None)
                        .apply_t(&coarse, t),
                ],
                1,
            )
            .flatten(1, -1)
        })
        .add(linear(&p / "out" / 0, 1024, 912))
        .add_fn(Tensor::silu)
}
fn spatial(p: nn::Path, name: &str, width: i64) -> nn::SequentialT {
    let single = name == "B";
    let duplicate = name == "C1";
    let conv = nn::ConvConfig {
        ws_init: uniform(1024),
        bs_init: uniform(1024),
        ..Default::default()
    };
    let mut net = nn::seq_t()
        .add_fn(move |x| {
            if single {
                x.select(1, 2)
            } else if duplicate {
                x.narrow(1, 2, 1).expand_as(x).flatten(1, 2)
            } else {
                x.flatten(1, 2)
            }
        })
        .add(down(&p / 0, if single { 3 } else { 15 }, 32))
        .add(down(&p / 1, 32, 64))
        .add(residual(&p / 2, 64, 3))
        .add(down(&p / 3, 64, 128))
        .add(residual(&p / 4, 128, 3))
        .add(down(&p / 5, 128, 256))
        .add(nn::conv2d(&p / 6, 256, width, 2, conv));
    for i in 7..=10 {
        net = net.add(residual(&p / i, width, 1));
    }
    net.add_fn(|x| x.flatten(1, -1))
}
fn transformer(p: nn::Path, width: i64) -> impl nn::ModuleT {
    let attention = &p / "self_attn";
    let mut projection = linear(&attention / "out_proj", width, width);
    tch::no_grad(|| {
        let _ = projection.bs.as_mut().unwrap().zero_();
    });
    let bound = (1.5 / width as f64).sqrt();
    let weights = attention.var(
        "in_proj_weight",
        &[width * 3, width],
        nn::Init::Uniform {
            lo: -bound,
            up: bound,
        },
    );
    let bias = attention.zeros("in_proj_bias", &[width * 3]);
    let ff = nn::seq()
        .add(linear(&p / "linear1", width, 4 * width))
        .add_fn(|x| x.gelu("none"))
        .add(linear(&p / "linear2", width * 4, width));
    let norm1 = nn::layer_norm(&p / "norm1", vec![width], Default::default());
    let norm2 = nn::layer_norm(&p / "norm2", vec![width], Default::default());
    nn::func_t(move |x, _| {
        let qkv = x
            .apply(&norm1)
            .linear(&weights, Some(&bias))
            .reshape([-1, 5, 3, width / 64, 64])
            .permute([2, 0, 3, 1, 4]);
        let probabilities =
            (qkv.get(0).matmul(&qkv.get(1).transpose(2, 3)) / 8.).softmax(-1, Kind::Float);
        let attention = probabilities
            .matmul(&qkv.get(2))
            .transpose(1, 2)
            .reshape([-1, 5, width]);
        let h = x + attention.apply(&projection);
        &h + h.apply(&norm2).apply(&ff)
    })
}
fn video(p: nn::Path, width: i64, depth: usize, conv: bool) -> nn::SequentialT {
    let enc = &p / "embed";
    let mut net = nn::seq_t().add_fn(|x| x.flatten(0, 1));
    net = if conv {
        net.add(down(&enc / 0, 3, 32))
            .add(down(&enc / 1, 32, 64))
            .add(down(&enc / 2, 64, 96))
            .add_fn(|x| x.flatten(1, -1))
            .add(linear(&enc / 4, 1536, width))
    } else {
        net.add_fn(|x| x.flatten(1, -1))
            .add(linear(&enc / 1, 3072, width))
    };
    let pos = p.randn("pos", &[1, 5, width], 0., 0.02);
    net = net.add_fn(move |x| x.reshape([-1, 5, width]) + &pos);
    for i in 0..depth {
        net = net.add(transformer(&p / "blocks" / i, width));
    }
    net.add_fn(|x| x.select(1, 2))
        .add(nn::layer_norm(&p / "norm", vec![width], Default::default()))
}
pub struct Refiner {
    pub name: String,
    pub store: nn::VarStore,
    encoder: nn::SequentialT,
    head: nn::Sequential,
}
impl Refiner {
    pub fn new(name: &str, device: Device) -> Result<Self> {
        let mut store = nn::VarStore::new(Device::Cpu);
        let p = store.root() / "encoder";
        let (encoder, width) = match name {
            "A" => (multiscale(p), 912),
            "B" => (spatial(p / "net", name, 896), 896),
            "C" | "C1" => (spatial(p / "net", name, 1216), 1216),
            "D" => (video(p, 704, 6, true), 704),
            "E" => (video(p, 896, 10, false), 896),
            "F" => (video(p, 1536, 10, false), 1536),
            _ => return Err("unknown refinement model".into()),
        };
        let h = store.root() / "head";
        let hidden = linear(&h / 0, width + 2, 128);
        let mut out = linear(&h / 2, 128, 3);
        tch::no_grad(|| {
            let _ = out.ws.normal_(0., 0.001);
            let _ = out.bs.as_mut().unwrap().zero_();
        });
        let head = nn::seq().add(hidden).add_fn(Tensor::silu).add(out);
        store.set_device(device);
        Ok(Self {
            name: name.to_owned(),
            store,
            encoder,
            head,
        })
    }
    pub fn restore(folder: &Path, label: &str, device: Device) -> Result<Self> {
        let name = if label == "student" { "A" } else { label };
        let mut net = Self::new(name, Device::Cpu)?;
        weights::load_refiner(&mut net.store, &folder.join(format!("{label}.pt")), name)?;
        net.store.set_device(device);
        Ok(net)
    }
    pub fn parameters(&self) -> usize {
        self.store
            .trainable_variables()
            .iter()
            .map(Tensor::numel)
            .sum()
    }
    pub fn save(&self, path: &Path, epoch: usize) -> Result<()> {
        if epoch == 0 {
            return Err("expected a positive training epoch".into());
        }
        weights::save_refiner(path, &self.store, &self.name, epoch)
    }
    pub fn forward(&self, images: &Tensor, base: &Tensor, train: bool) -> Result<Tensor> {
        let shape = images.size();
        if shape.len() != 5
            || shape[1..] != [5, 32, 32, 3]
            || shape[0] == 0
            || base.size() != [shape[0], 2]
            || images.kind() != Kind::Uint8
            || base.kind() != Kind::Float
            || train && shape[0] < 2
        {
            return Err(
                "expected five RGB patches with base diameter and confidence per sample".into(),
            );
        }
        let device = self.store.device();
        let x = images
            .to_device(device)
            .permute([0, 1, 4, 2, 3])
            .to_kind(Kind::Float)
            / 255.
            - 0.5;
        let b = base.to_device(device);
        let info = Tensor::stack(&[(b.select(1, 0) - 13.) / 4., b.select(1, 1) - 1.], 1);
        let y = Tensor::cat(&[x.apply_t(&self.encoder, train), info], 1).apply(&self.head);
        Ok((y / 2.).tanh() * 2.)
    }
    pub fn predict(&self, x: &Tensor, b: &Tensor, batch: usize) -> Result<Tensor> {
        if batch == 0 || x.size().first() != b.size().first() || x.numel() == 0 {
            return Err("invalid prediction batch".into());
        }
        let _guard = tch::no_grad_guard();
        let mut output = vec![];
        for (a, c) in x
            .split(batch as i64, 0)
            .iter()
            .zip(b.split(batch as i64, 0))
        {
            output.push(self.forward(a, &c, false)?.to_device(Device::Cpu));
        }
        Ok(Tensor::cat(&output, 0))
    }
}

pub mod chart;
pub mod data;
pub mod score;
#[cfg(test)]
mod tests;
pub mod train;

/// Run the complete controlled experiment. A replay is read-only with
/// respect to inputs and authenticates each model against the release.
/// Only a new bag-v3 study can enter the archived refitting routine.
pub fn study_archived(
    root: &Path,
    out: &Path,
    device: Device,
    replay: Option<&Path>,
) -> Result<()> {
    use data::Split;
    use serde_json::Value;
    use std::fs;
    if out.exists() {
        return Err("provide a fresh study output".into());
    }
    let manifest = replay
        .map(fs::read)
        .transpose()?
        .map(|b| serde_json::from_slice::<Value>(&b))
        .transpose()?;
    let training = train::checkpoints(root, device, manifest.as_ref())?;
    let teachers = train::teachers(&training)?;
    let legacy =
        replay.is_some() && training["A"]["train"] == 46245 && training["A"]["dev"] == 2300;
    let labels = NAMES.into_iter().chain(["student"]).collect::<Vec<_>>();
    fs::create_dir_all(out)?;
    let write = |name: &str, v: &Value| -> Result<()> {
        fs::write(
            out.join(format!("{name}.json")),
            format!("{}\n", serde_json::to_string_pretty(v)?),
        )?;
        Ok(())
    };
    write("training", &training)?;
    for split in [Split::Regression, Split::Fresh] {
        write(
            split.name(),
            &score::evaluate(root, split, &labels, &teachers, device, 5, legacy)?,
        )?;
        write(
            &format!("{}-10", split.name()),
            &score::evaluate(root, split, &["D"], &[], device, 10, legacy)?,
        )?;
    }
    let times = score::benchmark(root, &labels, device, legacy)?;
    write("benchmark", &times)?;
    let fresh: Value = serde_json::from_slice(&fs::read(out.join("fresh.json"))?)?;
    let chart = chart::render(&fresh["results"], &training, &times)?;
    fs::write(
        out.join("comparison.svg"),
        chart.replace("on an M4", "on this device"),
    )?;
    Ok(())
}
