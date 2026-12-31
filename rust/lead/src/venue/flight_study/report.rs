//! Self-contained report of frozen scores and representative development exposures.
use super::{
    optics::{Sensor, NPIXELS},
    read, score, Path, Result, Value, ORIGINAL, VIEWS,
};
use crate::venue::reference::reference;
use base64::{engine::general_purpose::STANDARD, Engine};
use jpeg_encoder::{ColorType, Encoder};
use serde_json::json;
use std::{fs::File, io::Write};

const TEMPLATE: &str = include_str!("../../../../../vision/flight_report.html");

fn jpeg(frame: &[u8], behind: bool) -> Result<String> {
    if frame.len() != NPIXELS {
        return Err("bad review frame".into());
    }
    let rotated;
    let (pixels, w, h) = if behind {
        rotated = (0..NPIXELS)
            .map(|i| frame[(539 - i % 540) * 960 + i / 540])
            .collect::<Vec<_>>();
        (&rotated[..], 540, 960)
    } else {
        (frame, 960, 540)
    };
    let mut bytes = Vec::new();
    Encoder::new(&mut bytes, 94).encode(pixels, w, h, ColorType::Luma)?;
    Ok(STANDARD.encode(bytes))
}

pub fn build(scenes: &Path, frames: &Path, folder: &Path, visibility: &Path) -> Result<String> {
    let scores = score::report(folder, false)?;
    let evidence = read(visibility)?;
    let release = read(&folder.join("release.json"))?;
    if evidence["release"] != release["release"] || release["release"] != super::RELEASE {
        return Err("visibility and camera results disagree on source".into());
    }
    let controlled = &evidence["controlled_light"]["venues"];
    let mut totals = json!({});
    for light in ["day", "dim", "lit", "half_lit"] {
        let mut pair = [0u64; 2];
        for venue in ["Fairway", "Range"] {
            for (i, k) in ["hits", "frames"].iter().enumerate() {
                pair[i] += controlled[venue]["summary"][light][*k]
                    .as_u64()
                    .ok_or("missing controlled-light count")?;
            }
        }
        totals[light] = json!(pair);
    }
    let mut pictures = json!({});
    let reference = reference(scenes, frames)?;
    for (i, name) in VIEWS.iter().enumerate() {
        let view = &reference.views[*name];
        for light in ["original", "dim", "dark"] {
            let mut sensor = if light == "original" {
                None
            } else {
                Some(Sensor::new(ORIGINAL, i, light)?)
            };
            for (&t, pixels) in view
                .ticks
                .iter()
                .zip(view.luma.as_chunks::<NPIXELS>().0.iter())
            {
                let exposed = sensor.as_mut().map(|s| s.apply(pixels));
                if t == 5 {
                    let frame = exposed.as_deref().unwrap_or(pixels);
                    pictures[format!("{name}/{light}")] = Value::String(jpeg(frame, i == 0)?);
                    break;
                }
            }
        }
    }
    let data = json!({"scores":scores,"light":totals,"frames":pictures});
    if TEMPLATE.matches("/*DATA*/null").count() != 1 {
        return Err("wrong flight report template".into());
    }
    Ok(TEMPLATE.replace("/*DATA*/null", &serde_json::to_string(&data)?))
}

pub fn run(args: &[String]) -> Result<()> {
    let [release, frames, folder, visibility, out] = args else {
        return Err(
            "expected flight-report RELEASE FRAMES FOLDER VISIBILITY.json NEW_REPORT.html".into(),
        );
    };
    if Path::new(out).try_exists()? {
        return Err("choose a new review file".into());
    }
    let html = build(
        Path::new(release),
        Path::new(frames),
        Path::new(folder),
        Path::new(visibility),
    )?;
    File::create_new(out)?.write_all(html.as_bytes())?;
    Ok(())
}
