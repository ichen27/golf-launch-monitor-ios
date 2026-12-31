use super::*;
use field::Request;
#[test]
fn control_stays_at_address_and_has_no_reference_launch() -> Result<()> {
    let split = "field-test";
    let trials = curriculum::block(split, 0)?;
    let (offset, trial) = trials
        .iter()
        .enumerate()
        .find(|(_, t)| t.assignment.kind == "whiff")
        .unwrap();
    let seed = 6_600_000 + offset as u32;
    let mut row = trial.scenario(split, seed);
    let swing = Swing::matrix(&row)?;
    for i in 0..108 {
        assert_eq!(swing.ball(i as f64 / 960.), swing.origin);
    }
    assert!(trial.verify(&row, split, seed).is_err());
    row["shot"] = Value::Null;
    trial.verify(&row, split, seed)?;
    for d in [1.75, 2.5, 4.] {
        for inside in [false, true] {
            assert_eq!(cutoff(Some(d), inside), d);
        }
    }
    Ok(())
}
#[test]
fn lens_and_sensor_round_trip() -> Result<()> {
    let q = Request::new(6_100_000, false).prepare()?;
    let lens = Lens::parse(&q.lens.metadata())?;
    assert_eq!(lens.project(q.swing.origin), q.lens.project(q.swing.origin));
    assert_eq!(q.size, [224, 144]);
    assert_eq!(cutoff(None, true), 2.5);
    assert_eq!(cutoff(Some(0.), true), 5.1);
    assert_eq!(cutoff(Some(0.), false), f64::INFINITY);
    assert_eq!(cutoff(Some(1.75), false), 1.75);
    let d = tempfile::tempdir().map_err(err)?;
    let path = d.path().join("scene.npz");
    let clip = Clip {
        frames: vec![vec![1, 2, 3], vec![4]],
        truth: vec![[0.; 5], [1.; 5]],
        info: q.info,
    };
    clip.write(&path)?;
    assert!(clip.write(&path).is_err());
    let loaded = Clip::read(&path)?;
    assert_eq!(loaded.frames, clip.frames);
    assert_eq!(loaded.truth, clip.truth);
    Request::new(6_100_000, false).verify_existing(&path)?;
    assert!(Request::new(6_100_000, true)
        .verify_existing(&path)
        .is_err());
    Ok(())
}
#[test]
fn benchmark_and_camera_contracts() -> Result<()> {
    use crate::spin_evidence::contrast::benchmark::plan;
    let mut req = Request::new(6_400_097, true);
    req.exposure = Some(0.01);
    assert!(req.prepare().is_err());
    req.exposure = None;
    req.post_frames = 27;
    assert!(req.prepare().is_err());
    let trials = plan("dev", "fixture")?;
    for t in trials.iter().step_by(16) {
        let mut req = Request::new(t.seed as u32, true);
        req.trial = Some(t);
        let s = req.prepare()?;
        assert_eq!((s.stop - s.start, s.frame.venue), (33, 0));
        assert_eq!(s.info["angle"], t.angle);
        req.plate = Some(Path::new("must-not-be-used.jpg"));
        assert!(req.prepare().is_err());
    }
    Ok(())
}
fn archive() -> Result<std::path::PathBuf> {
    std::env::var_os("LEAD_COVERAGE")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "missing field study".into())
}
const SAVED: [u32; 5] = [6100000, 6200001, 6260000, 6400001, 6500002];
#[test]
#[ignore = "five original archived calibration and field clips"]
fn archived_camera_draws() -> Result<()> {
    for seed in SAVED {
        let clip = Clip::read(&archive()?.join(format!("{seed}.npz")))?;
        let info = &clip.info;
        let req = Request::new(seed, info["crop"][2] == 960);
        let s = req.prepare_revision(curriculum::Revision::BagV2)?;
        assert!(curriculum::verify_row(info, curriculum::video_split(seed)?, seed).is_err());
        for key in [
            "club",
            "foam",
            "net",
            "venue",
            "ground",
            "kind",
            "curriculum",
        ] {
            assert_eq!(info[key], s.info[key], "{seed} {key}");
        }
        for k in [
            "mat", "marking", "color", "light", "cm", "angle", "inside", "crop", "start", "format",
            "offset", "exposure",
        ] {
            assert_eq!(info[k], s.info[k], "{seed} {k}");
        }
        let lens = Lens::parse(&info["camera"])?;
        assert!(lens.camera.eye.distance(s.lens.camera.eye) < 1e-12);
        assert!(lens.aim.distance(s.lens.aim) < 1e-12);
        assert_eq!(lens.camera.focal, s.lens.camera.focal);
        assert!((lens.camera.readout - s.lens.camera.readout).abs() < 1e-15);
        let [l, top] = s.frame.crop.unwrap();
        for (i, truth) in clip.truth.iter().enumerate() {
            let [x, y, d, t] = s
                .lens
                .observation(&s.swing, (s.start as f64 + i as f64 + s.offset) / 240.);
            for (a, b) in [
                (x - l as f64, truth[0]),
                (y - top as f64, truth[1]),
                (d * s.swing.radius / RADIUS, truth[2]),
                (t, truth[4]),
            ] {
                assert!((a - b).abs() < 1e-6, "{seed} {i} {a} vs {b}");
            }
        }
    }
    Ok(())
}
#[test]
#[ignore = "archived calibration and field pixels and macOS OpenGL"]
fn archived_field_video() -> Result<()> {
    for seed in SAVED {
        let clip = Clip::read(&archive()?.join(format!("{seed}.npz")))?;
        let mut req = Request::new(seed, clip.info["crop"][2] == 960);
        req.post_frames = 26;
        let mut s = req.prepare_revision(curriculum::Revision::BagV2)?;
        s.stop = s.start + clip.frames.len() as i32;
        let [w, h] = s.size;
        let result = s.render(&Renderer::new(w, h, true)?)?;
        assert_eq!(result.frames.len(), clip.frames.len());
        let mut delta = 0u64;
        let mut vis = 0_f64;
        for (i, packet) in result.frames.iter().enumerate() {
            let (a, _, _) = decode(packet)?;
            let (b, _, _) = decode(&clip.frames[i])?;
            assert_eq!(a.len(), b.len());
            delta += a
                .iter()
                .zip(&b)
                .map(|(x, y)| x.abs_diff(*y) as u64)
                .sum::<u64>();
            vis = vis.max((clip.truth[i][3] - result.truth[i][3]).abs());
        }
        let mae = delta as f64 / (clip.frames.len() * w * h * 3) as f64;
        eprintln!(
            "field {seed} {} frames mean RGB delta {mae} max visibility error {vis}",
            clip.frames.len()
        );
        assert!(mae < 2. && vis < 0.01);
    }
    Ok(())
}

#[test]
#[ignore = "macOS CGL rendering and image codecs"]
fn private_plate_preserves_labels_and_full_frame_lens() -> Result<()> {
    let dir = tempfile::tempdir().map_err(err)?;
    let plate = dir.path().join("empty.jpg");
    fs::write(
        &plate,
        pixels::encode(&[180, 60, 30].repeat(960 * 540), 960, 540, 95)?,
    )
    .map_err(err)?;
    let mut req = Request::new(6_100_003, false);
    req.plate = Some(&plate);
    let renderer = Renderer::new(224, 144, true)?;
    let a = req.render(&renderer)?;
    let file = dir.path().join("private.npz");
    a.write(&file)?;
    let a = Clip::read(&file)?;
    req.plate = None;
    let b = req.render(&renderer)?;
    assert_eq!(a.info["private_plate"], true);
    // The camera is outdoors for this seed even with a private plate.
    assert_eq!(a.info["inside"], false);
    let inside = a.info["inside"].as_bool().unwrap();
    assert_eq!(a.info["exposure"], field::profile(6_100_003, inside));
    assert_eq!(Lens::parse(&a.info["camera"])?.camera.width, 960);
    let (_, w, h) = decode(&a.frames[0])?;
    assert_eq!((w, h), (224, 144));
    assert_ne!(a.frames[0], b.frames[0]);
    assert_eq!(a.truth.len(), b.truth.len());
    for (u, v) in a.truth.iter().zip(&b.truth) {
        assert_eq!(u[..3], v[..3]);
    }
    Ok(())
}
