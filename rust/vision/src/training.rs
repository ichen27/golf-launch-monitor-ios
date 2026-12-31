//! Reproduce the retired two-camera fine-tuning experiment. The normal
//! training command remains disabled by the environment policy.
use crate::{
    detector::BallReader,
    model::{Architecture, Model},
    samples::{self, Data},
    Result,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};
use tch::{
    nn::{AdamW, OptimizerConfig},
    Device, Kind, Reduction, Tensor,
};

pub fn dense_loss(output: &Tensor, labels: &Tensor) -> Result<Tensor> {
    let (n, h, w, c) = output.size4()?;
    if c != 4 || labels.size() != [n, 4] {
        return Err("expected one ball label for each heat map".into());
    }
    let axes = |size| Tensor::arange(size, (Kind::Float, output.device())) * 8. + 0.5;
    let grid = Tensor::stack(
        &[
            axes(w).unsqueeze(0).expand([h, w], true),
            axes(h).unsqueeze(1).expand([h, w], true),
        ],
        2,
    );
    let y = labels.view([n, 1, 1, 4]);
    let delta = y.narrow(-1, 0, 2) - grid;
    let r2 = delta.square().sum_dim_intlist(-1, false, Kind::Float);
    let valid = y.select(-1, 3);
    let pos = r2.le(42.).logical_and(&valid.ge(0.55));
    let neg = r2.ge(90.).logical_or(&valid.lt(0.2));
    let logits = output.select(-1, 0);
    let mask = pos.to_kind(Kind::Float);
    let score =
        logits.binary_cross_entropy_with_logits::<Tensor>(&mask, None, None, Reduction::None)
            * (&mask - logits.sigmoid()).square()
            * pos.logical_or(&neg);
    let size = ((y.narrow(-1, 2, 1) - 12.) / 4.).expand([n, h, w, 1], true);
    let target = Tensor::cat(&[delta / 5., size], 3);
    let regr = output
        .narrow(-1, 1, 3)
        .smooth_l1_loss(&target, Reduction::None, 0.055);
    let denom = mask.sum(Kind::Float).clamp_min(1.);
    Ok((score.sum(Kind::Float)
        + (mask * regr.sum_dim_intlist(-1, false, Kind::Float)).sum(Kind::Float) * 4.)
        / denom)
}
pub(crate) fn precision_loss(output: &Tensor, y: &Tensor) -> Tensor {
    let delta = (output.narrow(-1, 0, 3) - y).abs();
    let scale = output.narrow(-1, 3, 3);
    (&delta * (-&scale).exp() + scale + delta * 0.4).mean(Kind::Float)
}
fn update<const K: usize>(net: &Model, data: &Data<K>) -> Result<([f64; 2], i64)> {
    let dense = net.kind == Architecture::Dense;
    let side = if dense { 80 } else { 32 };
    let n = data.labels.len();
    if n == 0 || K != if dense { 4 } else { 3 } || data.pairs.len() != n * side * side * 2 {
        return Err("invalid training sample dimensions".into());
    }
    let x = Tensor::from_slice(&data.pairs).view([n as i64, side as i64, side as i64, 2]);
    let y = Tensor::from_slice(data.labels.as_flattened()).view([n as i64, K as i64]);
    let lr = if dense { 0.00018 } else { 0.00012 };
    let mut opt = AdamW::default().build(&net.store, lr)?;
    let mut losses = [0.; 2];
    let mut batches = 0;
    for (epoch, mean) in losses.iter_mut().enumerate() {
        if epoch == 1 {
            opt.set_lr((lr + 0.00003) / 2.);
        }
        let mut total = 0.;
        for index in Tensor::randperm(n as i64, (Kind::Int64, Device::Cpu)).split(128, 0) {
            let labels = y.index_select(0, &index).to_device(net.store.device());
            let output = net.forward(&x.index_select(0, &index), true)?;
            let loss = if dense {
                dense_loss(&output, &labels)?
            } else {
                precision_loss(&output, &labels)
            };
            let cost = f64::try_from(&loss)?;
            if !cost.is_finite() {
                return Err("nonfinite training loss".into());
            }
            opt.backward_step(&loss);
            total += cost * index.size()[0] as f64;
            batches += 1;
        }
        *mean = total / n as f64;
    }
    Ok((losses, batches))
}
pub(crate) fn digest(path: &Path) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(fs::read(path)?)))
}

fn save_update<const K: usize>(
    net: &Model,
    data: &Data<K>,
    original: &Path,
    path: &Path,
) -> Result<Value> {
    let (loss, batches) = update(net, data)?;
    let mut vars: BTreeMap<_, _> = net.store.variables().into_iter().collect();
    for (name, stat) in Tensor::loadz_multi(original)? {
        if name.ends_with(".num_batches_tracked") {
            vars.insert(name, stat + batches);
        }
    }
    crate::weights::save(path, vars)?;
    Ok(json!({"loss":loss,"starting_sha256":digest(original)?,"sha256":digest(path)?}))
}

pub fn reproduce_archived(
    pilot: &Path,
    root: &Path,
    mode: &str,
    weights: &Path,
    count: usize,
    device: Device,
) -> Result<Value> {
    if !matches!(mode, "portrait" | "horizontal") {
        return Err("unknown camera format".into());
    }
    let models = root.join(mode).join("models");
    let destination = models.join("ball");
    if destination.try_exists()? {
        return Err("model path already exists".into());
    }
    let rows = samples::schedule(pilot, count)?;
    tch::manual_seed(1862);
    tch::set_num_threads(2);
    let reader = BallReader::load(weights, device)?;
    let examples = samples::training_data(root, mode, &rows)?;
    let mut report = json!({"mode":mode,"device":format!("{device:?}").to_lowercase(),"events":count,"windows":rows.len(),"ordered_ids_sha256":samples::schedule_hash(&rows)?,"dense_samples":examples.dense.labels.len(),"precision_samples":examples.detail.labels.len(),"models":{}});
    fs::create_dir_all(&models)?;
    let scratch = tempfile::tempdir_in(&models)?;
    for name in ["dense-15.pt", "precision.pt"] {
        let src = weights.join(name);
        let dest = scratch.path().join(name);
        report["models"][name] = if name == "dense-15.pt" {
            save_update(&reader.dense, &examples.dense, &src, &dest)?
        } else {
            save_update(&reader.detail, &examples.detail, &src, &dest)?
        };
    }
    fs::write(
        scratch.path().join("training.json"),
        format!("{}\n", serde_json::to_string_pretty(&report)?),
    )?;
    fs::rename(scratch.path(), destination)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_background_and_training_gradient() -> Result<()> {
        tch::set_num_threads(2);
        let output = Tensor::zeros([1, 1, 1, 4], (Kind::Float, Device::Cpu));
        let y = Tensor::zeros([1, 4], (Kind::Float, Device::Cpu));
        let loss = f64::try_from(dense_loss(&output, &y)?)?;
        assert!((loss - 0.25 * 2_f64.ln()).abs() < 1e-6);
        let net = Model::new(Architecture::Precision, Device::Cpu);
        let vs = net.store.variables();
        let before = vs["encoder.9.weight"].copy();
        let data = Data {
            pairs: vec![120; 4096],
            labels: vec![[0.2, 0.3, 1.]; 2],
        };
        let (loss, count) = update(&net, &data)?;
        assert!(loss.iter().all(|x| x.is_finite()));
        assert_eq!(count, 2);
        assert!(!before.equal(&vs["encoder.9.weight"]));
        Ok(())
    }
}
