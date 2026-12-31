//! Two independent heat maps over a shared stack of convolutions. This
//! retired experiment only permits the original training and dev partitions.
use crate::{model::block, weights, zones::half_pair, Result};
use lead::{
    impact::contact::random::Rng,
    venue::flight_study::{digest, movie::rtx, splits, write, VIEWS},
    zones::{
        disk::{joint_points, FRAMES},
        SIDE, SIZE,
    },
};
use serde_json::{json, Value};
use std::{fs, path::Path};
use tch::{
    nn::{self, AdamW, ModuleT, OptimizerConfig},
    Device, Kind, Reduction, Tensor,
};
mod data;
pub use data::audit;
use data::{samples, Samples};
#[cfg(test)]
mod tests;

pub const SEED: u64 = 93174;
const EPOCHS: usize = 6;
const GRID: usize = 24;
const CELLS: usize = GRID * GRID;
const HEADS: [&str; 2] = ["ball", "club"];
type Targets = [[f32; 3]; 2];

pub struct Model {
    pub(crate) store: nn::VarStore,
    encoder: nn::SequentialT,
    heads: [nn::SequentialT; 2],
}
impl Model {
    fn new(device: Device) -> Self {
        let store = nn::VarStore::new(device);
        let path = store.root();
        let mut encoder = nn::seq_t();
        for (i, (c, next, stride)) in [
            (6, 16, 2),
            (16, 24, 2),
            (24, 32, 1),
            (32, 40, 1),
            (40, 40, 1),
        ]
        .into_iter()
        .enumerate()
        {
            encoder = encoder.add(block(&path / "encoder" / i, c, next, stride));
        }
        let heads = HEADS.map(|name| {
            nn::seq_t()
                .add(block(&path / name / 0, 40, 24, 1))
                .add(nn::conv2d(&path / name / 1, 24, 3, 1, Default::default()))
        });
        Self {
            store,
            encoder,
            heads,
        }
    }
    pub fn load(dir: &Path, device: Device) -> Result<Self> {
        let receipt = data::read(&dir.join("training.json"))?;
        let file = dir.join("joint.pt");
        if receipt["weights"] != digest(&file)? {
            return Err("changed joint checkpoint".into());
        }
        let mut model = Self::new(device);
        weights::load(&mut model.store, &file)?;
        Ok(model)
    }
    pub fn forward(&self, x: &Tensor, training: bool) -> Result<Tensor> {
        let (n, 6, 96, 96) = x.size4()? else {
            return Err("expected paired 96 px images".into());
        };
        if n < 1 {
            return Err("empty pair batch".into());
        }
        let x = x.to_device(self.store.device()).to_kind(Kind::Float) / 255. - 0.5;
        let a = x.narrow(1, 0, 3);
        let diff = &a - x.narrow(1, 3, 3);
        let features = self
            .encoder
            .forward_t(&Tensor::cat(&[a, diff], 1), training);
        Ok(Tensor::cat(
            &self
                .heads
                .each_ref()
                .map(|head| head.forward_t(&features, training)),
            1,
        ))
    }
}
fn objective(pred: Tensor, points: Tensor) -> Tensor {
    let axis = Tensor::arange(24, (Kind::Float, pred.device())) * 8. + 3.5;
    let grid = Tensor::stack(
        &[
            axis.unsqueeze(0).expand([24, 24], true),
            axis.unsqueeze(1).expand([24, 24], true),
        ],
        0,
    );
    let p = pred.reshape([-1, 2, 3, 24, 24]);
    let y = points.view([-1, 2, 3, 1, 1]);
    let delta = y.narrow(2, 0, 2) - grid;
    let d2 = delta.square().sum_dim_intlist(2, false, Kind::Float);
    let valid = y.select(2, 2).gt(0.);
    let pos = d2.le(42.).logical_and(&valid);
    let neg = d2.ge(100.).logical_or(&valid.logical_not());
    let logits = p.select(2, 0);
    let target = pos.to_kind(Kind::Float);
    let loss =
        logits.binary_cross_entropy_with_logits::<Tensor>(&target, None, None, Reduction::None);
    let focal = loss * (&target - logits.sigmoid()).square() * pos.logical_or(&neg);
    let offset = p
        .narrow(2, 1, 2)
        .smooth_l1_loss(&(delta / 8.), Reduction::None, 0.1)
        .sum_dim_intlist(2, false, Kind::Float);
    let sums = |t: Tensor| t.sum_dim_intlist([0_i64, 2, 3].as_slice(), false, Kind::Float);
    (sums(focal + offset * 1.5 * &target) / sums(target).clamp_min(1.)).mean(Kind::Float)
}
fn train(data: Samples, device: Device, epochs: usize) -> Result<(Model, Vec<f64>)> {
    tch::manual_seed(SEED as i64);
    let mut rng = Rng::new(SEED);
    let n = data.labels.len();
    if n == 0 || epochs == 0 {
        return Err("empty joint fit".into());
    }
    let y = Tensor::from_slice(data.labels.as_flattened().as_flattened()).view([-1, 2, 3]);
    let x = data.tensor();
    drop(data);
    let net = Model::new(device);
    let mut opt = AdamW::default().build(&net.store, 0.003)?;
    let mut loss_log = vec![];
    for epoch in 0..epochs {
        opt.set_lr(
            0.0002 + 0.0014 * (1. + (std::f64::consts::PI * epoch as f64 / epochs as f64).cos()),
        );
        let ids = rng.permutation(n);
        let count = n.div_ceil(128);
        let mut total = Tensor::zeros([], (Kind::Float, device));
        let mut start = 0;
        for i in 0..count {
            let end = start + n / count + usize::from(i < n % count);
            let rows = Tensor::from_slice(
                &ids[start..end]
                    .iter()
                    .map(|&v| v as i64)
                    .collect::<Vec<_>>(),
            );
            let pred = net.forward(&x.index_select(0, &rows), true)?;
            let loss = objective(pred, y.index_select(0, &rows).to_device(device));
            opt.backward_step(&loss);
            total += loss.detach() * (end - start) as i64;
            start = end;
        }
        let value = f64::try_from(total)? / n as f64;
        if !value.is_finite() {
            return Err("invalid joint objective".into());
        }
        loss_log.push(value);
    }
    Ok((net, loss_log))
}
pub fn reproduce_archived(root: &Path, dest: &Path, device: Device) -> Result<Value> {
    let manifest = audit(root)?;
    fs::create_dir_all(dest)?;
    let file = dest.join("joint.pt");
    let receipt = dest.join("training.json");
    if file.exists() || receipt.exists() {
        return Err("joint training already frozen".into());
    }
    let data = samples(root, "train")?;
    let n = data.labels.len();
    let (net, losses) = train(data, device, EPOCHS)?;
    weights::save(&file, net.store.variables().into_iter().collect())?;
    let info = json!({"manifest":manifest,"frames":n,"epochs":EPOCHS,"seed":SEED,"loss":losses,
        "weights":digest(&file)?,"threshold":0.5,"device":format!("{device:?}").to_lowercase()});
    write(&receipt, &info)?;
    Ok(info)
}

#[derive(Default, Debug, Clone, Copy)]
struct Estimate {
    x: f64,
    y: f64,
    confidence: f64,
}
fn decode(output: &[f32]) -> Result<[Estimate; 2]> {
    if output.len() != 6 * CELLS || output.iter().any(|x| !x.is_finite()) {
        return Err("invalid joint output".into());
    }
    Ok(std::array::from_fn(|head| {
        let plane = &output[head * 3 * CELLS..];
        let i = (1..CELLS).fold(0, |best, i| if plane[i] > plane[best] { i } else { best });
        let x = (i % GRID) as f64 * 8. + 3.5 + 8. * plane[CELLS + i] as f64;
        let y = (i / GRID) as f64 * 8. + 3.5 + 8. * plane[CELLS * 2 + i] as f64;
        let confidence = if (0.0..=191.).contains(&x) && (0.0..=191.).contains(&y) {
            1. / (1. + (-f64::from(plane[i]).clamp(-60., 60.)).exp())
        } else {
            0.
        };
        Estimate { x, y, confidence }
    }))
}
#[derive(Default, Clone, Copy)]
struct Score {
    eligible: usize,
    read: usize,
    within: usize,
    total: f64,
    excluded: usize,
    on_excluded: usize,
}
impl Score {
    fn add(&mut self, [x, y, valid]: [f32; 3], e: Estimate) {
        let found = e.confidence >= 0.5;
        if valid > 0. {
            self.eligible += 1;
            if found {
                let error = (x as f64 - e.x).hypot(y as f64 - e.y);
                self.read += 1;
                self.within += usize::from(error <= 5.);
                self.total += error;
            }
        } else {
            self.excluded += 1;
            self.on_excluded += usize::from(found);
        }
    }
    fn report(&self) -> Value {
        json!({"eligible":self.eligible,"read":self.read,"within_5px":self.within,"mae_px":(self.read>0).then(||self.total/self.read as f64),"excluded":self.excluded,"on_excluded":self.on_excluded})
    }
}
pub fn development(root: &Path, dir: &Path, device: Device) -> Result<Value> {
    if audit(root)? != data::read(&dir.join("training.json"))?["manifest"] {
        return Err("different development split".into());
    }
    let model = Model::load(dir, device)?;
    let data = samples(root, "dev")?;
    let _guard = tch::no_grad_guard();
    let mut scores = [[Score::default(); 2]; 3];
    let mut n = 0;
    for batch in data.tensor().split(128, 0) {
        let result = model
            .forward(&batch, false)?
            .to_device(Device::Cpu)
            .flatten(0, -1);
        for row in Vec::<f32>::try_from(result)?.as_chunks::<{ 6 * CELLS }>().0 {
            for (k, p) in decode(row)?.into_iter().enumerate() {
                scores[data.views[n]][k].add(data.labels[n][k], p);
            }
            n += 1;
        }
    }
    if n != data.labels.len() {
        return Err("missing joint estimates".into());
    }
    let mut report = json!({});
    for (v, heads) in VIEWS.into_iter().zip(scores) {
        for (name, score) in HEADS.into_iter().zip(heads) {
            report[v][name] = score.report();
        }
    }
    Ok(report)
}
