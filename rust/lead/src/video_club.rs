//! Camera-conditioned club reconstruction for the checked Y-up, 21-joint
//! video skeleton. Animated layers reference immutable shared assets.
use crate::motion::PARENT;
use glam::{DMat3 as M, DQuat as Q, DVec3 as V};
use std::{fs, path::Path};
pub mod assets;
pub mod export;

pub type Result<T> = std::result::Result<T, String>;
pub type Body = [V; 21];
pub type World = [M; 21];

// Principal logarithm: a matrix conversion can choose either quaternion
// hemisphere. Treat q and -q identically, including in reversal tests.
fn rotvec(m: M) -> V {
    let q = Q::from_mat3(&m).normalize();
    if q.w < 0. { -q } else { q }.to_scaled_axis()
}

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub const NAMES: [&str; 21] = [
    "Hips",
    "Spine",
    "Chest",
    "Neck",
    "Head",
    "LeftShoulder",
    "LeftArm",
    "LeftForeArm",
    "LeftHand",
    "RightShoulder",
    "RightArm",
    "RightForeArm",
    "RightHand",
    "LeftUpLeg",
    "LeftLeg",
    "LeftFoot",
    "LeftToeBase",
    "RightUpLeg",
    "RightLeg",
    "RightFoot",
    "RightToeBase",
];

pub fn offsets() -> Body {
    let mut result = [V::ZERO; 21];
    result[1] = 0.22 * V::Y;
    result[2] = 0.30 * V::Y;
    result[3] = 0.09 * V::Y;
    result[4] = 0.13 * V::Y;
    for (n, sign) in [(0, 1.), (4, -1.)] {
        for (j, d) in [0.048, 0.147, 0.326, 0.273].into_iter().enumerate() {
            result[5 + n + j] = V::X * (sign * d);
        }
        result[13 + n] = V::X * (sign * 0.098);
        result[14 + n] = -0.44 * V::Y;
        result[15 + n] = -0.43 * V::Y;
        result[16 + n] = V::new(0., -0.07, 0.155);
    }
    result
}
pub fn joints() -> Vec<String> {
    let mut full = vec![NAMES[0].to_owned()];
    for i in 1..NAMES.len() {
        full.push(format!("{}/{}", full[PARENT[i]], NAMES[i]));
    }
    full
}

use serde_json::Value;
fn parse<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(error)
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|v| v.is_finite())
        .ok_or_else(|| "expected finite numeric field".to_owned())
}
fn vector(v: &Value) -> Result<V> {
    Ok(V::from_array(parse(v)?))
}
fn unit(v: V) -> Result<V> {
    if v.length() < 1e-8 || !v.is_finite() {
        return Err("indeterminate direction".into());
    }
    Ok(v.normalize())
}
pub mod refine;
use crate::spin_evidence::dual::{session::read, study::percentile};
use glam::DVec2 as P;
use serde_json::json;
fn list(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected array".into())
}
fn point(v: &Value) -> Result<P> {
    Ok(P::from_array(parse(v)?))
}
fn write_csv(path: &Path, rows: &[Value], keys: &[&str]) -> Result<()> {
    let mut writer = csv::Writer::from_path(path).map_err(error)?;
    writer.write_record(keys).map_err(error)?;
    for row in rows {
        writer
            .write_record(keys.iter().map(|&key| match &row[key] {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                v => v.to_string(),
            }))
            .map_err(error)?;
    }
    writer.flush().map_err(error)
}
pub mod projection;
fn index(v: &Value) -> Result<usize> {
    let n = number(v)?;
    if n < 0. || n.fract() != 0. || n >= usize::MAX as f64 {
        return Err("expected nonnegative index".into());
    }
    Ok(n as usize)
}
fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| "expected text".into())
}
fn safe_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() > 1 && bytes[0].is_ascii_alphabetic() && bytes[1..].iter().all(u8::is_ascii_digit)
}
fn flags<'a>(
    args: &'a [String],
    names: &[&str],
) -> Result<std::collections::BTreeMap<&'a str, &'a str>> {
    let mut flags = std::collections::BTreeMap::new();
    let (pairs, rest) = args.as_chunks::<2>();
    if !rest.is_empty() {
        return Err("expected option and value".into());
    }
    for [k, v] in pairs {
        if !names.contains(&k.as_str()) || flags.insert(k.as_str(), v.as_str()).is_some() {
            return Err(format!("unknown or repeated flag {k}"));
        }
    }
    Ok(flags)
}
fn read_csv(path: &Path) -> Result<Vec<Value>> {
    let mut input = csv::Reader::from_path(path).map_err(error)?;
    let keys = input.headers().map_err(error)?.clone();
    input
        .records()
        .map(|r| {
            let mut row = json!({});
            for (name, x) in keys.iter().zip(&r.map_err(error)?) {
                row[name] = json!(x);
            }
            Ok(row)
        })
        .collect()
}
fn save_json(path: &Path, v: &Value) -> Result<()> {
    fs::write(
        path,
        format!("{}\n", serde_json::to_string_pretty(v).map_err(error)?),
    )
    .map_err(error)
}
pub mod camera;
pub mod color;
pub mod rig;

pub mod motion;
pub mod skin;

pub mod validation;

pub mod observe;

pub mod compare;
pub mod golfer;
pub mod library;
pub mod matched;
pub mod portrait;
pub mod render;
