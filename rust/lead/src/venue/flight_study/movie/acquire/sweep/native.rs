//! Bounded binary protocol for the existing Swift camera. The child receives
//! unmarked luma and timestamps only. Reference labels stay in Rust.
use super::*;
use dimple_camera_ci::models;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdout, Command, Stdio},
};

pub struct Bridge {
    proc: Child,
    output: BufReader<ChildStdout>,
}
impl Bridge {
    pub fn open(binary: &Path, weights: Option<&Path>) -> Result<Self> {
        let mut command = Command::new(binary.canonicalize()?);
        if let Some(weights) = weights {
            models::verify_model(weights, None)?;
            command.arg(weights.canonicalize()?);
        }
        let mut proc = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let output = BufReader::new(proc.stdout.take().ok_or("missing bridge output")?);
        Ok(Self { proc, output })
    }
    pub fn measure(
        &mut self,
        frames: &[u8],
        times: &[f64],
        rest: Option<[f64; 3]>,
        readout: f64,
    ) -> Result<Value> {
        if !(2..=64).contains(&times.len())
            || times.iter().any(|t| !t.is_finite())
            || !readout.is_finite()
            || rest.is_some_and(|r| r.iter().any(|v| !v.is_finite()))
        {
            return Err("invalid detector clock or rest position".into());
        }
        let (w, h) = if frames.len() == times.len() * 960 * 540 {
            (960, 540)
        } else if frames.len() == times.len() * 80 * 80 {
            (80, 80)
        } else {
            return Err("expected native luma frames or paired patches".into());
        };
        let header = serde_json::to_vec(
            &json!({"width":w,"height":h,"times":times,"rest":rest,"readout":readout}),
        )?;
        let input = self.proc.stdin.as_mut().ok_or("missing camera input")?;
        input.write_all(&u32::try_from(header.len())?.to_le_bytes())?;
        input.write_all(&header)?;
        input.write_all(frames)?;
        input.flush()?;
        let mut line = String::new();
        if self.output.read_line(&mut line)? == 0 {
            return Err("incomplete native detector response".into());
        }
        Ok(serde_json::from_str(&line)?)
    }
    pub fn finish(mut self) -> Result<()> {
        self.proc
            .stdin
            .take()
            .ok_or("closed camera bridge")?
            .write_all(&0u32.to_le_bytes())?;
        if !self.proc.wait()?.success() {
            return Err("native extraction failed".into());
        }
        Ok(())
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        if self.proc.try_wait().ok().flatten().is_none() {
            let _ = self.proc.kill();
            let _ = self.proc.wait();
        }
    }
}

pub mod signal;
mod trees;
use crate::venue::flight_study::{
    expansion as base,
    optics::{Camera, CLOCK, REST},
    splits,
};
use pack::Row;
use std::collections::BTreeMap;

fn manifest(folder: &Path, hash: &str) -> Result<Value> {
    let path = folder.canonicalize()?.join("complete.json");
    base::verified(&path, &json!(hash))?;
    let m = read(&path)?;
    pack::enrolled(&m)?;
    let exposure = number(&m["exposure_s"])?;
    if m["schema"] != "dimple-rtx-expansion-v1" || exposure <= 0. || exposure > 1. / 240. {
        return Err("unexpected expansion exposure".into());
    }
    for c in list(&m["clips"])? {
        base::validate(c)?;
    }
    Ok(m)
}

fn rendered(bridge: &mut Bridge, dir: &Path, clip: &Value, exposure: f64) -> Result<Vec<Row>> {
    let frames = base::frames(dir, clip)?;
    let times = CLOCK.map(|t| t as f64 / 240.).collect::<Vec<_>>();
    let proposals = bridge.measure(&frames, &times, None, 0.)?;
    let views = list(&proposals)?;
    if views.len() != 26 {
        return Err("expected 26 detector observations".into());
    }
    let mut rng = pack::seed(clip)?;
    let camera = Camera::read(&clip["camera"])?;
    let rest = camera.project(REST);
    let stop = clip["first_contact_tick"].as_f64();
    let mut result = Vec::new();
    let positions = list(&clip["centers_m"])?;
    for (i, view) in views.iter().enumerate() {
        let tick = i as i32 - 1;
        if tick <= 0 || stop.is_some_and(|s| tick as f64 + 120. * exposure >= s) {
            continue;
        }
        let center = camera.project(crate::venue::point(&positions[i + 1])?);
        if center.pixel.distance(rest.pixel) < 0.9 * rest.radius {
            continue;
        }
        let [x, y] = center.pixel.to_array();
        let target = ((0.0..960.).contains(&x) && (0.0..540.).contains(&y)).then_some([
            x,
            y,
            2. * center.radius,
        ]);
        let candidates: Vec<components::Candidate> = serde_json::from_value(view.clone())?;
        result.extend(pack::examples(&candidates, target, tick, 8, &mut rng)?);
    }
    Ok(result)
}

fn train(
    binary: &Path,
    batches: &[(PathBuf, String)],
    out: &Path,
    supplement: &[Row],
    fractions: Option<&[f64]>,
) -> Result<Value> {
    if out.try_exists()? {
        return Err("model output already exists".into());
    }
    let (mut samples, mut receipts, mut hashes) = (Vec::new(), Vec::new(), BTreeSet::new());
    let mut bridge = Bridge::open(binary, None)?;
    for (folder, sha) in batches {
        let m = manifest(folder, sha)?;
        for clip in list(&m["clips"])? {
            if !hashes.insert(string(&clip["sha256"])?.to_owned()) {
                return Err("duplicate training burst".into());
            }
            let rows = rendered(&mut bridge, folder, clip, number(&m["exposure_s"])?)?;
            receipts.push(json!({"file":clip["file"],"sha256":clip["sha256"],"samples":rows.len(),"disks":rows.iter().filter(|r|r[25]!=0.).count()}));
            samples.extend(rows);
        }
    }
    bridge.finish()?;
    if !samples.iter().any(|r| r[25] != 0.) {
        return Err("missing expansion supervision".into());
    }
    let weights = fractions
        .map(|f| trees::component_weights(samples.len(), supplement.len(), f))
        .transpose()?;
    samples.extend_from_slice(supplement);
    let model = trees::fit(&samples, weights.as_deref())?;
    let mut plans = vec![models::EXPANSION];
    if !supplement.is_empty() {
        plans.push(models::SWEEP);
    }
    let mut receipt = models::provenance(&plans);
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let temp = tempfile::tempdir_in(parent)?;
    let file = temp.path().join("FlightDetector.json");
    serde_json::to_writer(fs::File::create_new(&file)?, &model)?;
    receipt["schema"] = json!(models::NATIVE);
    receipt["detector"] = json!(digest(&file)?);
    receipt["bridge"] = json!(digest(binary)?);
    receipt["trainer"] = json!(digest(&std::env::current_exe()?)?);
    receipt["manifests"] = json!(batches.iter().map(|b| &b.1).collect::<Vec<_>>());
    receipt["clips"] = json!(receipts);
    receipt["sweep_components"] = json!(supplement.len());
    if weights.is_some() {
        receipt["weighting"] = json!("equal-bursts-half-total");
    }
    receipt["components"] = json!(samples.len());
    receipt["matched"] = json!(samples.iter().filter(|r| r[25] != 0.).count());
    write(&temp.path().join("flight-detector-receipt.json"), &receipt)?;
    models::verify_model(&file, Some(models::NATIVE))?;
    fs::rename(temp.path(), out)?;
    println!(
        "{} {} bytes",
        receipt["detector"],
        out.join("FlightDetector.json").metadata()?.len()
    );
    Ok(model)
}

pub fn run(args: &[String]) -> Result<()> {
    const USAGE:&str="usage: lead native-detector DETECTOR OUTPUT --render DIRECTORY SHA256 [--render DIRECTORY SHA256 ...]";
    let [binary, out, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let (groups, remainder) = rest.as_chunks::<3>();
    if groups.is_empty() || !remainder.is_empty() {
        return Err(USAGE.into());
    }
    let mut batches = Vec::new();
    for [flag, dir, hash] in groups {
        if flag != "--render" {
            return Err(USAGE.into());
        }
        batches.push((PathBuf::from(dir), hash.clone()));
    }
    train(Path::new(binary), &batches, Path::new(out), &[], None)?;
    Ok(())
}

pub fn sweep(args: &[String]) -> Result<()> {
    const USAGE:&str="usage: lead native-detector-sweep train DETECTOR BASE PACKAGE DATA OUTPUT [--all-components]";
    let [mode, binary, base, package, data, out, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let all = matches!(rest,[flag] if flag=="--all-components");
    if mode != "train" || (!rest.is_empty() && !all) {
        return Err(USAGE.into());
    }
    let (base, package, data, out) = (
        Path::new(base),
        Path::new(package),
        Path::new(data),
        Path::new(out),
    );
    let original = transfer::expansion_manifests(base)?;
    let mut initial = Vec::new();
    for (dir, pin) in &original {
        initial.extend(list(&manifest(dir, pin)?["clips"])?.iter().cloned());
    }
    if initial.len() != 48 {
        return Err("expected all expansion views".into());
    }
    let (hash, plan) = checked(package, false)?;
    let receipts = transfer::batches(data)?;
    let clips = transfer::load(data, package, &plan, &receipts)?;
    let (inventory, audit) =
        transfer::inventory(&initial, &clips, &base.join("Field/inventory.jsonl"))?;
    let sample = transfer::sample(&clips, all)?;
    let matches = sample.train.iter().filter(|row| row[25] != 0.).count();
    if matches == 0 {
        return Err("missing sweep supervision".into());
    }
    let model = train(
        Path::new(binary),
        &original,
        out,
        &sample.train,
        sample.weights.as_deref(),
    )?;
    splits::save(&out.join("inventory.jsonl"), &inventory)?;
    let mut coverage = json!({});
    for key in [
        "id",
        "club",
        "venue",
        "view",
        "light",
        "stationary",
        "exposure_s",
    ] {
        let mut frequencies = BTreeMap::<String, usize>::new();
        for group in &clips {
            let v = &group.clip[key];
            let s = v
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| v.to_string());
            *frequencies.entry(s).or_default() += 1;
        }
        coverage[key] = json!(frequencies);
    }
    let hold = transfer::diagnostic(&model, &sample.diagnostic)?;
    let summary = json!({"plan":hash,"receipts":receipts,"audit":audit,"selected":sample.train.len(),"sampling":if all{"all-balanced"}else{"capped"},
        "selected_disks":matches,"diagnostic":hold,"clips":clips.len(),"training_clips":clips.iter().filter(|g|!g.clip["id"].as_str().unwrap().ends_with("_3")).count(),"coverage":coverage});
    write(&out.join("sweep.json"), &summary)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_manifest_from_a_different_training_plan_before_loading_frames() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let manifest_path = temp.path().join("complete.json");
        let output = temp.path().join("rows.npz");
        let input = json!({"schema":"dimple-rtx-expansion-v1","scene":models::provenance(&[])["scene"],
            "renderer":"PathTracing","clock_hz":240,"probe":false,"clips":[{}],"expansion_sha256":models::BAG[0]});
        write(&manifest_path, &input)?;
        assert!(manifest(temp.path(), &digest(&manifest_path)?).is_err());
        assert!(pack::pack(&manifest_path, &output).is_err());
        assert!(!output.exists());
        Ok(())
    }
    #[test]
    #[ignore = "requires LEAD_PACKAGE, FLIGHT_DETECTOR, 48 original expansion clips and full NativeSweep transfer"]
    fn calibrated_sweep_rebuild_accepts_only_training_phases_and_exports_both_forests() -> Result<()>
    {
        let pkg = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap());
        let verified = pkg.join("../../../coupled-only-1222/verified/Main");
        let binary = std::env::var_os("FLIGHT_DETECTOR")
            .map(PathBuf::from)
            .unwrap_or_else(|| verified.join("../detector"));
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("fit");
        let args = [
            "train".into(),
            binary,
            pkg.join("../../Expansion"),
            pkg.clone(),
            pkg.join("../data"),
            folder.clone(),
            "--all-components".into(),
        ]
        .map(|p: PathBuf| p.to_str().unwrap().to_owned());
        sweep(&args)?;
        let model = folder.join("FlightDetector.json");
        let receipt = models::verify_model(&model, Some(models::NATIVE))?;
        let original = read(&verified.join("flight-detector-receipt.json"))?;
        for key in [
            "components",
            "matched",
            "plans",
            "sweep_components",
            "weighting",
            "manifests",
            "clips",
        ] {
            assert_eq!(receipt[key], original[key], "{key}");
        }
        let actual = read(&folder.join("sweep.json"))?;
        let expected = read(&verified.join("sweep.json"))?;
        for key in [
            "receipts",
            "audit",
            "selected",
            "sampling",
            "selected_disks",
            "clips",
            "training_clips",
            "coverage",
        ] {
            assert_eq!(actual[key], expected[key], "{key}");
        }
        let fit = read(&model)?;
        for key in ["detector", "refinement"] {
            assert_eq!(list(&fit[key])?.len(), 28);
        }
        let actual = &actual["diagnostic"];
        let expected = &expected["diagnostic"];
        eprintln!("refitted phase-three diagnostic {actual} vs archive {expected}");
        assert_eq!(actual["disks"], expected["disks"]);
        assert_eq!(actual["components"], expected["components"]);
        // The original Cython and Rust implementations can resolve tied
        // impurity improvements differently. Check both heads against
        // the signed Swift input format and record the unselected scores.
        for key in ["disk_hits", "false_candidates"] {
            assert!((number(&actual[key])? - number(&expected[key])?).abs() < 120.);
        }
        Ok(())
    }
}

pub mod evaluation;
