use super::*;
use glam::DQuat as Q;
fn observation(frame: Q, speed: f64) -> Value {
    let markers = [
        V::new(-0.022, -0.035, -0.013),
        V::new(0.003, 0.045, -0.018),
        V::new(0.004, -0.038, 0.021),
        V::new(-0.023, 0.028, 0.017),
        V::new(-0.016, 0.005, 0.025),
    ];
    let arm = V::new(0.014, 0.012, 0.006);
    let origin = V::new(0.6, -0.8, 0.15);
    let window = |pre: bool| {
        let (start, offset, omega, v, outgoing) = if pre {
            (
                0.,
                V::ZERO,
                V::new(2., -20., 12.),
                V::new(39., -1., -4.),
                V::ZERO,
            )
        } else {
            (
                0.00045,
                V::new(0.015, -0.00045, -0.0018),
                V::new(4., -75., 98.),
                V::new(28.5, -1., -4.1),
                V::new(speed, 0., 0.6),
            )
        };
        let mut heads = Vec::new();
        let mut balls = Vec::new();
        let mut times = Vec::new();
        for k in if pre { -8..0 } else { 1..9 } {
            let dt = f64::from(k) / 20000.;
            let pose = Q::from_scaled_axis(omega * dt);
            heads.push(markers.map(|m| (origin + frame * (offset + dt * v + pose * m)).to_array()));
            balls.push(
                (origin + frame * (offset + arm + 0.021335 * V::X + dt * outgoing)).to_array(),
            );
            times.push(start + dt);
        }
        json!({"timeS":times,"ballM":balls,"headM":heads})
    };
    json!({"firstTouchS":0.,"separationS":0.00045,"markersM":markers.map(|v|v.to_array()),"strikeM":arm.to_array(),"headMassKg":0.255,"ballMassKg":0.04593,"ballRadiusM":0.021335,
        "headInertiaKgM2":[[0.00032,-0.00001,0.00002],[-0.00001,0.00014,0.00001],[0.00002,0.00001,0.00034]],"before":window(true),"after":window(false)})
}
#[test]
fn local_angular_rates_face_velocities_and_unclipped_energy() -> Result<()> {
    for frame in [Q::IDENTITY, Q::from_scaled_axis(V::new(-0.4, 0.8, 1.3))] {
        let mut r = observation(frame, 58.);
        let m = measurement::measure(&r)?;
        let omega = V::new(2., -20., 12.);
        let velocity = V::new(39., -1., -4.);
        let approach = 39. - 20. * 0.006 - 12. * 0.012;
        let separation = 58. - (28.5 - 75. * 0.006 - 98. * 0.012);
        let incoming = (0.255 * velocity.length_squared()
            + omega.dot(matrix(&r["headInertiaKgM2"])? * omega))
            / 2.;
        for (k, expected) in [
            ("normalRestitution", separation / approach),
            ("approachMps", approach),
            ("separationMps", separation),
            ("incomingHeadJ", incoming),
        ] {
            assert!((number(&m[k])? - expected).abs() < 1e-6, "{k}")
        }
        assert_eq!(m["outsidePassiveRange"], false);
        assert!(point(&m["rotationInput"]["headOmegaRadS"])?.abs_diff_eq(omega, 1e-7));
        assert_eq!(
            measurement::rotation_input(&r["markersM"], &r["before"], &r["firstTouchS"])?,
            m["rotationInput"]
        );
        assert!(m.get("ballSpinJ").is_none());
        r["ballOmegaRadS"] = json!([1, 2, 3]);
        assert!(measurement::measure(&r).is_err());
        r["ballInertiaKgM2"] = json!(0.000008);
        assert!((number(&measurement::measure(&r)?["ballSpinJ"])? - 0.000056).abs() < 1e-12);
        assert_eq!(
            measurement::measure(&observation(frame, 100.))?["outsidePassiveRange"],
            true
        );
    }
    Ok(())
}
#[test]
fn malformed_and_discontinuous_marker_windows_are_rejected() -> Result<()> {
    let r = observation(Q::IDENTITY, 58.);
    for (path, value) in [
        ("/firstTouchS", json!(0.00046)),
        ("/before/timeS/5", json!(0.)),
        ("/after/timeS/0", json!(0.0003)),
        ("/before/headM/2/2/1", json!(1.)),
        ("/after/headM/2/2/1", json!("x")),
        ("/markersM", json!([[1, 1, 1]])),
        ("/headInertiaKgM2/0/1", json!(0.)),
        ("/headInertiaKgM2/0/0", json!(9.)),
        ("/ballMassKg", json!(-1.)),
        ("/ballRadiusM", json!(0.1)),
        ("/after/ballM/1/2", json!(1.)),
    ] {
        let mut bad = r.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(measurement::measure(&bad).is_err(), "{path}");
    }
    let mut shifted = r;
    for v in shifted["after"]["ballM"].as_array_mut().unwrap() {
        v[1] = json!(number(&v[1])? + 0.04);
    }
    assert!(measurement::measure(&shifted).is_err());
    Ok(())
}
const LIB: &[u8] =
    br#"{"setups":[{"id":"test","club":"7 Iron","headId":"h","shaftId":"s","ballId":"b"}]}"#;
fn plan() -> Result<Value> {
    make_plan(
        LIB,
        "test",
        "2026-12-01",
        10,
        &json!([30, 39]),
        &json!(10),
        None,
    )
}
fn capture(plan: &Value) -> Result<Value> {
    let mut c = template(plan)?;
    c["date"] = plan["date"].clone();
    c["setupId"] = json!("test");
    c["faceCenterM"] = json!([0.014, 0.002, 0.]);
    c["attempts"][0] = json!({"slot":1,"source":1,"row":1,"centerFromLocal":[[1,0,0],[0,-1,0],[0,0,1]],"record":observation(Q::IDENTITY,58.)});
    Ok(c)
}
#[test]
fn frozen_conditions_axial_signs_missing_outcomes_and_no_reuse() -> Result<()> {
    let p = plan()?;
    assert_eq!(p, plan()?);
    assert_eq!(list(&p["slots"])?.len(), 40);
    for block in list(&p["slots"])?.as_chunks::<10>().0 {
        let distinct = block
            .iter()
            .map(|s| (s["site"].to_string(), s["approachMps"].to_string()))
            .collect::<BTreeSet<_>>();
        assert_eq!(distinct.len(), 10);
    }
    let mut c = capture(&p)?;
    let report = audit(LIB, &p, &c, None)?;
    assert_eq!(report["mapped"], 1);
    assert_eq!(report["measured"], 1);
    assert_eq!(report["conditions"].as_array().unwrap().len(), 10);
    let first = &report["attempts"][0];
    assert!(point(&first["headOmegaRadS"])?.abs_diff_eq(V::new(-2., -20., -12.), 1e-7));
    assert_eq!(first["measurement"]["strikeMm"], json!([-14., 6.]));
    assert_eq!(report["attempts"][1]["preError"], "Missing capture");
    c["attempts"][0]["record"]["after"] = Value::Null;
    let missed = audit(LIB, &p, &c, None)?;
    assert_eq!(missed["measured"], 0);
    assert_eq!(missed["mapped"], 1);
    assert_eq!(
        missed["attempts"][0]["headOmegaRadS"],
        first["headOmegaRadS"]
    );
    let next = make_plan(
        LIB,
        "test",
        "2026-12-02",
        11,
        &json!([30, 39]),
        &json!(10),
        Some(&report),
    )?;
    assert!(audit(LIB, &next, &capture(&next)?, Some(&report)).is_err());
    c["attempts"][1] = c["attempts"][0].clone();
    assert!(audit(LIB, &p, &c, None).is_err());
    c["attempts"][1]["slot"] = json!(2);
    c["attempts"][1]["row"] = json!(2);
    assert!(audit(LIB, &p, &c, None).is_err());
    c["attempts"][1]["record"] = observation(Q::from_rotation_z(0.25), 58.);
    let report = audit(LIB, &p, &c, None)?;
    assert_eq!(report["mapped"], 2);
    let dir = tempfile::tempdir()?;
    command::maps(dir.path(), &report)?;
    assert_eq!(
        fs::read_to_string(dir.path().join("control.csv"))?
            .lines()
            .count(),
        3
    );
    let mut changed = p;
    changed["slots"][1]["block"] = json!(2);
    assert!(audit(LIB, &changed, &c, None).is_err());
    Ok(())
}
#[test]
fn paired_summary_checks_assignments_status_inputs_and_frozen_controls() -> Result<()> {
    let p = plan()?;
    let r = audit(LIB, &p, &capture(&p)?, None)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    command::maps(root, &r)?;
    let a = root.join("control");
    let b = root.join("rotation");
    let rate = &r["attempts"][0]["headOmegaRadS"];
    for (name, dst, forward) in [("control", &a, 1.8288), ("rotation", &b, 0.9144)] {
        fs::create_dir(dst)?;
        let digest = hash(&fs::read(root.join(format!("{name}.csv")))?);
        let info = json!({"equipment":{"test":p["protocol"]["equipment"]},"base":"coupled-7i-1","face_frame":"strike","engine_sha256":p["engineSha256"],"profile":{"sha256":p["librarySha256"],"setup_map_sha256":digest}});
        write(&dst.join("Review.json"), &info)?;
        let event = json!({"kind":"club","outgoing":[44.704,0.,0.],"contactStudy":{"shaft":{"initialRadS":rate,"headRadS":[5.,-76.,100.]},"transfer":{"approachMps":40.,"separationMps":32.,"headIncidentJ":200.,"ballTranslationJ":80.,"ballToHeadRatio":0.43}}});
        write(
            &dst.join("ClubContact.json"),
            &json!({"1":{"event":event,"setupId":"test"}}),
        )?;
        let rates = if name == "rotation" {
            format!("{},{},{}", rate[0], rate[1], rate[2])
        } else {
            ",,".to_owned()
        };
        fs::write(dst.join("Replay.csv"),format!("source,row,shot,setup_id,face_frame,club,club_status,pre_normal_rad_s,pre_toe_rad_s,pre_up_rad_s,club_speed_mph,delivery_offset_mm,delivery_height_mm,tm_forward_m,tm_right_m,club_forward_m,club_right_m\n1,1,1,test,strike,7 Iron,available,{rates},100,10,6,0,0,{forward},0\n"))?;
    }
    let scored = compare(root, &a, &b)?;
    assert_eq!(scored["paired"], 1);
    assert_eq!(scored["metrics"]["landingYd"]["controlMAE"], 2.);
    assert_eq!(scored["metrics"]["landingYd"]["rotationMAE"], 1.);
    assert_eq!(scored["metrics"]["normalRestitution"]["n"], 1);
    let path = b.join("Review.json");
    let mut info = read(&path)?;
    for k in [
        "range_air_version",
        "range_air_sha256",
        "impact_response_version",
        "impact_response_sha256",
    ] {
        info["profile"][k] = json!("unplanned");
        fs::write(&path, serde_json::to_vec(&info)?)?;
        assert!(compare(root, &a, &b).is_err());
        info["profile"].as_object_mut().unwrap().remove(k);
    }
    Ok(())
}

#[test]
#[ignore = "requires Arc Lab material checkout, coupled scenes and OpenUSD"]
fn paired_real_engine_contacts_match_the_synthetic_probe() -> Result<()> {
    let arc = PathBuf::from(std::env::var("ARC_MATERIAL_CHECKOUT")?);
    let release = PathBuf::from(std::env::var("LEAD_PACKAGE")?).join("Release");
    let fixture = crate::venue::flight_study::validation::example_equipment(&arc)?;
    let bytes = serde_json::to_vec(&fixture)?;
    let id = text(&fixture["setups"][0]["id"])?;
    let p = make_plan(
        &bytes,
        id,
        "2026-12-01",
        10,
        &json!([30, 39]),
        &json!(10),
        None,
    )?;
    let mut c = capture(&p)?;
    c["setupId"] = json!(id);
    c["attempts"][0]["centerFromLocal"] = json!([[1, 0, 0], [0, 1, 0], [0, 0, 1]]);
    let r = audit(&bytes, &p, &c, None)?;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let profile = root.join("equipment.json");
    fs::write(&profile, &bytes)?;
    command::maps(root, &r)?;
    for mode in ["control", "rotation"] {
        let map = root.join(format!("{mode}.csv"));
        trackman::bake(
            &release,
            &arc,
            &root.join(mode),
            &[super::super::tests::driver_record(1)],
            &trackman::Options {
                study: Some(&profile),
                map: Some(&map),
                ..Default::default()
            },
        )?;
    }
    let report = compare(root, &root.join("control"), &root.join("rotation"))?;
    assert_eq!(report["paired"], 1);
    assert_eq!(report["metrics"]["normalRestitution"]["n"], 1);
    let details = read(&root.join("rotation/ClubContact.json"))?;
    let after = point(&details["1"]["event"]["contactStudy"]["shaft"]["headRadS"])?;
    let diff = point(&report["rows"][0]["rotation"]["postHeadOmegaRadS"])?;
    assert!(diff.abs_diff_eq(after - V::new(4., -75., 98.), 1e-7));
    Ok(())
}
