use super::*;

fn fixture() -> (Value, Value) {
    (
        json!({"session":"fresh","lastDevelopmentDay":"2026-01-11","frozen":{},"attempts":{
        "first":{"mode":"portrait","status":"read","prediction":{"speed":113,"loft":15,"direction":-1.5,"axis":-179,"carry":164},"calibratedLanding":[161,5]},
        "second":{"mode":"portrait","status":"noClip"}}}),
        json!({"first":"one","second":"two"}),
    )
}
fn export(path: &Path, rows: &[(&str, &str, &str)]) {
    let mut out = csv::Writer::from_path(path).unwrap();
    out.write_record(
        [
            "session_id",
            "activity_date_et",
            "activity",
            "measurement_id",
            "reduced_accuracy",
            "player_dexterity",
        ]
        .into_iter()
        .chain(FIELDS),
    )
    .unwrap();
    for &(id, day, flag) in rows {
        out.write_record([
            "fresh",
            day,
            "Virtual range",
            id,
            flag,
            "Right",
            "110",
            "16",
            "0",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "179",
            "160",
            "",
        ])
        .unwrap();
    }
    out.flush().unwrap();
}
const DAY: &str = "2026-01-12";

#[test]
fn field_denominators_include_misses_and_flags() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("ref.csv");
    let (pred, links) = fixture();
    export(&csv, &[("one", DAY, ""), ("two", DAY, "")]);
    let report = score(&pred, &links, &csv).unwrap();
    let r = &report["stations"]["portrait"];
    for (key, n) in [
        ("attempts", 2),
        ("noReads", 1),
        ("launchEligible", 2),
        ("launchPassed", 1),
    ] {
        assert_eq!(r[key], n);
    }
    for (key, mae) in [("axis", 2.), ("calibrated_carry", 1.), ("carry", 4.)] {
        assert_eq!(r["errors"][key]["mae"], mae);
    }
    assert!(r["errors"].get("spin").is_none());
    export(&csv, &[("one", DAY, "flag"), ("two", DAY, "")]);
    let report = score(&pred, &links, &csv).unwrap();
    let r = &report["stations"]["portrait"];
    assert_eq!(r["attempts"], 2);
    assert_eq!(r["launchEligible"], 1);
    assert_eq!(r["flaggedOrUnsupported"], 1);
    assert_eq!(r["errors"], json!({}));
}

#[test]
fn reject_cherry_picking_repeats_and_old_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("ref.csv");
    let (pred, links) = fixture();
    export(&csv, &[("one", DAY, ""), ("two", DAY, "")]);
    for bad in [json!({"first":"one"}), json!({"first":"one","second":null})] {
        assert!(score(&pred, &bad, &csv).is_err());
    }
    for row in [("one", DAY, ""), ("two", "2026-01-11", "")] {
        export(&csv, &[("one", DAY, ""), row]);
        assert!(score(&pred, &links, &csv).is_err());
    }
    let ledger = dir.path().join("ledger.json");
    fs::write(&ledger, r#"{"attempts":[{"id":"a","id":"b"}]}"#).unwrap();
    assert!(read(&ledger).is_err());
}

#[test]
fn only_simultaneous_distinct_stations_can_share_measurements() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("ref.csv");
    let (mut pred, _) = fixture();
    let links = json!({"first":"one","second":"one"});
    export(&csv, &[("one", DAY, "")]);
    for synced in [false, true] {
        pred["simultaneous"] = json!(synced);
        assert!(score(&pred, &links, &csv).is_err());
    }
    pred["attempts"]["second"]["mode"] = json!("horizontal");
    pred["simultaneous"] = json!(false);
    assert!(score(&pred, &links, &csv).is_err());
    pred["simultaneous"] = json!(true);
    let r = score(&pred, &links, &csv).unwrap();
    assert_eq!(r["measurements"], 1);
    assert_eq!(r["stations"]["horizontal"]["noReads"], 1);
}

#[test]
fn blind_ledger_preserves_every_scheduled_attempt() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("ledger.json");
    let (mut plan, _) = fixture();
    let mut attempts = vec![];
    for i in 0..5 {
        let name = i.to_string();
        if i > 0 {
            let folder = dir.path().join(&name);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("swing.mov"), []).unwrap();
        }
        attempts.push(json!({"id":name,"mode":"portrait","folder":name,"impact":(i!=1).then_some(2.),"calibration":"setup.json"}));
    }
    plan["attempts"] = json!(attempts);
    fs::write(&ledger, plan.to_string()).unwrap();
    let mut counter = 0;
    let out = infer_with(&ledger, json!({}), |_, _, _| {
        counter += 1;
        match counter {
            1 => Err("bad clock".into()),
            2 => Ok(json!({"mode":"portrait","prediction":null})),
            _ => Ok(json!({"mode":"horizontal","prediction":null})),
        }
    })
    .unwrap();
    assert_eq!(counter, 3);
    for (i, status) in ["noClip", "noImpact", "invalid", "abstained", "invalid"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(out["attempts"][i.to_string()]["status"], status);
    }
}
