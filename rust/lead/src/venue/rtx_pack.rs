//! Historical phone fixture and trigger formats. The registration coefficients
//! and ensemble files are authenticated against the frozen training inventory.
use super::{
    flight_study::{digest, movie::rtx, write, VIEWS},
    temporal::{
        features::{INPUTS, STRIKE},
        model::{Forest, Tree},
    },
};
use crate::npz::Reader;
use dimple_ios_tools::{data::load, Result};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub mod fixtures;
#[cfg(test)]
mod tests;
const TREES: usize = 48;
fn camera(view: &str) -> Result<u32> {
    VIEWS
        .iter()
        .position(|v| *v == view)
        .map(|n| n as u32)
        .ok_or_else(|| "unknown camera".into())
}
fn registration(
    view: &str,
    threshold: f64,
    mean: &[f64],
    scale: &[f64],
    weights: &[f64],
) -> Result<Vec<u8>> {
    if !(threshold > 0. && threshold <= 1.)
        || mean.len() != 41
        || scale.len() != 41
        || weights.len() != 42
        || scale.iter().any(|&v| v <= 0.)
        || mean
            .iter()
            .chain(scale)
            .chain(weights)
            .any(|v| !v.is_finite())
    {
        return Err("invalid aligned classifier".into());
    }
    let mut out = b"RTR1".to_vec();
    out.extend(camera(view)?.to_le_bytes());
    for value in std::iter::once(&threshold)
        .chain(mean)
        .chain(scale)
        .chain(weights)
    {
        out.extend(value.to_le_bytes());
    }
    Ok(out)
}

fn entry(feature: i32, pivot: i32, value: f64) -> [u8; 16] {
    let mut bytes = [0; 16];
    bytes[..4].copy_from_slice(&feature.to_le_bytes());
    bytes[4..8].copy_from_slice(&pivot.to_le_bytes());
    bytes[8..].copy_from_slice(&value.to_le_bytes());
    bytes
}
fn emit(
    tree: &Tree,
    index: usize,
    depth: usize,
    width: usize,
    out: &mut Vec<[u8; 16]>,
) -> Result<usize> {
    let node = tree.get(index).ok_or("missing trigger node")?;
    if depth > 16
        || node.iter().any(|v| !v.is_finite())
        || node[..3].iter().any(|v| v.fract() != 0.)
    {
        return Err("malformed trigger node".into());
    }
    let (left, right, feature) = (node[0], node[1], node[2]);
    if left == -1. && right == -1. {
        let prob = &node[4..];
        if prob.iter().any(|v| !(0.0..=1.).contains(v))
            || (prob.iter().sum::<f64>() - 1.).abs() > 1e-6
        {
            return Err("invalid trigger distribution".into());
        }
        out.push(entry(-1, -1, prob[STRIKE]));
        return Ok(index + 1);
    }
    if left != (index + 1) as f64
        || right <= left
        || right >= tree.len() as f64
        || !(0.0..width as f64).contains(&feature)
    {
        return Err("invalid trigger split".into());
    }
    let start = out.len();
    out.push([0; 16]);
    if emit(tree, index + 1, depth + 1, width, out)? != right as usize {
        return Err("misaligned trigger subtree".into());
    }
    let pivot = out.len();
    let end = emit(tree, right as usize, depth + 1, width, out)?;
    // Equality is over the emitted strike probability, independent of
    // the five other classifier states. Right children are absolute.
    if pivot == start + 2 && out.len() == pivot + 1 && out[start + 1] == out[pivot] {
        out[start] = out[pivot];
        out.truncate(start + 1);
    } else {
        out[start] = entry(feature as i32, i32::try_from(pivot)?, node[3]);
    }
    Ok(end)
}
pub fn encode(trees: &[Tree], view: &str, single: bool, threshold: f64) -> Result<Vec<u8>> {
    if trees.len() != TREES || !(threshold > 0. && threshold <= 1.) {
        return Err("invalid trigger ensemble".into());
    }
    let width = if single { 33 } else { INPUTS };
    let mut nodes = vec![];
    for tree in trees {
        if emit(tree, 0, 0, width, &mut nodes)? != tree.len() {
            return Err("unreachable trigger nodes".into());
        }
    }
    let mut out = b"RTG1".to_vec();
    for field in [
        camera(view)?,
        width as u32,
        TREES as u32,
        u32::try_from(nodes.len())?,
    ] {
        out.extend(field.to_le_bytes());
    }
    out.extend(threshold.to_le_bytes());
    out.extend_from_slice(nodes.as_flattened());
    Ok(out)
}
pub fn export_archived(root: &Path, dest: &Path) -> Result<()> {
    let frozen = load(&root.join("frozen.json"))?;
    let checked = |key: String| -> Result<PathBuf> {
        let file = root.join(&key);
        if frozen["assets"][&key] != digest(&file)? {
            return Err(format!("changed frozen trigger asset {key}").into());
        }
        Ok(file)
    };
    let mut files = vec![];
    for view in VIEWS {
        let mut model = Reader::open(&checked(format!("register/{view}.npz"))?)?;
        let body = registration(
            view,
            model.scalar("threshold")?,
            &model.floats("mean")?,
            &model.floats("scale")?,
            &model.floats("weights")?,
        )?;
        files.push((format!("{view}-register.bin"), body));
        let thresholds = load(&checked(format!("temporal/{view}/thresholds.json"))?)?;
        for key in ["temporal", "single"] {
            let source = checked(format!("temporal/{view}/{key}.npz"))?;
            let forest = Forest::load(&source)?;
            let threshold = thresholds[key]["threshold"]
                .as_f64()
                .ok_or("missing trigger threshold")?;
            files.push((
                format!("{view}-{key}.bin"),
                encode(forest.trees(), view, key == "single", threshold)?,
            ));
        }
    }
    let dir = dest.join("temporal");
    fs::create_dir_all(&dir)?;
    for (name, data) in files {
        fs::write(dir.join(name), data)?;
    }
    Ok(())
}
