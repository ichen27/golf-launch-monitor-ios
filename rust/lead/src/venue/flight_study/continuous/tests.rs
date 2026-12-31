use super::*;

fn fixture(view: &str) -> (Value, Value, Value) {
    let (x, y, position) = match view {
        "behind" => (760, 270, "trailArm"),
        "lead" => (320, 270, "lead"),
        _ => (480, 390, "rear"),
    };
    let row = json!({"view":view,"file":format!("{view}/swing.mov"),"marker":2,"x":x,"y":y,"club":"7 iron","teeMM":0});
    let mut record = json!({"mount":"landscape","viewpoint":position,"capture":{"width":1920,"height":1080,"fps":240,"iso":400,"exposure":0.001},
        "lensCM":100,"teeMM":0,"focalPixels":1300,"upRaw":[0,0.8,-0.6],"mountChanged":view!="behind"});
    let mut stream = json!({"codec_type":"video","codec_name":"h264","width":1920,"height":1080,"has_b_frames":0,"time_base":"1/60000"});
    if view == "behind" {
        record["mount"] = json!("portrait");
        record["upRaw"] = json!([-1, 0, 0]);
        record["automatic"] = json!({"ballRaw":{"x":x,"y":y},"zone":{}});
        stream["side_data_list"] = json!([{"rotation":-90}]);
    } else {
        let far = if view == "lead" {
            json!({"x":600,"y":390})
        } else {
            json!({"x":480,"y":200})
        };
        record["continuous"] =
            json!({"zone":{"targetLine":{"nearRaw":{"x":480,"y":390},"farRaw":far}}});
    }
    let packets = (-130..60)
        .map(|i| json!({"pts":120000+i*250+if i>12 {250}else{0}}))
        .collect::<Vec<_>>();
    (row, record, json!({"streams":[stream],"packets":packets}))
}

#[test]
fn continuous_pose_and_mount_change_remain_independent() -> Result<()> {
    let (row, mut record, probe) = fixture("lead");
    let (p, s) = profile(&row, &record, &probe)?;
    assert!(p["development_only"] == true && p["mount_changed"] == true);
    assert!(p["initial_angle_in_range"] == false && p["pose_verified"] == false);
    assert!(number(&p["camera"]["eye"][0])? > 0.);
    assert_eq!(s["setup_px"], json!([640.5, 540.5]));
    assert_eq!(s["gaps"], 1);
    assert_eq!(list(&p["pts"])?.len(), 176);
    assert_eq!(p["pts"][175], 176 * 250);
    assert!(p["readout_s"].is_null());
    record["upRaw"] = json!([0, 0.5, -0.75f64.sqrt()]);
    let (p, _) = profile(&row, &record, &probe)?;
    assert!(
        p["initial_angle_in_range"] == true
            && p["mount_changed"] == true
            && p["pose_verified"] == false
    );
    record["continuous"]["zone"] = json!({});
    assert!(profile(&row, &record, &probe).is_err());
    Ok(())
}
#[test]
fn markers_require_a_matching_clock_and_saved_pose() {
    let (row, mut record, mut probe) = fixture("behind");
    for (key, value) in [
        ("marker", json!(2.001)),
        ("view", json!("lead")),
        ("x", json!(761)),
        ("teeMM", json!(1)),
    ] {
        let mut changed = row.clone();
        changed[key] = value;
        assert!(profile(&changed, &record, &probe).is_err());
    }
    record["mountChanged"] = json!(true);
    assert!(profile(&row, &record, &probe).is_err());
    record["mountChanged"] = json!(false);
    probe["packets"][50] = probe["packets"][49].clone();
    assert!(profile(&row, &record, &probe).is_err());
    let (row, record, mut probe) = fixture("trail");
    probe["packets"] = json!((-130..60)
        .map(|i| json!({"pts":120000+i*500}))
        .collect::<Vec<_>>());
    assert!(profile(&row, &record, &probe).is_err());
}
#[test]
fn marker_selection_excludes_reviewed_and_teed_and_removes_names() -> Result<()> {
    let mut rows = VIEWS
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let mut row = fixture(v).0;
            row["id"] = json!(i);
            row
        })
        .collect::<Vec<_>>();
    let mut extra = rows[2].clone();
    extra["x"] = json!(340);
    extra["id"] = json!(3);
    rows.push(extra.clone());
    extra["id"] = json!(4);
    extra["club"] = json!("Driver");
    rows.push(extra);
    let inputs = |r: &Value| {
        let (_, s, p) = fixture(string(&r["view"])?);
        Ok((s, p))
    };
    let (profiles, summary) = select(&rows, &BTreeSet::from([3]), inputs)?;
    assert_eq!(summary["views"]["lead"]["available"], 1);
    assert_eq!(summary["views"]["lead"]["setup_px"], json!([640.5, 540.5]));
    assert_eq!(profiles["behind"]["rotation_deg"], -90);
    assert!(number(&profiles["trail"]["camera"]["eye"][0])? < 0.);
    assert!(!profiles.to_string().contains(".mov"));
    assert!(select(&rows, &BTreeSet::from([100]), inputs).is_err());
    Ok(())
}
fn recorded_fixture(view: &str) -> (Value, Value) {
    let (_, mut record, mut data) = fixture(view);
    record["capture"]["iso"] = json!(500);
    if view == "behind" {
        record["lensCM"] = json!(88);
        record["teeMM"] = json!(12);
        record["focalPixels"] = json!(1380);
        record["automatic"]["ballRaw"] = json!({"x":650,"y":230});
        record["alignment"] = json!({"targetRaw":{"x":12,"y":42}});
    } else {
        record["calibration"] = json!({"up":[0,1,0],"focal":690,"height":0.88,"tee":0.012,"k1":0,
            "ball":{"x":525,"y":444},"target":{"x":655,"y":352},"readout":0});
    }
    let stream = &mut data["streams"][0];
    stream["nb_frames"] = json!(4);
    stream["bit_rate"] = json!("71234567");
    stream["codec_tag_string"] = json!("avc1");
    stream["pix_fmt"] = json!("yuv420p");
    stream["profile"] = json!("High");
    stream["level"] = json!(52);
    data["packets"] =
        json!([0, 251, 501, 1002].map(|i| json!({"pts":i,"flags":if i==0{"K_"}else{"__"}})));
    (record, data)
}
#[test]
fn recorded_sensor_center_and_aim_before_display_rotation() -> Result<()> {
    for (view, x, y, rotation, heading) in [
        ("behind", 1300.5, 460.5, -90, "assumed_optical_heading"),
        ("trail", 1050.5, 888.5, 0, "saved_target"),
    ] {
        let (record, data) = recorded_fixture(view);
        let result = recorded::measure(view, &record, &data, None)?;
        let camera = &result["camera"];
        assert_eq!(number(&camera["focal"])?, 1380.);
        assert_eq!(result["rotation_deg"], rotation);
        assert!((number(&camera["eye"][2])? - 0.88).abs() < 1e-10);
        assert_eq!(result["setup_px"], json!([x, y]));
        assert_eq!(result["heading_source"], heading);
        assert!(result["readout_s"].is_null() && result["color_space"].is_null());
        assert_eq!(result["bit_rate"], 71234567);
        assert_eq!(result["app_target_bit_rate"], 72000000);
        let anchor = V::new(0.34, -0.78, RADIUS + 0.012);
        let (pose, mm) = sensor_pose(camera, anchor)?;
        assert!((pose.determinant() - 1.).abs() < 1e-10);
        assert!((mm * 1920. / 36. - 1380.).abs() < 1e-10);
        assert!(projected(camera, anchor, anchor, false)?
            .unwrap()
            .abs_diff_eq(P::new(x, y), 1e-8));
        let past = pose.transform_point3(V::Z);
        assert!(projected(camera, past, anchor, true)?.is_none());
        assert!(projected(camera, past, anchor, false).is_err());
    }
    let (mut record, data) = recorded_fixture("behind");
    record["configuredReadoutSeconds"] = json!(0.003);
    record["automatic"]["zone"]["targetLine"] =
        json!({"nearRaw":{"x":690,"y":230},"farRaw":{"x":595,"y":195}});
    let result = recorded::measure("behind", &record, &data, None)?;
    assert_eq!(result["heading_source"], "marked_floor_line");
    assert!(number(&result["yaw_deg"])?.abs() > 1e-5);
    assert_eq!(result["configured_readout_s"], 0.003);
    assert!(result["readout_s"].is_null());
    Ok(())
}
#[test]
fn recorded_packet_clock_uses_both_saved_references() -> Result<()> {
    let (mut record, data) = recorded_fixture("behind");
    let clock = [0., 251., 501., 1002.].map(|t| t / 60000.);
    record["clock"]["seconds"] = json!(clock);
    let m = recorded::measure("behind", &record, &data, Some(&clock.map(|t| t + 15.)))?;
    assert_eq!(m["pts"], json!([0, 251, 501, 1002]));
    assert_eq!(m["gap_after"], json!([2]));
    assert_eq!(m["keyframes"], json!([0]));
    assert_eq!(m["verified_clock"], true);
    assert!(recorded::measure("behind", &record, &data, Some(&[0., 1., 2., 3.])).is_err());
    record["clock"]["seconds"] = json!([0, 1, 2, 3]);
    assert!(recorded::measure("behind", &record, &data, Some(&clock)).is_err());
    Ok(())
}
#[test]
fn recorded_rejects_bad_formats_clocks_and_calibrations() {
    let (record, data) = recorded_fixture("behind");
    for (k, v) in [
        ("width", json!(960)),
        ("has_b_frames", json!(1)),
        ("side_data_list", json!([])),
    ] {
        let mut bad = data.clone();
        bad["streams"][0][k] = v;
        assert!(recorded::measure("behind", &record, &bad, None).is_err());
    }
    let (record, mut data) = recorded_fixture("trail");
    assert!(recorded::measure("lead", &record, &data, None).is_err());
    for (k, v) in [
        ("up", json!([0, 0, 0])),
        ("ball", json!({"x":455,"y":212})),
        ("tee", json!(0.2)),
        ("k1", json!(0.15)),
        ("readout", json!(0.04)),
    ] {
        let mut bad = record.clone();
        bad["calibration"][k] = v;
        assert!(recorded::measure("trail", &bad, &data, None).is_err());
    }
    for tick in [0, 1002] {
        data["packets"][2]["pts"] = json!(tick);
        assert!(recorded::measure("trail", &record, &data, None).is_err());
    }
    data["packets"][2]["pts"] = json!(501);
    data["packets"].as_array_mut().unwrap().pop();
    assert!(recorded::measure("trail", &record, &data, None).is_err());
}
#[test]
fn do_not_pool_recorded_camera_positions() -> Result<()> {
    let (record, data) = recorded_fixture("trail");
    let first = recorded::measure("trail", &record, &data, None)?;
    let mut second = first.clone();
    second["iso"] = json!(1250);
    second["exposure_s"] = json!(0.0012);
    let summary = recorded::summarize(&[first.clone(), second])?;
    assert_eq!(summary["interval_ticks"], json!({"251":2,"250":2,"501":2}));
    assert_eq!(summary["gaps"], 2);
    assert_eq!(summary["clips_with_gaps"], 2);
    assert_eq!(summary["frames"], 8);
    assert_eq!(list(&summary["exposure_iso_counts"])?.len(), 2);
    assert_eq!(summary["ranges"]["iso"], json!([500., 1250.]));
    assert!(summary.get("pts").is_none() && summary.get("camera").is_none());
    let (record, data) = recorded_fixture("behind");
    assert!(
        recorded::summarize(&[first, recorded::measure("behind", &record, &data, None)?]).is_err()
    );
    assert!(recorded::summarize(&[]).is_err());
    Ok(())
}
#[test]
fn shutter_duration_retains_packet_gaps() -> Result<()> {
    let mut input = json!({"pts":[0,250,501,1002,1252,1503],"timescale":60000,"exposure_s":0.000999,"readout_s":null,"last_rest":2});
    let rows = plan(&input, 2, 2, 1)?;
    assert_eq!(
        rows.iter()
            .map(|r| r["pts"].as_i64().unwrap())
            .collect::<Vec<_>>(),
        [0, 251, 752, 1002]
    );
    let left = number(&rows[1]["mid"])?;
    let right = number(&rows[2]["mid"])?;
    assert!(((right - left) / 240. - 501. / 60000.).abs() < 1e-10);
    assert_eq!((left + right) / 2., 324.);
    let span = |r: &Value| -> Result<f64> { Ok(number(&r["ticks"][8])? - number(&r["ticks"][0])?) };
    assert_eq!(list(&rows[0]["ticks"])?.len(), 9);
    input["readout_s"] = json!(-0.002);
    let rolling = plan(&input, 2, 2, 1)?;
    assert!(span(&rolling[0])? > span(&rows[0])?);
    assert_eq!(rolling[0]["ticks"][4], rows[0]["mid"]);
    Ok(())
}
