use super::*;
const BASE: Estimate = [85., 23., 4., 62., 29., 3., 0., -1., 10., 5., 3000., 179.];
fn shot(i: u64) -> Value {
    json!({"shot":i,"status":"Paired","dimple":{"clip":i,"trackman_shot":i},
      "trackman":{"normalizedMeasurement":{"spinRate":1},"measurement":{"kind":"Measurement","id":format!("ref-{i}"),
        "time":"2026-06-22T01:15:00+00:00","ballSpeed":100.*0.44704,"launchAngle":18.,"launchDirection":-3.,
        "attackAngle":-4.,"impactOffset":-0.002,"spinRate":4000.,"spinAxisActual":-179.,
        "carryActual":130.*0.9144,"carrySideActual":-50.*0.9144}}})
}
fn archive(shots: Vec<Value>) -> Value {
    json!({"date":"2026-06-21","shots":shots})
}
fn prediction(i: u64) -> Value {
    json!({"id":format!("{i}-0"),"values":BASE})
}
#[test]
fn substitutions_coverage_and_counterfactual_landings() -> Result<()> {
    let mut alternate = BASE;
    alternate[10] = 3600.;
    alternate[11] = -177.;
    let mut p = prediction(1);
    p["shadow"] = json!(alternate);
    let mut missing = shot(3);
    missing["status"] = json!("No clip");
    missing["dimple"] = Value::Null;
    let mut incomplete = shot(4);
    incomplete["trackman"]["measurement"]["carryActual"] = Value::Null;
    let mut flag = shot(5);
    flag["status"] = json!("Clip estimate");
    let shots = archive(vec![
        shot(1),
        shot(2),
        missing,
        incomplete,
        flag,
        json!({"status":"After session"}),
    ]);
    let observed = [
        p,
        json!({"id":"2-0","values":null}),
        prediction(4),
        prediction(5),
    ];
    let input = pairs(&shots, &observed, false)?;
    assert_eq!(
        input.counts,
        json!({"attempts":5,"noClip":1,"incompleteReference":1,"noReadWithReference":1,"matched":2,"flaggedMatched":1,"historyAvailable":1})
    );
    let batch = panel(&input.reads);
    assert_eq!(batch[0], subset(&BASE));
    assert_eq!(batch[4], [85., 23., 4., 4000., 179.]);
    assert_eq!(batch[8], [85., 23., 4., 3000., -179.]);
    assert_eq!(batch[20], subset(&alternate));
    assert_eq!(batch[21], subset(&BASE));
    let fake = vec![[117_f64.hypot(46.), 117., -46.]; 22];
    let result = attribution(&input.reads, &batch, &fake)?;
    let table = &result["matched"]["errors"];
    assert!((table["phone"]["landingYd"].as_f64().unwrap() - 5.).abs() < 1e-9);
    assert_eq!(table["phone"]["axisDeg"], 2.);
    assert_eq!(table["historyBoth"]["spinRPM"], 700.);
    assert_eq!(
        result["unflagged"]["errors"]["historyRate"]["spinRPM"],
        400.
    );
    let replay = score(&input, [110., 120.], None, Path::new("."))?;
    for k in &METRICS[2..] {
        let part = GROUPS
            .iter()
            .map(|g| replay["matched"]["reductions"][g][k].as_f64().unwrap())
            .sum::<f64>();
        let e = &replay["matched"]["errors"];
        assert!(
            (part - e["phone"][k].as_f64().unwrap() + e["launch+rate+axis"][k].as_f64().unwrap())
                .abs()
                < 1e-8
        );
    }
    assert!(!replay.to_string().contains("ref-"));
    Ok(())
}
#[test]
fn require_complete_attempt_ledger_and_earlier_profiles() {
    assert!(pairs(&archive(vec![shot(1)]), &[], false).is_err());
    assert!(pairs(&archive(vec![shot(1), shot(1)]), &[prediction(1)], false).is_err());
    let mut row = prediction(1);
    row["shadow"] = json!(vec![1.; 12]);
    assert!(pairs(&archive(vec![shot(1)]), &[row], false).is_err());
    for (field, bad) in [
        ("id", json!("")),
        ("kind", json!("Normalized")),
        ("time", json!("2026-06-23T12:00:00Z")),
        ("time", json!("2026-06-21T12:00:00")),
        ("carrySideActual", json!(800.)),
    ] {
        let mut test = shot(1);
        test["trackman"]["measurement"][field] = bad;
        assert!(pairs(&archive(vec![test]), &[prediction(1)], false).is_err());
    }
    let study = json!({"session_day":"2026-04-05","folds":{"2026-03-19":{}},
        "session":{"settings":{"older_landing":INITIAL,"older_refit":INITIAL}}});
    assert!(profiles(&study, "2026-04-05".parse().unwrap(), [100.; 2]).is_err());
    assert_eq!(
        profiles(&study, "2026-04-06".parse().unwrap(), [100.; 2]).unwrap()[0],
        INITIAL
    );
    assert!(scales(&json!({"drag":74.,"lift":100.})).is_err());
}
#[test]
fn partial_motion_row_and_protected_fields() -> Result<()> {
    let mut motion = BASE;
    motion[7] = -4.;
    motion[8] = -2.;
    let mut alt = motion;
    alt[3] = 64.;
    alt[10] = 3700.;
    let row = json!({"id":"1-0","base":BASE,"prediction":{"support":3,"values":motion,"rangeEstimate":alt}});
    let mut partial = shot(2);
    partial["trackman"]["measurement"]["spinRate"] = Value::Null;
    let answers = archive(vec![shot(1), partial, shot(3)]);
    let input = pairs(
        &answers,
        &[
            row.clone(),
            json!({"id":"2-0","base":BASE}),
            json!({"id":"3-0"}),
        ],
        true,
    )?;
    let data = motion_score(&input, Some([100.; 2]))?;
    assert_eq!(data["coverage"]["noRead"], 1);
    let mae = &data["all"]["mae"];
    assert_eq!(mae["spin_rate_rpm"]["n"], 1);
    assert_eq!(mae["attack_angle_deg"]["n"], 2);
    assert_eq!(mae["attack_angle_deg"]["motionWins"], 1);
    assert_eq!(mae["spin_axis_actual_deg"]["baseline"], 2.);
    assert_eq!(mae["landing_miss_yd"]["n"], 2);
    assert_eq!(mae["face_angle_deg"]["n"], 0);
    for support in [json!(true), json!(2.0), json!(1), json!(6)] {
        let mut bad = row.clone();
        bad["prediction"]["support"] = support;
        assert!(pairs(&archive(vec![shot(1)]), &[bad], true).is_err());
    }
    for field in ["values", "rangeEstimate"] {
        let mut bad = row.clone();
        bad["prediction"][field][0] = json!(100.);
        assert!(pairs(&archive(vec![shot(1)]), &[bad], true).is_err());
    }
    Ok(())
}
