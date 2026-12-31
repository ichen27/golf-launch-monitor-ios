//! Historical 40-square dense and 32-square precision fits. Read only the
//! complete, ordered training cache and write new checkpoint files.
use super::dataset::{shard, Stage};
use crate::{
    model::{Architecture, Model},
    samples::Data,
    training::{dense_loss, precision_loss},
    weights, Result,
};
use lead::spin_evidence::simulation::trajectory::score::seeds;
use std::{f64::consts::PI, fs, path::Path};
use tch::{
    nn::{AdamW, OptimizerConfig},
    Device, Kind, Tensor,
};

fn training_data<const K: usize>(root: &Path, stage: Stage) -> Result<Data<K>> {
    let expected = seeds("crop")?.chain(seeds("training")?).collect::<Vec<_>>();
    let mut paths = vec![];
    for entry in fs::read_dir(root.join(stage.folder()))? {
        let path = entry?.path();
        if path.extension().is_some_and(|s| s == "npz") {
            paths.push(path);
        }
    }
    paths.sort();
    if paths.len() != expected.len().div_ceil(240) {
        return Err("incomplete or mixed training partition".into());
    }
    let mut data = Data::default();
    for (ids, file) in expected.chunks(240).zip(paths) {
        let chunk = shard::<K>(&file, stage, ids)?;
        data.pairs.extend(chunk.pairs);
        data.labels.extend(chunk.labels);
    }
    Ok(data)
}
// Initialize on the CPU, in the original module order. LibTorch's native
// defaults for new layers differ from the archived Conv2d/Linear defaults.
fn initialized(stage: Stage, device: Device) -> Result<Model> {
    let (kind, seed, count) = match stage {
        Stage::Dense => (Architecture::Dense, 617, 7),
        Stage::Precision => (Architecture::Precision, 842, 6),
    };
    let mut net = Model::new(kind, Device::Cpu);
    let mut names = (0..count)
        .map(|i| format!("encoder.{i}.0"))
        .collect::<Vec<_>>();
    match stage {
        Stage::Dense => names.extend(["head.0.0".into(), "head.1".into()]),
        Stage::Precision => names.extend(["encoder.7".into(), "encoder.9".into()]),
    }
    let _guard = tch::no_grad_guard();
    tch::manual_seed(seed);
    let mut vars = net.store.variables();
    for key in names {
        let w = vars
            .get_mut(&format!("{key}.weight"))
            .ok_or("missing detector weights")?;
        let bound = 1. / (w.size()[1..].iter().product::<i64>() as f64).sqrt();
        let _ = w.uniform_(-bound, bound);
        if let Some(b) = vars.get_mut(&format!("{key}.bias")) {
            let _ = b.uniform_(-bound, bound);
        }
    }
    net.store.set_device(device);
    Ok(net)
}
fn fit<const K: usize>(
    out: &Path,
    stage: Stage,
    data: Data<K>,
    epochs: usize,
    device: Device,
) -> Result<Vec<f64>> {
    let n = data.labels.len() as i64;
    let side = stage.side() as i64;
    if epochs == 0
        || n == 0
        || data.pairs.len() != n as usize * stage.side().pow(2) * 6
        || K != if stage == Stage::Dense { 4 } else { 3 }
    {
        return Err("missing or invalid localization examples".into());
    }
    let x = Tensor::from_slice(&data.pairs).view([n, side, side, 6]);
    let y = Tensor::from_slice(data.labels.as_flattened()).view([n, K as i64]);
    drop(data);
    let net = initialized(stage, device)?;
    let (lr, floor) = match stage {
        Stage::Dense => (0.002, 0.00008),
        Stage::Precision => (0.0015, 0.000045),
    };
    let mut opt = AdamW::default().build(&net.store, lr)?;
    let mut losses = vec![];
    let save = |name: String| -> Result<()> {
        let dir = tempfile::tempdir_in(out)?;
        let tmp = dir.path().join("network.pt");
        weights::save(&tmp, net.store.variables().into_iter().collect())?;
        fs::hard_link(tmp, out.join(name))?;
        Ok(())
    };
    for epoch in 0..epochs {
        opt.set_lr(floor + 0.5 * (lr - floor) * (1. + (PI * epoch as f64 / epochs as f64).cos()));
        let mut total = 0.;
        let mut error = Tensor::zeros([3], (Kind::Float, device));
        for idx in Tensor::randperm(n, (Kind::Int64, Device::Cpu)).split(256, 0) {
            let target = y.index_select(0, &idx).to_device(device);
            let pred = net.forward(&x.index_select(0, &idx), true)?;
            let loss = match stage {
                Stage::Dense => dense_loss(&pred, &target)?,
                Stage::Precision => {
                    error += (pred.narrow(1, 0, 3).detach() - &target)
                        .abs()
                        .sum_dim_intlist(0, false, Kind::Float);
                    precision_loss(&pred, &target)
                }
            };
            let cost = f64::try_from(&loss)?;
            if !cost.is_finite() {
                return Err("non-finite trajectory fit".into());
            }
            opt.backward_step(&loss);
            total += cost * idx.size()[0] as f64;
        }
        losses.push(total / n as f64);
        match stage {
            Stage::Dense => save(format!("dense-{}.pt", epoch + 1))?,
            Stage::Precision => eprintln!(
                "epoch {} precision MAE {:?}",
                epoch + 1,
                Vec::<f32>::try_from((error / n).to_device(Device::Cpu))?
            ),
        }
    }
    if stage == Stage::Precision {
        save("precision.pt".into())?;
    }
    Ok(losses)
}
pub fn train_archived(
    root: &Path,
    stage: Stage,
    epochs: usize,
    device: Device,
) -> Result<Vec<f64>> {
    match stage {
        Stage::Dense => fit(
            root,
            stage,
            training_data::<4>(root, stage)?,
            epochs,
            device,
        ),
        Stage::Precision => fit(
            root,
            stage,
            training_data::<3>(root, stage)?,
            epochs,
            device,
        ),
    }
}
#[test]
fn grid_decode_optimizers_and_native_storage() -> Result<()> {
    tch::set_num_threads(1);
    let mut heat = vec![[-10., 0., 0., 0.]; 30];
    heat[16] = [10., 0.2, -0.1, 0.5];
    let peaks = crate::detector::proposals(&heat, 6)?;
    assert_eq!(peaks.len(), 1);
    for (a, b) in peaks[0].iter().zip([33.5, 16., 14.]) {
        assert!((a - b).abs() < 0.001);
    }
    let temp = tempfile::tempdir()?;
    let data = Data {
        pairs: vec![89; 3 * 40 * 40 * 6],
        labels: vec![
            [40., 36., 11., 1.],
            [26., 30., 10., 1.],
            [30., 20., 14., 0.],
        ],
    };
    let losses = fit(temp.path(), Stage::Dense, data, 2, Device::Cpu)?;
    assert_eq!(losses.len(), 2);
    let local = Data {
        pairs: vec![124; 3 * 32 * 32 * 6],
        labels: vec![[0.; 3]; 3],
    };
    fit(temp.path(), Stage::Precision, local, 1, Device::Cpu)?;
    let models = super::Trajectory::load(
        &temp.path().join("dense-2.pt"),
        Some(&temp.path().join("precision.pt")),
        Device::Cpu,
    )?;
    let track = models.detect_sized(&[vec![80; 80 * 80 * 3]], 80, 80)?;
    assert_eq!(track.len(), 1);
    assert!(training_data::<4>(temp.path(), Stage::Dense).is_err());
    Ok(())
}

#[test]
fn detector_and_refinement_trials_have_disjoint_seeds() -> Result<()> {
    let mut used = std::collections::BTreeSet::new();
    for (split, count) in [
        ("crop", 6240),
        ("training", 2400),
        ("development", 960),
        ("holdout", 1000),
    ] {
        let ids = seeds(split)?;
        assert_eq!(ids.len(), count);
        for seed in ids {
            assert!(used.insert(seed), "overlap in {split} at {seed}");
        }
    }
    Ok(())
}

#[test]
fn matching_frames_and_positive_local_uncertainty() -> Result<()> {
    tch::set_num_threads(1);
    let net = Model::new(Architecture::Precision, Device::Cpu);
    let frames = vec![vec![104; 32 * 32 * 3]; 2];
    let result = super::refine(&net, &frames, 32, 32, &vec![vec![]]);
    assert!(result.unwrap_err().to_string().contains("proposal count"));
    let input = Tensor::randint(256, [3, 32, 32, 6], (Kind::Uint8, Device::Cpu));
    let output = net.forward(&input, false)?;
    assert_eq!(output.size(), [3, 6]);
    let delta = output.narrow(1, 0, 3);
    assert_eq!(delta.size(), [3, 3]);
    let scale = output.narrow(1, 3, 3).exp();
    assert!(bool::try_from(
        scale.isfinite().logical_and(&scale.gt(0.)).all()
    )?);
    Ok(())
}
