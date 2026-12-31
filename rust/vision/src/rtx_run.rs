//! Dated seven-arm evaluation. Freeze all inputs, generate all returns
//! without opening the test labels, then verify every return before scoring.
//! No training or rendering is initiated by this module.
use crate::{setup, shared::rtx as shared, zones, Result};
use dimple_ios_tools::data::{load, write_new};
use lead::{
    venue::{
        flight_study::{digest, movie::rtx::sources},
        rtx_metrics as metrics,
        temporal::rtx as temporal,
    },
    zones::register,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tch::Device;

pub const ARMS: [&str; 7] = [
    "ball", "register", "temporal", "metrics", "control", "setup", "shared",
];
const OUTPUTS: [&str; 3] = ["predictions.json", "receipt.json", "scores.json"];
fn files(dir: &Path, recursive: bool, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let file = entry.path();
        if kind.is_symlink() {
            return Err("unexpected link inside a model submission".into());
        }
        if kind.is_dir() && recursive {
            files(&file, true, out)?
        }
        if !kind.is_file() {
            continue;
        }
        if recursive {
            if file
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| OUTPUTS.contains(&s))
            {
                continue;
            }
        } else if file.extension().is_none_or(|s| s != "json") {
            continue;
        }
        out.push(file);
    }
    Ok(())
}
fn digests(root: &Path, paths: impl IntoIterator<Item = PathBuf>) -> Result<Value> {
    let mut v = json!({});
    for path in paths {
        let key = path
            .strip_prefix(root)?
            .to_str()
            .ok_or("invalid study filename")?;
        if !path.is_file() {
            return Err(format!("missing study file {key}").into());
        }
        v[key] = json!(digest(&path)?)
    }
    Ok(v)
}
/// Each version of a camera clip has one video file and one companion
/// receipt. Restrict the proof to the expected split × club combinations.
fn verify_clips(root: &Path) -> Result<()> {
    let proof = load(&root.join("protocol/verified-full.json"))?;
    if proof["main"]["test_fraction"] != 0.15
        || proof["files"].as_object().is_none_or(|m| m.len() != 117)
    {
        return Err("unverified evaluation assets".into());
    }
    for split in ["train", "dev", "test"] {
        for i in 0..39 {
            let name = format!("{split}/club{i:02}");
            let file = root.join("video").join(&name);
            let row = &proof["files"][&name];
            for (kind, ext) in [("video", "mp4"), ("receipt", "json")] {
                if row[kind] != digest(&file.with_extension(ext))? {
                    return Err("camera bundle changed".into());
                }
            }
        }
    }
    Ok(())
}
fn inputs(root: &Path) -> Result<Value> {
    verify_clips(root)?;
    let base = sources(root)?.0;
    let history = digests(
        &base,
        [
            "protocol/references.json",
            "provenance/real/recipe.json",
            "provenance/real/truth.json",
        ]
        .map(|k| base.join(k)),
    )?;
    if history["provenance/real/truth.json"]
        != load(&base.join("protocol/references.json"))?["phone"]
    {
        return Err("historical replay changed".into());
    }
    let mut paths = vec![root.join("RUN.md")];
    for section in ["settings", "timeline", "protocol"] {
        files(&root.join(section), false, &mut paths)?
    }
    for arm in ARMS {
        let dir = root.join(arm);
        if !dir.join("training.json").is_file() {
            return Err(format!("missing {arm} training record").into());
        }
        files(&dir, true, &mut paths)?;
    }
    Ok(json!({"history":history,"assets":digests(root,paths)?}))
}
pub fn fingerprint(root: &Path) -> Result<Value> {
    let mut submission = inputs(root)?;
    submission["code"] = json!({"rust_executable_sha256":digest(&std::env::current_exe()?)?});
    Ok(submission)
}
fn require_fresh(root: &Path) -> Result<()> {
    if root.join("predictions.json").exists()
        || ARMS.iter().any(|arm| {
            OUTPUTS
                .iter()
                .any(|name| root.join(arm).join(name).exists())
        })
    {
        return Err("pre-existing study returns".into());
    }
    Ok(())
}
pub fn freeze(root: &Path) -> Result<()> {
    require_fresh(root)?;
    write_new(&root.join("frozen.json"), &fingerprint(root)?)
}
pub fn seals(root: &Path) -> Result<Value> {
    let mut paths = vec![root.join("frozen.json")];
    for arm in ARMS {
        paths.push(root.join(arm).join("predictions.json"));
        if arm != "temporal" {
            paths.push(root.join(arm).join("receipt.json"))
        }
    }
    digests(root, paths)
}
fn check_frozen(root: &Path) -> Result<()> {
    if fingerprint(root)? != load(&root.join("frozen.json"))? {
        return Err("submission changed".into());
    }
    Ok(())
}
fn check_returns(root: &Path) -> Result<()> {
    if seals(root)? != load(&root.join("predictions.json"))? {
        return Err("sealed returns changed".into());
    }
    Ok(())
}
/// The historic runtime has a different code record. Its retained checksum
/// inventory binds the original manifest and all returns. Never use this
/// path to open a new submission.
pub fn verify_archived(root: &Path) -> Result<()> {
    let sums = fs::read_to_string(root.join("SHA256SUMS"))?;
    for name in ["frozen.json", "predictions.json"] {
        let expected = format!("{}  {name}", digest(&root.join(name))?);
        if !sums.lines().any(|s| s == expected) {
            return Err("archive checksum mismatch".into());
        }
    }
    check_returns(root)?;
    let frozen = load(&root.join("frozen.json"))?;
    let actual = inputs(root)?;
    if actual["history"] != frozen["history"]
        || actual["assets"] != frozen["assets"]
        || frozen["code"].as_object().is_none_or(|v| v.is_empty())
    {
        return Err("changed evidence bundle".into());
    }
    Ok(())
}

fn record(dir: &Path, data: &Value) -> Result<()> {
    write_new(&dir.join("predictions.json"), data)?;
    let receipt = digests(
        dir,
        ["training.json", "predictions.json"].map(|k| dir.join(k)),
    )?;
    write_new(&dir.join("receipt.json"), &receipt)
}
pub fn predict(root: &Path, device: Device) -> Result<()> {
    require_fresh(root)?;
    check_frozen(root)?;
    zones::predict(root, &root.join("ball"), device)?;
    register::predict(root, &root.join("register"))?;
    write_new(
        &root.join("temporal/predictions.json"),
        &temporal::predict(root)?,
    )?;
    record(&root.join("metrics"), &json!(metrics::replay(root)?))?;
    record(&root.join("control"), &metrics::control::replay(root)?)?;
    setup::zones::predict(root, &root.join("setup"), device)?;
    write_new(
        &root.join("shared/predictions.json"),
        &json!(shared::replay(root)?),
    )?;
    let receipt = digests(root, shared::ARTIFACTS.map(|k| root.join(k)))?;
    write_new(&root.join("shared/receipt.json"), &receipt)?;
    check_frozen(root)?;
    write_new(&root.join("predictions.json"), &seals(root)?)
}
pub fn score(root: &Path) -> Result<()> {
    check_frozen(root)?;
    check_returns(root)?;
    for arm in ARMS {
        let folder = root.join(arm);
        let report = match arm {
            "ball" => zones::score(root, &folder)?,
            "register" => register::score(root, &folder)?,
            "temporal" => temporal::score(root)?,
            "metrics" => metrics::score(root)?,
            "control" => metrics::control::score(root)?,
            "setup" => setup::zones::score(root, &folder)?,
            "shared" => shared::score(root)?,
            _ => unreachable!(),
        };
        write_new(&folder.join("scores.json"), &report)?;
    }
    check_frozen(root)?;
    check_returns(root)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_arm_required_before_scoring() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        assert!(seals(root).is_err());
        assert!(lead::venue::flight_study::movie::rtx::labels(root, "test").is_err());
        write_new(&root.join("frozen.json"), &json!({}))?;
        for arm in ARMS {
            let folder = root.join(arm);
            fs::create_dir(&folder)?;
            for key in ["predictions.json", "receipt.json"] {
                if arm == "temporal" && key == "receipt.json" {
                    continue;
                }
                assert!(seals(root).is_err());
                write_new(&folder.join(key), &json!({}))?
            }
        }
        assert!(require_fresh(root).is_err());
        let sealed = seals(root)?;
        assert_eq!(sealed.as_object().unwrap().len(), 14);
        write_new(&root.join("predictions.json"), &sealed)?;
        check_returns(root)?;
        fs::write(root.join("temporal/predictions.json"), "[]")?;
        assert_ne!(sealed, seals(root)?);
        assert!(check_returns(root).is_err());
        Ok(())
    }
    #[test]
    fn frozen_artifact_inventory_rejects_mutation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("protocol"))?;
        write_new(
            &root.join("protocol/verified-full.json"),
            &json!({"main":{"test_fraction":0.15},"files":{}}),
        )?;
        assert!(verify_clips(root).is_err());
        fs::create_dir(root.join("model"))?;
        fs::write(root.join("model/x.npz"), "x")?;
        fs::write(root.join("model/scores.json"), "{}")?;
        let mut assets = vec![];
        files(root, true, &mut assets)?;
        assert_eq!(assets.len(), 2);
        let before = digests(root, assets.clone())?;
        fs::write(root.join("model/x.npz"), "y")?;
        assert_ne!(before, digests(root, assets)?);
        Ok(())
    }
    #[test]
    fn archived_complete_submission() -> Result<()> {
        let Some(path) = std::env::var_os("LEAD_RTX_RUN") else {
            return Ok(());
        };
        verify_archived(Path::new(&path))
    }
}
