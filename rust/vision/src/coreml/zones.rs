//! Frozen 192 px per-camera adapters plus the six historical phone shapes.
//! Require both the global freeze ledger and each training receipt before
//! the first checkpoint is opened by the tensor runtime.
use super::*;
use lead::venue::flight_study::VIEWS;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Copy)]
struct Adapter {
    file: &'static str,
    view: &'static str,
    model: &'static str,
    input: &'static str,
    dims: [usize; 4],
}
const TYPES: [(&str, Architecture, [usize; 4]); 4] = [
    ("Setup", Architecture::Setup, [1, 1, 32, 32]),
    ("BallNet", Architecture::Setup, [1, 3, 32, 32]),
    ("DenseBall", Architecture::Dense, [1, 6, 96, 96]),
    ("PrecisionNet", Architecture::Precision, [1, 6, 32, 32]),
];
fn layout(native: bool) -> Vec<Adapter> {
    if native {
        return [
            ("PortraitSetup", "behind", "Setup", "pixels", [1, 1, 32, 32]),
            (
                "PortraitDense",
                "behind",
                "DenseBall",
                "pixels",
                [1, 2, 96, 232],
            ),
            (
                "PortraitPrecision",
                "behind",
                "PrecisionNet",
                "pixels",
                [1, 2, 32, 32],
            ),
            ("BallNet", "trail", "BallNet", "patch", [1, 3, 32, 32]),
            ("DenseBall", "trail", "DenseBall", "pair", [1, 6, 270, 480]),
            (
                "PrecisionNet",
                "trail",
                "PrecisionNet",
                "pair",
                [1, 6, 32, 32],
            ),
        ]
        .map(|(file, view, model, input, dims)| Adapter {
            file,
            view,
            model,
            input,
            dims,
        })
        .to_vec();
    }
    VIEWS
        .into_iter()
        .flat_map(|view| {
            TYPES.into_iter().map(move |(name, _, dims)| Adapter {
                file: name,
                view,
                model: name,
                input: "pixels",
                dims,
            })
        })
        .collect()
}
type Files = BTreeMap<(&'static str, &'static str), (PathBuf, Architecture)>;
fn checkpoints(root: &Path) -> Result<Files> {
    let read =
        |path: &str| -> Result<Value> { Ok(serde_json::from_slice(&fs::read(root.join(path))?)?) };
    let frozen = read("frozen.json")?;
    let ball = read("ball/training.json")?;
    let setup = read("setup/training.json")?;
    let mut paths = Files::new();
    for view in VIEWS {
        for (name, arch, _) in TYPES {
            let (group, file, key, record) = if name == "Setup" {
                ("setup", format!("{view}.pt"), view.to_owned(), &setup)
            } else {
                let file = format!("{view}-{name}.pt");
                ("ball", file.clone(), file, &ball)
            };
            let item = format!("{group}/{file}");
            let path = root.join(&item);
            let hash = digest(&path)?;
            if record["models"][&key]["sha256"] != hash || frozen["assets"][&item] != hash {
                return Err(format!("changed {view} {name} weights").into());
            }
            paths.insert((view, name), (path, arch));
        }
    }
    Ok(paths)
}
/// On macOS publish only a complete directory that passed CPU parity on
/// both a random image and a uniform plate at its actual native dimensions.
pub fn export_archived(root: &Path, dest: &Path, native: bool) -> Result<Value> {
    let paths = checkpoints(root)?;
    let adapters = layout(native);
    let target = dest.join(if native { "native" } else { "ball" });
    if target.try_exists()? {
        return Err("export requires a new directory".into());
    }
    #[cfg(not(target_os = "macos"))]
    {
        for a in adapters {
            let _ = (&paths[&(a.view, a.model)], a.file, a.input, a.dims);
        }
        Err("Apple Core ML verification requires macOS".into())
    }
    #[cfg(target_os = "macos")]
    {
        tch::manual_seed(if native { 3778 } else { 921 });
        tch::set_num_threads(2);
        fs::create_dir_all(dest)?;
        let tmp = tempfile::tempdir_in(dest)?;
        let stage = tmp.path().join("model");
        let exe = verifier(tmp.path())?;
        let mut report = serde_json::json!({});
        for a in adapters {
            let (path, arch) = &paths[&(a.view, a.model)];
            let net = Model::load(*arch, path, Device::Cpu)?;
            let file = tmp.path().join(format!("{}-{}.mlmodel", a.view, a.file));
            fs::write(&file, encode_shape(&net, a.input, a.dims)?)?;
            let mut peak = 0f32;
            for pixel in [None, Some(if native { 96 } else { 80 })] {
                peak = peak.max(verify(&net, &file, &exe, a.input, a.dims, pixel)?);
            }
            let key = if native {
                format!("{}.bin", a.file)
            } else {
                format!("{}/{}.bin", a.view, a.file)
            };
            let out = stage.join(&key);
            fs::create_dir_all(out.parent().unwrap())?;
            report[&key] = serde_json::json!({"sha256":digest(&file)?,"maxAbsoluteError":peak});
            fs::rename(file, out)?;
        }
        fs::rename(stage, target)?;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn both_ledgers_and_native_dimensions() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let mut freeze = json!({});
        for group in ["setup", "ball"] {
            let dir = root.join(group);
            fs::create_dir(&dir)?;
            let mut record = json!({});
            for a in layout(false) {
                let setup = a.model == "Setup";
                if (group == "setup") != setup {
                    continue;
                }
                let key = if setup {
                    a.view.to_owned()
                } else {
                    format!("{}-{}.pt", a.view, a.model)
                };
                let name = if setup {
                    format!("{}.pt", a.view)
                } else {
                    key.clone()
                };
                let file = dir.join(&name);
                fs::write(&file, &name)?;
                let hash = digest(&file)?;
                record["models"][key]["sha256"] = json!(hash);
                freeze["assets"][format!("{group}/{name}")] = json!(hash);
            }
            fs::write(dir.join("training.json"), record.to_string())?;
        }
        fs::write(root.join("frozen.json"), freeze.to_string())?;
        assert_eq!(checkpoints(root)?.len(), 12);
        let native = layout(true);
        assert_eq!(native.len(), 6);
        assert_eq!(native[4].dims, [1, 6, 270, 480]);
        assert_eq!(native[3].input, "patch");
        assert_eq!(native[1].dims, [1, 2, 96, 232]);
        fs::write(root.join("setup/behind.pt"), "changed")?;
        assert!(checkpoints(root).is_err());
        freeze["assets"]["setup/behind.pt"] = json!(digest(&root.join("setup/behind.pt"))?);
        fs::write(root.join("frozen.json"), freeze.to_string())?;
        assert!(checkpoints(root).is_err());
        Ok(())
    }
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "original frozen RTX archive and Apple CPU verification"]
    fn all_eighteen_adapters() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = PathBuf::from(std::env::var("LEAD_RTX")?);
        for native in [false, true] {
            let report = export_archived(&root, tmp.path(), native)?;
            let entries = report.as_object().unwrap();
            assert_eq!(entries.len(), if native { 6 } else { 12 });
            eprintln!(
                "native {native}, {} model probes, peak error {}",
                2 * entries.len(),
                entries
                    .values()
                    .map(|r| r["maxAbsoluteError"].as_f64().unwrap())
                    .fold(0., f64::max)
            );
        }
        Ok(())
    }
}
