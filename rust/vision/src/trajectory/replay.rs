//! Proposals are produced entirely from the JPEG packets. Read camera
//! geometry only to solve an unlabeled burst after observation.
use super::{refine, Candidates, Trajectory};
use crate::{model::Model, Result};
use lead::{
    npz::Reader,
    spin_evidence::simulation::{
        images::{decode, Lens},
        trajectory::{self, score::seeds},
    },
    venue::media::Frame,
};
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};
pub fn read_frames(path: &Path) -> Result<Vec<Vec<u8>>> {
    let mut file = Reader::open(path)?;
    let sizes = file.integers("sizes")?;
    let (_, data) = file.bytes("images")?;
    let mut bytes = &data[..];
    let mut frames = Vec::with_capacity(sizes.len());
    for size in sizes {
        let (packet, remaining) = bytes
            .split_at_checked(size.try_into()?)
            .ok_or("bad image boundary")?;
        let (rgb, w, h) = decode(packet)?;
        if [w, h] != [960, 540] {
            return Err("expected a full-frame RGB burst".into());
        }
        frames.push(rgb);
        bytes = remaining;
    }
    if frames.is_empty() || !bytes.is_empty() {
        return Err("missing or trailing images".into());
    }
    Ok(frames)
}
fn apply(
    root: &Path,
    split: &str,
    out: &Path,
    mut infer: impl FnMut(u32, &[Vec<u8>]) -> Result<Value>,
) -> Result<()> {
    if !matches!(split, "development" | "holdout") {
        return Err("expected held-out clips".into());
    }
    fs::create_dir_all(out)?;
    for f in fs::read_dir(out)? {
        if f?.path().extension().is_some_and(|e| e == "json") {
            return Err("use a new folder for predictions".into());
        }
    }
    for seed in seeds(split)? {
        let frames = read_frames(&root.join(split).join(format!("{seed}.npz")))?;
        let rows = infer(seed, &frames)?;
        let mut file = fs::File::create_new(out.join(format!("{seed}.json")))?;
        serde_json::to_writer(&mut file, &rows)?;
        file.flush()?;
    }
    Ok(())
}
pub fn detect_archived(net: &Trajectory, root: &Path, split: &str, out: &Path) -> Result<()> {
    apply(root, split, out, |_, frames| {
        Ok(json!(net.proposals(frames, 960, 540)?))
    })
}
pub fn refine_archived(
    model: &Model,
    root: &Path,
    split: &str,
    source: &Path,
    out: &Path,
) -> Result<()> {
    apply(root, split, out, |seed, frames| {
        let rows: Candidates =
            serde_json::from_slice(&fs::read(source.join(format!("{seed}.json")))?)?;
        Ok(json!(refine(model, frames, 960, 540, &rows)?))
    })
}
pub fn burst(folder: &Path) -> Result<(Lens, Vec<Vec<u8>>)> {
    let v: Value = serde_json::from_slice(&fs::read(folder.join("camera.json"))?)?;
    if v["width"] != 960
        || v["height"] != 540
        || v.as_object().ok_or("expected camera")?.keys().any(|k| {
            !matches!(
                k.as_str(),
                "eye" | "aim" | "width" | "height" | "focal" | "readout" | "k1"
            )
        })
    {
        return Err("expected calibrated 960 by 540 camera".into());
    }
    for k in ["k1", "readout"] {
        if v.get(k).is_some_and(|v| !v.is_number()) {
            return Err(format!("invalid {k}").into());
        }
    }
    let lens = Lens::parse(&v)?;
    if lens.camera.readout.abs() > 1. / 240. {
        return Err("readout exceeds frame interval".into());
    }
    let mut images = vec![];
    for file in fs::read_dir(folder)? {
        let path = file?.path();
        if path.extension().is_some_and(|s| s == "png") {
            images.push(path);
        }
    }
    images.sort();
    if !(10..=240).contains(&images.len()) {
        return Err("expected 10 to 240 PNG frames".into());
    }
    let frames = images
        .iter()
        .map(|p| -> Result<_> {
            let data = Frame::read(p)?;
            if data.size() != [960, 540] {
                return Err("bad burst dimensions".into());
            }
            Ok(data.pixels.into_flattened())
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((lens, frames))
}
pub fn infer(net: &Trajectory, folder: &Path) -> Result<Value> {
    let (camera, frames) = burst(folder)?;
    if frames.len() > 48 {
        return Err("trim the impact burst to at most 48 frames".into());
    }
    let found = net.proposals(&frames, 960, 540)?;
    let rows: trajectory::Detections = if let Some(model) = &net.precision {
        refine(model, &frames, 960, 540, &found)?
            .into_iter()
            .map(|r| r.into_iter().map(Vec::from).collect())
            .collect()
    } else {
        found
            .into_iter()
            .map(|r| r.into_iter().map(Vec::from).collect())
            .collect()
    };
    let (track, est) = trajectory::measure(&camera, &rows, None)?;
    let launch=est.map(|[speed,up,dir,t,res]|json!({"speed_mph":speed,"elevation_deg":up,"direction_deg":dir,"impact_frame":t,"median_residual":res}));
    let path = track
        .points
        .iter()
        .map(|p| [p.frame as f64, p.image.x, p.image.y, p.image.z])
        .collect::<Vec<_>>();
    Ok(json!({"launch":launch,"track_frame_x_y_diameter":path}))
}
#[test]
#[ignore = "original camera clips, maps and precision regressions for both cohorts"]
fn archived_rgb_predictions() -> Result<()> {
    use tch::Device;
    let root = std::path::PathBuf::from(std::env::var("LEAD_COVERAGE")?).join("trajectory");
    tch::set_num_threads(2);
    let model = Trajectory::load(
        &root.join("dense-15.pt"),
        Some(&root.join("precision.pt")),
        Device::Cpu,
    )?;
    for split in ["development", "holdout"] {
        for seed in seeds(split)?.take(2) {
            let frames = read_frames(&root.join(split).join(format!("{seed}.npz")))?;
            let raw = model.proposals(&frames, 960, 540)?;
            let detail = refine(model.precision.as_ref().unwrap(), &frames, 960, 540, &raw)?;
            for (kind, current) in [("raw", json!(raw)), ("refined", json!(detail))] {
                let old: trajectory::Detections = serde_json::from_slice(&fs::read(
                    root.join(kind).join(split).join(format!("{seed}.json")),
                )?)?;
                let rows: trajectory::Detections = serde_json::from_value(current)?;
                assert_eq!(rows.len(), old.len());
                let mut max = 0_f64;
                let mut changed = 0;
                for (x, y) in rows.iter().zip(old) {
                    if x.len() != y.len() {
                        changed += 1;
                    }
                    for (a, b) in x.iter().flatten().zip(y.iter().flatten()) {
                        max = max.max((a - b).abs());
                    }
                }
                eprintln!(
                    "{kind} {seed}: {} frames changed {changed}, max error {max}",
                    rows.len()
                );
                assert!(max < 0.003 && changed == 0);
            }
        }
    }
    Ok(())
}
