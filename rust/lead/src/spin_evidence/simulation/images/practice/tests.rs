use super::*;
fn fixture_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iOS/Fixtures")
}
fn verify(name: &str, actual: &Value) -> Result<()> {
    let old: Value = serde_json::from_slice(
        &fs::read(fixture_root().join(name).join("Replay.json")).map_err(err)?,
    )
    .map_err(err)?;
    for key in ["height", "focal", "k1", "readout", "tee"] {
        assert!(
            (number(&old, key)? - number(actual, key)?).abs() < 1e-10,
            "{name} {key}"
        );
    }
    for i in 0..3 {
        assert!((actual["up"][i].as_f64().unwrap() - old["up"][i].as_f64().unwrap()).abs() < 1e-12);
    }
    for point in ["ball", "target"] {
        for key in ["x", "y"] {
            assert!(
                (number(&old[point], key)? - number(&actual[point], key)?).abs() < 1e-9,
                "{name} {point} {key}"
            );
        }
    }
    assert!(actual.get("shot").is_none() && actual.get("launch").is_none());
    assert_eq!(old["foam"], actual["foam"]);
    Ok(())
}
#[test]
fn retained_calibrations() -> Result<()> {
    let lens = camera(POSE, 1, 240)?;
    for (name, seed, _) in EXAMPLES {
        let foam = name != "Marked";
        let s = Delivery::new(seed, foam)?.swing;
        verify(name, &setup(&lens, s.origin, s.radius, foam))?;
    }
    for (name, seed, club, kind) in DEMOS {
        let seq = library::shot(&(seed, club.into(), kind.into(), false), true)?;
        verify(name, &setup(&seq.lens, seq.swing.origin, RADIUS, false))?;
    }
    let read = |name: &str| fs::read(fixture_root().join(name).join("Replay.json")).map_err(err);
    for name in ["OrangeFoam", "YellowFoam"] {
        assert_eq!(read("Foam")?, read(name)?);
        assert!(fixture_root().join(name).join("Preview.jpg").is_file());
        assert!(
            fs::metadata(fixture_root().join(name).join("Replay.mov"))
                .map_err(err)?
                .len()
                > 10000
        );
    }
    Ok(())
}
#[test]
#[ignore = "requires macOS CGL, ffmpeg and ffprobe"]
fn all_seven_movies() -> Result<()> {
    let temp = tempfile::tempdir().map_err(err)?;
    let root = temp.path();
    examples(root)?;
    demos(&root.join("clips"), root)?;
    for name in EXAMPLES.map(|v| v.0).into_iter().chain(DEMOS.map(|v| v.0)) {
        let dir = root.join(name);
        let actual: Value =
            serde_json::from_slice(&fs::read(dir.join("Replay.json")).map_err(err)?)
                .map_err(err)?;
        verify(name, &actual)?;
        let probe = |p: &Path| -> Result<Vec<u8>> {
            let out = Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    "v:0",
                    "-show_entries",
                    "stream=width,height,avg_frame_rate,time_base,nb_frames",
                    "-of",
                    "json",
                ])
                .arg(p.join("Replay.mov"))
                .output()
                .map_err(err)?;
            if !out.status.success() {
                return Err("missing movie".into());
            }
            Ok(out.stdout)
        };
        assert_eq!(probe(&dir)?, probe(&fixture_root().join(name))?, "{name}");
        let (rgb, w, h) = decode(&fs::read(dir.join("Preview.jpg")).map_err(err)?)?;
        assert_eq!([w, h], [960, 540]);
        let (original, _, _) =
            decode(&fs::read(fixture_root().join(name).join("Preview.jpg")).map_err(err)?)?;
        let diff = rgb
            .iter()
            .zip(&original)
            .map(|(a, b)| a.abs_diff(*b) as u64)
            .sum::<u64>() as f64
            / rgb.len() as f64;
        eprintln!("{name} preview mean RGB delta {diff}");
        assert!(diff < 2.);
    }
    Ok(())
}
