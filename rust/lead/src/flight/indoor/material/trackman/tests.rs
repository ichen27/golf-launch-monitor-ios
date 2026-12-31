use super::*;

fn stroke(id: &str) -> Value {
    json!({"club":"7Iron",
        "measurement":{"id":id,"reducedAccuracy":null,"playerDexterity":"Right","ballSpeed":54.,
            "clubSpeed":35.7632,"attackAngle":-2.,"clubPath":3.,"faceAngle":1.,"dynamicLoft":24.,"impactOffset":0.004,"impactHeight":-0.002},
        "normalizedMeasurement":{"id":id,"reducedAccuracy":[],"ballSpeed":44.704,"launchAngle":19.,"launchDirection":-1.,"spinRate":4500.,"spinAxis":-8.,"carry":125.,"carrySide":-35.,"maxHeight":17.,"hangTime":4.,"landingAngle":33.,"total":130.,"totalSide":-50.,"clubSpeed":42.}})
}
fn row() -> Value {
    json!({"shot":9,"source":1,"row":9,"reason":null,"club":"7 Iron",
        "launch":{"speed":105.,"loft":18.,"direction":2.,"spin":4900.,"axis":4.},
        "delivery":{"club":"7 Iron","clubSpeed":80.,"attack":-3.,"path":1.,"face":2.,"dynamicLoft":22.,"side":0.,"height":0.},
        "target":{"forward":131.,"right":7.,"peak":22.,"hang":5.4,"descent":40.},"total":{"forward":137.,"right":8.}})
}
fn export(path: &Path, strokes: &[Value]) -> Result<()> {
    Ok(fs::write(
        path,
        serde_json::to_vec(
            &json!({"kind":"VIRTUAL_RANGE","strokeCount":strokes.len(),"strokes":strokes}),
        )?,
    )?)
}
#[test]
fn paired_exports_and_id_based_correction_preserve_only_eligible_measurements() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let p = temp.path().join("activity.json");
    let d = temp.path().join("corrections.csv");
    let read = |map| inputs::read_exports(std::slice::from_ref(&p), map);
    let input = stroke("private-id");
    export(&p, std::slice::from_ref(&input))?;
    let base = read(None)?.remove(0);
    assert!(base["reason"].is_null());
    assert_eq!(base["launch"]["speed"], 100.);
    assert_eq!(base["target"]["forward"], 120.);
    assert_eq!(base["total"]["forward"], 120.);
    assert_eq!(base["delivery"]["clubSpeed"], 80.);
    assert_eq!(base["delivery"]["height"], -2.);
    assert_eq!(base["delivery"]["side"], 4.);
    assert!(!base.to_string().contains("private-id"));
    let corrections = |s: &str| {
        fs::write(
            &d,
            format!("measurement_id,expected_club,replacement_club,evidence\n{s}\n"),
        )
    };
    for bad in [
        "private-id,7Iron,8Iron,better_result",
        "private-id,7Iron,7Iron,verified_video",
        "private-id,6Iron,7Iron,equipment_log",
        "missing,7Iron,8Iron,equipment_log",
        "private-id,7Iron,8Iron,equipment_log\nprivate-id,7Iron,6Iron,equipment_log",
    ] {
        corrections(bad)?;
        assert!(read(Some(&d)).is_err())
    }
    corrections("private-id,7Iron,8Iron,equipment_log")?;
    let corrected = read(Some(&d))?.remove(0);
    assert_eq!(corrected["delivery"]["club"], "8 Iron");
    assert_eq!(corrected["club"], "8 Iron");
    for key in ["launch", "target", "total"] {
        assert_eq!(base[key], corrected[key])
    }
    assert!(!corrected.to_string().contains("private-id"));
    export(&p, &[input.clone(), input.clone()])?;
    assert_eq!(read(None)?[1]["reason"], "duplicate");
    assert!(read(Some(&d)).is_err());
    for (k, value, reason) in [
        ("id", json!("missing"), "unpaired_measurement"),
        ("reducedAccuracy", json!(["ClubSpeed"]), "reduced_accuracy"),
    ] {
        let mut bad = input.clone();
        bad["measurement"][k] = value;
        export(&p, &[bad])?;
        assert_eq!(read(None)?[0]["reason"], reason);
        assert!(read(Some(&d)).is_err());
    }
    let mut incomplete = input.clone();
    incomplete["measurement"]
        .as_object_mut()
        .unwrap()
        .remove("reducedAccuracy");
    export(&p, &[incomplete])?;
    assert_eq!(read(None)?[0]["reason"], "unknown_quality");
    for (lie, radius, paired) in [(62., 1., true), (0., 1., false), (62., 0., false)] {
        let mut m = input.clone();
        m["measurement"]["dynamicLie"] = json!(lie);
        m["measurement"]["swingRadius"] = json!(radius);
        export(&p, &[m])?;
        let out = read(None)?;
        for k in ["dynamicLie", "swingRadius"] {
            assert_eq!(out[0]["delivery"].get(k).is_some(), paired)
        }
    }
    let mut missing = input;
    missing["measurement"]["clubSpeed"] = json!("bad");
    export(&p, &[missing])?;
    let out = read(None)?;
    assert!(out[0]["delivery"].is_null());
    assert_eq!(out[0]["launch"], base["launch"]);
    assert!(read(Some(&d)).is_err());
    Ok(())
}

#[test]
fn csv_unit_conversion_and_cross_file_duplicates() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let a = temp.path().join("a.csv");
    let b = temp.path().join("b.json");
    fs::write(&a,"activity,club,measurement_id,normalized_measurement_id,reduced_accuracy,normalized_reduced_accuracy,normalized_ball_speed_mph,normalized_launch_angle_deg,normalized_launch_direction_deg,normalized_spin_rate_rpm,normalized_spin_axis_deg,normalized_carry_yd,normalized_carry_side_yd,normalized_max_height_ft,normalized_hang_time_s,normalized_landing_angle_deg\nVirtual range,7Iron,id-1,id-1,,,100,19,-1,4500,-8,125,-35,51,4,33\n")?;
    export(&b, &[stroke("id-1")])?;
    let inputs = inputs::read_exports(&[a.clone(), b], None)?;
    assert!(inputs[0]["reason"].is_null(), "{inputs:?}");
    assert!((number(&inputs[0]["target"]["forward"])? - 120. * 0.9144).abs() < 1e-10);
    assert!((number(&inputs[0]["target"]["peak"])? - 51. * 0.3048).abs() < 1e-10);
    assert!(inputs[0]["delivery"].is_null());
    assert_eq!(inputs[1]["reason"], "duplicate");
    fs::write(&a, "measurement_id,measurement_id\na,b\n")?;
    assert!(inputs::read_exports(&[a], None).is_err());
    Ok(())
}

#[test]
fn landmarks_respect_fractional_timing_sign_launch_and_descent() -> Result<()> {
    for (d, hang) in [
        (1., 1.),
        (3.125, 3.125),
        (1.371, 1.371),
        (0.007, 0.007),
        (2.4, 2.573),
        (1., 0.930007),
        (0.0053, 0.0136),
    ] {
        let mut t = (0..(d * FPS).ceil() as usize)
            .map(|k| k as f64 / FPS)
            .collect::<Vec<_>>();
        t.push(d);
        let p = t
            .iter()
            .map(|&t| V::new(t * (30. - t), t * (t - 2.), 5. * t * (d - t)))
            .collect::<Vec<_>>();
        let v = V::new(30., -2., 5. * d);
        let descent = (5. * d)
            .atan2((30. - 2. * d).hypot(2. * d - 2.))
            .to_degrees()
            * hang
            / d;
        let last = *p.last().unwrap();
        let target = if d == hang {
            json!({"forward":last.x,"right":last.y,"hang":hang,"peak":1.25*d*d,"descent":descent})
        } else {
            json!({"forward":hang*(30.-hang),"right":0.1*hang,"hang":hang,"peak":1.29*hang*hang,"descent":descent})
        };
        let out = landmarks::reconstruct(&t, &p, v, &target)?;
        assert!(out
            .windows(2)
            .all(|w| w[0].0 < w[1].0 && w[0].1.x < w[1].1.x));
        assert!(out[1].1.abs_diff_eq(v * out[1].0, 1e-12));
        let apex = out.iter().max_by(|a, b| a.1.z.total_cmp(&b.1.z)).unwrap();
        assert!((apex.0 - hang / 2.).abs() < 1e-10);
        assert_eq!(apex.1.z, number(&target["peak"])?);
        let end = out.last().unwrap();
        assert_eq!(end.0, hang);
        let delta = end.1 - out[out.len() - 2].1;
        assert!(((-delta.z).atan2(delta.truncate().length()).to_degrees() - descent).abs() < 1e-7);
        if d == hang {
            for (&time, &pos) in t.iter().zip(&p) {
                assert!(out
                    .iter()
                    .any(|&(k, q)| (time - k).abs() < 1e-11 && pos.abs_diff_eq(q, 1e-11)));
            }
        }
        for k in ["hang", "peak", "forward", "descent"] {
            let mut invalid = target.clone();
            invalid[k] = json!(-1.);
            assert!(landmarks::reconstruct(&t, &p, v, &invalid).is_err());
        }
        t[1] = 0.;
        assert!(landmarks::reconstruct(&t, &p, v, &target).is_err());
    }
    Ok(())
}
#[test]
fn predictions_never_receive_landing_or_record_identifiers() -> Result<()> {
    let record = row();
    let request = payload(std::slice::from_ref(&record), &json!({}))?;
    assert_eq!(
        request,
        json!({"requests":[{"launch":record["launch"]},{"delivery":record["delivery"]}]})
    );
    let mut skipped = record;
    skipped["delivery"] = Value::Null;
    assert_eq!(
        payload(&[skipped], &json!({}))?["requests"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    Ok(())
}
#[test]
fn comparison_tracks_keep_their_own_terminal_subframe() -> Result<()> {
    for (name, last) in [("Matched", 500.5), ("Launch", 600.5), ("Club", 700.5)] {
        let source = format!(
            r#"def Xform "World"
{{
    def Sphere "{name}"
    {{
        double3 xformOp:translate.timeSamples = {{
            0: (1, -2, 0.021335),
            240: (51, -3, 20.021335),
            {last}: (121, -6, 0.021335),
        }}
    }}
}}
"#
        );
        let track = stage::read_track(&source, name)?;
        assert_eq!(track.len(), 3);
        assert_eq!(track[2], (last, V::new(121., -6., 0.021335)));
        assert!(stage::read_track(&source.replace("240:", "0:"), name).is_err());
        assert!(stage::read_track(&source, "Missing").is_err());
    }
    Ok(())
}

#[test]
#[ignore = "requires native OpenUSD composition with usdcat"]
fn comparison_references_physical_tracks_and_holds_shorter_clocks() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let r = 0.021335;
    let origin = V::new(1., -2., r);
    save(&dir.join("Venue.usdc"),"#usda 1.0\ndef Xform \"World\" {\n    def Xform \"Venue\" {\n        def Xform \"Set\" {\n            def Xform \"Structure\" {\n                def Cube \"Slab\" {}\n            }\n        }\n    }\n}\n")?;
    for (i, mode) in ["Matched", "Launch", "Club"].iter().enumerate() {
        fs::create_dir(dir.join(mode))?;
        let track = [
            (0., origin),
            (240., origin + V::new(50., -1., 20.)),
            (500.5 + 100. * i as f64, origin + V::new(120., -4., 0.)),
        ];
        let dest = dir.join(mode).join("0009.usdc");
        stage::write_stage(&dest, mode, &track, r)?;
        stage::verify_stage(&dest, &track, r)?;
    }
    fs::create_dir(dir.join("Compare"))?;
    let path = dir.join("Compare/0009.usdc");
    stage::compare(&path, true, origin, &row()["total"])?;
    let src = usdcat(&path, Some("/World/Matched,/World/Launch,/World/Club"))?;
    for (i, mode) in ["Matched", "Launch", "Club"].iter().enumerate() {
        assert_eq!(
            stage::read_track(&src, mode)?.last().unwrap().0,
            500.5 + 100. * i as f64
        )
    }
    assert!(src.contains("endTimeCode = 700.5"));
    let layer = usdcat(&path, None)?;
    assert!(
        layer.contains("bool scaledMarkers = 1") || layer.contains("bool scaledMarkers = true")
    );
    let batch = dir.join("Batch");
    let capture = dir.join("Capture");
    let string = |p: &Path| p.to_string_lossy().into_owned();
    kit::run(&[
        string(&batch),
        "--probe".into(),
        "--prepare".into(),
        string(&path),
    ])?;
    let requests = batch.join("0009");
    let mut frame = crate::venue::media::Frame::blank([1152, 648], [0; 3]);
    for (i, tick) in [0., 240., 500.5, 700.5].into_iter().enumerate() {
        let pass = requests.join(format!("{i:04}"));
        let sample = read(&pass.join("sample.json"))?;
        assert_eq!(sample["tick"], tick);
        let request = read(&pass.join("request.json"))?;
        assert_eq!(request["render_settings"]["camera"], "/World/Overview");
        for (index, pixel) in frame.pixels.iter_mut().enumerate() {
            *pixel = [((index / 16) % 256) as u8, (i * 32) as u8, 50];
        }
        frame.save_png(&pass.join("sharp.0001.png"))?;
    }
    let ingest = |dest: &Path| {
        kit::run(&[
            string(dest),
            "--probe".into(),
            "--from".into(),
            string(&batch),
            string(&path),
        ])
    };
    ingest(&capture)?;
    assert!(capture.join("complete").is_file());
    let receipt = read(&capture.join("0009/frames.json"))?;
    assert_eq!(
        receipt["frames"][3]["center"],
        receipt["frames"][2]["center"]
    );
    assert_eq!(receipt["frames"][3]["sampled_s"], 700.5 / 240.);
    fs::write(requests.join("0001/sample.json"), "{}")?;
    let failed = dir.join("Failed");
    assert!(ingest(&failed).is_err());
    assert!(!failed.exists());
    Ok(())
}
#[test]
#[ignore = "requires pinned ARC_MATERIAL_CHECKOUT and LEAD_PACKAGE/Release"]
fn detached_range_replays_launch_and_delivery_independently() -> Result<()> {
    let root = PathBuf::from(std::env::var("LEAD_PACKAGE")?).join("Release");
    let arc = PathBuf::from(std::env::var("ARC_MATERIAL_CHECKOUT")?);
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("Review");
    let base = row();
    let mut outside = base.clone();
    outside["delivery"]["side"] = json!(45.);
    let (_, sim) = forward(&arc, &[base.clone(), outside], &json!({}))?;
    assert_eq!(sim[0].0, sim[1].0);
    assert!(sim[0].1.is_some() && sim[1].1.is_none());
    let review = bake(
        &root,
        &arc,
        &out,
        std::slice::from_ref(&base),
        &Options::default(),
    )?;
    assert_eq!(review["review_only"], true);
    for mode in ["Matched", "Launch", "Club", "Compare"] {
        assert_eq!(review["counts"][mode], 1);
    }
    let src = usdcat(&out.join("Matched/0009.usdc"), Some("/World/ShotBall"))?;
    let keys = stage::read_track(&src, "ShotBall")?;
    let (end, p) = *keys.last().unwrap();
    assert_eq!(end, 5.4 * FPS);
    assert!((p - keys[0].1).abs_diff_eq(V::new(131., -7., 0.), 1e-9));
    assert!(bake(&root, &arc, &out, &[base], &Options::default()).is_err());
    Ok(())
}

#[test]
fn response_profile_and_range_adjustment_require_an_explicit_study() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let root = folder.path().join("release");
    fs::create_dir(&root)?;
    let dest = folder.path().join("new");
    let missing = folder.path().join("missing");
    for candidate in [
        Options {
            impact_response: Some(&missing),
            ..Default::default()
        },
        Options {
            range_air: Some(&missing),
            ..Default::default()
        },
    ] {
        let reason = bake(&root, &missing, &dest, &[row()], &candidate)
            .unwrap_err()
            .to_string();
        assert!(reason.contains("explicit golf study"));
        assert!(!dest.exists());
    }
    assert!(range::build(&root, &root, 0.).is_err());
    Ok(())
}
#[test]
#[ignore = "requires ARC_MATERIAL_CHECKOUT and Node"]
fn calibrated_range_air_preserves_contact_and_uses_each_paths_own_launch() -> Result<()> {
    let arc = PathBuf::from(std::env::var("ARC_MATERIAL_CHECKOUT")?);
    let mut control = json!({"golfStudy":{"aero":{"dragBase":0.21,"dragSpin":0.18,"dragSlow":0.1,"liftSpin":1.6,"liftLimit":3,"liftLow":2,"liftScale":0.02}}});
    let base = row();
    let (_, reference) = forward(&arc, std::slice::from_ref(&base), &control)?;
    control["rangeAir"] =
        json!({"version":"normalized-range-air-v1","coefficients":vec![[0.,0.];90]});
    let (_, zero) = forward(&arc, std::slice::from_ref(&base), &control)?;
    assert_eq!(reference, zero);
    control["rangeAir"]["coefficients"] = json!(vec![[0.001, -0.001]; 90]);
    let mut altered = base.clone();
    altered["launch"]["speed"] = json!(120);
    altered["launch"]["axis"] = json!(42);
    altered["target"] = Value::Null;
    altered["total"] = Value::Null;
    let mut outside = base.clone();
    outside["delivery"]["side"] = json!(50);
    let (_, sim) = forward(&arc, &[base, altered, outside], &control)?;
    assert_eq!(sim[0].1, sim[1].1);
    assert_ne!(sim[0].0, sim[1].0);
    assert!(sim[2].1.is_none());
    let club = |i: usize| sim[i].1.as_ref().unwrap();
    assert_eq!(
        reference[0].1.as_ref().unwrap()["events"][0],
        club(0)["events"][0]
    );
    assert_ne!(
        sim[0].0["properties"]["ball"]["aero"],
        club(0)["properties"]["ball"]["aero"]
    );
    assert_eq!(reference[0].0["velocity"], sim[0].0["velocity"]);
    assert_ne!(
        reference[0].0["summary"]["carryM"],
        sim[0].0["summary"]["carryM"]
    );
    control["rangeAir"]["coefficients"][0][1] = json!(1.1);
    assert!(forward(&arc, &[], &control).is_err());
    Ok(())
}
#[test]
#[ignore = "requires ARC_MATERIAL_CHECKOUT and Node"]
fn response_profile_matches_the_ordered_study_and_modifies_only_delivery() -> Result<()> {
    let arc = PathBuf::from(std::env::var("ARC_MATERIAL_CHECKOUT")?);
    let node = r#"{"stiffnessScale":1,"frictionScale":1,"restitutionScale":1,"pressureToeM":0,"pressureUpM":0,"shearCoupling":0}"#;
    let raw=r#"{"impact":{"byClub":{"7 Iron":{"depthM":0.01,"centerToeM":0,"centerUpM":0,"inertiaKgM2":[0.00035,0.00025,0.00023],"normalResponse":{"restitution":0.8,"ratePerMps":0},"strike":{"tangent":{"toe":0,"up":0,"upPerMm":0}},"faceMap":{"sideMm":[-30,30],"heightMm":[-15,15],"nodes":[[NODE,NODE],[NODE,NODE]]}}}}}"#.replace("NODE",node);
    let mut profile = json!({"golfStudy":parse(raw.as_bytes())?});
    let mut record = row();
    record["delivery"] = json!({"club":"7 Iron","clubSpeed":72,"attack":-3,"path":2,"face":1,"dynamicLoft":25,"side":3,"height":-2});
    let (_, baseline) = forward(&arc, std::slice::from_ref(&record), &profile)?;
    let mut coeff = [[0.; 17]; 5];
    coeff[0][0] = 0.05;
    profile["impactResponse"] = json!({"version":"impact-response-v1","studyDigest":hash(raw.as_bytes()),"byClub":{"7 Iron":{"referenceLoft":25,"coefficients":coeff}}});
    let mut invalid = record.clone();
    invalid["delivery"]["height"] = json!(40);
    let mut altered = record.clone();
    altered["launch"]["speed"] = json!(55);
    altered["delivery"]["dynamicLie"] = json!(62);
    altered["delivery"]["swingRadius"] = json!(1.3);
    let (_, sim) = simulate_batch(
        &arc,
        &[record.clone(), altered, invalid],
        &profile,
        Some(raw.as_bytes()),
    )?;
    assert_eq!(sim[0].0, baseline[0].0);
    assert_eq!(sim[0].1, sim[1].1);
    assert!(sim[2].1.is_none());
    assert!(
        number(&sim[0].1.as_ref().unwrap()["launch"]["speed"])?
            > number(&baseline[0].1.as_ref().unwrap()["launch"]["speed"])?
    );
    profile["impactResponse"]["byClub"]["7 Iron"]["coefficients"][0][0] = json!(0);
    assert_eq!(
        simulate_batch(&arc, &[record], &profile, Some(raw.as_bytes()))?.1,
        baseline
    );
    profile["impactResponse"]["studyDigest"] = json!("wrong");
    assert!(simulate_batch(&arc, &[], &profile, Some(raw.as_bytes())).is_err());
    Ok(())
}

#[test]
#[ignore = "requires pinned Arc Lab material checkout"]
fn same_club_can_change_equipment_independently_of_supplied_launch() -> Result<()> {
    use super::super::tests::driver_record;
    let arc = PathBuf::from(std::env::var("ARC_MATERIAL_CHECKOUT")?);
    let study = crate::venue::flight_study::validation::example_equipment(&arc)?;
    let setup = &study["setups"][0];
    let mut short = setup.clone();
    short["ball"]["compression"]
        .as_array_mut()
        .unwrap()
        .truncate(2);
    let (_, partial) = forward(
        &arc,
        &[driver_record(1)],
        &json!({"golfStudy":{"setups":[short]}}),
    )?;
    assert!(partial[0].0.is_object() && partial[0].1.is_none());
    let mut records = [driver_record(1), driver_record(2), driver_record(1)];
    for (i, r) in records.iter_mut().enumerate() {
        r["setupId"] = study["setups"][i % 2]["id"].clone();
    }
    records[2]["launch"]["speed"] = json!(150);
    records[2]["target"] = json!({});
    let (_, sims) = forward(&arc, &records, &json!({"golfStudy":study}))?;
    let club = sims[0].1.as_ref().unwrap();
    assert_eq!(sims[0].1, sims[2].1);
    assert_ne!(sims[0].0["launch"], sims[2].0["launch"]);
    assert_ne!(club["launch"], sims[1].1.as_ref().unwrap()["launch"]);
    for frame in ["strike", "center"] {
        let mut variant = setup.clone();
        variant["head"]["curvature"]["frame"] = json!(frame);
        let (_, run) = forward(
            &arc,
            &records[..1],
            &json!({"golfStudy":{"setups":[variant]}}),
        )?;
        assert_eq!(run[0].1.as_ref(), Some(club));
        let n = point(&club["events"][0]["normal"])?;
        assert!(n.y.atan2(n.x).to_degrees().abs() < 1e-7);
        assert!((n.z.asin().to_degrees() - 14.).abs() < 1e-7);
    }
    for (i, (path, contact)) in sims.iter().take(2).enumerate() {
        let selected = &study["setups"][i];
        let club = contact.as_ref().unwrap();
        assert_eq!(path["setupId"], selected["id"]);
        assert!(path["properties"].get("club").is_none());
        assert_eq!(path["properties"]["ball"], club["properties"]["ball"]);
        assert_eq!(
            path["properties"]["ball"]["material"]["rebound"],
            selected["ball"]["rebound"]
        );
        assert!(club["events"][0].get("compressionEstimate").is_some());
    }
    Ok(())
}

#[test]
#[ignore = "requires pinned Arc Lab material checkout, coupled scenes and OpenUSD"]
fn mapped_mixed_ball_radii_share_the_same_surface() -> Result<()> {
    use super::super::tests::driver_record;
    let arc = PathBuf::from(std::env::var("ARC_MATERIAL_CHECKOUT")?);
    let release = PathBuf::from(std::env::var("LEAD_PACKAGE")?).join("Release");
    let mut study = crate::venue::flight_study::validation::example_equipment(&arc)?;
    study["setups"][1]["ball"]["radiusM"] = json!(0.0214);
    let dir = tempfile::tempdir()?;
    let profile = dir.path().join("profile.json");
    write(&profile, &study)?;
    let map = dir.path().join("map.csv");
    let setups = &study["setups"];
    fs::write(
        &map,
        format!(
            "source,row,setup_id,normal_rad_s,toe_rad_s,up_rad_s\n1,1,{},0,-5,10\n1,2,{},,,\n",
            setups[0]["id"].as_str().unwrap(),
            setups[1]["id"].as_str().unwrap()
        ),
    )?;
    let dest = dir.path().join("review");
    let summary = bake(
        &release,
        &arc,
        &dest,
        &[1, 2, 3].map(driver_record),
        &Options {
            study: Some(&profile),
            map: Some(&map),
            ..Default::default()
        },
    )?;
    assert!(summary["ball_radius_m"].is_null());
    assert_eq!(summary["face_frame"], "strike");
    assert_eq!(summary["excluded"], json!({"no_setup_assignment":1}));
    assert_eq!(summary["counts"]["ClubContact"], 2);
    let contacts = read(&dest.join("ClubContact.json"))?;
    assert_eq!(
        point(&contacts["1"]["event"]["contactStudy"]["shaft"]["initialRadS"])?,
        V::new(0., -5., 10.)
    );
    let mut heights = Vec::new();
    let records = csv::Reader::from_path(dest.join("Replay.csv"))?
        .deserialize::<std::collections::BTreeMap<String, String>>()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    assert_eq!(records.len(), 2);
    for (i, r) in records.iter().enumerate() {
        assert_eq!(r["setup_id"], setups[i]["id"].as_str().unwrap());
        let expected = number(&setups[i]["ball"]["radiusM"])?;
        let shot = r["shot"].parse::<usize>()?;
        for mode in ["Matched", "Launch", "Club"] {
            let src = usdcat(
                &dest.join(format!("{mode}/{shot:04}.usdc")),
                Some("/World/ShotBall"),
            )?;
            let line = src
                .lines()
                .find_map(|l| l.trim().strip_prefix("double radius = "))
                .ok_or("missing radius")?;
            assert_eq!(line.parse::<f64>()?, expected);
            let keys = stage::read_track(&src, "ShotBall")?;
            heights.push(keys[0].1.z - expected);
        }
    }
    assert!(heights.iter().all(|v| (*v - heights[0]).abs() < 1e-10));
    Ok(())
}
