//! Reproduce the archived contact study on CPU-only synthetic inputs.
//! The experiments have no app deployment or training entry point.
use crate::Result;
pub mod rtx;
use dimple_ios_tools::shared::study::{self, Law, Samples};
use lead::{
    portrait::views::offset_strike,
    spin_evidence::simulation::{direction, launch_values},
};
use serde_json::{json, Value};
use tch::{
    nn::{AdamW, Init, OptimizerConfig, VarStore},
    Device, Kind, Reduction, Tensor,
};

fn offset(
    club: &str,
    [speed, path, attack, face, loft, side, height]: [f64; 7],
    cor: f64,
    friction: f64,
) -> Result<[f64; 5]> {
    let wood = club == "Driver" || club.ends_with(" wood");
    let mass = match club {
        "Driver" => 0.203,
        "PW" | "GW" | "SW" | "LW" => 0.291,
        _ => {
            let n = club
                .split_once(' ')
                .ok_or("invalid contact club")?
                .0
                .parse::<u32>()? as f64;
            if wood {
                0.207 + 0.003 * n
            } else {
                0.217 + 0.007 * n
            }
        }
    };
    let normal = direction(face, loft);
    let toe = direction(face + 90., 0.);
    let arm = normal * (if wood { 0.04 } else { 0.008 })
        + side * 0.001 * toe
        + (height * 0.001 - if wood { 0. } else { 0.013 }) * normal.cross(toe);
    let moments = if wood {
        [0.0003, 0.0003, 0.00045]
    } else {
        [0.00025, 0.00009, 0.00024]
    };
    let [v, w, _, _] = offset_strike(
        direction(path, attack) * (0.44704 * speed),
        normal,
        mass,
        moments.into(),
        arm,
        cor,
        friction,
    )?;
    Ok(launch_values(v, w))
}
fn matrix(data: &[Vec<f64>]) -> Result<Tensor> {
    let width = data.first().ok_or("empty training panel")?.len();
    if width == 0
        || data
            .iter()
            .any(|r| r.len() != width || r.iter().any(|v| !(*v as f32).is_finite()))
    {
        return Err("training requires finite paired examples".into());
    }
    let v = data.iter().flatten().map(|&x| x as f32).collect::<Vec<_>>();
    Ok(Tensor::from_slice(&v).view([data.len() as i64, width as i64]))
}
fn gain(xs: &[Vec<f64>]) -> Tensor {
    let values = xs
        .iter()
        .flat_map(|x| {
            (0..7).map(|j| {
                let w = x[60 + j];
                if x[13 + j] == 1. && (0.0..=1.).contains(&w) {
                    (1. - w) as f32
                } else {
                    1.
                }
            })
        })
        .collect::<Vec<_>>();
    Tensor::from_slice(&values).view([xs.len() as i64, 7])
}

/// Fit the delivery residual or Cartesian spin correction using the
/// original order of parameter initialization and minibatch permutations.
pub fn fit_network(samples: &Samples, epochs: usize, seed: i64) -> Result<Value> {
    if epochs == 0 || samples.x.len() != samples.y.len() {
        return Err("invalid paired training sizes".into());
    }
    let x = matrix(&samples.x)?;
    let y = matrix(&samples.y)?;
    let (n, width) = x.size2()?;
    let out = y.size()[1];
    if !matches!((width, out), (57 | 67, 7) | (69 | 79, 2)) {
        return Err("invalid shared training width".into());
    }
    let trust = (width == 67).then(|| gain(&samples.x));
    tch::set_num_threads(2);
    tch::manual_seed(seed);
    let store = VarStore::new(Device::Cpu);
    let mut layers = Vec::new();
    for (i, dims) in [width, 64, 48, out].windows(2).enumerate() {
        let scale = (dims[0] as f64).sqrt().recip();
        let init = Init::Uniform {
            lo: -scale,
            up: scale,
        };
        let root = store.root() / i;
        layers.push((
            root.var("weight", &[dims[1], dims[0]], init),
            root.var("bias", &[dims[1]], init),
        ));
    }
    let mut opt = AdamW::default().build(&store, 0.004)?;
    for epoch in 0..epochs {
        let phase = std::f64::consts::PI * epoch as f64 / epochs as f64;
        opt.set_lr(0.0004 + 0.0018 * (1. + phase.cos()));
        for ids in Tensor::randperm(n, (Kind::Int64, Device::Cpu)).split(1024, 0) {
            let mut pred = x.index_select(0, &ids);
            for (i, (w, b)) in layers.iter().enumerate() {
                pred = pred.linear(w, Some(b));
                if i < 2 {
                    pred = pred.relu();
                }
            }
            if let Some(g) = &trust {
                pred *= g.index_select(0, &ids);
            }
            let loss = pred.smooth_l1_loss(&y.index_select(0, &ids), Reduction::Mean, 0.35);
            if !f64::try_from(&loss)?.is_finite() {
                return Err("non-finite impact loss".into());
            }
            opt.backward_step(&loss);
        }
    }
    let mut encoded = vec![];
    for (w, b) in layers {
        // The archived model fingerprint uses widened float32 weights.
        let weights = Vec::<Vec<f64>>::try_from(w.to_kind(Kind::Double))?;
        let bias = Vec::<f64>::try_from(b.to_kind(Kind::Double))?;
        encoded.push(json!({"weights":weights,"bias":bias}));
    }
    Ok(Value::Array(encoded))
}
pub fn reproduce_archived(recipe: &str, events: usize, epochs: usize) -> Result<(Value, Value)> {
    study::reproduce(recipe, events, epochs, offset, fit_network)
}
pub fn score_archived(
    model: &Value,
    split: &str,
    events: usize,
    law: Law,
) -> Result<(Value, Value)> {
    let panel = study::generate(split, events, &[law], offset)?;
    study::score(model, &panel)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trusted_delivery_masks_loss_and_unknowns_remain_movable() -> Result<()> {
        let mut x = vec![0.; 67];
        x[13..20].fill(1.);
        x[60..67].fill(1.);
        let mut p = Samples {
            x: vec![x; 16],
            y: vec![vec![1.; 7]; 16],
        };
        let baseline = fit_network(&p, 1, 971)?;
        p.y.iter_mut().for_each(|r| r.fill(-1.));
        // A fully trusted component never contributes a data gradient.
        let masked = gain(&p.x);
        assert_eq!(f64::try_from(masked.sum(Kind::Double))?, 0.);
        for r in &mut p.x {
            r[60] = -1.;
            r[61] = 0.;
            r[15] = 0.;
        }
        assert_eq!(f64::try_from(gain(&p.x).sum(Kind::Double))?, 48.);
        assert_ne!(fit_network(&p, 1, 971)?[2]["bias"], baseline[2]["bias"]);
        p.y[0][0] = f64::INFINITY;
        assert!(fit_network(&p, 1, 971).is_err());
        Ok(())
    }
    #[test]
    fn offset_law_produces_both_sliding_and_sticking_contacts() -> Result<()> {
        if std::process::Command::new("node")
            .arg("--version")
            .output()
            .is_err()
        {
            return Ok(());
        }
        let mut clubs = std::collections::BTreeSet::new();
        let mut sliding = [false; 2];
        let panel = study::generate("dev2", 1320, &[Law::Offset], |club, d, cor, friction| {
            let y = offset(club, d, cor, friction)?;
            clubs.insert(club.to_string());
            let v = direction(y[2], y[1]);
            let n = direction(d[3], d[4]);
            let c = v.dot(n);
            let shear = (v - n * c).length();
            sliding[usize::from((shear - friction * c).abs() < 1e-9)] = true;
            assert!(shear <= friction * c + 1e-9);
            Ok(y)
        })?;
        assert_eq!(clubs.len(), 13);
        assert_eq!(sliding, [true, true]);
        assert_eq!(panel.len(), 4620);
        Ok(())
    }
    #[test]
    fn reproducible_archive_path_and_joint_counts() -> Result<()> {
        if ["swiftc", "node"].iter().any(|tool| {
            std::process::Command::new(tool)
                .arg("--version")
                .output()
                .is_err()
        }) {
            return Ok(());
        }
        let (model, meta) = reproduce_archived("confidence", 928, 1)?;
        assert_eq!(model["version"], 2);
        assert!(meta["correctionRows"].as_u64().unwrap() > 0);
        let (views, agreement) = score_archived(&model, "dev3", 44, Law::Offset)?;
        assert_eq!(views.as_object().unwrap().len(), 4);
        assert_eq!(agreement.as_object().unwrap().len(), 6);
        Ok(())
    }
}
