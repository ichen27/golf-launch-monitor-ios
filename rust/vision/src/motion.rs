//! Archived down-the-line motion experiments. Fit only checked training
//! bursts and score separate evaluation panels. No current model export.
use crate::Result;
use lead::{
    npz::Reader,
    spin_evidence::simulation::{coverage::motion::checked_bursts, track},
};
use serde_json::Value;
use std::{fs, path::Path};
use tch::{
    nn::{self, Module, ModuleT, OptimizerConfig},
    Device, Kind, Tensor,
};
mod checkpoint;
pub mod club;
pub mod infer;
pub mod spin;
pub mod study;

fn initial(n: i64) -> nn::Init {
    let b = 1. / (n as f64).sqrt();
    nn::Init::Uniform { lo: -b, up: b }
}
fn dense(path: nn::Path, widths: [i64; 4]) -> nn::Sequential {
    let mut net = nn::seq();
    for (i, d) in widths.windows(2).enumerate() {
        let p = &path / (2 * i);
        let w = p.var("weight", &[d[1], d[0]], initial(d[0]));
        let b = p.var("bias", &[d[1]], initial(d[0]));
        net = net.add_fn(move |x| x.linear(&w, Some(&b)));
        if i != 2 {
            net = net.add_fn(|x| x.silu());
        }
    }
    net
}
fn vector<const N: usize>(z: &mut Reader, key: &str) -> Result<[f64; N]> {
    z.vector(key)?
        .try_into()
        .map_err(|_| format!("invalid vector length {key}").into())
}
fn percentile(mut x: Vec<f64>, p: f64) -> f64 {
    x.sort_unstable_by(f64::total_cmp);
    let index = (x.len() - 1) as f64 * p;
    let a = x[index.floor() as usize];
    a + index.fract() * (x[index.ceil() as usize] - a)
}
struct Stats<const N: usize, const D: usize> {
    mean: [f64; N],
    scale: [f64; N],
    baseline: [f64; D],
}
impl<const N: usize, const D: usize> Stats<N, D> {
    fn fit(x: &[[f64; N]], y: &[[f64; D]]) -> Result<Self> {
        if y.is_empty() {
            return Err("missing training targets".into());
        }
        let (mean, scale) = track::standardize(x)?;
        let baseline =
            std::array::from_fn(|j| percentile(y.iter().map(|row| row[j]).collect(), 0.5));
        Ok(Self {
            mean,
            scale: scale.map(|v| v.max(1e-5)),
            baseline,
        })
    }
    fn apply(&self, x: [f64; N]) -> [f32; N] {
        std::array::from_fn(|i| ((x[i] - self.mean[i]) / self.scale[i]) as f32)
    }
    fn tensor(&self, x: &[[f64; N]]) -> Tensor {
        let data = x.iter().flat_map(|v| self.apply(*v)).collect::<Vec<_>>();
        Tensor::from_slice(&data).view([-1, N as i64])
    }
}
fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "historical motion replay under LEAD_MOTION"]
    fn original_blind_window() -> Result<()> {
        tch::set_num_threads(1);
        let root = std::path::PathBuf::from(std::env::var("LEAD_MOTION")?);
        let id = "001-45-high";
        let prediction = infer::Motion::load(&root)?.infer(&root.join("confirm").join(id))?;
        let expected = &read(&root.join("final.json"))?[id];
        eprintln!("historical synthetic motion replay {id} {prediction}");
        assert_eq!(
            prediction["track"].as_array().unwrap().len(),
            expected["track"].as_array().unwrap().len()
        );
        assert_eq!(prediction["last"], expected["last"]);
        for key in ["first", "spin"] {
            let actual: [f64; 2] = serde_json::from_value(prediction[key].clone())?;
            let reference: [f64; 2] = serde_json::from_value(expected[key].clone())?;
            assert_eq!(actual, reference, "{key}");
        }
        for key in ["launch", "club"] {
            let actual: Vec<f64> = serde_json::from_value(prediction[key].clone())?;
            let original: Vec<f64> = serde_json::from_value(expected[key].clone())?;
            assert_eq!(actual.len(), original.len());
            let drift = actual
                .iter()
                .zip(&original)
                .map(|(a, b)| (a - b).abs())
                .fold(0., f64::max);
            eprintln!("{key} max drift {drift}");
            assert!(drift < 0.1, "{key} {actual:?} vs {original:?}");
        }
        Ok(())
    }
    #[test]
    #[ignore = "archived motion controls under LEAD_MOTION"]
    fn original_development_windows() -> Result<()> {
        tch::set_num_threads(1);
        let root = std::path::PathBuf::from(std::env::var("LEAD_MOTION")?);
        let club = club::ClubNet::load(&root.join("club.pt"))?;
        let spin = spin::SpinNet::load(&root.join("spin.pt"))?;
        let tmp = tempfile::tempdir()?;
        club.save(&tmp.path().join("club.pt"))?;
        spin.save(&tmp.path().join("spin.pt"))?;
        let same = club::ClubNet::load(&tmp.path().join("club.pt"))?;
        let same_spin = spin::SpinNet::load(&tmp.path().join("spin.pt"))?;
        let examples = read(&root.join("dev-club.json"))?;
        let mut max = 0.0f64;
        let mut n = 0;
        for row in examples.as_array().unwrap().iter().take(32) {
            let mut z = Reader::open(
                &root
                    .join("dev")
                    .join(format!("{}.npz", row["name"].as_str().unwrap())),
            )?;
            let burst = club::Burst::read(&mut z)?;
            let result = club.predict(&burst)?;
            assert_eq!(result.delivery, same.predict(&burst)?.delivery);
            let expected: Option<[f64; 3]> = serde_json::from_value(row["prediction"].clone())?;
            assert_eq!(result.delivery.is_some(), expected.is_some());
            if let (Some(y), Some(v)) = (result.delivery, expected) {
                n += 1;
                for (a, b) in y.into_iter().zip(v) {
                    max = max.max((a - b).abs())
                }
            }
        }
        eprintln!("motion club {n} reads, max drift {max}");
        assert!(n > 0 && max < 0.01);
        let examples = read(&root.join("dev-spin.json"))?;
        let mut max = 0.0f64;
        let mut raw = 0;
        let mut ranked = 0;
        for row in examples.as_array().unwrap().iter().take(37) {
            let mut z = Reader::open(
                &root
                    .join("dev")
                    .join(format!("{}.npz", row["name"].as_str().unwrap())),
            )?;
            let input = spin::Input::read(&mut z)?;
            let p = spin.predict(&input, false)?;
            assert_eq!(p.score, same_spin.predict(&input, false)?.score);
            let raw_ok = p.raw == serde_json::from_value(row["raw"].clone())?;
            let selected_ok = p.selected.filter(|_| p.score >= 0.7)
                == serde_json::from_value(row["prediction"].clone())?;
            let delta = (p.score - row["score"].as_f64().unwrap()).abs();
            if !raw_ok || !selected_ok || delta > 0.001 {
                eprintln!(
                    "spin mismatch {row} -> raw {:?}, selected {:?}, confidence {}",
                    p.raw, p.selected, p.score
                );
            }
            raw += usize::from(raw_ok);
            ranked += usize::from(selected_ok);
            max = max.max(delta);
        }
        eprintln!(
            "motion spin raw {raw}/37, selected {ranked}/37, max confidence difference {max}"
        );
        assert_eq!((raw, ranked), (37, 37));
        assert!(max < 0.00001);
        Ok(())
    }
    #[test]
    fn normalizer_preserves_precision_and_rejects_cross_load() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("spin.pt");
        let store = nn::VarStore::new(Device::Cpu);
        let _model = spin::ranker(store.root() / "rank");
        let stats = Stats::fit(&[[1. / 3.; 14], [0.; 14]], &[[3200., -1.], [3700., 5.]])?;
        checkpoint::save(&file, &store, &stats)?;
        let restored = spin::SpinNet::load(&file)?;
        assert_eq!(restored.baseline(), [3450., 2.]);
        assert!(club::ClubNet::load(&file).is_err());
        Ok(())
    }
}
