//! Offline detector-transfer, indoor-bay and Trail-room studies.
//! Verify the frozen inventory before opening separately held references.
//! Only digests of historical serialized models are used, never their code.
use super::flight_study::digest;
use crate::impact::evidence::parse;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const VIEWS: [&str; 3] = ["behind", "trail", "lead"];
const SEEDS: [u32; 3] = [41, 73, 137];
const ARMS: [&str; 3] = ["real", "simple", "indoor"];
const TRANSFER: [&str; 3] = ["phone", "raw", "finished"];
const LOCKED: [&str; 6] = [
    "fits/inputs.json",
    "fits/points.json",
    "fits/freeze.json",
    "motion.json",
    "RUN.md",
    "movies.json",
];
pub mod bay;
pub mod departure;
pub mod detector;
pub mod image;
pub mod interiors;
pub mod motion;
pub mod score;
pub mod shared;
pub mod study;
pub mod trail;
fn load(path: &Path) -> Result<Value> {
    Ok(parse(&fs::read(path)?)?)
}
fn save(path: &Path, v: &Value) -> Result<()> {
    let mut f = fs::File::create_new(path)?;
    writeln!(f, "{}", serde_json::to_string_pretty(v)?)?;
    Ok(())
}
fn safe(root: &Path, name: &str) -> Result<PathBuf> {
    if name.is_empty()
        || Path::new(name)
            .components()
            .any(|v| !matches!(v, Component::Normal(_)))
    {
        return Err("invalid relative study path".into());
    }
    let path = root.join(name);
    if path.exists() && !path.canonicalize()?.starts_with(root.canonicalize()?) {
        return Err("study path escapes root".into());
    }
    Ok(path)
}
fn object(v: &Value) -> Result<&serde_json::Map<String, Value>> {
    v.as_object().ok_or_else(|| "expected study object".into())
}
fn list(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected study list".into())
}
fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| "expected text field".into())
}
fn num(v: &Value) -> Result<f64> {
    v.as_f64().ok_or_else(|| "expected number".into())
}
fn keys(v: &Value) -> Result<BTreeSet<&str>> {
    Ok(object(v)?.keys().map(String::as_str).collect())
}
fn must<'a>(v: &'a Value, k: &str) -> Result<&'a Value> {
    v.get(k).ok_or_else(|| format!("missing field {k}").into())
}
fn hashes(root: &Path, lock: &Value, required: &[&str]) -> Result<()> {
    if required.iter().any(|k| lock.get(k).is_none()) {
        return Err("incomplete frozen inventory".into());
    }
    for (k, v) in object(lock)? {
        if digest(&safe(root, k)?)? != text(v)? {
            return Err(format!("altered input {k}").into());
        }
    }
    Ok(())
}
fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let i = v.len() / 2;
    (v[i] + v[(v.len() - 1) / 2]) / 2.
}
pub fn run(op: &str, args: &[String]) -> Result<()> {
    match (op, args) {
        ("transfer-departure", args) => departure::run(args),
        ("indoor-score", [root, key]) => save(
            &Path::new(root).join("scores.json"),
            &score::indoor(Path::new(root), Path::new(key))?,
        ),
        ("trail-room-score", [root, key]) => save(
            &Path::new(root).join("scores.json"),
            &score::trail(Path::new(root), Path::new(key))?,
        ),
        ("transfer-score", [root, key, out]) => save(
            Path::new(out),
            &score::transfer(Path::new(root), Path::new(key))?,
        ),
        _ => Err("expected STUDY KEY [NEW_OUTPUT for transfer-score]".into()),
    }
}

#[cfg(test)]
mod tests;
