//! Archived synthetic marker overlays on the unmodified portrait frames.
use crate::{detector::BallReader, Result};
use lead::portrait::optical::{study, Model};
use serde_json::Value;
use std::path::Path;
use tch::Device;
pub fn detector_check(
    events: &[Value],
    model: &Model,
    portrait: &Path,
    split: &str,
) -> Result<Value> {
    let reader = BallReader::load(&portrait.join("models/ball"), Device::Cpu)?;
    Ok(study::detector_check(
        events,
        model,
        portrait,
        split,
        |frames| reader.centers(frames),
    )?)
}
pub fn reproduce_archived(pilot: &Path, out: &Path, portrait: Option<&Path>) -> Result<Value> {
    Ok(study::reproduce_archived(pilot, out, |events, model| {
        portrait
            .map(|p| detector_check(events, model, p, "test").map_err(|e| e.to_string()))
            .transpose()
    })?)
}

#[test]
#[ignore = "500 original portrait windows, 50 whiffs and frozen checkpoints"]
fn original_pixel_detector() -> Result<()> {
    use std::{fs, path::PathBuf};
    tch::set_num_threads(2);
    let pilot = PathBuf::from(std::env::var("LEAD_SPIN_SESSION")?).join("pilot");
    let root = PathBuf::from(std::env::var("LEAD_OPTICAL")?);
    let model = serde_json::from_slice(&fs::read(root.join("optical/Optical.json"))?)?;
    let saved: Value = serde_json::from_slice(&fs::read(root.join("optical/report.json"))?)?;
    let events = study::split(&pilot, "test", &mut Default::default())?;
    // v2 contains the ranker and its reports, but the overlay experiment
    // used the earlier 1,200-event detector. v2's detector ran separately.
    let portrait = PathBuf::from(std::env::var("LEAD_TRAIL_ARM_V1")?).join("portrait");
    for (name, hash) in [
        (
            "dense-15.pt",
            "210ab2b624e8e10c0d9d57bafc67f69b2b5cb63a738c14c6d8567adfa4ff8cb9",
        ),
        (
            "precision.pt",
            "d712d291431e31085b74686cadc05c990748fdba0eda95461520a22c6cf709b6",
        ),
    ] {
        assert_eq!(
            crate::training::digest(&portrait.join("models/ball").join(name))?,
            hash
        );
    }
    let reader = BallReader::load(&portrait.join("models/ball"), Device::Cpu)?;
    let mut capture = std::env::var_os("LEAD_PIXEL_LOG")
        .map(fs::File::create_new)
        .transpose()?;
    let got = study::detector_check(&events, &model, &portrait, "test", |frames| {
        use std::io::Write;
        let hits = reader.centers(frames)?;
        if let Some(writer) = capture.as_mut() {
            serde_json::to_writer(&mut *writer, &hits).map_err(|e| e.to_string())?;
            writer.write_all(b"\n").map_err(|e| e.to_string())?;
        }
        Ok(hits)
    })?;
    eprintln!("overlay detector {got}");
    let reference = &saved["detectorTest"];
    assert_eq!(got["original"], reference["original"]);
    assert_eq!(got["whiff"], reference["whiff"]);
    for k in ["attempts", "tracked", "reads", "within"] {
        assert_eq!(got["markedOverlay"][k], reference["markedOverlay"][k]);
    }
    for j in 0..2 {
        let error = |v: &Value| v["markedOverlay"]["mae"][j].as_f64().unwrap();
        assert!((error(&got) - error(reference)).abs() < 1e-9);
    }
    Ok(())
}
