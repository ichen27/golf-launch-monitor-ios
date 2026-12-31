//! December 22 fast-shutter controls. Read-only inspection of historical
//! motion, paired 80 px crops and exact checkpoint inputs. No training path.
use super::*;
use crate::venue::flight_study::optics::REST;
use crate::venue::flight_study::{
    digest, list,
    movie::acquire::sweep::{self, transfer},
    read, DETECTOR,
};
use glam::DVec3 as V;
use std::path::{Path, PathBuf};
use sweep::{components::FEATURES, pack::Row};

pub const SHUTTERS: [f64; 8] = [0.0005, 0.0008, 0.001, 0.0012, 0.0014, 0.0017, 0.002, 0.0028];

pub fn trajectory(seed: u32, variant: usize) -> Result<(&'static str, Vec<Projection>)> {
    if !DETECTOR.contains(&seed) || variant >= SHUTTERS.len() {
        return Err("expected an optical training family and declared exposure".into());
    }
    let view = if (seed + variant as u32).is_multiple_of(4) {
        "trail"
    } else {
        "lead"
    };
    let Sample {
        mut camera,
        velocity,
        ..
    } = sample(seed, view, false)?;
    let mut rng = Rng::from_words([seed, variant as u32, 583, 0]);
    camera.eye = REST + uniform(&mut rng, 0.65, 1.04) * (camera.eye - REST);
    let direction = velocity.normalize();
    let speed = uniform(&mut rng, 50., 81.);
    let normal = (V::Z - direction.z * direction).normalize();
    let acceleration = speed.powi(2)
        * (uniform(&mut rng, 0.0006, 0.0027) * normal
            - uniform(&mut rng, 0.003, 0.006) * direction)
        - 9.80665 * V::Z;
    let n = if variant.is_multiple_of(2) { 11 } else { 5 };
    let t = uniform(&mut rng, 0.003, 0.015);
    let path = (0..n)
        .map(|i| {
            let s = t + SHUTTERS[variant] * (i - n / 2) as f64 / n as f64;
            camera.project(REST + speed * s * direction + 0.5 * s * s * acceleration)
        })
        .collect();
    Ok((view, path))
}
pub fn local_pair(seed: u32, variant: usize) -> Result<Option<(&'static str, LocalPair)>> {
    let (view, mut path) = trajectory(seed, variant)?;
    if path
        .iter()
        .any(|p| !(0.0..960.).contains(&p.pixel.x) || !(0.0..540.).contains(&p.pixel.y))
    {
        return Ok(None);
    }
    let mut rng = Rng::from_words([seed, variant as u32, 184, 0]);
    let lo = P::splat(3.)
        - path
            .iter()
            .map(|p| p.pixel - p.radius)
            .fold(P::splat(f64::INFINITY), P::min);
    let hi = P::splat(76.)
        - path
            .iter()
            .map(|p| p.pixel + p.radius)
            .fold(P::splat(f64::NEG_INFINITY), P::max);
    if hi.cmplt(lo).any() {
        return Ok(None);
    }
    let shift = P::new(uniform(&mut rng, lo.x, hi.x), uniform(&mut rng, lo.y, hi.y));
    for p in &mut path {
        p.pixel += shift;
    }
    let mut current = Raster::background(&mut rng, 80, 80);
    let base = current.pixels.clone();
    for _ in 0..2 {
        let center = P::new(uniform(&mut rng, 1., 79.), uniform(&mut rng, 1., 79.));
        current.clutter(&mut rng, center, 1.);
    }
    let target = (rng.uniform() > 0.20).then_some(path[path.len() / 2]);
    if target.is_some() {
        current.paint(&path, uniform(&mut rng, 180., 255.));
    }
    let sigma = uniform(&mut rng, 0.36, 1.10);
    let light = ["day", "dim", "dark", "day"][(seed as usize + 2 * variant) % 4];
    let mut sensor = Sensor::new(seed, view_index(view)? as usize, light)?;
    sensor.rng = rng;
    Ok(Some((
        view,
        LocalPair {
            base: sensor.apply(&blur(&base, 80, sigma)),
            frame: sensor.apply(&blur(&current.pixels, 80, sigma)),
            target,
        },
    )))
}

fn pinned(snapshot: &transfer::Receipts, current: &transfer::Receipts) -> Result<()> {
    if snapshot.is_empty() || snapshot.iter().any(|(k, v)| current.get(k) != Some(v)) {
        return Err("checkpoint differs from delivered RTX batches".into());
    }
    Ok(())
}
/// Read-only reconstruction of the original capped selection. The burst
/// index is intentionally never a detector feature. The historical receipt
/// is not accepted by the coupled-only native detector trainer.
pub struct Sources {
    pub original: Vec<(PathBuf, String)>,
    rows: Vec<Row>,
}

impl Sources {
    pub fn examples(
        &self,
    ) -> impl ExactSizeIterator<Item = ([f32; FEATURES], Option<[f32; 3]>)> + '_ {
        self.rows.iter().map(|r| {
            let x = std::array::from_fn(|i| r[i + 1]);
            let y = (r[25] != 0.).then_some([r[23], r[24], r[25]]);
            (x, y)
        })
    }
}

pub fn sources(base: &Path, package: &Path, data: &Path, checkpoint: &Path) -> Result<Sources> {
    let config = read(&checkpoint.join("sweep.json"))?;
    let provenance = read(&checkpoint.join("flight-detector-receipt.json"))?;
    let hashes = transfer::expansion_manifests(base)?;
    if hashes
        .iter()
        .map(|p| Some(p.1.as_str()))
        .ne(list(&provenance["manifests"])?.iter().map(|v| v.as_str()))
        || provenance["detector"] != digest(&checkpoint.join("FlightDetector.json"))?
        || provenance["optical_seeds"] != serde_json::json!([DETECTOR.start, DETECTOR.end])
    {
        return Err("changed base training inputs".into());
    }
    let (hash, plan) = sweep::checked(package, false)?;
    if config["plan"] != hash {
        return Err("changed motion plan".into());
    }
    let snapshot: transfer::Receipts = serde_json::from_value(config["receipts"].clone())?;
    pinned(&snapshot, &transfer::batches(data)?)?;
    let groups = transfer::load(data, package, &plan, &snapshot)?;
    let selection = transfer::sample(&groups, false)?;
    let disks = selection.train.iter().filter(|r| r[25] != 0.).count();
    if config["selected"] != selection.train.len()
        || config["selected_disks"] != disks
        || provenance["sweep_components"] != selection.train.len()
    {
        return Err("inconsistent RTX training sample".into());
    }
    Ok(Sources {
        original: hashes,
        rows: selection.train,
    })
}

pub fn audit_checkpoint(
    base: &Path,
    package: &Path,
    data: &Path,
    checkpoint: &Path,
) -> Result<(usize, usize)> {
    let src = sources(base, package, data, checkpoint)?;
    Ok((
        src.rows.len(),
        src.examples().filter(|(_, y)| y.is_some()).count(),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};
    #[test]
    fn closer_faster_training_directions_with_and_without_ball() -> Result<()> {
        assert!(trajectory(DETECTOR.end, 0).is_err());
        assert!(trajectory(DETECTOR.start, 8).is_err());
        let mut cases = BTreeSet::new();
        let mut long = BTreeSet::new();
        let mut wide = false;
        for seed in DETECTOR.take(16) {
            for i in 0..8 {
                let (view, path) = trajectory(seed, i)?;
                let center = path[path.len() / 2];
                let Some((name, pair)) = local_pair(seed, i)? else {
                    continue;
                };
                assert_eq!(view, name);
                cases.insert((view, pair.target.is_none()));
                if view == "lead" && center.radius >= 10. {
                    wide = true;
                }
                if path.last().unwrap().pixel.distance(path[0].pixel) > 3. * center.radius {
                    long.insert(view);
                }
                assert_eq!(pair.frame.len(), 6400);
                assert_eq!(pair.frame, local_pair(seed, i)?.unwrap().1.frame);
                if let Some(target) = pair.target {
                    assert_eq!(target.radius, center.radius);
                    assert!((target.pixel - target.radius).min_element() >= 3. - 1e-9);
                    assert!((target.pixel + target.radius).max_element() <= 76. + 1e-9);
                }
            }
        }
        assert!(wide);
        assert_eq!(cases.len(), 4);
        assert_eq!(long, BTreeSet::from(["lead", "trail"]));
        Ok(())
    }
    #[test]
    fn checkpoint_examples_separate_detector_features_from_targets() {
        let mut row = [1.; 26];
        row[0] = 9.;
        row[23..].copy_from_slice(&[0.05, -0.25, 1.1]);
        let mut negative = row;
        negative[23..].fill(0.);
        let source = Sources {
            original: vec![],
            rows: vec![row, negative],
        };
        assert_eq!(
            source.examples().collect::<Vec<_>>(),
            [([1.; 22], Some([0.05, -0.25, 1.1])), ([1.; 22], None),]
        );
    }
    #[test]
    fn checkpoint_ignores_new_groups_and_rejects_replacements() -> Result<()> {
        let first = BTreeMap::from([(
            "Bay-000000".into(),
            BTreeMap::from([("rows.npz".into(), "old".into())]),
        )]);
        let mut current = first.clone();
        current.insert("Bay-000004".into(), BTreeMap::new());
        pinned(&first, &current)?;
        current.insert("Bay-000000".into(), BTreeMap::new());
        assert!(pinned(&first, &current).is_err());
        Ok(())
    }
}
