use super::*;

fn fixture() -> (Value, Value) {
    let points = |v: Value| {
        JOINTS
            .map(|j| (j, v.clone()))
            .into_iter()
            .collect::<BTreeMap<_, _>>()
    };
    let truth = json!({"width":100,"height":200,"fps":240,"event":"demo","impact":2,"frames":vec![json!({"joints":points(json!([10,20]))});13]});
    let frames=(0..13).step_by(4).map(|i|json!({"frame":i,"t":i as f64/240.,"people":1,"joints":points(json!([0.105,0.1025,0.5]))})).collect::<Vec<_>>();
    (
        truth,
        json!({"width":100,"height":200,"hz":60,"decoded":13,"frames":frames}),
    )
}

#[test]
fn frame_selection_and_no_reads() -> Result<()> {
    let (mut t, mut p) = fixture();
    t["frames"][8]["joints"]["nose"] = json!([100, 20]);
    for (i, n) in [0, 2].into_iter().enumerate() {
        p["frames"][i]["people"] = json!(n);
        p["frames"][i]["joints"] = json!({});
    }
    p["frames"][2]["joints"]["leftElbow"] = json!([0, 0, 0.49]);
    p["frames"][3]["joints"]["rightWrist"] = json!([0.135, 0.1225, 0.9]);
    let s = score(&t, &p, 0.5)?;
    for (key, n) in [
        ("total", 4),
        ("fullyInFrame", 3),
        ("truncated", 1),
        ("visibleJoints", 51),
        ("readJoints", 24),
        ("fullReads", 1),
        ("lowConfidence", 1),
        ("noReads", 2),
        ("multiple", 1),
        ("noPose", 1),
    ] {
        assert_eq!(s[key], n, "{key}");
    }
    assert!((number(&s["meanErrorPx"])? - 5. / 24.).abs() < 1e-10);
    assert!((number(&s["joints"]["rightWrist"]["meanErrorPx"])? - 2.5).abs() < 1e-10);
    assert!(s["frames"][0]["meanErrorPx"].is_null());
    Ok(())
}
#[test]
fn paired_requires_same_opportunities() -> Result<()> {
    let (mut a, mut x) = fixture();
    let (mut b, mut y) = fixture();
    a["frames"][0]["joints"]["nose"] = json!([-1, 1]);
    b["frames"][4]["joints"]["nose"] = json!([10, 200]);
    x["frames"][2]["joints"]
        .as_object_mut()
        .unwrap()
        .remove("rightHip");
    y["frames"][2]["joints"]["leftKnee"] = json!([0.105, 0.1025, 0.1]);
    y["frames"][3]["joints"]["rightHip"] = json!([0.105, 0.1525, 0.9]);
    let s = paired((&a, &x), (&b, &y), 0.5)?;
    assert_eq!(s["visibleBoth"], 50);
    assert_eq!(s["readBoth"], 48);
    for side in ["first", "second"] {
        assert_eq!(s[side]["readJoints"], 49);
    }
    assert!(number(&s["firstMatchedMeanErrorPx"])?.abs() < 1e-10);
    assert!((number(&s["secondMatchedMeanErrorPx"])? - 10. / 48.).abs() < 1e-10);
    b["event"] = json!("another");
    assert!(paired((&a, &x), (&b, &y), 0.5).is_err());
    Ok(())
}

#[test]
fn reject_partial_and_misaligned() {
    let (mut t, p) = fixture();
    for (path, replacement) in [
        ("/decoded", json!(14)),
        ("/width", json!(200)),
        ("/frames/1/t", json!(0.2)),
        ("/frames/1/frame", json!(0)),
        ("/frames/1/people", json!(0)),
        ("/frames/0/joints/nose", json!([0.5, 0.5, 2])),
    ] {
        let mut invalid = p.clone();
        *invalid.pointer_mut(path).unwrap() = replacement;
        assert!(score(&t, &invalid, 0.5).is_err(), "{path}");
    }
    let mut short = p.clone();
    short["frames"].as_array_mut().unwrap().pop();
    assert!(score(&t, &short, 0.5).is_err());
    assert!(score(&t, &p, 0.).is_err());
    t["frames"][0]["joints"]
        .as_object_mut()
        .unwrap()
        .remove("nose");
    assert!(score(&t, &p, 0.5).is_err());
}
#[test]
#[ignore = "requires WHOLE_POSE_BIN (macOS Vision) and FFmpeg"]
fn portrait_metadata_and_cadence() -> Result<()> {
    let detector = std::env::var("WHOLE_POSE_BIN")?;
    let tmp = tempfile::tempdir()?;
    for args in [
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=black:size=640x360:rate=240",
            "-frames:v",
            "13",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "landscape.mp4",
        ][..],
        &[
            "-display_rotation:v:0",
            "-90",
            "-i",
            "landscape.mp4",
            "-c",
            "copy",
            "portrait.mov",
        ][..],
    ] {
        assert!(Command::new("ffmpeg")
            .current_dir(tmp.path())
            .args(["-v", "error"])
            .args(args)
            .status()?
            .success());
    }
    for (path, w, h) in [("landscape.mp4", 640, 360), ("portrait.mov", 360, 640)] {
        let out = Command::new(&detector)
            .arg(tmp.path().join(path))
            .output()?;
        assert!(out.status.success());
        let p: Value = serde_json::from_slice(&out.stdout)?;
        assert_eq!(p["width"], w);
        assert_eq!(p["height"], h);
        assert_eq!(p["decoded"], 13);
        assert_eq!(array(&p["frames"])?.len(), 4);
        for (i, f) in array(&p["frames"])?.iter().enumerate() {
            assert_eq!(f["frame"], i * 4);
            assert_eq!(f["people"], 0);
            assert_eq!(f["joints"], json!({}));
        }
    }
    Ok(())
}
