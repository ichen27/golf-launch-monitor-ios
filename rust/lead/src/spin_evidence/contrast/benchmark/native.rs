//! Archive-only adapter for the original native detector and AirborneTrack.
//! The per-clip model input includes an approximate origin, never the impact
//! frame, the strike state, or the answers used by the independent scorer.
use super::super::{image::gray, BurstCamera};
use super::{
    error, frames, fs, geometry, json, lock, locked, map, parse, save, BTreeMap, BTreeSet, Path,
    Result, Value, CENTER, P, RADIUS, V,
};
use crate::{
    spin_evidence::dual::digest,
    venue::flight_study::{self, movie::acquire::sweep::native::Bridge},
};
use sha2::{Digest, Sha256};
use std::io::Read;
use zip::ZipArchive;

const ANCHOR: usize = 8;

pub fn archived_inputs(
    directory: &Path,
    cfg: &Value,
    mut visit: impl FnMut(&str, &Value, &[u8]) -> Result<()>,
) -> Result<()> {
    let split = cfg["split"]
        .as_str()
        .filter(|v| matches!(*v, "test" | "dev"))
        .ok_or("invalid split")?;
    let inputs = locked(
        &directory.join(format!("{split}-inputs.json")),
        &cfg["inputs_sha256"],
    )?;
    let manifest = map(&inputs)?;
    if manifest.len() != cfg["count"].as_u64().ok_or("missing launch clip count")? as usize {
        return Err("incorrect number of launch clips".into());
    }
    let mut seen = BTreeSet::new();
    let mut paths = BTreeSet::new();
    for entry in fs::read_dir(directory).map_err(error)? {
        let path = entry.map_err(error)?.path();
        if path
            .file_name()
            .and_then(|f| f.to_str())
            .is_some_and(|f| f.starts_with(&format!("{split}-")) && f.ends_with(".zip"))
        {
            paths.insert(path);
        }
    }
    for path in paths {
        let mut archive = ZipArchive::new(fs::File::open(path).map_err(error)?).map_err(error)?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(error)?;
            let uid = entry
                .name()
                .strip_suffix(".npz")
                .filter(|v| !v.is_empty() && !v.contains(['/', '\\']))
                .ok_or("unexpected launch clip")?
                .to_owned();
            let setup = manifest.get(&uid).ok_or("unexpected launch clip")?;
            if !seen.insert(uid.clone()) {
                return Err("duplicate launch clip".into());
            }
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).map_err(error)?;
            if setup["sha256"] != format!("{:x}", Sha256::digest(&bytes)) {
                return Err("corrupt launch clip".into());
            }
            visit(&uid, setup, &bytes)?;
        }
    }
    if seen.len() != manifest.len() {
        return Err("incomplete launch split".into());
    }
    Ok(())
}

pub fn camera_setup(uid: &str, info: &Value) -> Result<(BurstCamera, [f64; 3], Value)> {
    let config = &info["camera"];
    if config.get("width").is_some_and(|v| v != 960)
        || config.get("height").is_some_and(|v| v != 540)
        || info["fps"] != 240
    {
        return Err("unexpected sensor or cadence".into());
    }
    let camera = geometry(config)?;
    let calibration = camera.calibration;
    let basis = calibration.rotation;
    let radius = parse::<f64>(&info["diameter_mm"])? / 2000.;
    let height = radius + parse::<f64>(&info["tee_m"])?;
    let rest = basis * (V::Z * height - camera.eye);
    if !(0.005..=0.05).contains(&radius) || rest.z <= radius {
        return Err("invalid ball setup".into());
    }
    let (pos, d) = camera.project(height);
    let mount = json!({"id":uid,"rest":rest.to_array(),"height":camera.eye.z,"focal":calibration.focal,"up":basis.z_axis.to_array(),"forward":basis.x_axis.to_array()});
    Ok((calibration, [pos.x, pos.y, d * radius / RADIUS], mount))
}

/// Detector times already incorporate row readout in the distorted image.
pub fn pinhole(cam: BurstCamera, observations: &[[f64; 5]]) -> Vec<[f64; 5]> {
    let mut out = Vec::new();
    'point: for &[time, x, y, diameter, confidence] in observations {
        let distorted = (P::new(x, y) - CENTER) / cam.focal;
        let mut uv = distorted;
        let mut scale = 1.;
        for _ in 0..16 {
            scale = 1. + cam.k1 * uv.length_squared();
            if !(scale > 0.5 && scale < 1.5) {
                continue 'point;
            }
            uv = distorted / scale;
        }
        let check = uv * (1. + cam.k1 * uv.length_squared());
        let p = CENTER + cam.focal * uv;
        if (check - distorted).abs().max_element() < 1e-7
            && (p - CENTER).abs().cmple(CENTER + P::splat(0.5)).all()
        {
            out.push([time, p.x, p.y, diameter / scale, confidence]);
        }
    }
    out
}

pub fn launch(fit: &Value) -> Result<Option<[f64; 3]>> {
    if fit["result"] != "resolved" {
        return Ok(None);
    }
    let [forward, _, up]: [f64; 3] = parse(&fit["velocity"])?;
    let speed = parse(&fit["mph"])?;
    if forward <= 0. || up <= 0. || !(1.0..=230.).contains(&speed) {
        return Ok(None);
    }
    Ok(Some([
        speed,
        parse(&fit["elevation"])?,
        parse(&fit["direction"])?,
    ]))
}

pub struct Native<'a> {
    pub detector: &'a Path,
    pub solver: &'a Path,
    pub weights: BTreeMap<String, &'a Path>,
    pub temporal: Option<&'a Path>,
}

impl Native<'_> {
    fn temporal_for(&self, name: &str) -> bool {
        name == "selected" && self.temporal.is_some()
    }
    fn provenance(&self, cfg: &Value) -> Result<Value> {
        let mut run = json!({"detector":digest(self.detector)?,"solver":digest(self.solver)?,"adapter":format!("{:x}",Sha256::digest(include_bytes!("native.rs"))),
            "models":{},"anchor":ANCHOR,"inputs_sha256":cfg["inputs_sha256"]});
        if let Some(path) = self.temporal {
            run["temporal_detector"] = json!(digest(path)?);
        }
        if self.weights.is_empty() {
            return Err("no native weights".into());
        }
        for (name, path) in &self.weights {
            if name.is_empty() || name.contains(['/', '\\']) {
                return Err("invalid model name".into());
            }
            run["models"][name] = json!(digest(path)?);
        }
        Ok(run)
    }
    pub fn compare_archived(&self, directory: &Path, split: &str, out: &Path) -> Result<()> {
        let cfg = lock(split)?;
        let initial = self.provenance(&cfg)?;
        if let Some(p) = out.parent() {
            fs::create_dir_all(p).map_err(error)?;
        }
        fs::create_dir(out).map_err(error)?;
        save(&out.join("run.json"), &initial)?;
        let mut predictors = BTreeMap::new();
        for (name, path) in &self.weights {
            let bin = if self.temporal_for(name) {
                self.temporal.unwrap()
            } else {
                self.detector
            };
            predictors.insert(
                name.clone(),
                (Bridge::open(bin, Some(path)).map_err(error)?, Vec::new()),
            );
        }
        let tmp = tempfile::tempdir().map_err(error)?;
        let file = tmp.path().join("clip.npz");
        archived_inputs(directory, &cfg, |id, info, bytes| {
            let (cam, raw, mount) = camera_setup(id, info)?;
            let n: usize = parse(&info["frames"])?;
            if !(2..=64).contains(&n) {
                return Err("invalid burst length".into());
            }
            fs::write(&file, bytes).map_err(error)?;
            let mut luma = Vec::with_capacity(n * 960 * 540);
            for frame in frames(&file, n)? {
                luma.extend(frame.as_chunks::<3>().0.iter().map(|&bgr| gray(bgr)));
            }
            let times: Vec<_> = (0..n).map(|i| (i as f64 - ANCHOR as f64) / 240.).collect();
            for (name, (predict, requests)) in &mut predictors {
                let response = predict
                    .measure(&luma, &times, Some(raw), cam.readout)
                    .map_err(error)?;
                if response.as_array().map(Vec::len)
                    != Some(1 + usize::from(self.temporal_for(name)))
                {
                    return Err("unexpected number of detector tracks".into());
                }
                let rows: Vec<[f64; 5]> = parse(&response[0])?;
                let mut request = mount.clone();
                request["observations"] = json!(pinhole(cam, &rows));
                requests.push(request);
            }
            Ok(())
        })?;
        let mut outputs = BTreeMap::new();
        for (name, (predict, requests)) in predictors {
            predict.finish().map_err(error)?;
            let mut predictions = json!({});
            for fit in flight_study::geometry(self.solver, &requests).map_err(error)? {
                let id = fit["id"].as_str().ok_or("missing id")?;
                predictions[id] = json!(launch(&fit)?);
            }
            let model = if self.temporal_for(&name) {
                "Lead temporal transfer and AirborneTrack"
            } else {
                "Native regulation detector and AirborneTrack"
            };
            outputs.insert(name.clone(), json!({"inputs_sha256":cfg["inputs_sha256"],"weights":[initial["models"][&name]],"model":model,"predictions":predictions}));
        }
        if self.provenance(&cfg)? != initial {
            return Err("detector, solver or weights changed during inference".into());
        }
        let mut frozen = json!({});
        for (name, result) in outputs {
            let path = out.join(format!("{name}.json"));
            save(&path, &result)?;
            frozen[name] = json!(digest(&path)?);
        }
        save(&out.join("freeze.json"), &frozen)
    }
}

/// Apply a frozen DenseBall + PrecisionNet pipeline without passing the
/// benchmark answers or native detector input directory to the model.
pub fn predict_with(
    directory: &Path,
    cfg: &Value,
    weights: [&Path; 2],
    device: &str,
    mut measure: impl FnMut(&Value, &[Vec<u8>]) -> Result<Option<[f64; 3]>>,
) -> Result<Value> {
    let hashes = || -> Result<_> { Ok([digest(weights[0])?, digest(weights[1])?]) };
    let before = hashes()?;
    let mut predictions = json!({});
    for (uid, setup) in map(&super::inputs(directory, cfg)?)? {
        let mut rgb = frames(
            &directory.join(format!("{uid}.npz")),
            parse(&setup["frames"])?,
        )?;
        for img in &mut rgb {
            for pixel in img.as_chunks_mut::<3>().0 {
                pixel.swap(0, 2);
            }
        }
        predictions[uid] = json!(measure(&setup["camera"], &rgb)?);
    }
    if hashes()? != before {
        return Err("weights changed during inference".into());
    }
    Ok(
        json!({"inputs_sha256":cfg["inputs_sha256"],"predictions":predictions,"model":"DenseBall + PrecisionNet / regulation fit","device":device,"weights":before}),
    )
}
