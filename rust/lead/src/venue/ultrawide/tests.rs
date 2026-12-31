use super::*;
use dimple_camera_ci::models;
fn clip() -> Result<Value> {
    let mut c = json!({"id":"s00_0","seed":9,"ticks":ticks().as_slice(),"exposure_s":0.001,"readout_s":0.003,"stationary":false,"first_contact_tick":6.3,"impact_tick":0.2,"tee_m":0.014,
        "camera":{"width":960,"height":540,"focal":360,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"eye":[0.3,0.1,-1.4]},"club_px":vec![[200.,270.];N],"view":"lead","venue":"Bay","file":"run.npz","sha256":"a".repeat(64)});
    let address = rest(&c)?;
    let mut points = vec![address; N];
    for (i, p) in points.iter_mut().enumerate().skip(13) {
        p[0] += 15. * (i - 12) as f64;
    }
    c["ball_px"] = json!(points);
    Ok(c)
}
#[test]
fn home_is_never_used_for_model_selection_and_assets_are_unique() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    for (venue, letter) in [("Home", "a"), ("Bay", "b")] {
        let mut c = clip()?;
        c["venue"] = json!(venue);
        c["sha256"] = json!(letter.repeat(64));
        let batch = json!({"schema":SOURCE,"scene":models::provenance(&[])["scene"],"probe":false,"renderer":"PathTracing","face_sha256":check::LEAD_FACE_HASH,"expansion_sha256":models::BAG[0],"clock_hz":240,"clips":[c]});
        fs::create_dir(root.join(venue))?;
        write(&root.join(venue).join("manifest.json"), &batch)?;
    }
    for (home, venue) in [(true, "Home"), (false, "Bay")] {
        let data = inventory(root, home)?;
        assert_eq!(data.entries.len(), 1);
        assert_eq!(data.entries[0].clip["venue"], venue);
    }
    let mut batch = read(&root.join("Bay/manifest.json"))?;
    batch["clips"][0]["id"] = json!("s01_2");
    batch["clips"][0]["seed"] = json!(17);
    write(&root.join("manifest.json"), &batch)?;
    assert!(inventory(root, false).is_err());
    Ok(())
}
#[test]
fn address_masks_labels_and_scale_jitter_preserve_feature_separation() -> Result<()> {
    let mut c = clip()?;
    let [x, y, d] = rest(&c)?;
    assert!((x - (479.5 - 108. / 1.435335)).abs() < 1e-8);
    assert!((y - (269.5 + 36. / 1.435335)).abs() < 1e-8);
    let labels = targets(&c)?;
    assert_eq!(
        labels.moving,
        std::array::from_fn(|i| (13..=18).contains(&i))
    );
    assert_eq!(labels.approach.iter().position(|&b| b), Some(1));
    let mut rows = vec![json!([]); N];
    let features = |i: usize, u: f64, v: f64, size: f64| {
        let mut sample = vec![i as f64, u, v, size];
        sample.extend((0..103).map(|i| i as f64));
        json!([sample])
    };
    rows[13] = features(13, x + 16., y, d);
    rows[10] = features(10, 200., 271., 2. * d);
    let data = samples::label(&json!(rows), &c)?;
    assert_eq!(&data.coverage[..3], &[1, 6, 1]);
    assert_eq!(data.x, [std::array::from_fn(|i| i as f32); 2]);
    assert_eq!(data.y[0][0], 2.);
    assert!((data.y[0][5] as f64 + 1. / d).abs() < 1e-7);
    assert_eq!(&data.y[1][..4], &[1., -1., 0., 1.]);
    c["stationary"] = json!(true);
    assert!(!targets(&c)?.moving.iter().any(|&b| b));
    c["tee_m"] = json!(0.074);
    assert!(targets(&c).is_err());
    c["id"] = json!("s00_3");
    assert!(samples::label(&json!([]), &c).is_err());
    c["split"] = json!("train");
    assert!(split(&c).is_err());
    let mut data = samples::Data {
        x: vec![[1.; 103]; 128],
        y: vec![[1.; 6]; 128],
        coverage: [0; 4],
    };
    samples::augment_scale(&mut data, 9377);
    let mut lo = f32::INFINITY;
    let mut hi = 0.0f32;
    for (x, y) in data.x.iter().zip(&data.y) {
        lo = lo.min(x[0]);
        hi = hi.max(x[0]);
        assert_eq!(x[18], x[0] * x[0]);
        assert_eq!(x[0], y[1]);
        assert_eq!(x[22..], [1.; 81]);
        assert_eq!(y[3..], [1.; 3]);
    }
    assert!(hi - lo > 1.);
    Ok(())
}
#[test]
fn caches_require_exact_identity_and_schema_before_warm_use() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let key = "c".repeat(64);
    let p = tmp.path().join(format!("{key}.npz"));
    for identity in [Some(key.clone()), None, Some("f".repeat(64))] {
        let mut file = Writer::create(&p)?;
        file.rows("x", &[[0.; 103]])?;
        file.rows("y", &[[0.; 6]])?;
        file.floats("coverage", &[0.; 4])?;
        if let Some(k) = &identity {
            file.string("key", k)?;
        }
        file.finish()?;
        assert_eq!(
            samples::checked_cache(&p).is_ok(),
            identity.as_ref() == Some(&key)
        );
        fs::remove_file(&p)?;
    }
    Ok(())
}

#[test]
fn monitor_reference_is_raw_training_day_only() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("shots.json");
    let strokes=(0..24).map(|i|json!({"time":format!("2026-12-16T00:11:{i:02}Z"),"measurement":{"ballSpeed":44.704,"launchAngle":10,"launchDirection":1},"normalizedMeasurement":{"ballSpeed":0,"launchAngle":88,"launchDirection":90}})).collect::<Vec<_>>();
    let mut record = json!({"strokes":strokes,"strokeCount":24});
    write(&path, &record)?;
    let (shots, rows) = samples::raw_monitor(&path)?;
    assert_eq!(rows.len(), 24);
    assert!((shots[0][0] - 100.).abs() < 1e-8);
    let mut entries = Vec::new();
    for (token, id, speed) in [
        ("close", "s00_0", 100.),
        ("far", "s01_0", 24.),
        ("held", "s02_3", 100.),
    ] {
        let mut c = clip()?;
        c["id"] = json!(id);
        c["launch"] = json!({"speed_mph":speed,"elevation_deg":10,"direction_deg":1});
        entries.push(Entry {
            token: token.into(),
            path: PathBuf::new(),
            clip: c,
        });
    }
    let w = samples::relevance(&entries, &shots)?;
    assert!(w["close"] > w["far"] && !w.contains_key("held"));
    record["strokes"][1]["time"] = json!("2026-12-16T12:11:01Z");
    fs::write(&path, serde_json::to_vec(&record)?)?;
    assert!(samples::raw_monitor(&path).is_err());
    Ok(())
}
#[test]
#[ignore = "requires LEAD_PACKAGE and LEAD_ULTRAWIDE_BRIDGE (lead-temporal.sh)"]
fn checked_ultra_wide_batches_home_exclusion_and_one_full_decoded_burst() -> Result<()> {
    let package = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap());
    let root = package.join("../../../coupled-only-1222");
    let receipt = read(&root.join("Lead/fit.json"))?;
    let data = inventory(&root.join("LeadBatches"), false)?;
    assert_eq!(data.receipt, receipt["audit"]);
    let report = audit::check_entries(&data, false, false)?;
    assert_eq!(report["all"]["clips"], 308);
    let home = inventory(&root.join("LeadBatches"), true)?;
    assert!(!home.entries.is_empty());
    audit::check_entries(&home, false, true)?;
    let entry = data
        .entries
        .iter()
        .find(|v| split(&v.clip).ok() == Some("train"))
        .unwrap();
    let frames = entry.read()?;
    let mut bridge = Bridge::open(
        Path::new(&std::env::var_os("LEAD_ULTRAWIDE_BRIDGE").unwrap()),
        None,
    )?;
    let rows = bridge.measure(
        &frames,
        &ticks().map(|k| k as f64 / 240.),
        Some(rest(&entry.clip)?),
        number(&entry.clip["readout_s"])?,
    )?;
    let data = samples::label(&rows, &entry.clip)?;
    bridge.finish()?;
    assert!(!data.x.is_empty());
    let mut count = 0;
    let mut components = 0;
    for item in fs::read_dir(root.join("LeadFeatures"))? {
        let path = item?.path();
        if path.extension().is_some_and(|ext| ext == "npz") {
            components += samples::checked_cache(&path)?.x.len();
            count += 1;
        }
    }
    assert_eq!(count, 265);
    assert_eq!(components, 152506 + 28101);
    Ok(())
}
#[test]
fn localize_uses_detector_clock_and_keeps_unread_strikes_and_controls() -> Result<()> {
    let mut c = clip()?;
    c["club"] = json!("7i");
    c["light"] = json!("day");
    c["ball_color"] = json!("white");
    let labels = targets(&c)?;
    let [x, y, d] = labels.ball[13];
    let t = 1. / 240. + 0.003 * ((y + 0.5) / 540. - 0.5);
    let observation = [t, x, y, d, 0.95];
    let matches = score::localize(
        &json!([observation]),
        &labels.ball,
        &labels.moving,
        2.,
        0.003,
    )?;
    assert_eq!(matches["correct"], 1);
    assert!(score::localize(
        &json!([observation, observation]),
        &labels.ball,
        &labels.moving,
        2.,
        0.003
    )
    .is_err());
    let mut p = json!({"id":"burst","fit":{"id":"burst","result":"noFit"},"setup":{"observations":[]},"sensor_readout_s":0.003,"club_track":[]});
    for (exposure, tee, label, lie) in [
        (0.0005, 0., "<=0.5 ms", "floor"),
        (0.001, 0.003, ">0.5 ms", "teed"),
    ] {
        let mut trial = c.clone();
        trial["camera"]["eye"][2] = json!(-1.414 + tee);
        trial["tee_m"] = json!(tee);
        trial["exposure_s"] = json!(exposure);
        let row = score::compare(&p, "burst", &trial)?;
        assert_eq!(row["exposure_group"], label);
        assert_eq!(row["lie"], lie);
        let mut control = row.clone();
        control["stationary"] = json!(true);
        control["status"] = json!("resolved");
        let summary = score::summary(&[&control, &row])?;
        assert_eq!(summary["no_read"], 1);
        assert_eq!(summary["false_reads"], 1);
        assert_eq!(summary["attempts"], 1);
        assert!(summary["mae"].is_null());
    }
    c["ball_px"][13][1] = json!(528.);
    let shifted = 1. / 240. - 0.003 * (528.5 / 540. - 0.5);
    p["setup"]["observations"] = json!([[shifted, x, 528., d, 1.]]);
    p["sensor_readout_s"] = json!(-0.003);
    let row = score::compare(&p, "burst", &c)?;
    assert_eq!(row["ball"]["correct"], 1);
    assert_eq!(row["render_readout_s"], 0.003);
    assert_eq!(row["sensor_readout_s"], -0.003);
    for bad in ["20", "nan"] {
        let args = [
            "none",
            "none",
            "none",
            "none",
            "none",
            "--assume-readout-ms",
            bad,
        ]
        .map(str::to_owned);
        assert!(score::run(&args)
            .unwrap_err()
            .to_string()
            .contains("240 Hz"));
    }
    for (v, mph) in [
        ([-1, 0, 1], 75.),
        ([1, 0, 0], 75.),
        ([1, 0, 1], 0.99),
        ([1, 0, 1], 230.1),
    ] {
        p["fit"] = json!({"id":"burst","result":"resolved","velocity":v,"mph":mph});
        let motion = score::compare(&p, "burst", &c)?;
        let mut held = c.clone();
        held["stationary"] = json!(true);
        let control = score::compare(&p, "burst", &held)?;
        let summary = score::summary(&[&control, &motion])?;
        assert_eq!(summary["rejected_launches"], 1);
        assert_eq!(summary["rejected_controls"], 1);
    }
    for speed in [1., 230.] {
        let fit = json!({"result":"resolved","velocity":[1,0,1],"mph":speed,"elevation":45,"direction":0});
        assert_eq!(score::play_status(&fit)?, "resolved");
    }
    Ok(())
}

#[test]
fn changed_prediction_receipts_and_baseline_flags_cannot_bypass_provenance() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = tmp.path().join("predictions.json");
    write(&p, &json!([{"id":"one"}]))?;
    let manifest = tmp.path().join("freeze.json");
    let audit = json!({"plans":[models::BAG[0]],"render_sha256":"a".repeat(64)});
    let mut receipt = models::provenance(&[models::BAG[0]]);
    receipt["audit"] = audit.clone();
    receipt["baseline"] = json!(false);
    receipt["predictions"] = json!(digest(&p)?);
    let data = Inventory {
        entries: vec![Entry {
            token: "one".into(),
            path: p.clone(),
            clip: json!({"stationary":true}),
        }],
        rows: vec![],
        receipt: audit,
    };
    write(&manifest, &receipt)?;
    assert_eq!(club::simulation(&data, &p)?["attempts"], 0);
    for (field, value) in [
        ("predictions", json!("e".repeat(64))),
        ("baseline", json!(true)),
        ("scene", json!({})),
        ("audit", json!({})),
    ] {
        let mut bad = receipt.clone();
        bad[field] = value;
        fs::write(&manifest, serde_json::to_vec(&bad)?)?;
        assert!(club::simulation(&data, &p).is_err());
    }
    let model = tmp.path().join("network.json");
    write(&model, &json!({"schema":models::LEAD}))?;
    let path = model.to_str().unwrap();
    assert!(
        score::run(&["none", "none", path, "none", "none", "--baseline"].map(str::to_owned))
            .is_err()
    );
    assert!(Bridge::open(Path::new("unused"), Some(&model)).is_err());
    Ok(())
}

#[test]
#[ignore = "requires LEAD_PACKAGE and frozen historical Lead predictions"]
fn frozen_test_predictions_reproduce_errors_and_club_references() -> Result<()> {
    let root =
        PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap()).join("../../../coupled-only-1222");
    let data = inventory(&root.join("LeadBatches"), false)?;
    let path = root.join("LeadTest/predictions.json");
    let frozen = read(&path)?;
    let expected = read(&root.join("LeadTest/score.json"))?;
    let entries = data
        .entries
        .iter()
        .filter(|e| split(&e.clip).ok() == Some("test"))
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), 43);
    let events = list(&frozen)?
        .iter()
        .zip(entries)
        .map(|(p, c)| score::compare(p, &c.token, &c.clip))
        .collect::<Result<Vec<_>>>()?;
    let actual = score::summary(&events.iter().collect::<Vec<_>>())?;
    let baseline = &expected["all"];
    for key in [
        "attempts",
        "resolved",
        "passed",
        "no_read",
        "controls",
        "false_reads",
        "rejected_launches",
        "rejected_controls",
    ] {
        assert_eq!(actual[key], baseline[key], "{key}");
    }
    for key in ["mae", "bias", "p95"] {
        assert!(point(&actual[key])?.abs_diff_eq(point(&baseline[key])?, 1e-9));
    }
    for k in ["ball", "head"] {
        for key in [
            "tracks",
            "at_least_three_matches",
            "points",
            "correct",
            "projected_in_frame",
            "precision",
            "recall",
            "median_px",
            "p95_px",
        ] {
            assert!(
                (number(&actual[k][key])? - number(&baseline[k][key])?).abs() < 1e-9,
                "{k} {key}"
            );
        }
    }
    assert_eq!(club::simulation(&data, &path)?["attempts"], 41);
    Ok(())
}
