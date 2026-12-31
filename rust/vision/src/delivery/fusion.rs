//! Offline transfer baseline conditioned on a separately fitted club model.
use super::{fit, Layer, Model, Panel, CENTER, SCALE};
use crate::{foam, Result};
use lead::{
    impact::contact::random::Rng,
    launch::Shot,
    spin_evidence::simulation::curriculum::{MATERIALS, PAIRS, VERSION},
};
use serde_json::{json, Value};
use std::{fs, path::Path};
use tch::{nn, Device, Kind, Tensor};
const OUTPUT: Shot = [20., 8., 6., 3500., 20.];

fn prior(x: &[f64; 18]) -> Shot {
    // Historical centered iron approximation. This was never a measured COR.
    let speed = x[12] * (x[1] - x[14]).to_radians().cos() * 1.755 / (1. + 0.04593 / 0.26);
    [speed, x[1], x[2], 5000., 0.]
}
struct Samples {
    rows: Vec<[f64; 18]>,
    targets: Vec<Shot>,
}
impl Samples {
    fn new(club: &Model, n: usize, seed: u32) -> Result<Self> {
        let panel = Panel::data(n, seed)?;
        let guess: Vec<Vec<f32>> = Vec::try_from(club.predict(&panel.input())?)?;
        let mut mask = Rng::new(seed as u64 + 211);
        let mut rows = Vec::with_capacity(n);
        let mut targets = Vec::with_capacity(n);
        for (r, y) in panel.rows.iter().zip(guess) {
            let mut x = [0.; 18];
            x[..12].copy_from_slice(&foam::inputs(r, mask.uniform() < 0.35)?);
            for i in 0..3 {
                x[12 + i] = y[i] as f64 * SCALE[i] + CENTER[i];
                x[15 + i] = y[3 + i] as f64 * SCALE[i];
            }
            rows.push(x);
            targets.push(r.regulation);
        }
        Ok(Self { rows, targets })
    }
    fn split(club: &Model, name: &str) -> Result<Self> {
        let (_, n, seed, _) = PAIRS
            .into_iter()
            .find(|r| r.0 == name)
            .ok_or("Missing fusion partition")?;
        Self::new(club, n, seed)
    }
}

fn evaluate(train: &Samples, test: &Samples, out: &Path, epochs: usize) -> Result<Value> {
    let (mean, scale) = foam::statistics(&train.rows)?;
    let (center, _) = foam::statistics(&train.targets)?;
    let x = foam::normalize(&train.rows, mean, scale);
    let xt = foam::normalize(&test.rows, mean, scale);
    let n = test.rows.len() as f64;
    let mut report = json!({"impulse_speed_mae":test.rows.iter().zip(&test.targets).map(|(x,y)|(prior(x)[0]-y[0]).abs()).sum::<f64>()/n});
    for mode in ["ball_only", "learned", "hybrid"] {
        tch::manual_seed(940);
        let width = if mode == "ball_only" { 12 } else { 18 };
        let offset = |r: &[f64; 18]| if mode == "hybrid" { prior(r) } else { center };
        let y: Vec<f32> = train
            .rows
            .iter()
            .zip(&train.targets)
            .flat_map(|(r, t)| {
                let base = offset(r);
                (0..5).map(move |j| ((t[j] - base[j]) / OUTPUT[j]) as f32)
            })
            .collect();
        let store = nn::VarStore::new(Device::Cpu);
        let p = store.root();
        let layers = [
            Layer::new(&p / 0, &[64, width]),
            Layer::new(&p / 2, &[48, 64]),
            Layer::new(&p / 4, &[5, 48]),
        ];
        let forward =
            |v: &Tensor| layers[2].linear(&layers[1].linear(&layers[0].linear(v).silu()).silu());
        fit(
            &store,
            &x.narrow(1, 0, width),
            &Tensor::from_slice(&y).view([-1, 5]),
            epochs,
            false,
            forward,
        )?;
        let _guard = tch::no_grad_guard();
        let preds: Vec<Vec<f32>> = Vec::try_from(Tensor::cat(
            &xt.narrow(1, 0, width)
                .split(512, 0)
                .iter()
                .map(forward)
                .collect::<Vec<_>>(),
            0,
        ))?;
        let mut mae = [0.; 5];
        for (i, row) in preds.iter().enumerate() {
            let base = offset(&test.rows[i]);
            let pred: Shot = std::array::from_fn(|j| base[j] + row[j] as f64 * OUTPUT[j]);
            if pred.iter().any(|v| !v.is_finite()) {
                return Err("Non-finite fusion output".into());
            }
            if mode == "hybrid" && i == 0 {
                fs::write(
                    out.join("fusion-check.json"),
                    serde_json::to_vec(&json!({"input":test.rows[0],"output":pred}))?,
                )?;
            }
            for j in 0..5 {
                mae[j] += (pred[j] - test.targets[i][j]).abs();
            }
        }
        report[mode] = json!(mae.map(|v| v / n));
        if mode == "hybrid" {
            let layers = layers
                .iter()
                .map(|l| {
                    Ok(foam::Layer {
                        weights: Vec::try_from(l.w.to_kind(Kind::Double))?,
                        bias: Vec::try_from(l.b.to_kind(Kind::Double))?,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            let bound = |init: f64, op: fn(f64, f64) -> f64| -> [f64; 18] {
                std::array::from_fn(|i| train.rows.iter().map(|r| r[i]).fold(init, op))
            };
            let payload = json!({"version":1,"curriculum":VERSION, "materials":MATERIALS, "mean":mean,"scale":scale,"outputScale":OUTPUT,"layers":layers,
                "lower":bound(f64::INFINITY,f64::min),"upper":bound(f64::NEG_INFINITY,f64::max)});
            fs::write(out.join("Fusion.json"), serde_json::to_vec(&payload)?)?;
        }
    }
    fs::write(out.join("fusion-report.json"), format!("{report:#}\n"))?;
    Ok(report)
}
pub fn reproduce_archived(out: &Path) -> Result<Value> {
    let club = Model::selected(out)?;
    evaluate(
        &Samples::split(&club, "fusion-train")?,
        &Samples::split(&club, "fusion-test")?,
        out,
        30,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn verify(dir: &Path) -> Result<()> {
        let payload: Value = serde_json::from_slice(&fs::read(dir.join("Fusion.json"))?)?;
        let check: Value = serde_json::from_slice(&fs::read(dir.join("fusion-check.json"))?)?;
        let x: [f64; 18] = serde_json::from_value(check["input"].clone())?;
        let scale: [f64; 18] = serde_json::from_value(payload["scale"].clone())?;
        let mean: [f64; 18] = serde_json::from_value(payload["mean"].clone())?;
        let mut z: Vec<f64> = (0..18).map(|j| (x[j] - mean[j]) / scale[j]).collect();
        let layers: Vec<foam::Layer> = serde_json::from_value(payload["layers"].clone())?;
        for (i, l) in layers.iter().enumerate() {
            z = l
                .weights
                .iter()
                .zip(&l.bias)
                .map(|(w, b)| {
                    let v = w.iter().zip(&z).map(|(a, b)| a * b).sum::<f64>() + b;
                    if i < 2 {
                        v / (1. + (-v).exp())
                    } else {
                        v
                    }
                })
                .collect();
        }
        assert_eq!(z.len(), 5);
        for j in 0..5 {
            let actual = prior(&x)[j] + z[j] * OUTPUT[j];
            assert!((actual - check["output"][j].as_f64().unwrap()).abs() < OUTPUT[j] * 1e-5);
        }
        Ok(())
    }
    #[test]
    fn three_arms_share_visible_rows_and_export_only_the_hybrid() -> Result<()> {
        tch::set_num_threads(1);
        let m = Model::new(super::super::Head::Tcn);
        let temp = tempfile::tempdir()?;
        let train = Samples::new(&m, 2048, 73201)?;
        let test = Samples::new(&m, 100, 73202)?;
        for r in &test.rows {
            if r[9] == 0. {
                assert_eq!(r[10..12], [0.; 2]);
            }
            assert!(r[15..].iter().all(|v| *v > 0.));
        }
        let report = evaluate(&train, &test, temp.path(), 1)?;
        for key in ["ball_only", "learned", "hybrid"] {
            assert_eq!(report[key].as_array().unwrap().len(), 5);
        }
        verify(temp.path())
    }
    #[test]
    #[ignore = "original fusion model and Swift fixture"]
    fn historical_fusion_probe() -> Result<()> {
        verify(Path::new(&std::env::var("LEAD_CLUB_LAB")?))
    }
    #[test]
    #[ignore = "archived checkpoints and 49,152 case fit"]
    fn historical_selected_refit() -> Result<()> {
        tch::set_num_threads(2);
        let dir = std::path::PathBuf::from(std::env::var("LEAD_CLUB_LAB")?);
        let out = tempfile::tempdir()?;
        for name in ["club.json", "tcn.pt", "transformer.pt"] {
            fs::copy(dir.join(name), out.path().join(name))?;
        }
        let report = reproduce_archived(out.path())?;
        eprintln!("paired transfer {report}");
        assert!(
            report["hybrid"][0].as_f64().unwrap() < report["impulse_speed_mae"].as_f64().unwrap()
        );
        verify(out.path())
    }
}
