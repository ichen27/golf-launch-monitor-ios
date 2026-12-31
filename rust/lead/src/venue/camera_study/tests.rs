use super::*;
use calibration::{choose, correct, difference, features, guard};
fn model(fields: &[&str], bias: f64) -> Heads {
    fields
        .iter()
        .map(|&k| {
            (
                k.to_string(),
                serde_json::from_value(json!({
                    "center":[0.],"spread":[1.],"beta":[bias,0.],"scale":1.,"n":100,"penalty":5.
                }))
                .unwrap(),
            )
        })
        .collect()
}
fn value(x: f64) -> Value {
    json!({"value":x,"source":"image"})
}
#[test]
fn panel_assignment_and_mixed_roster() {
    let mut rows:Vec<_>=(0..550).map(|i|json!({"split":"train","version":VERSION,"family":i.to_string(),
        "id":i.to_string(),"seed":11_500_000+i,"grams":45.93,"group":if i<500{"strike"}else{"control"}})).collect();
    assert_eq!(paired::partition(&rows).unwrap(), (VERSION, "train"));
    assert_eq!(
        splits::paired_rows(&json!(rows), None).unwrap()[0]["split"],
        "train"
    );
    rows[549]["split"] = json!("test");
    assert!(paired::partition(&rows).is_err());
    assert!(splits::paired_rows(&json!(rows), None).is_err());
    assert!(training(Path::new("."), "test").is_err());
}
#[test]
fn robust_residual_and_identity() -> Result<()> {
    let sample = |x: f64, y: f64| Row {
        x: Some(vec![0., 1.]),
        values: json!({"ball_mph":value(x)}),
        reference: json!({"ball_mph":y}),
    };
    let mut train = vec![sample(95., 100.); 120];
    train[0] = sample(95., 15.);
    let dev = vec![sample(75., 80.); 100];
    let heads = choose(&train, &dev)?;
    let corrected = correct(&heads, dev[0].x.as_deref(), &dev[0].values)?;
    assert!((corrected["ball_mph"]["value"].as_f64().unwrap() - 80.).abs() < 0.001);
    assert_eq!(dev[0].values["ball_mph"]["value"], 75.);
    assert!(choose(&train, &vec![sample(80., 80.); 100])?.is_empty());
    assert!(choose(&train[..50], &dev)?.is_empty());
    Ok(())
}
#[test]
fn source_caps_and_joint_guard() -> Result<()> {
    let heads = model(&FIELDS, 2000.);
    let x = Some(&[1.][..]);
    let values = json!({"ball_mph":value(90.),"club_mph":{"value":64,"source":"inferred"},
        "spin_rpm":{"value":5000,"source":"optical"},"path_deg":{"value":2,"source":"unknown"}});
    assert_eq!(correct(&heads, x, &json!({}))?, json!({}));
    assert_eq!(correct(&heads, None, &values)?, values);
    let applied = correct(&heads, x, &values)?;
    assert_eq!(applied.as_object().unwrap().len(), 4);
    assert_eq!(applied["ball_mph"], value(98.));
    assert_eq!(applied["path_deg"]["source"], "unknown");
    for k in ["club_mph", "spin_rpm"] {
        assert_eq!(applied[k], values[k]);
    }
    assert_eq!(difference("axis_deg", 179., -179.), -2.);
    let mut heads = model(&["ball_mph"], 7.);
    let row = Row {
        x: Some(vec![0.]),
        values: json!({"ball_mph":value(100.),"elevation_deg":value(15.),"direction_deg":value(0.)}),
        reference: json!({"ball_mph":100.,"elevation_deg":15.,"direction_deg":0.}),
    };
    guard(&mut heads, &[row])?;
    assert!(heads.is_empty());
    Ok(())
}
#[test]
fn observation_integrity_and_station_guard() -> Result<()> {
    for i in [38, 39] {
        let mut station = vec![0; 128];
        station[i] = 1;
        assert!(features("behind", "7i", &json!({"station":station}), &json!({}))?.is_none());
    }
    assert!(features("behind", "7i", &json!({}), &json!({}))?.is_none());
    let a = features("trail", "7i", &json!({"track":[1,2]}), &json!({}))?;
    assert_eq!(
        a,
        features(
            "trail",
            "7i",
            &json!({"track":[1,2],"id":"other","truth":20,"seed":5}),
            &json!({})
        )?
    );
    for (raw, why) in [
        (json!({"id":"005"}), "response"),
        (json!({"track":[1]}), "observations"),
    ] {
        let err = observed(0, "Behind", &raw, &json!({"track":[2]}), &json!({}))
            .err()
            .unwrap();
        assert!(err.to_string().contains(why));
    }
    Ok(())
}
#[test]
fn intervals_use_keys_and_include_misses() -> Result<()> {
    let mut roster = json!({"rows":[]});
    let mut base = json!({"rows":[]});
    let mut candidate = json!({"rows":[]});
    for i in 0..4 {
        let mut row = json!({"event_id":i.to_string(),"view":"trail"});
        let mut truth = row.clone();
        truth["family_id"] = json!(i.to_string());
        truth["kind"] = json!("strike");
        truth["ball"] = json!("regulation");
        for k in FIELDS {
            truth["reference"][k] = json!(1.);
        }
        roster["rows"].as_array_mut().unwrap().push(truth);
        row["values"] = if i == 0 {
            json!({})
        } else {
            json!({"ball_mph":value(5.)})
        };
        base["rows"].as_array_mut().unwrap().push(row.clone());
        for k in FIELDS {
            row["values"][k] = value(1.);
        }
        candidate["rows"].as_array_mut().unwrap().insert(0, row);
    }
    let out = &intervals::compare(&roster, &base, &candidate)?["trail"];
    assert_eq!(
        out["joint_percentage_points"]["launch"],
        json!({"n":4,"change":100.,"ci95":[100.,100.]})
    );
    assert_eq!(out["mae_on_common"]["ball_mph"]["n"], 3);
    assert_eq!(out["mae_on_common"]["ball_mph"]["change"], -4.);
    roster["rows"][3]["family_id"] = json!("0");
    assert!(intervals::compare(&roster, &base, &candidate).is_err());
    Ok(())
}
#[test]
fn archived_camera_study() -> Result<()> {
    let Some(root) = std::env::var_os("LEAD_CAMERA_REPLAY") else {
        return Ok(());
    };
    verify(Path::new(&root))?;
    eprintln!("matched predeclared inputs, 24 selected calibration heads, 3300 returns, scores and intervals");
    Ok(())
}
