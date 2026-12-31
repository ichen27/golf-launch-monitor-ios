//! One acquisition clock for both the stage checks and the renderer.
//! The sensor sees sharp RGB only. A moving RGB burst supplies no visibility labels.
use super::*;
use crate::{
    archive::{COUNT, HEIGHT, WIDTH},
    camera::number,
    impact::contact::random::Rng,
    local::{accumulate, integrated, schedule, sensor_luma_with_noise, Bin},
};
use std::path::PathBuf;

pub(super) struct Shutter {
    pub ticks: Vec<f64>,
    pub bins: Vec<Bin>,
}

pub(super) fn shutter(spec: &Value) -> Result<Shutter> {
    archive::review_frames(spec)?;
    if spec["review_only"] != true || spec["diagnostic"] != (spec["venue"] == "Home") {
        return Err("expected a review scene with separate Home diagnostics".into());
    }
    archive::identifier(&spec["clip_id"])?;
    archive::check_split(archive::identifier(&spec["motion_id"])?, &spec["split"])?;
    let frames = spec["frames"].as_array().ok_or("missing exposure times")?;
    let samples = spec["samples"]
        .as_u64()
        .filter(|n| (1..=128).contains(n))
        .ok_or("invalid sample count")? as usize;
    let bins = schedule(
        HEIGHT,
        number(&frames[0]["exposure_s"])?,
        number(&frames[0]["readout_s"])?,
        samples,
    )?;
    let mut ticks = Vec::with_capacity(samples * COUNT);
    for f in frames {
        let time = number(&f["time_s"])?;
        for bin in &bins {
            let tick = IMPACT + HZ * (time + bin.offset);
            if !(START..=END).contains(&tick) {
                return Err("shutter exceeds the authored USD window".into());
            }
            ticks.push(tick);
        }
    }
    Ok(Shutter { ticks, bins })
}

pub(super) fn capture(
    out: &Path,
    spec: &Value,
    shutter: &Shutter,
    mut sample: impl FnMut(f64) -> Result<Vec<[u8; 3]>>,
) -> Result<PathBuf> {
    let id = archive::identifier(&spec["clip_id"])?;
    if out.join(id).try_exists().map_err(err)? {
        return Err("refusing to overwrite a review capture".into());
    }
    let seed = spec["seed"]
        .as_u64()
        .and_then(|s| u32::try_from(s).ok())
        .ok_or("invalid sensor seed")?;
    let level = number(&spec["level"])?;
    if level <= 0. {
        return Err("invalid light level".into());
    }
    // Light is already baked into the stage. The seeded noise is applied once,
    // after row integration, never once per sharp render.
    let noise = Rng::new(seed.into()).uniform().mul_add(1.1, 0.45) * (1. / level.sqrt()).min(3.);
    let mut luma = Vec::with_capacity(COUNT * WIDTH * HEIGHT);
    let mut total = vec![[0f32; 3]; WIDTH * HEIGHT];
    let mut first = vec![];
    let mut moved = false;
    for (i, row) in shutter.ticks.chunks_exact(shutter.bins.len()).enumerate() {
        total.fill([0.; 3]);
        for (&tick, bin) in row.iter().zip(&shutter.bins) {
            accumulate(&mut total, &sample(tick)?, &bin.weights)?;
        }
        if i == 0 {
            first.extend(total.iter().copied().map(integrated));
        } else if !moved {
            moved = total
                .iter()
                .copied()
                .map(integrated)
                .ne(first.iter().copied());
        }
        luma.extend(sensor_luma_with_noise(&total, seed, i as u32, noise));
    }
    if !moved {
        return Err("repeated image for every timestamp".into());
    }
    let mut record = spec.clone();
    for f in record["frames"]
        .as_array_mut()
        .ok_or("missing frame labels")?
    {
        for name in ["club", "ball"] {
            f[format!("{name}_visible")] = if f[format!("{name}_in_frame")] == true {
                Value::Null
            } else {
                Value::Bool(false)
            };
            f[format!("{name}_target")] = Value::Bool(false);
        }
    }
    let meta = json!({"mode":"PathTracing","source":REVISION,"samples":spec["samples"],
        "seed":seed,"stage_sha256":spec["stage_sha256"]});
    archive::write_review(out, &record, &luma, &meta, archive::review_frames(&record)?)?;
    Ok(out.join(id).join("manifest.json"))
}
