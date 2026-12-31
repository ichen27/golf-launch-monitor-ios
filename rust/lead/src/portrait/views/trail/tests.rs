use super::{fit::*, *};
use std::{collections::BTreeSet, path::PathBuf};
#[test]
fn disjoint_seeds_whiffs_and_perturbed_taps() -> Result<()> {
    let mut seeds = BTreeSet::new();
    for split in ["train", "dev", "test"] {
        for i in [0, 1, 24, 25, 9999] {
            let t = prepare(i, split)?;
            let r = &t.truth;
            assert!(seeds.insert(r["seed"].as_u64().unwrap()));
            assert_eq!(r["club"], if i % 2 == 0 { "Driver" } else { "7i" });
            assert_eq!(r["miss"], i % 26 >= 24);
            assert_eq!(r["shot"] == json!([0., 0., 0., 0., 0.]), i % 26 >= 24);
            assert!((t.impact * 240. - 34.5).abs() <= 0.5);
            assert_eq!(num(&r["exposure"])?, EXPOSURE);
            assert!((t.calibration[1] - 52.38).abs() <= 3.);
            assert!((num(&r["yaw"])? - 19.12).abs() <= 4.);
            assert!((t.camera.eye - V::new(-0.1, 0.75, 1.2)).abs().max_element() <= 0.02);
            let [x, y, _] = t.camera.project(t.swing.origin);
            assert!(
                (x - t.calibration[2])
                    .abs()
                    .max((y - t.calibration[3]).abs())
                    <= 3.
            );
            assert_eq!(*r, prepare(i, split)?.truth);
        }
    }
    assert!(prepare(10000, "train").is_err() && prepare(0, "other").is_err());
    assert!(collect(Path::new("none"), Path::new("none"), "dev", 384, 1, None).is_err());
    assert!(collect(
        Path::new("none"),
        Path::new("none"),
        "train",
        0,
        1,
        Some(Path::new("none"))
    )
    .is_err());
    Ok(())
}
#[test]
fn distinct_partitions_and_launch_only_features() -> Result<()> {
    let row = json!({"ref":{"seed":10,"split":"train"}});
    assert!(check(&[row.clone(), row.clone()], "train").is_err());
    assert!(check(std::slice::from_ref(&row), "dev").is_err());
    assert!(fit_archived(&[row], &[json!({"ref":{"seed":10,"split":"dev"}})]).is_err());
    assert!(inputs(&[1., 2., f64::NAN]).is_err() && inputs(&[0., 12., -2.]).is_err());
    let mut rng = Rng::new(914);
    let data: Vec<_> = (0..40)
        .map(|_| (from_fn(|_| rng.normal()), from_fn(|_| rng.normal())))
        .collect();
    let m = fit(&data, &LAUNCH, 1., false)?;
    let mut both = [1.; 28];
    both[..3].copy_from_slice(&[41., 15., 3.]);
    assert_eq!(
        m.predict(&inputs(&both)?)?,
        m.predict(&inputs(&both[..3])?)?
    );
    Ok(())
}
#[test]
fn recover_signed_spin_per_meter_per_second() -> Result<()> {
    let data = (45..68)
        .map(|v| {
            let mut y = [0.; 8];
            y[6] = 50. * v as f64;
            y[7] = -24.;
            (inputs(&[v as f64, 13., 0.]).unwrap(), y)
        })
        .collect::<Vec<_>>();
    let model = fit(&data, &LAUNCH, 1., true)?;
    for (x, y) in data {
        for (a, b) in model.predict(&x)?.iter().zip(y) {
            assert!((a - b).abs() < 1e-8);
        }
    }
    Ok(())
}
fn example() -> (Model, Value) {
    let constant = |bias| Regression {
        columns: vec![0],
        center: vec![0.],
        scale: vec![1.],
        weights: from_fn(|_| vec![0.]),
        bias,
        vector: false,
    };
    let family = Family {
        simple: constant([93., 2., 1., 7., 1., 13., 3300., -1.]),
        motion: constant([95., 0., 2., 10., 5., 14., 3010., 4.]),
        enabled: [true; 8],
        speed_scale: 1.02,
    };
    let model = Model {
        version: 2,
        driver: family.clone(),
        iron: family,
    };
    let mut x = [0.; 28];
    x[0] = 126. * 0.44704 / 1.02;
    x[1] = 13.;
    let row = json!({"ref":{"seed":10,"split":"test","club":"Driver","miss":false,"speed":95,"path":0,"face":2,"side":12,"height":6,"loft":14,"shot":[126,13,0,3000,4]},
        "pred":{"launch":&x[..3],"trail":x,"speed_mps":126.*0.44704,"elevation_deg":13,"azimuth_deg":0,"club_mps":95.*0.44704,"path_deg":0,"face_deg":2,
        "lateral_mm":10,"height_mm":5,"loft_deg":14,"spin_rpm":3010,"axis_deg":4}});
    (model, row)
}
#[test]
fn count_missing_and_boundary_reads_without_contact_fallback() -> Result<()> {
    let (mut model, mut row) = example();
    let mut missing = row.clone();
    missing["ref"]["seed"] = 11.into();
    missing["pred"] = json!({});
    let mut whiff = missing.clone();
    whiff["ref"]["seed"] = 12.into();
    whiff["ref"]["miss"] = true.into();
    let report = score::summary(&[row.clone(), missing, whiff], &model)?;
    let s = &report["all"];
    assert_eq!(s["attempts"], 2);
    assert_eq!(s["whiffs"], 1);
    assert_eq!(s["false_launches"], 0);
    for key in [
        "launch_pass",
        "paired_contact",
        "contact_pass",
        "launch_only_contact_pass",
        "paired_spin",
        "spin_pass",
        "launch_only_spin_pass",
    ] {
        assert_eq!(s[key], 1, "{key}");
    }
    assert_eq!(
        s["error"]["lateral_mm"],
        json!({"reads":1,"mae":2.0,"control_mae":12.0,"launch_only_mae":5.0})
    );
    assert_eq!(
        s["error"]["height_mm"],
        json!({"reads":1,"mae":1.0,"control_mae":6.0,"launch_only_mae":5.0})
    );
    for key in [
        "lateral_mm",
        "spin_rpm",
        "speed_mps",
        "azimuth_deg",
        "trail",
    ] {
        let mut changed = row.clone();
        changed["pred"][key] = json!(77);
        assert!(score::summary(&[changed], &model).is_err());
    }
    model.driver.enabled[4] = false;
    row["pred"]["height_mm"] = 1.into();
    assert!(score::summary(std::slice::from_ref(&row), &model)
        .unwrap_err()
        .contains("fall back"));
    for k in ["height_mm", "spin_rpm", "axis_deg"] {
        row["pred"].as_object_mut().unwrap().remove(k);
    }
    let report = score::summary(&[row], &model)?;
    let s = &report["Driver"];
    assert_eq!(s["paired_spin"], 0);
    assert_eq!(s["paired_contact"], 0);
    assert!(s["error"]["height_mm"]["launch_only_mae"].is_null());
    Ok(())
}
fn compare(x: &Value, y: &Value, at: &str) {
    match y {
        Value::Object(obj) => {
            for (k, v) in obj {
                compare(&x[k], v, &format!("{at}.{k}"));
            }
        }
        Value::Array(a) => {
            assert_eq!(x.as_array().unwrap().len(), a.len());
            for (i, v) in a.iter().enumerate() {
                compare(&x[i], v, &format!("{at}.{i}"));
            }
        }
        Value::Number(n) => assert!(
            (x.as_f64().unwrap() - n.as_f64().unwrap()).abs() < 1e-7,
            "{at} {x} != {y}"
        ),
        _ => assert_eq!(x, y, "{at}"),
    }
}
#[test]
#[ignore = "requires the close Trail v2 panels"]
fn preserved_calibration_and_every_independent_score() -> Result<()> {
    let root = PathBuf::from(std::env::var("LEAD_TRAIL").map_err(err)?);
    let (train, dev, test) = (
        load(&root.join("train-v2"))?,
        load(&root.join("dev-v2"))?,
        load(&root.join("independent"))?,
    );
    assert_eq!((train.len(), dev.len(), test.len()), (988, 312, 312));
    let read = |name: &str| -> Result<Value> {
        serde_json::from_slice(&fs::read(root.join(name)).map_err(err)?).map_err(err)
    };
    let model = fit_archived(&train, &dev)?;
    compare(&json!(model), &read("v2.json")?, "model");
    let scores = score::summary(&test, &model)?;
    compare(&scores, &read("second-score.json")?, "scores");
    for row in train.iter().chain(&dev).chain(&test) {
        let r = &row["ref"];
        let t = prepare(
            r["index"].as_u64().unwrap() as u32,
            r["split"].as_str().unwrap(),
        )?;
        compare(&t.truth, r, "geometry");
    }
    Ok(())
}
#[test]
#[cfg(target_os = "macos")]
#[ignore = "requires native CGL"]
fn sixty_frames_and_camera_control_plates() -> Result<()> {
    let renderer = Renderer::new(W, H, true)?;
    for i in [0, 25] {
        let mut t = prepare(i, "train")?;
        let [x, y, _] = t.camera.project(t.swing.origin);
        let mut frames = vec![];
        t.stream(&renderer, &mut frames)?;
        assert_eq!(frames.len(), 60 * W * H);
        let level =
            |tick: usize| frames[tick * W * H + y.round() as usize * W + x.round() as usize];
        for j in 0..28 {
            assert!(level(j).abs_diff(level(0)) < 36);
        }
        for j in 42..60 {
            assert_eq!(level(j).abs_diff(level(0)) < 36, i == 25);
        }
    }
    Ok(())
}
