use super::*;
#[test]
fn fixed_pixel_centers_and_mark_bounds() -> Result<()> {
    let frame = (0..AREA).map(|i| i as u8).collect::<Vec<_>>();
    for (x, y) in [(15.3, 15.2), (447.1, 175.9), (310., 146.)] {
        let (image, center) = crop(&frame, [x, y])?;
        assert_eq!(center, [x.floor() + 0.5, y.floor() + 0.5]);
        assert_eq!(image[15 * 32 + 15], frame[y as usize * WIDTH + x as usize]);
    }
    for p in [
        [14., 15.],
        [15., 14.],
        [448., 15.],
        [15., 176.],
        [f64::NAN, 16.],
    ] {
        assert!(crop(&frame, p).is_err());
    }
    assert!(valid([1., 0., 0., 0.]));
    for p in [
        [0.; 4],
        [3., 2.1, 0., 0.],
        [2., 0., -3., 0.],
        [2., 0., 0., -2.],
        [2., 0., 0., 3.],
        [2., f64::NAN, 0., 0.],
    ] {
        assert!(!valid(p));
    }
    Ok(())
}

#[test]
fn station_or_pairing_error_precedes_pixel_loading() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    for folder in ["inputs/train", "answers/train"] {
        fs::create_dir_all(root.join(folder))?;
    }
    fs::write(
        root.join("answers/train/test.json"),
        r#"{"family":"a","miss":false}"#,
    )?;
    for (mode, station, family, miss, message) in [
        ("portrait", "faceOn", "a", false, "station"),
        ("horizontal", "trailArm", "a", false, "station"),
        ("portrait", "trailArm", "a", true, "family"),
        ("portrait", "trailArm", "b", false, "family"),
    ] {
        fs::write(
            root.join("inputs/train/test.json"),
            json!({"mode":mode,"station":station}).to_string(),
        )?;
        let error = read(root, "train", "test", Some((family, miss)))
            .err()
            .unwrap();
        assert!(error.to_string().contains(message));
    }
    Ok(())
}
#[test]
fn symmetry_controls_and_real_optimizer_step() -> Result<()> {
    tch::set_num_threads(2);
    let mut frame = vec![0u8; AREA];
    for (i, v) in frame.iter_mut().enumerate() {
        let (x, y) = ((i % WIDTH) as i32, (i / WIDTH) as i32);
        if (x - 321).pow(2) + (y - 146).pow(2) <= 36 {
            *v = 255;
        }
        if (70..75).contains(&y) && (100..105).contains(&x) {
            *v = 175;
        }
    }
    let mut rng = Rng::new(4232);
    let mut data = Data::default();
    for _ in 0..10 {
        append(&mut data, &frame, [321., 146., 12.], &mut rng)?;
    }
    for (i, (patch, &[pos, dx, dy, d])) in data
        .pairs
        .as_chunks::<1024>()
        .0
        .iter()
        .zip(&data.labels)
        .enumerate()
    {
        assert_eq!(pos, if i % 4 < 2 { 1. } else { 0. });
        if pos == 1. {
            let mask = patch
                .iter()
                .enumerate()
                .filter(|(_, v)| **v == 255)
                .map(|(j, _)| j)
                .collect::<Vec<_>>();
            let mean = |f: fn(usize) -> usize| {
                mask.iter().copied().map(f).sum::<usize>() as f32 / mask.len() as f32
            };
            assert_eq!(mean(|j| j % 32) - 15.5, 4. * dx);
            assert_eq!(mean(|j| j / 32) - 15.5, 4. * dy);
            assert_eq!(11. + 6. * d, 12.);
        } else {
            assert!(!patch.contains(&255));
            if i % 4 == 3 {
                assert!(patch.contains(&175));
            }
        }
    }
    let net = Model::new(Architecture::Setup, Device::Cpu);
    let weight = || net.store.variables()["layers.12.weight"].copy();
    let before = weight();
    let x = Tensor::from_slice(&data.pairs).view([-1, 32, 32, 1]);
    let y = Tensor::from_slice(data.labels.as_flattened()).view([-1, 4]);
    optimize(&net, &x, &y, 1, 0.002)?;
    assert!(!before.equal(&weight()));
    Ok(())
}

#[test]
#[ignore = "requires the private trail-arm v2 setup checkpoint and paired development windows"]
fn reproduce_frozen_setup_development() -> Result<()> {
    use std::path::PathBuf;
    tch::set_num_threads(2);
    let tmp = PathBuf::from(std::env::var_os("LEAD_PORTRAIT").ok_or("set LEAD_PORTRAIT")?);
    let root = tmp.join("../../models/dimple-portrait-v2/portrait");
    let model = root.join("models/setup");
    let expected: Value = serde_json::from_slice(&fs::read(model.join("training.json"))?)?;
    assert_eq!(digest(&model.join("setup.pt"))?, expected["sha256"]);
    let net = Model::load(Architecture::Setup, &model.join("setup.pt"), Device::Cpu)?;
    let report = development(&root, &net)?;
    for (k, v) in expected["development"].as_object().unwrap() {
        let delta = (report[k].as_f64().unwrap() - v.as_f64().unwrap()).abs();
        assert!(delta < 1e-5, "{k} delta {delta}");
    }
    Ok(())
}
