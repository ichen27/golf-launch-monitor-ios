//! A collection is successful only when its final index has been written.
//! The frozen pilot has an independent receipt. For new runs, reconstruct
//! both the schedule and all scene contents before a renderer reads a layer.
use super::*;
use crate::{dataset, local};
use serde::Serialize;
use std::{collections::BTreeSet, io::Write};

const REFERENCE: &str = "2bbea15b6fae226dffc55dca1636b33603eebcb5";
pub const ORIGINAL: &str = "8ff57ff9691bc35637a11c36cf712b7f0941e3bb2b45305a37c5a70e5fe6427e";
const COLLECTION: &str = "dimple-lead-collection-v1";
const STAGE: &str = "dimple-lead-stage-v1";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Settings {
    seed: u64,
    repeats: usize,
    practice: bool,
    mode: String,
    record_rejections: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            seed: 2930,
            repeats: 2,
            practice: false,
            mode: "response".into(),
            record_rejections: false,
        }
    }
}
fn private_root(path: &Path) -> Result<PathBuf> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(err)?;
    }
    builder
        .create(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    path.canonicalize().map_err(err)
}
fn write(path: &Path, data: &[u8]) -> Result<()> {
    fs::File::create_new(path)
        .map_err(err)?
        .write_all(data)
        .map_err(err)
}
fn bytes(x: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(x).map_err(err)
}
fn read_checked(path: &Path, expected: &Value) -> Result<Vec<u8>> {
    if !path.symlink_metadata().map_err(err)?.is_file() {
        return Err("expected regular scene file".into());
    }
    let data = fs::read(path).map_err(err)?;
    if expected != &sha(&data) {
        return Err(format!("changed file {}", path.display()));
    }
    Ok(data)
}

struct Files {
    layer: String,
    path: Vec<u8>,
    record: Value,
}
impl Pilot {
    /// Check the entire collection before using any of its scenes as templates.
    pub fn verify_collection(&self, root: &Path) -> Result<Value> {
        self.reopen(root, |_, _| Ok(()))
    }

    fn files(&self, dir: &Path, scene: &Scene, mode: &str) -> Result<Files> {
        let layer = scene.layer(self, dir)?;
        let path = bytes(&scene.path)?;
        let mut record = scene.spec.clone();
        let attrs = json!({"review_only":true,"schema":STAGE,"frames":scene.frames,"club":scene.metadata()?,
            "model_sha256":self.digest,"plan_sha256":package::PLAN_SHA256,
            "stage_sha256":sha(layer.as_bytes()),"trajectory_sha256":sha(&path),"impact_mode":mode});
        record
            .as_object_mut()
            .ok_or("invalid scene")?
            .extend(attrs.as_object().unwrap().clone());
        Ok(Files {
            layer,
            path,
            record,
        })
    }

    fn generate(&self, root: &Path, settings: &Settings) -> Result<Value> {
        if !matches!(settings.mode.as_str(), "response" | "speed" | "control") {
            return Err("unknown impact mode".into());
        }
        let specs = cases(
            list(&self.plan["shots"])?,
            settings.repeats,
            settings.seed,
            settings.practice,
        )?;
        let root = private_root(root)?;
        let mut counts = BTreeMap::<String, usize>::new();
        let mut clips = vec![];
        let mut skips = vec![];
        for spec in &specs {
            let id = archive::identifier(&spec["clip_id"])?;
            let scene = match self.scene(spec, &settings.mode) {
                Ok(m) => m,
                Err(reason) if settings.record_rejections => {
                    skips.push(json!({"id":id,"reason":reason}));
                    continue;
                }
                Err(e) => return Err(format!("{id}: {e}")),
            };
            let dir = private_root(&root.join("scenes").join(id))?;
            let files = self.files(&dir, &scene, &settings.mode)?;
            let stage = dir.join("scene.usda");
            write(&stage, files.layer.as_bytes())?;
            crate::rtx::validate_stage(&stage, &files.record).map_err(|e| format!("{id}: {e}"))?;
            write(&dir.join("trajectory.json"), &files.path)?;
            let data = bytes(&files.record)?;
            write(&dir.join("scene.json"), &data)?;
            clips.push(json!({"id":id,"motion":spec["motion_id"],"split":spec["split"],"diagnostic":spec["diagnostic"],"sha256":sha(&data)}));
            let group = if spec["diagnostic"] == true {
                "diagnostic"
            } else {
                string(&spec["split"])?
            };
            *counts.entry(group.to_owned()).or_default() += 1;
        }
        if clips.is_empty() {
            return Err("no valid captures".into());
        }
        let report = json!({"schema":COLLECTION,"review_only":true,"reference":REFERENCE,"package":self.plan["scene"],
            "plan_sha256":package::PLAN_SHA256,"model_sha256":self.digest,"choices":self.bundle["choices"],
            "cases":clips,"counts":counts,"attempts":specs.len(),"rejections":skips,"settings":settings});
        write(&root.join("collection.json"), &bytes(&report)?)?;
        Ok(report)
    }

    fn reopen(
        &self,
        folder: &Path,
        mut visit: impl FnMut(&Scene, &Path) -> Result<()>,
    ) -> Result<Value> {
        let root = folder.canonicalize().map_err(err)?;
        let data = fs::read(root.join("collection.json")).map_err(err)?;
        let original = sha(&data) == ORIGINAL;
        let book: Value = serde_json::from_slice(&data).map_err(err)?;
        if book["schema"] != COLLECTION
            || book["review_only"] != true
            || book["reference"] != REFERENCE
            || book["plan_sha256"] != package::PLAN_SHA256
            || book["model_sha256"] != self.digest
            || book["choices"] != self.bundle["choices"]
            || book["package"] != self.plan["scene"]
        {
            return Err("capture sources changed".into());
        }
        let settings = if original {
            Settings {
                practice: true,
                ..Settings::default()
            }
        } else {
            Settings::deserialize(&book["settings"]).map_err(err)?
        };
        let items = list(&book["cases"])?;
        let rejects = list(&book["rejections"])?;
        if items.is_empty()
            || settings
                .repeats
                .checked_mul(if settings.practice { 16 } else { 12 })
                != Some(items.len() + rejects.len())
            || book["attempts"] != items.len() + rejects.len()
        {
            return Err("incomplete scene roster".into());
        }
        let specs = cases(
            list(&self.plan["shots"])?,
            settings.repeats,
            settings.seed,
            settings.practice,
        )?;
        let mut skipped = BTreeSet::new();
        for item in rejects {
            if !settings.record_rejections || !skipped.insert(archive::identifier(&item["id"])?) {
                return Err("bad rejection list".into());
            }
        }
        let mut counts = BTreeMap::<String, usize>::new();
        let mut iter = items.iter();
        for mut spec in specs {
            let id = archive::identifier(&spec["clip_id"])?.to_owned();
            if skipped.remove(id.as_str()) {
                if self.scene(&spec, &settings.mode).is_ok() {
                    return Err("valid scene marked rejected".into());
                }
                continue;
            }
            let item = iter.next().ok_or("missing case")?;
            if item["id"] != id
                || item["motion"] != spec["motion_id"]
                || item["split"] != spec["split"]
                || item["diagnostic"] != spec["diagnostic"]
            {
                return Err("changed clip, motion, split or venue".into());
            }
            let dir = root.join("scenes").join(&id);
            if dir.canonicalize().map_err(err)? != dir {
                return Err("redirected scene directory".into());
            }
            let record: Value =
                serde_json::from_slice(&read_checked(&dir.join("scene.json"), &item["sha256"])?)
                    .map_err(err)?;
            let stage = dir.join("scene.usda");
            read_checked(&stage, &record["stage_sha256"])?;
            read_checked(&dir.join("trajectory.json"), &record["trajectory_sha256"])?;
            // The system trigonometric functions can differ by a few ULPs
            // across build profiles. Use the authored camera basis only after
            // comparing it with all nine coefficients of the seeded basis.
            // All layer, label and trajectory digests still have to match.
            let basis = checked_basis(&spec["camera"]["matrix"], &record["camera"]["matrix"])?;
            spec["camera"]["matrix"] = basis;
            let scene = self.scene(&spec, &settings.mode)?;
            if original {
                let text = fs::read_to_string(&stage).map_err(err)?;
                let rig = package::relative(
                    &dir,
                    &self
                        .package
                        .join("Variants")
                        .join(format!("{}.usdc", string(&spec["motion_id"])?)),
                )?;
                let view = package::relative(
                    &dir,
                    &self
                        .package
                        .join("Release")
                        .join(string(&spec["venue"])?)
                        .join("Views.usda"),
                )?;
                if !text.contains(&format!("@{view}@"))
                    || !text.contains(&format!("@{rig}@</Equipment>"))
                    || !text.contains(&format!("@{rig}@</Golfer>"))
                {
                    return Err("original scene references a different package".into());
                }
            } else if self.files(&dir, &scene, &settings.mode)?.record != record {
                return Err(format!("{id}: recomputed scene, labels or launch differ"));
            }
            crate::rtx::validate_stage(&stage, &record)?;
            let group = if spec["diagnostic"] == true {
                "diagnostic"
            } else {
                string(&spec["split"])?
            };
            *counts.entry(group.to_owned()).or_default() += 1;
            visit(&scene, &stage)?;
        }
        if !skipped.is_empty() || iter.next().is_some() || book["counts"] != json!(counts) {
            return Err("incorrect scene counts".into());
        }
        Ok(json!(counts))
    }
    fn render(&self, root: &Path, out: &Path, limit: usize) -> Result<Value> {
        if limit == 0 {
            return Err("expected a positive limit".into());
        }
        let out = private_root(out)?;
        let mut n = 0;
        self.reopen(root, |scene, stage| {
            if n >= limit {
                return Ok(());
            }
            let (luma, labels) = local::render(scene, stage)?;
            let mut record = scene.spec.clone();
            record["frames"] = json!(labels);
            let folder = if record["diagnostic"] == true {
                "home"
            } else {
                "clips"
            };
            dataset::write_clip(&out.join(folder), &record, &luma, "OpenGL USD review")?;
            n += 1;
            Ok(())
        })?;
        let mut report = json!({});
        for name in ["clips", "home"] {
            if out.join(name).is_dir() {
                report[name] = dataset::audit(&out.join(name))?;
            }
        }
        write(&out.join("audit.json"), &bytes(&report)?)?;
        Ok(report)
    }
}

fn checked_basis(planned: &Value, authored: &Value) -> Result<Value> {
    let a = <[[f64; 3]; 3]>::deserialize(planned).map_err(err)?;
    let b = <[[f64; 3]; 3]>::deserialize(authored).map_err(err)?;
    if a.into_iter()
        .flatten()
        .zip(b.into_iter().flatten())
        .any(|(x, y)| (x - y).abs() > 8. * f64::EPSILON)
    {
        return Err("changed camera basis".into());
    }
    Ok(authored.clone())
}

#[test]
fn camera_rounding_cannot_disguise_a_new_pose() {
    let m = json!([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]);
    let mut other = m.clone();
    other[1][0] = json!(f64::EPSILON);
    assert_eq!(checked_basis(&m, &other).unwrap(), other);
    other[1][0] = json!(1e-12);
    assert!(checked_basis(&m, &other).is_err());
    assert!(checked_basis(&m, &json!([])).is_err());
}

pub fn run(args: &[String]) -> Result<()> {
    let [op, package, fit, folder, rest @ ..] = args else {
        return Err("expected pilot[-check|-render] PACKAGE FIT_DIR COLLECTION ...".into());
    };
    let mut settings = Settings::default();
    let mut render = None;
    match op.as_str() {
        "pilot" => {
            let mut args = rest.iter();
            while let Some(key) = args.next() {
                match key.as_str() {
                    "--mode" => settings.mode = args.next().ok_or("missing mode")?.clone(),
                    "--repeats" => {
                        settings.repeats =
                            args.next().ok_or("missing repeats")?.parse().map_err(err)?
                    }
                    "--seed" => {
                        settings.seed = args.next().ok_or("missing seed")?.parse().map_err(err)?
                    }
                    "--practice" => settings.practice = true,
                    "--record-rejections" => settings.record_rejections = true,
                    _ => return Err(format!("unknown option {key}")),
                }
            }
        }
        "pilot-check" if rest.is_empty() => (),
        "pilot-render" => {
            render = Some(match rest {
                [out] => (out, usize::MAX),
                [out, flag, n] if flag == "--limit" => (out, n.parse().map_err(err)?),
                _ => return Err("expected NEW_OUTPUT [--limit N]".into()),
            })
        }
        _ => return Err("unknown pilot options".into()),
    }
    let pilot = Pilot::load(package.as_ref(), fit.as_ref())?;
    let result = if let Some((out, limit)) = render {
        pilot.render(folder.as_ref(), out.as_ref(), limit)?
    } else if op == "pilot-check" {
        pilot.verify_collection(folder.as_ref())?
    } else {
        pilot.generate(folder.as_ref(), &settings)?["counts"].clone()
    };
    println!("{result}");
    Ok(())
}
