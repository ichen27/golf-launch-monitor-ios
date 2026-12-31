//! Historical five-frame portrait club locator. The heatmaps identify
//! pre-contact points, without any reference shots or flight pixels.
use crate::{training::digest, weights, Result};
use lead::video_club::portrait::data::{self, TrainingSet, H, W};
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, path::Path};
use tch::{
    nn::{self, AdamW, ModuleT, OptimizerConfig},
    Device, Kind, Tensor,
};
const WIDTH: i64 = W as i64;
const HEIGHT: i64 = H as i64;
mod adapt;
pub use adapt::adapt_archived;
pub struct Model {
    pub(crate) store: nn::VarStore,
    layers: nn::SequentialT,
}
impl Model {
    pub fn new(device: Device) -> Self {
        let store = nn::VarStore::new(device);
        let path = store.root() / "layers";
        let mut layers = nn::seq_t();
        let mut prev = 10;
        for (i, out) in [24, 32, 40, 48, 48, 32].into_iter().enumerate() {
            let k = if i == 0 { 5 } else { 3 };
            let pad = k / 2;
            let range = 1. / ((prev * k * k) as f64).sqrt();
            let conv = nn::ConvConfig {
                bias: false,
                stride: if i == 0 { 2 } else { 1 },
                padding: pad,
                ws_init: nn::Init::Uniform {
                    lo: -range,
                    up: range,
                },
                ..Default::default()
            };
            let bn = nn::BatchNormConfig {
                ws_init: nn::Init::Const(1.),
                ..Default::default()
            };
            layers = layers
                .add(nn::conv2d(&path / (i * 3), prev, out, k, conv))
                .add(nn::batch_norm2d(&path / (i * 3 + 1), out, bn))
                .add_fn(|x| x.relu());
            prev = out;
        }
        let range = 1. / (prev as f64).sqrt();
        let init = nn::Init::Uniform {
            lo: -range,
            up: range,
        };
        layers = layers.add(nn::conv2d(
            &path / 18,
            prev,
            5,
            1,
            nn::ConvConfig {
                ws_init: init,
                bs_init: init,
                ..Default::default()
            },
        ));
        Self { store, layers }
    }
    pub fn load(dir: &Path, device: Device) -> Result<Self> {
        let file = dir.join("head.pt");
        let info: Value = serde_json::from_slice(&fs::read(dir.join("fit.json"))?)?;
        if info["sha256"] != digest(&file)? {
            return Err("club checkpoint hash mismatch".into());
        }
        let mut net = Self::new(Device::Cpu);
        weights::load(&mut net.store, &file)?;
        net.store.set_device(device);
        Ok(net)
    }
    pub fn forward(&self, pixels: &Tensor, train: bool) -> Result<Tensor> {
        let (n, c, h, w) = pixels.size4()?;
        if n < 1 || c != 5 || h != HEIGHT || w != WIDTH {
            return Err("expected five 88 by 160 luma planes".into());
        }
        let x = (pixels.to_kind(Kind::Float) - 110.) / 80.;
        let delta = (&x - x.mean_dim(1, true, Kind::Float)) * 2.;
        Ok(self.layers.forward_t(&Tensor::cat(&[x, delta], 1), train))
    }
    fn save(&self, out: &Path, mut info: Value) -> Result<Value> {
        let tmp = tempfile::tempdir_in(out)?;
        let checkpoint = tmp.path().join("head.pt");
        weights::save(&checkpoint, self.store.variables().into_iter().collect())?;
        info["sha256"] = json!(digest(&checkpoint)?);
        let meta = tmp.path().join("fit.json");
        fs::write(&meta, serde_json::to_vec(&info)?)?;
        fs::rename(checkpoint, out.join("head.pt"))?;
        fs::rename(meta, out.join("fit.json"))?;
        Ok(info)
    }
}
fn grid(device: Device) -> Tensor {
    let raw: Vec<_> = (0..HEIGHT / 2)
        .flat_map(|y| (0..WIDTH / 2).flat_map(move |x| [x as f32 * 4. + 0.5, y as f32 * 4. + 0.5]))
        .collect();
    Tensor::from_slice(&raw)
        .view([HEIGHT / 2, WIDTH / 2, 2])
        .to_device(device)
}
fn heat(points: &Tensor, grid: &Tensor) -> Tensor {
    let d = (points.unsqueeze(2).unsqueeze(2) - grid)
        .square()
        .sum_dim_intlist(-1, false, Kind::Float);
    (-d / (2. * 4.5f64.powi(2))).exp()
}
fn objective(logits: Tensor, target: Tensor) -> Tensor {
    let count = logits.size()[0];
    let p = logits.sigmoid();
    let scale = &target * 8. + p.detach().square() + 0.02;
    ((p - target).square() * scale).sum(Kind::Float) / count
}
fn tensors(training: TrainingSet) -> (Tensor, Tensor) {
    let images = Tensor::from_slice(&training.pixels).view([-1, 5, HEIGHT, WIDTH]);
    let points =
        Tensor::from_slice(training.centers.as_flattened().as_flattened()).view([-1, 5, 2]);
    (images, points)
}
fn evaluate(net: &Model, dev: &Tensor, targets: &Tensor, grid: &Tensor) -> Result<(i64, i64)> {
    let _guard = tch::no_grad_guard();
    let grid = grid.to_device(Device::Cpu).view([-1, 2]);
    let (mut hits, mut wrong, mut at) = (0, 0, 0);
    for chunk in dev.split(64, 0) {
        let n = chunk.size()[0];
        let logits = net
            .forward(&chunk.to_device(net.store.device()), false)?
            .to_device(Device::Cpu);
        let (conf, indices) = logits.flatten(2, -1).sigmoid().max_dim(-1, false);
        let pred = grid.index_select(0, &indices.view([-1])).view([n, 5, 2]);
        let error =
            (pred - targets.narrow(0, at, n))
                .square()
                .sum_dim_intlist(-1, false, Kind::Float);
        let visible = conf.ge(0.4);
        hits += error
            .lt(36.)
            .logical_and(&visible)
            .sum(Kind::Int64)
            .int64_value(&[]);
        wrong += error
            .ge(36.)
            .logical_and(&visible)
            .sum(Kind::Int64)
            .int64_value(&[]);
        at += n;
    }
    Ok((hits, wrong))
}
pub fn train_archived(root: &Path, out: &Path, device: Device, epochs: usize) -> Result<Value> {
    if epochs == 0 || out.exists() {
        return Err("fresh output and positive epoch count required".into());
    }
    tch::manual_seed(2741);
    tch::set_num_threads(2);
    let mut seen = BTreeSet::new();
    let (input, pts) = tensors(data::training_set(&root.join("train"), &mut seen)?);
    let training = seen.clone();
    let (dev, targets) = tensors(data::training_set(&root.join("dev"), &mut seen)?);
    fs::create_dir_all(out)?;
    let grid = grid(device);
    let mut net = Model::new(Device::Cpu);
    net.store.set_device(device);
    let mut opt = AdamW::default().build(&net.store, 0.003)?;
    let n = input.size()[0];
    let bound =
        Tensor::from_slice(&[(WIDTH * 2 - 3) as f32, (HEIGHT * 2 - 3) as f32]).to_device(device);
    let mut best = -1;
    let mut report = None;
    for epoch in 0..epochs {
        let phase = std::f64::consts::PI * epoch as f64 / epochs as f64;
        opt.set_lr(0.00012 + (0.003 - 0.00012) * (1. + phase.cos()) / 2.);
        for idx in Tensor::randperm(n, (Kind::Int64, Device::Cpu)).split(48, 0) {
            let data = input
                .index_select(0, &idx)
                .to_kind(Kind::Float)
                .to_device(device);
            let points = pts.index_select(0, &idx).to_device(device);
            let gain = Tensor::rand([idx.size()[0], 1, 1, 1], (Kind::Float, device)) + 0.5;
            let noise = gain.rand_like() * 4.;
            let data = (data - 110.) * &gain + 70. + gain.rand_like() * 80.;
            let blank = gain.rand_like().lt(0.085);
            let frame = data.narrow(1, 0, 1).where_self(&blank, &data) + data.randn_like() * noise;
            let visible = points
                .ge(3.)
                .logical_and(&points.lt_tensor(&bound))
                .all_dim(-1, false);
            let target =
                heat(&points, &grid) * visible.unsqueeze(-1).unsqueeze(-1) * blank.logical_not();
            opt.backward_step(&objective(
                net.forward(&frame.clamp(0., 255.), true)?,
                target,
            ));
        }
        let (hits, wrong) = evaluate(&net, &dev, &targets, &grid)?;
        let score = hits - 2 * wrong;
        if score > best {
            best = score;
            let info = json!({"epoch":epoch+1,"train":n,"dev":dev.size()[0],"seed":2741,"trainFamilies":training,"families":seen});
            report = Some(net.save(out, info)?);
        }
    }
    report.ok_or("no development candidate qualified".into())
}
#[test]
fn locator_dimensions_and_backward_pass() -> Result<()> {
    tch::set_num_threads(1);
    let net = Model::new(Device::Cpu);
    let opt = (Kind::Float, Device::Cpu);
    let pixels = Tensor::rand([2, 5, 88, 160], opt) * 255.;
    let points = Tensor::rand([2, 5, 2], opt) * 80.;
    let logits = net.forward(&pixels, true)?;
    assert_eq!(logits.size(), [2, 5, 44, 80]);
    let loss = objective(logits, heat(&points, &grid(Device::Cpu)));
    loss.backward();
    assert!(loss.double_value(&[]).is_finite());
    assert!(net.forward(&pixels.narrow(1, 0, 4), false).is_err());
    assert!(net
        .store
        .trainable_variables()
        .iter()
        .all(|v| v.grad().defined()));
    Ok(())
}
