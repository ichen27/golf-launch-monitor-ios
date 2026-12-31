use super::super::{continuous::sensor_pose, RADIUS, V};
use super::*;

fn recording(view: &str) -> Value {
    json!({"pts":[0,250,501,1002,1252,1503],"timescale":60000,"fps":240,"exposure_s":0.000999,"iso":100,"readout_s":null,
        "rotation_deg":if view=="behind"{-90}else{0},"tee_m":0,"last_rest":2,"view":view,
        "camera":{"width":1920,"height":1080,"focal":1350,"eye":[-3,0,0.65],"matrix":[[0,1,0],[0,0,1],[1,0,0]]}})
}
#[test]
fn original_clocks_only_and_no_verified_pose_assumption() -> Result<()> {
    let mut p = recording("lead");
    p["source_view"] = json!("lead");
    p["development_only"] = json!(true);
    p["clock_source"] = json!("original_mov_pts");
    let check =
        |profile: &Value| capture_clock(&json!({"lead":profile}), &["lead"], 2, 2, 1, false);
    assert_eq!(check(&p)?.len(), 4);
    assert!(note("lead", &p).contains("unverified"));
    for (field, value) in [
        ("source_view", json!("trail")),
        ("clock_source", json!("proxy")),
        ("observed", json!(false)),
    ] {
        let mut bad = p.clone();
        bad[field] = value;
        assert!(check(&bad).is_err());
    }
    Ok(())
}
#[test]
fn export_strips_private_records_and_rejects_wrong_setups() -> Result<()> {
    let behind = recording("behind");
    let mut trail = recording("trail");
    trail["private"] = json!("recording");
    let mut lead = trail["camera"].clone();
    lead["width"] = json!(960);
    lead["height"] = json!(540);
    lead["focal"] = json!(736);
    let scenes = json!({"cameras":{"lead":lead}});
    let profiles = cameras(&behind, &trail, &scenes, 2, 2)?;
    assert!(profiles["trail"].get("private").is_none());
    assert_eq!(profiles["lead"]["observed"], false);
    assert_eq!(profiles["behind"]["observed"], true);
    assert_eq!(profiles["lead"]["camera"]["focal"], 1472.);
    assert_eq!(scenes["cameras"]["lead"]["width"], 960);
    trail["tee_m"] = json!(0.025);
    assert!(cameras(&behind, &trail, &scenes, 2, 2).is_err());
    for (k, value) in [
        ("pts", json!([0, 250, 250, 501])),
        ("exposure_s", json!(0)),
        ("readout_s", json!("nan")),
        ("last_rest", json!(-1)),
        ("timescale", json!(0)),
    ] {
        let mut changed = behind.clone();
        changed[k] = value;
        assert!(plan(&changed, 1, 1, 1).is_err());
    }
    assert!(plan(&behind, 4, 3, 1).is_err());
    trail["camera"]["matrix"] = json!([[-1, 0, 0], [0, -1, 0], [0, 0, -1]]);
    assert!(sensor_pose(&trail["camera"], V::ZERO).is_err());
    Ok(())
}

#[test]
fn visibility_timing_and_projection_must_agree() -> Result<()> {
    let profile = recording("trail");
    let camera = &profile["camera"];
    let anchor = V::new(0.01, -0.8, RADIUS);
    let mut rows = plan(&profile, 2, 2, 2)?;
    for (i, r) in rows.iter_mut().enumerate() {
        let p = anchor + V::X * (i.saturating_sub(1) as f64 / 8.);
        r["index"] = json!(i);
        r["ball_m"] = json!(p.to_array());
        r["uv"] = json!({"trail":projected(camera,p,anchor,false)?.unwrap().to_array()});
    }
    let mut render =
        json!({"sensor_wh":[1920,1080],"contact_tick":324,"views":["trail"],"records":rows});
    assert_eq!(validate_render(&render, &profile, "trail")?, 2);
    let mut bad = profile.clone();
    bad["exposure_s"] = json!(0.0005);
    assert!(validate_render(&render, &bad, "trail").is_err());
    bad = render.clone();
    bad["records"][2]["uv"]["trail"][1] = json!(4.);
    assert!(validate_render(&bad, &profile, "trail").is_err());
    bad = render.clone();
    bad["records"][0]["ticks"][1] = json!(0.);
    assert!(validate_render(&bad, &profile, "trail").is_err());
    let (pose, _) = sensor_pose(camera, anchor)?;
    render["records"][3]["ball_m"] = json!(pose.transform_point3(V::Z).to_array());
    render["records"][3]["ball_enabled"] = json!(false);
    render["records"][3]["uv"]["trail"] = Value::Null;
    assert_eq!(validate_render(&render, &profile, "trail")?, 2);
    render["records"][3]["uv"]["trail"] = json!([0, 0]);
    assert!(validate_render(&render, &profile, "trail").is_err());
    render["records"][3]["ball_enabled"] = json!(true);
    assert!(validate_render(&render, &profile, "trail").is_err());
    render["records"][3]["uv"]["trail"] = Value::Null;
    assert_eq!(validate_render(&render, &profile, "trail")?, 2);
    assert!(check::require_receipt(&render).is_err());
    Ok(())
}

#[test]
fn packet_audit_forbids_resampling_and_wrong_display_rotation() -> Result<()> {
    let stream = json!({"codec_name":"h264","width":1920,"height":1080,"has_b_frames":0,"pix_fmt":"yuv420p","time_base":"1/60000","side_data_list":[{"rotation":-90}]});
    let pts = [0, 250, 751];
    let data = json!({"streams":[stream],"packets":pts.map(|t|json!({"pts":t,"flags":if t==0{"K_"}else{"__"}}))});
    assert_eq!(
        audit_stream(&data, "behind", &pts)?["gaps_after"],
        json!([1])
    );
    assert!(audit_stream(&data, "trail", &pts).is_err());
    assert!(audit_stream(&data, "behind", &[0, 250, 500]).is_err());
    let probe = json!({"streams":[stream],"packets":(["1.0","1.0125","1.004167"].map(|t|json!({"pts_time":t})))});
    let expected = [2., 2. + 1. / 240., 2. + 3. / 240.];
    let actual = crops::clock(&probe, &expected)?;
    assert!((actual[2] - 3. / 240.).abs() < 1e-10);
    for bad in [
        vec![0., 1. / 240., 2. / 240.],
        vec![0., 1. / 240.],
        vec![0., 0., 3. / 240.],
        vec![0., 3. / 240., 1. / 240.],
        vec![0., 1. / 240., f64::NAN],
    ] {
        assert!(crops::clock(&probe, &bad).is_err());
    }
    Ok(())
}

#[test]
fn crop_box_uses_address_and_rotates_portrait_once() -> Result<()> {
    for (view, setup, side, target) in [
        ("behind", P::new(652., 215.), 300, P::new(96., 108.)),
        ("trail", P::new(569.5, 333.), 384, P::new(90., 114.)),
    ] {
        let bounds = crops::crop_box(view, setup)?;
        let [x, y, w] = bounds;
        assert_eq!([x % 2, y % 2, w], [0, 0, side]);
        let q = (setup * 2. + 1. - P::new(x as f64, y as f64)) * 192. / w as f64 - 0.5;
        let rotated = if view == "behind" {
            P::new(191. - q.y, q.x)
        } else {
            q
        };
        assert!(rotated.abs_diff_eq(target, 0.7));
        let mut image = Frame::blank([1920, 1080], [0; 3]);
        image.rect(x, y, 8, 8, [20, 40, 60]);
        let mut out = Vec::new();
        crops::append(&image, bounds, view == "behind", &mut out);
        let first = if view == "behind" { 191 * 3 } else { 0 };
        assert_eq!(&out[first..first + 3], &[20, 40, 60]);
        assert_eq!(out.len(), 192 * 192 * 3);
    }
    for (view, x, y) in [
        ("lead", 640., 270.),
        ("trail", 2., 3.),
        ("behind", 960., 539.),
    ] {
        assert!(crops::crop_box(view, P::new(x, y)).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "requires LEAD_PACKAGE and December 19 camera study"]
fn original_three_encoded_movies_and_93_packet_clocks() -> Result<()> {
    let root = super::super::tests::expansion().join("../../phone-capture-1219/v1");
    let profiles = read(&root.join("provenance/profile-verified.json"))?;
    let mut total = 0;
    for view in VIEWS {
        let dir = root.join(view);
        let capture = read(&dir.join("complete.json"))?;
        let record = read(&dir.join("report.json"))?;
        // This older experiment predates coupled-7i-1. Read its geometry
        // for comparison, but do not accept its manifest for a new export.
        assert!(check::require_receipt(&capture["scene"]).is_err());
        assert_eq!(validate_render(&capture, &profiles[view], view)?, 128);
        let movie = dir.join(format!("{view}.mov"));
        let stamps = serde_json::from_value::<Vec<i64>>(read(&dir.join("clock.json"))?)?;
        let summary = audit_movie(&movie, view, &stamps)?;
        for (k, v) in summary.as_object().unwrap() {
            super::super::compare(v, &record[k], &format!("{view}/{k}"));
        }
        let center = P::from_array(serde_json::from_value(
            capture["records"][0]["uv"][view].clone(),
        )?);
        let image = Frame::read(&dir.join("sensor-start.png"))?;
        let expected = &record["response"];
        let actual = response::fit_response(&image, center, &expected["target"])?;
        for key in ["blur_sigma_px", "detail_gain"] {
            assert!((number(&actual[key])? - number(&expected[key])?).abs() < 0.001);
        }
        for key in ["edge_width_px", "radius_px"] {
            let (a, b) = (
                number(&actual["source"][key])?,
                number(&expected["source"][key])?,
            );
            assert!((a - b).abs() < 0.001, "{view} {key} {a} vs {b}");
        }
        if view == "lead" {
            assert_eq!(
                fs::metadata(dir.join("frames.gray"))?.len(),
                960 * 540 * 176
            );
            continue;
        }
        let setup = (center - 0.5) / 2.;
        let times = stamps
            .iter()
            .map(|&t| t as f64 / 60_000.)
            .collect::<Vec<_>>();
        let (pixels, clock) = crops::decode(&movie, view, setup, &times)?;
        let mut data = crate::npz::Reader::open(&dir.join("recorded.npz"))?;
        let (shape, archived) = data.bytes("pixels")?;
        assert_eq!(shape, [176, 192, 192, 3]);
        assert_eq!(data.floats("times")?, clock);
        let changed = pixels.iter().zip(&archived).filter(|(a, b)| a != b).count();
        eprintln!(
            "{view} encoded crop channels changed {changed}/{}",
            pixels.len()
        );
        assert_eq!(changed, 0);
        let mut clips = Vec::new();
        for entry in fs::read_dir(root.join("profiles"))? {
            let path = entry?.path();
            if path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix(&format!("{view}-")))
                .and_then(|s| s.parse::<usize>().ok())
                .is_some()
            {
                clips.push(read(&path)?);
            }
        }
        total += clips.len();
        let mut measured = recorded::summarize(&clips)?;
        let mut archived = read(&root.join(format!("profiles/{view}.json")))?;
        for summary in [&mut measured, &mut archived] {
            summary["configured_readouts"]
                .as_array_mut()
                .unwrap()
                .sort_by_key(Value::to_string);
        }
        super::super::compare(&measured, &archived, view);
    }
    assert_eq!(total, 93);
    Ok(())
}
