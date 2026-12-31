use super::*;

fn times(n: usize) -> Vec<f64> {
    (0..n).map(|i| i as f64 / 240.).collect()
}

fn example(portrait: bool, seed: u64) -> (Value, Value, P) {
    let mode = if portrait { "portrait" } else { "horizontal" };
    let mount = if portrait { "portrait" } else { "landscape" };
    let c = Camera::setup(mode, seed, 0.003, None).unwrap();
    let up = c.matrix.z_axis;
    let [x, y, _] = c.project(V::Z * RADIUS);
    let (a, b) = if portrait { (y, 539. - x) } else { (x, y) };
    let gravity = if portrait {
        [-up.y, up.x, up.z]
    } else {
        up.to_array()
    };
    let d = json!({"capture":{"fps":240,"width":1920,"height":1080,"exposure":0.001,"camera":"fixture"},
        "clock":{"seconds":times(120)},"club":"7 iron","teeMM":0,"focalPixels":2.*c.focal,"mount":mount,
        "viewpoint":station(mode).unwrap(),"upRaw":gravity,"alignment":{"ballRaw":{"x":a,"y":b}}});
    let cal = json!({"camera":"fixture","fps":240,"focalPixels":2.*c.focal,"mount":mount,
        "displaySize":[c.width*2,c.height*2],"timing":{"scanAxis":if portrait{"-x"}else{"+y"},
            "scanSeconds":0.003,"splitDifferenceUs":1},
        "alignment":{"eyeMeters":c.eye.to_array(),"rotation":c.matrix.transpose().to_cols_array_2d(),
           "fitRmsPx":0,"checkRmsPx":0,"checkLineDeg":0}});
    (d, cal, P::new(x, y))
}

#[test]
fn clock_must_be_contiguous_around_impact_only() {
    let t = times(192);
    let without = |i| {
        let mut x = t.clone();
        x.remove(i);
        x
    };
    assert_eq!(window(&t, 0.25), Ok(54));
    assert_eq!(window(&without(18), 0.25), Ok(53));
    let mut duplicate = t.clone();
    duplicate.push(*t.last().unwrap());
    for bad in [
        without(55),
        without(69),
        t.iter().map(|x| x * 1.03).collect(),
        duplicate,
        t.iter().map(|x| x + 0.5).collect(),
    ] {
        assert!(window(&bad, 0.25).is_err());
    }
    for bad in [0., f64::NAN, t[191]] {
        assert!(window(&t, bad).is_err());
    }
}

#[test]
fn movie_transform_and_pts_match_sidecar() {
    let t = times(20);
    let mut probe = json!({"streams":[{"width":1920,"height":1080,"side_data_list":[{"rotation":-90}]}],
        "frames":t.iter().map(|s|json!({"best_effort_timestamp_time":(s+1.).to_string()})).collect::<Vec<_>>()});
    verify_probe(&probe, &t, true).unwrap();
    assert!(verify_probe(&probe, &t, false).is_err());
    assert!(verify_probe(&probe, &t[..19], true).is_err());
    let mut rolled = t.clone();
    rolled.rotate_right(1);
    assert!(verify_probe(&probe, &rolled, true).is_err());
    probe["frames"][12]["best_effort_timestamp_time"] = json!("1.050021");
    assert!(verify_probe(&probe, &t, true).is_err());
}

fn address(meta: &Value) -> P {
    let point = |key: &str| P::from_array(serde_json::from_value(meta[key].clone()).unwrap());
    point("address") + point("offset")
}

#[test]
fn calibrated_views_and_club_picker() {
    for portrait in [false, true] {
        for seed in 889..929 {
            let (mut d, cal, ball) = example(portrait, seed);
            d["configuredReadoutSeconds"] = json!(0);
            for (label, key) in [
                ("7 iron", "7i"),
                ("3 wood", "3W"),
                ("SW 54°", "54°"),
                ("GW 50°", "GW"),
            ] {
                d["club"] = json!(label);
                let meta = inputs(&d, &cal).unwrap();
                assert_eq!(
                    meta["mode"],
                    if portrait { "portrait" } else { "horizontal" }
                );
                assert_eq!(meta["station"], d["viewpoint"]);
                assert_eq!(meta["club"], key);
                assert!(address(&meta).distance(ball) < 1e-9);
                assert_eq!(meta["scan"], 0.003);
            }
            d["club"] = json!("Driver");
            d["teeMM"] = json!(35);
            d["alignment"] = Value::Null;
            assert!(address(&inputs(&d, &cal).unwrap()).y < ball.y);
        }
    }
    for (label, key) in [
        ("9 hybrid", "9H"),
        ("6 wood", "6W"),
        ("SW 56°", "SW56°"),
        ("3 iron", "3i"),
        ("PW", "PW"),
    ] {
        assert_eq!(capture::club_name(label).unwrap(), key);
        assert_eq!(capture::native_club(key).unwrap(), label);
    }
}

#[test]
fn reject_relabelled_stations_and_invalid_calibration() {
    let (d, cal, _) = example(true, 889);
    let mut without = d.clone();
    without.as_object_mut().unwrap().remove("viewpoint");
    assert!(inputs(&without, &cal).is_err());
    for (field, value) in [
        ("viewpoint", Value::Null),
        ("viewpoint", json!("faceOn")),
        ("viewpoint", json!("rear")),
        ("teeMM", json!(20)),
        ("focalPixels", json!(500)),
        ("upRaw", json!([0, 1, 0])),
        ("club", json!("9 hybrid")),
        ("alignment", json!({"ballRaw":{"x":0,"y":0}})),
    ] {
        let mut wrong = d.clone();
        wrong[field] = value;
        assert!(inputs(&wrong, &cal).is_err(), "{field}");
    }
    let mut wrong = d.clone();
    wrong["capture"]["fps"] = json!(120);
    assert!(inputs(&wrong, &cal).is_err());
    for (field, value) in [
        ("/mount", json!("landscape")),
        ("/camera", json!("different")),
        ("/timing/scanSeconds", json!(-0.003)),
        ("/alignment/checkLineDeg", json!(2)),
        ("/alignment/rotation/0/0", json!(12)),
    ] {
        let mut bad = cal.clone();
        *bad.pointer_mut(field).unwrap() = value;
        assert!(inputs(&d, &bad).is_err(), "{field}");
    }
    for eye in [[0., -2.5, 0.9], [-2.5, 0., 0.9], [-1.86, 0.5, 0.89]] {
        let mut bad = cal.clone();
        bad["alignment"]["eyeMeters"] = json!(eye);
        assert!(inputs(&d, &bad).unwrap_err().contains("station"));
    }
}

#[test]
fn sensor_crop_orients_once() {
    let mut frame = vec![0; 1920 * 1080 * 3];
    for portrait in [false, true] {
        let (d, cal, _) = example(portrait, 889);
        let meta = inputs(&d, &cal).unwrap();
        let offset: [usize; 2] = serde_json::from_value(meta["offset"].clone()).unwrap();
        for (i, pixel) in frame.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let ramp = if portrait { 1079 - i / 1920 } else { i % 1920 };
            pixel.fill((ramp / 8) as u8);
        }
        let mut out = vec![];
        crop(&frame, portrait, offset, &mut out).unwrap();
        assert_eq!(out.len(), HEIGHT * WIDTH);
        for row in out.as_chunks::<WIDTH>().0 {
            for (x, &sample) in row.iter().enumerate() {
                assert_eq!(sample, ((x + offset[0]) / 4) as u8);
            }
        }
    }
}

#[test]
#[ignore = "requires ffmpeg with a MOV encoder and ffprobe"]
fn full_take_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let (mut d, cal, _) = example(false, 889);
    d["clock"]["seconds"] = json!(times(20));
    let write = |d: &Value| std::fs::write(dir.path().join("capture.json"), d.to_string()).unwrap();
    write(&d);
    let encoded = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=white:size=1920x1080:rate=240",
            "-frames:v",
            "20",
            "-codec:v",
            "mpeg4",
            "-threads",
            "2",
        ])
        .arg(dir.path().join("swing.mov"))
        .status()
        .unwrap();
    assert!(encoded.success());
    let (_, burst) = read_take(dir.path(), &cal, 8. / 240.).unwrap();
    assert_eq!(burst.len(), N * HEIGHT * WIDTH);
    assert!(burst.iter().all(|&y| y > 250));
    d["interrupted"] = json!(true);
    write(&d);
    assert!(capture::read_metadata(dir.path()).is_err());
}
