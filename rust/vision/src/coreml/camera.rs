//! RGB Swift readers predating the single-plane detector. Pair identifiers
//! bind the frozen search and refinement networks to the same camera.
use super::*;
use std::path::PathBuf;
pub fn checkpoints(root: &Path, mode: &str) -> Result<[(PathBuf, String); 2]> {
    let station = match mode {
        "portrait" => "trailArm",
        "horizontal" => "rear",
        _ => return Err("unknown camera mode".into()),
    };
    let folder = root.join(mode).join("models");
    let manifest: Value = serde_json::from_slice(&fs::read(folder.join("frozen.json"))?)?;
    if manifest["version"] != 1
        || manifest["mode"] != mode
        || manifest.get("station").map_or(Some("rear"), Value::as_str) != Some(station)
    {
        return Err(format!("wrong frozen camera mode or station for {mode}").into());
    }
    let source = |file: &str| -> Result<_> {
        let path = folder.join(file);
        let hash = digest(&path)?;
        if manifest["sha256"][file] != hash {
            return Err(format!("changed {mode} checkpoint {file}").into());
        }
        Ok((path, hash))
    };
    Ok([source("ball/dense-15.pt")?, source("ball/precision.pt")?])
}

#[derive(Clone, Copy)]
pub enum Profile {
    Ball,
    Trajectory,
    Dual,
}
#[cfg(not(target_os = "macos"))]
pub fn export_archived(_: Profile, _: &Path, _: &Path) -> Result<Value> {
    Err("camera exports require native Core ML verification".into())
}
#[cfg(target_os = "macos")]
pub fn export_archived(profile: Profile, root: &Path, out: &Path) -> Result<Value> {
    use crate::{ball::BallNet, trajectory::temporal::frontend};
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::PermissionsExt;
    use tch::Kind;
    let dual = matches!(profile, Profile::Dual);
    if dual && out.exists() {
        return Err("use a fresh directory for the four camera exports".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let temp = tempfile::tempdir_in(parent)?;
    let exe = verifier(temp.path())?;
    let folder = temp.path().join("models");
    fs::create_dir(&folder)?;
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?;
    let mut report = serde_json::json!({});
    let _guard = tch::no_grad_guard();
    let mut emit = |id: &str,
                    model: &Model,
                    key: &str,
                    dims: [usize; 4],
                    labels: &[(&str, &str)]|
     -> Result<()> {
        let file = temp.path().join(format!("{id}.mlmodel"));
        fs::write(&file, encode_camera(model, key, dims, labels)?)?;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600))?;
        let mut shape = dims.map(|d| d as i64);
        if dual {
            shape[1] = 2
        }
        let mut x = Tensor::randint(256, shape, (Kind::Uint8, Device::Cpu));
        if dual {
            x = x.repeat_interleave_self_int(3, 1, None)
        }
        let input = x.permute([0, 2, 3, 1]);
        let mut expected = model.forward(&input, false)?;
        if model.kind == Architecture::Dense {
            expected = expected.permute([0, 3, 1, 2])
        }
        let precision = model.kind == Architecture::Precision;
        let mut peak = verify_prediction(&file, &exe, key, &x, &expected, precision)?;
        if precision && !dual {
            // A clipped log variance can conceal an incorrect exported layer.
            let embedding = model.embedding(&input)?;
            let raw = embedding.narrow(1, embedding.size()[1] - 6, 6);
            peak = peak.max(verify_prediction(&file, &exe, key, &x, &raw, false)?);
        }
        report[id] =
            serde_json::json!({"peak":peak,"bytes":file.metadata()?.len(),"sha256":digest(&file)?});
        fs::rename(file, folder.join(format!("{id}.bin")))?;
        Ok(())
    };
    match profile {
        Profile::Ball => {
            let model = BallNet::load(root, Device::Cpu)?;
            emit("BallNet", &model.model, "patch", [1, 3, 32, 32], &[])?;
        }
        Profile::Trajectory => {
            tch::manual_seed(124);
            let net = frontend::released(root, Device::Cpu)?;
            emit("DenseBall", &net.dense, "pair", [1, 6, 270, 480], &[])?;
            emit(
                "PrecisionNet",
                &net.precision.ok_or("missing precision checkpoint")?,
                "pair",
                [1, 6, 32, 32],
                &[],
            )?;
        }
        Profile::Dual => {
            tch::manual_seed(58201);
            for (mode, prefix) in [("portrait", "Portrait"), ("horizontal", "Horizontal")] {
                let sources = checkpoints(root, mode)?;
                let pair = format!(
                    "{:x}",
                    Sha256::digest(format!("{}{}", sources[0].1, sources[1].1))
                );
                for ((path, _), (name, kind, h, w)) in sources.into_iter().zip([
                    ("DenseBall", Architecture::Dense, 96, 232),
                    ("PrecisionNet", Architecture::Precision, 32, 32),
                ]) {
                    let model = Model::load(kind, &path, Device::Cpu)?;
                    emit(
                        &format!("{prefix}{name}"),
                        &model,
                        "pair",
                        [1, 6, h, w],
                        &[
                            ("studyMode", mode),
                            ("studyNetwork", name),
                            ("studyPair", &pair),
                        ],
                    )?;
                }
            }
        }
    }
    if !out.exists() {
        fs::rename(folder, out)?
    } else if dual {
        return Err("destination already exists".into());
    } else {
        let files = fs::read_dir(&folder)?.collect::<std::io::Result<Vec<_>>>()?;
        if files.iter().any(|f| out.join(f.file_name()).exists()) {
            return Err("camera asset already present".into());
        }
        for file in files {
            fs::hard_link(file.path(), out.join(file.file_name()))?
        }
    }
    Ok(report)
}
#[test]
fn camera_station_and_immutable_pair() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("portrait/models");
    fs::create_dir_all(root.join("ball"))?;
    let mut manifest =
        serde_json::json!({"mode":"portrait","station":"trailArm","version":1,"sha256":{}});
    for id in ["ball/dense-15.pt", "ball/precision.pt"] {
        fs::write(root.join(id), id)?;
        manifest["sha256"][id] = digest(&root.join(id))?.into();
    }
    let file = root.join("frozen.json");
    fs::write(&file, manifest.to_string())?;
    assert_eq!(checkpoints(temp.path(), "portrait")?.len(), 2);
    fs::write(root.join("ball/precision.pt"), "changed")?;
    assert!(checkpoints(temp.path(), "portrait").is_err_and(|e| e.to_string().contains("changed")));
    manifest["station"] = "rear".into();
    fs::write(&file, manifest.to_string())?;
    assert!(checkpoints(temp.path(), "portrait").is_err_and(|e| e.to_string().contains("station")));
    Ok(())
}
#[test]
#[cfg(target_os = "macos")]
#[ignore = "published RGB models, dated rear and Trail Arm pairs, native Swift Core ML"]
fn original_rgb_models() -> Result<()> {
    tch::set_num_threads(2);
    let rounds = PathBuf::from(std::env::var("LEAD_ROUNDS")?);
    let dir = tempfile::tempdir()?;
    for (profile, id, source, n) in [
        (Profile::Ball, "ball", rounds.join("matrix/shots.pt"), 1),
        (
            Profile::Trajectory,
            "trajectory",
            rounds.join("trajectory"),
            2,
        ),
        (
            Profile::Dual,
            "dual",
            std::env::var("LEAD_TRAIL_ARM_V1")?.into(),
            4,
        ),
    ] {
        let result = export_archived(profile, &source, &dir.path().join(id))?;
        assert_eq!(result.as_object().unwrap().len(), n);
        eprintln!("{id} {result}");
    }
    Ok(())
}
