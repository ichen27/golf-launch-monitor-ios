use super::*;
fn examples() -> (Value, Value) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/measurement");
    (
        data::load(&folder.join("roster.json")).unwrap(),
        data::load(&folder.join("returns.json")).unwrap(),
    )
}
fn panel(doc: &Value, run: &Value) -> Value {
    score(doc, run, None, &[]).unwrap()["panels"][0].take()
}
#[test]
fn denominators_inclusive_thresholds_and_roster_digest() {
    let (doc, mut run) = examples();
    run["rows"].as_array_mut().unwrap().reverse();
    let report = score(&doc, &run, None, &[]).unwrap();
    assert_eq!(
        report["roster_sha256"],
        "b7aa36e7ca3b7a60d3f050782fc2ea61221f2e69ed4f90f56d02022a4a72bc27"
    );
    let p = &report["panels"][0];
    assert_eq!(p["strikes"], 2);
    assert_eq!(p["controls"]["n"], 1);
    assert_eq!(p["controls"]["known"], 0);
    let joint = &p["joint"];
    assert_eq!(joint["launch"]["passed"], 1);
    assert_eq!(joint["launch"]["no_read"], 1);
    assert_eq!(joint["launch"]["outside"], 0);
    assert_eq!(joint["launch"]["supported_passed"], 1);
    assert_eq!(joint["contact"]["missing_reference"], 1);
    assert_eq!(joint["contact"]["passed"], 1);
    assert_eq!(joint["contact"]["supported_reads"], 0);
    assert_eq!(joint["spin"]["supported_passed"], 0);
    assert_eq!(joint["spin"]["passed"], 1);
    assert_eq!(p["fields"]["axis_deg"]["paired"]["bias"], -2.);
    assert!(p["fields"]["club_mph"]["by_source"]["inferred"].is_object());
    run["rows"][2]["values"]["direction_deg"]["value"] = json!(1.501);
    assert_eq!(panel(&doc, &run)["joint"]["launch"]["outside"], 1);
    let mut encoded = String::new();
    canonical(&json!(["🟠", 1.0, 1e-7]), &mut encoded);
    assert_eq!(encoded, r#"["\ud83d\udfe0", 1.0, 1e-07]"#);
}
#[test]
fn partial_contact_optical_spin_and_derived_values() {
    let (mut doc, mut run) = examples();
    let values = &mut run["rows"][0]["values"];
    values.as_object_mut().unwrap().remove("height_mm");
    for key in ["axis_deg", "spin_rpm"] {
        values[key]["source"] = json!("optical");
    }
    for (k, x, y) in [("face_deg", -2, -3), ("path_deg", 3, 1)] {
        doc["rows"][0]["reference"][k] = json!(x);
        values[k] = json!({"value":y,"source":"image"});
    }
    let p = panel(&doc, &run);
    assert_eq!(p["joint"]["contact"]["no_read"], 1);
    assert_eq!(p["fields"]["lateral_mm"]["paired"]["n"], 1);
    assert_eq!(p["joint"]["spin"]["supported_passed"], 1);
    assert_eq!(p["fields"]["face_to_path_deg"]["paired"]["bias"], 1.);
    assert_eq!(
        p["fields"]["smash"]["paired"]["mae"],
        (103.0f64 / 82. - 100. / 80.).abs()
    );
    doc["rows"][0]["reference"]["club_mph"] = json!(0);
    assert_eq!(
        panel(&doc, &run)["fields"]["smash"]["paired"],
        json!({"n":0})
    );
}
#[test]
fn trigger_denominators_and_false_controls() {
    let (mut doc, mut run) = examples();
    doc["mode"] = json!("live");
    run["mode"] = json!("live");
    for (i, v) in [true, false, true].into_iter().enumerate() {
        run["rows"][i]["triggered"] = json!(v);
    }
    run["rows"][2]["values"] = run["rows"][0]["values"].clone();
    let p = panel(&doc, &run);
    assert_eq!(p["strike_triggers"], json!({"known":2,"triggered":1}));
    assert_eq!(p["controls"]["false_launch"], 1);
    assert_eq!(p["controls"]["false_spin"], 1);
    assert_eq!(p["fields"]["ball_mph"]["reads"], 1);
    run["rows"][0]["triggered"] = json!(false);
    assert!(score(&doc, &run, None, &[]).is_err());
}
#[test]
fn comparison_distinguishes_common_errors_from_coverage() {
    let (doc, run) = examples();
    let mut base = run.clone();
    base["run"] = json!("old");
    base["rows"][0]["values"]["ball_mph"]["value"] = json!(108);
    for (k, v) in doc["rows"][1]["reference"].as_object().unwrap() {
        base["rows"][1]["values"][k] = json!({"value":v,"source":"image"});
    }
    let p = &score(&doc, &run, Some(&base), &[]).unwrap()["panels"][0];
    let change = &p["fields"]["ball_mph"]["comparison"];
    assert_eq!(change["lost"], 1);
    assert_eq!(change["candidate_common"]["mae"], 3.);
    assert_eq!(change["baseline_common"]["mae"], 8.);
    assert_eq!(p["joint"]["launch"]["comparison"]["gained"], 1);
    assert_eq!(p["joint"]["launch"]["comparison"]["lost"], 1);
    assert!(score(&doc, &run, Some(&run), &[]).is_err());
}
#[test]
fn keep_groups_and_partial_cross_view_references_distinct() {
    let (mut doc, mut run) = examples();
    doc["rows"][1]["ball"] = json!("foam");
    doc["rows"][2]["view"] = json!("lead");
    run["rows"][2]["view"] = json!("lead");
    for by in [vec![], vec!["scene"]] {
        assert_eq!(
            score(&doc, &run, None, &by).unwrap()["panels"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }
    assert!(score(&doc, &run, None, &["shape"]).is_err());
    assert!(score(&doc, &run, None, &["scene", "scene"]).is_err());
    let (mut doc, mut run) = examples();
    let mut r = doc["rows"][0].clone();
    r["view"] = json!("close");
    r["reference"] = json!({"ball_mph":100.0});
    doc["rows"].as_array_mut().unwrap().push(r);
    let mut v = run["rows"][0].clone();
    v["view"] = json!("close");
    run["rows"].as_array_mut().unwrap().push(v);
    assert_eq!(
        score(&doc, &run, None, &[]).unwrap()["panels"][1]["joint"]["launch"]["references"],
        0
    );
    doc["rows"][3]["reference"]["ball_mph"] = json!(99);
    assert!(score(&doc, &run, None, &[])
        .unwrap_err()
        .to_string()
        .contains("ball_mph"));
    doc["rows"][3]["reference"] = json!({});
    doc["rows"][3]["club"] = json!("PW");
    assert!(score(&doc, &run, None, &[])
        .unwrap_err()
        .to_string()
        .contains("club"));
}
#[test]
fn invalid_rows_metadata_sources_and_projections() {
    let (mut doc, mut run) = examples();
    for (k, v) in [
        ("version", json!("2")),
        ("schema", json!(true)),
        ("stage", json!("saved")),
        ("mode", json!("live")),
        ("split", json!("test")),
    ] {
        let mut bad = run.clone();
        bad[k] = v;
        assert!(score(&doc, &bad, None, &[]).is_err());
    }
    for (k, v) in [
        ("view", json!("trail")),
        ("reason", json!("")),
        ("reference", json!({})),
        ("event_id", json!("b")),
    ] {
        let mut bad = run.clone();
        bad["rows"][2][k] = v;
        assert!(score(&doc, &bad, None, &[]).is_err());
    }
    let mut short = run.clone();
    short["rows"].as_array_mut().unwrap().pop();
    assert!(score(&doc, &short, None, &[]).is_err());
    for (k, v, tag) in [
        ("ball_mph", json!(-1), "image"),
        ("path_deg", json!(true), "image"),
        ("height_mm", Value::Null, "image"),
        ("lateral_mm", json!(2), "projected"),
        ("spin_rpm", json!(5000), "image"),
        ("face_deg", json!(0), "optical"),
        ("club_mph", json!(0), "derived"),
        ("smash", json!(1.2), "image"),
        ("edge_mm", json!(0), "image"),
    ] {
        run["rows"][1]["values"] = json!({(k):{"value":v,"source":tag}});
        assert!(score(&doc, &run, None, &[]).is_err(), "{k}");
    }
    run["rows"][1]["values"] = json!({"edge_mm":{"value":-8,"source":"projected"}});
    let p = panel(&doc, &run);
    assert_eq!(p["fields"]["edge_mm"]["reads"], 1);
    assert_eq!(p["fields"]["lateral_mm"]["reads"], 1);
    doc["rows"][2]["reference"]["club_mph"] = json!(12);
    assert!(score(&doc, &run, None, &[]).is_err());
}
