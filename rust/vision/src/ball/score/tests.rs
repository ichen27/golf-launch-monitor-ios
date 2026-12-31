use super::*;

#[test]
fn regulation_launch_and_practice_controls_have_separate_denominators() {
    let live =
        json!({"miss":false,"tracked":true,"visible":6,"foam":false,"read":true,"passed":true});
    let practice =
        json!({"miss":false,"tracked":true,"visible":9,"foam":true,"read":false,"passed":false});
    let control = json!({"miss":true,"linked":true});
    assert_eq!(
        shots(&[&live, &practice, &control]),
        json!({"strikes":2,"tracked":2,"visible_five":2,"regulation":1,"read":1,"passed":1,"outside":0,"controls":1,"false_links":1})
    );
    assert!(quantile(&[], 0.5).is_none());
    assert_eq!(quantile(&[[1.; 4], [3.; 4]], 0.5), Some([2.; 4]));
}
#[test]
#[ignore = "full archived color and matrix reports"]
fn published_group_counts() -> Result<()> {
    let root = PathBuf::from(std::env::var("LEAD_ROUNDS")?);
    for (file, shots) in [("colors/score.json", false), ("matrix/final.json", true)] {
        let data: Value = serde_json::from_slice(&fs::read(root.join(file))?)?;
        if shots {
            assert_eq!(
                report(
                    &data["trials"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .collect::<Vec<_>>()
                ),
                data
            );
        } else {
            assert_eq!(
                colors(&data["clips"].as_array().unwrap().iter().collect::<Vec<_>>()),
                data["summary"]
            );
        }
    }
    Ok(())
}
#[test]
#[ignore = "pre-curriculum held-out RGB archives and original frozen detectors"]
fn archived_decisions() -> Result<()> {
    let root = PathBuf::from(std::env::var("LEAD_ROUNDS")?);
    tch::set_num_threads(1);
    for (file, weights, shots) in [
        ("colors/score.json", "colors/foam.pt", false),
        ("matrix/final.json", "matrix/shots.pt", true),
    ] {
        let data: Value = serde_json::from_slice(&fs::read(root.join(file))?)?;
        let net = BallNet::load(&root.join(weights), Device::Cpu)?;
        let mut n = 0;
        let rows = data[if shots { "trials" } else { "clips" }]
            .as_array()
            .unwrap();
        for r in rows.iter().step_by(17) {
            if r["group"] == "original" {
                continue;
            }
            let folder = if shots {
                root.join("matrix/data/test")
            } else {
                root.join("colors/data").join(r["group"].as_str().unwrap())
            };
            let path = folder.join(format!("{}.npz", r["seed"]));
            let result = predict(
                &net,
                &path,
                if shots {
                    Protocol::Shots
                } else {
                    Protocol::Color(true)
                },
            )?;
            assert_eq!(&result, r, "{}", path.display());
            n += 1;
        }
        assert!(n > 25);
        eprintln!("{file}: {n} replayed trial rows");
    }
    Ok(())
}

#[test]
fn ballnet_release_uses_realized_shot_assignments() -> Result<()> {
    let archive = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/shots/trials.json");
    let data: Value = serde_json::from_reader(fs::File::open(archive)?)?;
    let rows = data["tests"].as_array().unwrap();
    let jobs = matrix::plan("test")?;
    assert_eq!(rows.len(), jobs.len());
    let mut switched = 0;
    for (row, job) in rows.iter().zip(&jobs) {
        verify_release_trial(row, job)?;
        if job.3 && row["foam"] == false {
            let mut wrong = row.clone();
            wrong["foam"] = json!(true);
            assert!(verify_release_trial(&wrong, job).is_err());
            switched += 1;
        }
    }
    assert!(switched > 0);
    Ok(())
}

#[test]
fn ballnet_release_rejects_incomplete_and_mixed_panels_before_loading() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let weights = dir.path().join("no-model.pt");
    let study = Study {
        weights: &weights,
        workers: 1,
    };
    for seed in [4_200_000, 4_500_000] {
        fs::write(dir.path().join(format!("{seed}.npz")), b"incomplete")?;
        assert!(study
            .ballnet_v010(dir.path())
            .unwrap_err()
            .to_string()
            .contains("979-clip"));
    }
    Ok(())
}

#[test]
#[ignore = "requires the two BallNet holdout parts, shots.pt and archived final report"]
fn ballnet_release_replays_all_979_clips() -> Result<()> {
    let root = PathBuf::from(std::env::var("LEAD_ROUNDS")?).join("matrix");
    let model = root.join("shots.pt");
    let study = Study {
        weights: &model,
        workers: 2,
    };
    let expected: Value = serde_json::from_slice(&fs::read(root.join("final.json"))?)?;
    let measured = study.ballnet_v010(&root.join("data/test"))?;
    let rows = measured["trials"].as_array().unwrap();
    assert_eq!(rows.len(), 979);
    eprintln!("original release controls {}", measured["total"]);
    for (i, r) in rows.iter().enumerate() {
        assert_eq!(r, &expected["trials"][i], "trial {}", r["seed"]);
    }
    for field in ["total", "clubs", "shots"] {
        assert_eq!(measured[field], expected[field], "{field}");
    }
    Ok(())
}

#[test]
#[ignore = "LEAD_ORIGINAL synthetic benchmark, frozen detector, CGL and libturbojpeg"]
fn original_rear_height() -> Result<()> {
    tch::set_num_threads(1);
    let root = PathBuf::from(std::env::var("LEAD_ORIGINAL")?);
    let frozen = BallNet::load(&root.join("ball.pt"), Device::Cpu)?;
    let correction = Rear::load(&root.join("adjust.npz"))?;
    let full: Value = serde_json::from_slice(&fs::read(root.join("verified.json"))?)?;
    let expected: Vec<Value> = serde_json::from_slice(&fs::read(root.join("height_check.json"))?)?;
    assert_eq!(expected.len(), 120);
    // Indoor and outdoor launches, both practice swings, and a failed low read.
    let indices = [0, 1, 18, 19, 21];
    let comparison = json!({"clips":indices.map(|i| full["clips"][i].clone())});
    let rows = frozen.rear_height(&root.join("data/benchmark"), &correction, &comparison)?;
    assert_eq!(rows.len(), indices.len());
    for (k, (row, i)) in rows.iter().zip(indices).enumerate() {
        let wanted = &expected[i];
        assert_eq!(row["id"], k);
        assert_eq!(wanted["id"], i);
        for field in [
            "indoor",
            "club",
            "miss",
            "height",
            "ref_error",
            "ref_read",
            "low_read",
            "rest",
            "n",
        ] {
            assert_eq!(row[field], wanted[field], "{field}, clip {i}");
        }
        let low =
            |item: &Value| serde_json::from_value::<Option<[f64; 4]>>(item["low_error"].clone());
        match (low(row)?, low(wanted)?) {
            (Some(a), Some(b)) => {
                let drift = a
                    .iter()
                    .zip(b)
                    .map(|(x, y)| (x - y).abs())
                    .fold(0., f64::max);
                eprintln!("10 cm comparison {i}, max absolute drift {drift}");
                assert!(drift < 1e-4);
            }
            (None, None) => (),
            _ => panic!("changed low camera read for clip {i}"),
        }
    }
    Ok(())
}

#[test]
#[ignore = "macOS CGL"]
fn projected_ball_area_centroid_and_club_occlusion() -> Result<()> {
    use glam::DVec3 as V;
    use lead::{
        launch::Air,
        spin_evidence::dual::scene::{Frame, Renderer, Swing},
    };
    let lens = Lens::new(V::new(-2.5, 0., 0.85), V::new(0., 0., 0.38), 900., 0., 0.)?;
    let swing = Swing::inferred([135., 11., 3., 2600., 5.], Air::default(), false, false)?;
    let renderer = Renderer::new(960, 540, false)?;
    let frame = Frame {
        seed: 21,
        ..Frame::default()
    };
    let at_rest = renderer.frame(&lens.camera, &swing, -0.025, frame)?;
    assert_eq!(at_rest.len(), 960 * 540);
    let [x, y, d] = lens.project(swing.ball(-0.025));
    let (mut n, mut sx, mut sy) = (0., 0., 0.);
    for (i, c) in at_rest.iter().enumerate() {
        if c[3] > 127 {
            n += 1.;
            sx += (i % 960) as f64;
            sy += (i / 960) as f64;
        }
    }
    assert!((sx / n - x).abs() <= 0.35 && (sy / n - y).abs() <= 0.35);
    assert!((n / (std::f64::consts::PI * (d / 2.).powi(2)) - 1.).abs() <= 0.05);
    let alpha = |rgba: &[[u8; 4]]| rgba.iter().map(|p| p[3] as f64).sum::<f64>();
    let impact = renderer.frame(&lens.camera, &swing, 0., frame)?;
    assert!(alpha(&impact) < alpha(&at_rest) * 0.92);
    Ok(())
}

#[test]
#[ignore = "LEAD_ORIGINAL synthetic benchmark, CGL and libturbojpeg"]
fn original_rear_camera_pixels_and_visibility() -> Result<()> {
    use lead::spin_evidence::{dual::scene::Renderer, simulation::images::library};
    let root = PathBuf::from(std::env::var("LEAD_ORIGINAL")?);
    let original = Clip::read(&root.join("data/benchmark/0000.npz"))?;
    let renderer = Renderer::new(960, 540, false)?;
    let height = original.info["camera"]["eye"][2].as_f64().unwrap();
    let rebuilt = library::rear_height(&renderer, &original.info, height)?;
    assert_eq!(rebuilt.info, original.info);
    assert_eq!(rebuilt.frames.len(), 22);
    assert_eq!(rebuilt.frames.len(), original.frames.len());
    for (i, (a, b)) in rebuilt.frames.iter().zip(&original.frames).enumerate() {
        assert!(a == b, "different rear JPEG at frame {i}");
    }
    assert_eq!(rebuilt.truth.len(), original.truth.len());
    let drift = rebuilt
        .truth
        .iter()
        .flatten()
        .zip(original.truth.iter().flatten())
        .map(|(a, b)| (a - b).abs())
        .fold(0., f64::max);
    eprintln!(
        "{} JPEGs reproduced, maximum label error {drift}",
        rebuilt.frames.len()
    );
    assert!(drift < 1e-8);
    Ok(())
}
