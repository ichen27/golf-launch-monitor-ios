//! Archived BallNet camera comparisons and read-only replay graphics.
//! The synthetic studies remain offline APIs. No trainer uses this path.
use super::*;
use glam::DVec3 as V;
use lead::{
    launch::Air,
    spin_evidence::{
        dual::scene::{Frame, Renderer, Swing},
        simulation::images::Lens,
    },
};
use std::fs;
mod compare;
mod gallery;
mod movie;
mod replay;
pub use compare::{aggregate, compare, passed, stress};
pub use gallery::report;
pub use movie::multiview;
pub use replay::replay;

fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn miss(info: &Value) -> Result<bool> {
    info["miss"]
        .as_bool()
        .ok_or_else(|| "missing control label".into())
}
fn inside(info: &Value) -> Result<bool> {
    info["inside"]
        .as_bool()
        .ok_or_else(|| "missing environment".into())
}
fn room(info: &Value) -> Result<&'static str> {
    Ok(if inside(info)? {
        "Indoor net"
    } else {
        "Outdoor range"
    })
}
fn club(info: &Value) -> Result<&str> {
    info["club"]
        .as_str()
        .ok_or_else(|| "missing club label".into())
}
fn reference(info: &Value) -> Result<[f64; 3]> {
    let n = |k: usize| info["shot"][k].as_f64().ok_or("invalid launch");
    Ok([n(0)?, n(1)?, n(2)?])
}
fn offset(info: &Value) -> Result<f64> {
    Ok(info["start"].as_f64().ok_or("missing start")?
        + info["offset"].as_f64().ok_or("missing offset")?)
}
fn grid_clip(root: &Path, index: u32, h: u32, a: u32) -> Result<(String, Video)> {
    let file = format!("{index:04}-{h:02}-{a:02}.npz");
    let clip = Video::read(&root.join("grid").join(&file))?;
    if clip.info["empirical"] != false
        || clip.info["seed"] != 902000 + index
        || clip.info["angle"] != a
        || clip.info["cm"] != h
        || (clip.w, clip.h) != (960, 540)
    {
        return Err("expected the matching synthetic grid replay".into());
    }
    Ok((file, clip))
}
