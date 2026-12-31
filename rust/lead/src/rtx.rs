//! Four-venue pilot stage validation and RGB-only RTX review.
use crate::archive::{self, HZ};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

mod batch;
pub(crate) mod kit;
mod sensor;
mod stage;
pub(crate) use stage::validate_stage;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) const REVISION: &str = "2bbea15b6fae226dffc55dca1636b33603eebcb5";
const START: f64 = 310.;
const IMPACT: f64 = 324.;
const END: f64 = 350.;
type Result<T> = std::result::Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn read(path: &Path) -> Result<Vec<u8>> {
    if !path.symlink_metadata().map_err(err)?.is_file() {
        return Err(format!("expected regular file {}", path.display()));
    }
    fs::read(path).map_err(err)
}

fn descriptor(folder: &Path) -> Result<Value> {
    let root = folder
        .parent()
        .and_then(Path::parent)
        .ok_or("missing scene collection")?;
    let id = folder
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("missing clip ID")?;
    let book: Value = serde_json::from_slice(&read(&root.join("collection.json"))?).map_err(err)?;
    let bytes = read(&folder.join("scene.json"))?;
    let s: Value = serde_json::from_slice(&bytes).map_err(err)?;
    let expected = json!({"id":id,"motion":s["motion_id"],"split":s["split"],"diagnostic":s["diagnostic"],"sha256":digest(&bytes)});
    let mut cases = book["cases"]
        .as_array()
        .ok_or("missing scene index")?
        .iter()
        .filter(|r| r["id"] == id);
    if book["schema"] != "dimple-lead-collection-v1"
        || book["review_only"] != true
        || book["reference"] != REVISION
        || s["schema"] != "dimple-lead-stage-v1"
        || s["clip_id"] != id
        || ["plan_sha256", "model_sha256"].iter().any(|k| {
            book[k] != s[k]
                || s[k]
                    .as_str()
                    .is_none_or(|x| x.len() != 64 || !x.bytes().all(|b| b.is_ascii_hexdigit()))
        })
        || cases.next() != Some(&expected)
        || cases.next().is_some()
        || s["trajectory_sha256"] != digest(&read(&folder.join("trajectory.json"))?)
    {
        return Err("scene does not match the review collection".into());
    }
    Ok(s)
}

fn check(folder: &Path) -> Result<Value> {
    let s = descriptor(folder)?;
    let path = folder.join("scene.usda");
    if s["stage_sha256"] != digest(&read(&path)?) {
        return Err("changed USD layer".into());
    }
    sensor::shutter(&s)?;
    validate_stage(&path, &s)?;
    Ok(s)
}

pub fn run(args: &[String]) -> std::result::Result<(), Box<dyn std::error::Error>> {
    use batch::Batch;
    let usage="expected rtx SCENE --check-only | --prepare NEW_BATCH | CLIPS --from BATCH | CLIPS --kit-port PORT";
    let [scene, rest @ ..] = args else {
        return Err(usage.into());
    };
    let folder = Path::new(scene).canonicalize()?;
    let spec = check(&folder)?;
    let id = archive::identifier(&spec["clip_id"])?;
    let shutter = sensor::shutter(&spec)?;
    match rest {
        [mode] if mode == "--check-only" => println!("Checked {id}"),
        [mode, root] if mode == "--prepare" => {
            let root = Path::new(root);
            Batch::open(&folder, &spec, &shutter, root, true)?;
            println!("{}", root.join("batch.json").display());
        }
        [clips, mode, arg] if mode == "--from" || mode == "--kit-port" => {
            let out = Path::new(clips);
            if out.join(id).try_exists()? {
                return Err("capture already exists".into());
            }
            let root = if mode == "--kit-port" {
                let kit = kit::Service::connect(arg.parse()?)?;
                let name = out
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or("expected named output root")?;
                let root = out.with_file_name(format!("{name}.{id}.kit"));
                let batch = Batch::open(&folder, &spec, &shutter, &root, true)?;
                for (_, request) in &batch.passes {
                    kit.run(request)?;
                }
                // Reopen the source and generated layers after the external render.
                if check(&folder)? != spec {
                    return Err("source changed while rendering".into());
                }
                root
            } else {
                arg.into()
            };
            let batch = Batch::open(&folder, &spec, &shutter, &root, false)?;
            println!("{}", batch.capture(out, &spec, &shutter)?.display());
        }
        _ => return Err(usage.into()),
    }
    Ok(())
}
