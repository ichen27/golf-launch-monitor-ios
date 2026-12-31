use super::*;
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, path::PathBuf};
fn sample() -> Result<Burst> {
    render(
        &json!({"family":"0","club":"7i","launch":{"speed":75,"loft":18,"direction":-1,"spin":3000,"axis":-9},
        "config":{"settings":{"grade":0,"crossGrade":0}},"path":[[0,0,0,0,0],[0.05,1.59,-0.028,0.505,0]]}),
        Condition::Marked,
        None,
    )
}
fn model() -> Model {
    Model {
        version: VERSION.into(),
        weights: std::array::from_fn(|i| if i == 0 { 1. } else { i as f64 * 0.0001 }),
        bias: 0.,
        threshold: 0.5,
        training_bursts: 0,
        hypotheses: 0,
        positives: 0,
    }
}
#[test]
fn texture_supplies_signed_spin_independently_of_speed() -> Result<()> {
    let mut sample = sample()?;
    let peaks = sample.peaks().ok_or("missing rotational evidence")?;
    assert!(
        peaks.len() <= 8
            && peaks
                .iter()
                .all(|p| p.features.iter().all(|x| x.is_finite()))
    );
    assert!((peaks[0].rpm - 3000.).abs() <= 100. && (peaks[0].tilt + 9.).abs() <= 3.);
    sample.launch[0] *= 0.6;
    for (a, b) in peaks.iter().zip(sample.peaks().unwrap()) {
        assert_eq!(a.features, b.features);
    }
    assert!(Model {
        threshold: 0.99999,
        ..model()
    }
    .predict(&peaks)
    .is_none());
    Ok(())
}
#[test]
fn reject_incomplete_untracked_and_blank_images() -> Result<()> {
    let Burst {
        mut frames,
        track,
        launch,
        scan,
    } = sample()?;
    assert!(candidates(&frames[..14 * FRAME], &track, launch, scan).is_none());
    for clock in [-0.003, 1. / 120., f64::NAN] {
        assert!(candidates(&frames, &track, launch, clock).is_none());
    }
    assert!(candidates(&frames, &track[..4], launch, scan).is_none());
    let mut reversed = track.clone();
    reversed.reverse();
    assert!(candidates(&frames, &reversed, launch, scan).is_none());
    assert!(candidates(&frames, &track, [80., f64::NAN, 0.], scan).is_none());
    for (i, value) in [7.5, 453., 170., 5.8, 0.1].into_iter().enumerate() {
        let mut bad = track.clone();
        for hit in &mut bad {
            hit[i] = value;
        }
        assert!(candidates(&frames, &bad, launch, scan).is_none());
    }
    frames.fill(135);
    assert!(candidates(&frames, &track, launch, scan).is_none() && model().predict(&[]).is_none());
    Ok(())
}
#[test]
fn preserve_misses_controls_and_family_isolation() -> Result<()> {
    let rows = [
        None,
        Some([0.9, 100., 4.]),
        Some([0.8, 400., 3.]),
        Some([0.4, 110., 1.]),
    ];
    assert_eq!(
        study::metrics(&rows, 0.6, true),
        json!({"attempts":4,"reads":2,"within":1,"mae":[250.0,3.5]})
    );
    assert_eq!(
        study::metrics(&rows, 0.6, false),
        json!({"attempts":4,"reads":2})
    );
    let tmp = tempfile::tempdir().map_err(err)?;
    let mut seen = BTreeSet::new();
    for name in ["train", "dev"] {
        fs::write(
            tmp.path().join(format!("{name}.jsonl")),
            json!({"family":"one","split":name}).to_string(),
        )
        .map_err(err)?;
    }
    assert_eq!(study::split(tmp.path(), "train", &mut seen)?.len(), 1);
    assert!(study::split(tmp.path(), "dev", &mut seen).is_err());
    Ok(())
}
#[cfg(target_os = "macos")]
#[test]
fn swift_reader_matches_including_flat_and_short_rejections() -> Result<()> {
    use std::process::Command;
    let burst = sample()?;
    let expected = model().predict(&burst.peaks().unwrap()).unwrap();
    let temp = tempfile::tempdir().map_err(err)?;
    let dir = temp.path();
    fs::create_dir(dir.join("Portrait")).map_err(err)?;
    fs::write(
        dir.join("Portrait/Optical.json"),
        serde_json::to_vec(&model()).map_err(err)?,
    )
    .map_err(err)?;
    fs::write(dir.join("frames.raw"), burst.frames).map_err(err)?;
    fs::write(
        dir.join("main.swift"),
        format!(
            r#"
import Foundation
let data = try Data(contentsOf: Bundle.main.resourceURL!.appendingPathComponent("frames.raw"))
let size = 464*192
let frames = (0..<16).map {{ Array(data[($0*size)..<(($0+1)*size)]) }}
let track: [[Double]] = {}
let launch: [Double] = {}
func read(_ images: [[UInt8]]) throws -> [Double]? {{
    try PortraitOptical.estimate(frames: images, track: track, launch: launch, scan: {})
}}
let result = try read(frames)
let blank = try read(Array(repeating: [UInt8](repeating: 127, count:size), count:16))
let short = try read(Array(frames.prefix(12)))
print(String(decoding: try JSONEncoder().encode([result, blank, short]), as: UTF8.self))
"#,
            json!(burst.track),
            json!(burst.launch),
            burst.scan
        ),
    )
    .map_err(err)?;
    let exe = dir.join("check");
    let swift =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../iOS/App/PortraitOptical.swift");
    assert!(Command::new("swiftc")
        .arg(swift)
        .arg(dir.join("main.swift"))
        .arg("-o")
        .arg(&exe)
        .status()
        .map_err(err)?
        .success());
    let output = Command::new(exe).output().map_err(err)?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let [got, flat, short]: [Option<[f64; 3]>; 3] =
        serde_json::from_slice(&output.stdout).map_err(err)?;
    for (a, b) in got.unwrap().into_iter().zip(expected) {
        assert!((a - b).abs() < 1e-7);
    }
    assert!(flat.is_none() && short.is_none());
    Ok(())
}
fn roots() -> Result<(PathBuf, PathBuf)> {
    Ok((
        PathBuf::from(std::env::var("LEAD_SPIN_SESSION").map_err(err)?).join("pilot"),
        PathBuf::from(std::env::var("LEAD_OPTICAL").map_err(err)?).join("optical"),
    ))
}
#[test]
#[ignore = "original spin pilot and archived v2 optical model"]
fn original_signed_correlation_and_controls() -> Result<()> {
    let (pilot, root) = roots()?;
    let mut model: Model =
        serde_json::from_slice(&fs::read(root.join("Optical.json")).map_err(err)?).map_err(err)?;
    let mut seen = BTreeSet::new();
    let mut count = 0;
    let mut worst = 0f64;
    for name in ["dev", "test"] {
        let events = study::split(&pilot, name, &mut seen)?;
        let saved: Value =
            serde_json::from_slice(&fs::read(root.join(format!("{name}.json"))).map_err(err)?)
                .map_err(err)?;
        if name == "dev" {
            model.threshold = 0.;
        } else {
            model.threshold = 0.6;
        }
        for kind in Condition::ALL {
            let rows = study::evaluate(&events, &model, kind)?;
            let reference: Vec<study::Row> =
                serde_json::from_value(saved[kind.name()].clone()).map_err(err)?;
            assert_eq!(rows.len(), reference.len());
            for (i, (a, b)) in rows.iter().zip(reference).enumerate() {
                assert_eq!(
                    a.is_some(),
                    b.is_some(),
                    "{name}/{kind:?} at {i}: {a:?} {b:?}"
                );
                if let (Some(a), Some(b)) = (a, b) {
                    for j in 0..3 {
                        worst = worst.max((a[j] - b[j]).abs());
                        assert!(worst < 1e-7, "{name}/{kind:?} at {i}: {a:?} {b:?}");
                    }
                }
                count += 1;
            }
        }
    }
    eprintln!("optical frozen {count} attempts, max absolute change {worst}");
    assert_eq!(count, 4000);
    Ok(())
}
#[test]
#[ignore = "complete original training, development and test splits"]
fn original_ranker_refit() -> Result<()> {
    let (pilot, root) = roots()?;
    let tmp = tempfile::tempdir().map_err(err)?;
    let out = tmp.path().join("fit");
    let report = study::reproduce_archived(&pilot, &out, |_, _| Ok(None))?;
    let fit: Model =
        serde_json::from_slice(&fs::read(out.join("Optical.json")).map_err(err)?).map_err(err)?;
    eprintln!(
        "optical refit counts {} {} {} threshold {} results {report}",
        fit.training_bursts, fit.hypotheses, fit.positives, fit.threshold
    );
    assert_eq!(
        (fit.training_bursts, fit.hypotheses, fit.positives),
        (5000, 27600, 1082)
    );
    assert_eq!(fit.threshold, 0.6);
    let want: Value =
        serde_json::from_slice(&fs::read(root.join("report.json")).map_err(err)?).map_err(err)?;
    for k in ["dev", "test"] {
        assert_eq!(report[k], want[k]);
    }
    Ok(())
}
