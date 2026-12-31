use super::*;
use score::*;
pub(super) fn read(name: &str) -> Result<Value> {
    serde_json::from_slice(
        &fs::read(Path::new("../../examples/impact-views").join(name)).map_err(err)?,
    )
    .map_err(err)
}
pub(super) fn equal(a: &Value, b: &Value, path: &str) {
    match b {
        Value::Object(map) => {
            assert_eq!(a.as_object().unwrap().len(), map.len(), "{path}");
            for (k, v) in map {
                equal(&a[k], v, &format!("{path}/{k}"));
            }
        }
        Value::Array(v) => {
            assert_eq!(a.as_array().unwrap().len(), v.len(), "{path}");
            for (i, item) in v.iter().enumerate() {
                equal(&a[i], item, &format!("{path}/{i}"));
            }
        }
        Value::Number(_) => assert!(
            (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-8,
            "{path} {a} != {b}"
        ),
        _ => assert_eq!(a, b, "{path}"),
    }
}
#[test]
fn both_published_panels_all_fields_and_twists() -> Result<()> {
    for repeat in [false, true] {
        let p = if repeat { "repeat-" } else { "" };
        let mut rows = read(&format!("{p}rows.json"))?;
        let values = rows.as_array_mut().unwrap();
        for (j, row) in values.iter().enumerate() {
            let (mut swing, spec) = trial(j as u32 + if repeat { 52 } else { 0 })?;
            for (k, v) in spec.as_object().unwrap() {
                equal(v, &row["truth"][k], k);
            }
            if spec["miss"] == true {
                assert_eq!(swing.pose(0.01).ball, swing.origin);
                continue;
            }
            let hit = swing.pose(0.);
            let point = hit.face.transpose() * (hit.ball - hit.head);
            assert!(
                (point
                    - V::new(
                        swing.radius,
                        num(&spec["side"])? / 1000.,
                        num(&spec["height"])? / 1000.
                    ))
                .length()
                    < 1e-9
            );
            let before = swing.pose(-0.001).face;
            let after = swing.pose(0.005).face;
            assert!(swing.twist.length() > 0.);
            swing.twist = V::ZERO;
            assert_eq!(before, swing.pose(-0.001).face);
            assert!(!(after - swing.pose(0.005).face).abs_diff_eq(M::ZERO, 1e-4));
        }
        equal(
            &score(values, repeat)?,
            &read(&format!("{p}summary.json"))?,
            p,
        );
        assert!(score(values, !repeat).is_err());
        values[0]["views"]["shutter"]["exposure"] = values[0]["views"]["range"]["exposure"].clone();
        assert!(score(values, repeat).unwrap_err().contains("shutter"));
    }
    Ok(())
}
#[test]
fn inverse_camera_and_cue_abstention() -> Result<()> {
    for i in [0, 1] {
        let (s, t) = trial(i)?;
        let mut optics = None;
        for view in VIEWS {
            let (cam, cal) = setup(mount(view)?, &s, &mut Rng::new(17))?;
            let settings = (cam.focal, cam.readout);
            assert_eq!(*optics.get_or_insert(settings), settings);
            let cfg = rotation_setup(
                &json!({"calibration":cal,"club":if i==0{"Driver"}else{"7 iron"}}),
                &json!({"launch":{"mph":110,"impactSeconds":0.15},"times":[]}),
            )?;
            let matrix: [[f64; 3]; 3] =
                serde_json::from_value(cfg["rotation"].clone()).map_err(err)?;
            assert!(cam
                .matrix
                .abs_diff_eq(M::from_cols_array_2d(&matrix), 1e-10));
            for (j, v) in cam.project(s.origin).iter().take(2).enumerate() {
                assert!((v - 2. * num(&cfg["ball"][j])? - 0.5).abs() < 1e-9);
            }
            assert!((num(&cfg["height_above_tee"])? - cam.eye.z + num(&t["tee"])?).abs() < 1e-9);
            assert_eq!(cfg["wood"], i == 0);
            assert!((camera_azimuth(&cfg)? - mount(view)?[1]).abs() < 1e-8);
        }
    }
    assert!((lateral_mm(&json!([2, 0, 6, 0]), 60.).unwrap() + 8.).abs() < 1e-12);
    assert!(lateral_mm(&Value::Null, 15.).is_none());
    assert!(lateral_mm(&json!([0, 0, 0, 0]), 90.).is_none());
    assert!(lateral_mm(&json!([1, 2, null, 4]), 0.).is_none());
    Ok(())
}

#[test]
fn horizontal_mounts_paths_and_missing_models() -> Result<()> {
    use horizontal::*;
    let (s, t) = trial(104)?;
    for (name, x, y) in [("mild", 1.65, 0.6), ("across", 1.45, 0.7)] {
        let (cam, _) = setup(mount(name)?, &s, &mut Rng::new(1))?;
        assert!(cam.eye.abs_diff_eq(V::new(-x, y, 0.89), 1e-10));
    }
    assert_eq!(mount("close")?[0], mount("across")?[0]);
    let camera = |name| detail(&s, t["seed"].as_u64().unwrap(), mount(name)?, 0.001);
    let old = camera("range")?;
    let near = camera("across")?;
    assert!(near.0 > old.0 && near.2 > old.2 && !near.3);
    for (text, status) in [
        ("Experimental club model unavailable.", "model_unavailable"),
        ("Club model unavailable.", "model_unavailable"),
        ("No clear clubhead path. Try brighter lighting.", "no_path"),
    ] {
        assert_eq!(
            compact(&json!({"launch":{},"clubError":text}))?["club_status"],
            status
        );
    }
    assert!(compact(&json!({"launch":{},"clubError":"unknown"})).is_err());
    let mut archive = read("horizontal.json")?;
    let rows = archive.as_array_mut().unwrap();
    let summary = horizontal::score(rows)?;
    let mut unavailable = 0;
    for (k, count) in MOUNTS.into_iter().zip([11, 9, 7, 4, 9, 8]) {
        let r = &summary[k];
        assert_eq!(r["paths"], count);
        assert_eq!(r["strikes"], 24);
        assert_eq!(r["whiffs"], 2);
        for f in ["false_launch", "front", "optical"] {
            assert_eq!(r[f], 0);
        }
        unavailable += r["model_unavailable"].as_u64().unwrap();
        assert_eq!(
            num(&r["both"])?,
            num(&summary["range"]["both"])? + num(&r["gained"])? - num(&r["lost"])?
        );
    }
    assert_eq!(unavailable, 16);
    assert!(horizontal::score(&rows[1..]).is_err());
    rows[0]["views"].as_object_mut().unwrap().remove("close");
    assert!(horizontal::score(rows).is_err());
    Ok(())
}
#[test]
fn all_attempts_and_center_on_paired_rows() -> Result<()> {
    let (_, mut t) = trial(0)?;
    t["shot"][4] = json!(179);
    assert_eq!(errors(&t, &json!({"spin":{"axisDegrees":-178}}))?[9], 3.);
    let p = json!({"launch":{"mph":t["shot"][0],"elevation":t["shot"][1],"direction":t["shot"][2]},"motion":null});
    let data = [p, json!({"motion":null})].map(|p| json!({"truth":t,"views":{"range":p}}));
    let rows = data.each_ref();
    let e = rows
        .iter()
        .map(|r| errors(&t, &r["views"]["range"]))
        .collect::<Result<Vec<_>>>()?;
    let m = panel(&rows, "range", &e)?;
    for (k, v) in [
        ("strikes", 2),
        ("launch", 1),
        ("pass_launch", 1),
        ("pass_with_delivery", 0),
    ] {
        assert_eq!(m[k], v);
    }
    assert!(m["mae"][9].is_null());
    let data = [
        (10, 4, json!([7, 3])),
        (1, 1, Value::Null),
        (2, 3, json!([10, 2])),
    ]
    .map(|(s, h, p)| json!({"truth":{"side":s,"height":h},"views":{"range":{"pose_mm":p}}}));
    let rows = data.each_ref();
    let stats = pose(&rows, "range")?;
    assert_eq!(stats["n"], 2);
    assert_eq!(stats["mae_mm"], json!([5.5, 1.]));
    assert_eq!(stats["center_mae_same_mm"], json!([6., 3.5]));
    assert_eq!(stats["within_5mm_both"], 1);
    assert_eq!(pose(&rows[1..2], "range")?["mae_mm"], json!([null, null]));
    let tmp = tempfile::tempdir().map_err(err)?;
    let root = tmp.path();
    assert!(collect(root, 1, false).is_err());
    for dir in ["answers", "predictions", "features"] {
        fs::create_dir(root.join(dir)).map_err(err)?;
        for v in VIEWS {
            let obj = match dir {
                "features" => json!({"motion":null,"pose_mm":null}),
                "answers" => json!({"id":v,"exposure":0.0007,"dim":false}),
                _ => json!({}),
            };
            fs::write(
                root.join(dir).join(format!("0000-{v}.json")),
                obj.to_string(),
            )
            .map_err(err)?;
        }
    }
    assert!(collect(root, 1, false).unwrap_err().contains("pair"));
    Ok(())
}
