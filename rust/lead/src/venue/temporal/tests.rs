use super::*;
#[test]
fn native_freeze_preserves_the_first_submission() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    assert!(freeze(root).is_err());
    for key in ASSETS {
        let path = root.join(key);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, key)?;
    }
    freeze(root)?;
    verify_frozen(root)?;
    assert!(freeze(root).is_err());
    fs::write(root.join(ASSETS[1]), "substituted")?;
    assert!(verify_frozen(root).is_err());
    Ok(())
}
fn row(id: &str) -> Value {
    json!({"event_id":id,"family_id":"shared","club":"Driver","view":"behind","kind":"strike",
    "tee_mm":0,"detected":true,"extra":0,"frame_error":null,"duration_s":1.})
}
#[test]
fn simultaneous_attempt_and_family_counts() -> Result<()> {
    let mut rows = ["a", "b", "c", "d", "e"].map(row);
    rows[0]["frame_error"] = json!(-1);
    rows[1]["frame_error"] = json!(2);
    rows[1]["extra"] = json!(1);
    rows[2]["family_id"] = json!("other");
    rows[2]["detected"] = json!(false);
    rows[3]["kind"] = json!("practice");
    rows[3]["extra"] = json!(2);
    rows[4]["kind"] = json!("whiff");
    rows[4]["detected"] = json!(false);
    let report = summarize(&rows, "rendered", "test")?;
    let p = &report["by_view"]["behind"];
    assert_eq!(p["strikes"], 3);
    assert_eq!(p["detected"], 2);
    assert_eq!(p["false_triggers"], 4);
    assert_eq!(p["false_per_hour"], 2880.);
    assert_eq!(p["timing"]["within_one_rate"], 1. / 3.);
    assert_eq!(p["timing"]["mae"], 1.5);
    let f = &p["family_rates"]["all_strikes_detected"];
    assert_eq!(f["n"], 2);
    assert_eq!(f["k"], 1);
    assert!(number(&f["wilson95"][0])? < 0.5 && number(&f["wilson95"][1])? > 0.5);
    assert_eq!(p["family_rates"]["any_false_trigger"]["k"], 1);
    assert!(p["targets"]["timing_mae_frames"].is_null());
    assert!(p["fields"]["spin_rpm"]["mae"].is_null());
    Ok(())
}
#[test]
fn conditional_error_targets_and_position_counts() -> Result<()> {
    let reference = json!({"ball_mph":105,"elevation_deg":19,"direction_deg":-1,"spin_rpm":3200});
    let data = json!({"ball_mph":{"value":107,"source":"image"},"elevation_deg":{"value":17.5,"source":"image"},
        "direction_deg":{"value":-1,"source":"image"},"spin_rpm":{"value":3700,"source":"inferred"}});
    let mut a = row("a");
    a["reference"] = reference.clone();
    a["frame_error"] = json!(1);
    a["readings"] = data.clone();
    let mut b = a.clone();
    b["view"] = json!("trail");
    b["frame_error"] = json!(-1);
    b["readings"] = json!({"values":data});
    let mut c = row("b");
    c["family_id"] = json!("other");
    c["view"] = json!("trail");
    c["reference"] = reference;
    c["tee_mm"] = json!(35);
    c["detected"] = json!(false);
    let result = summarize(&[a, b, c], "rendered", "test")?;
    assert!(map(&result["by_view_club"]["behind"]["Driver"]["targets"])?
        .values()
        .all(|v| v == true));
    assert_eq!(result["by_club"]["Driver"]["events"], 2);
    assert_eq!(result["by_tee"]["ground"]["events"], 1);
    assert_eq!(result["by_tee"]["medium"]["missed"], 1);
    let t = &result["by_view"]["trail"];
    assert_eq!(t["launch"]["coverage"], 0.5);
    assert_eq!(t["targets"]["launch_coverage"], false);
    assert_eq!(t["fields"]["spin_rpm"]["mae"], 500.);
    assert!(t["targets"]["spin_rpm_mae"].is_null());
    assert_eq!(
        result["measurement"]["panels"][1]["joint"]["launch"]["no_read"],
        1
    );
    Ok(())
}
#[test]
fn no_archive_hour_rate_or_missing_data_pass() -> Result<()> {
    let mut r = row("x");
    r["kind"] = json!("control");
    r["duration_s"] = json!(3600);
    let report = summarize(std::slice::from_ref(&r), "rendered", "test")?;
    assert_eq!(report["overall"]["false_per_hour"], 1.);
    assert_eq!(report["overall"]["targets"]["false_per_hour"], false);
    assert!(report["overall"]["targets"]["recall"].is_null());
    let report = summarize(&[r], "replay", "dev")?;
    let p = &report["by_view"]["behind"];
    assert!(
        p["false_per_hour"].is_null()
            && p["targets"]["false_per_hour"].is_null()
            && p.get("family_rates").is_none()
    );
    Ok(())
}
#[test]
fn malformed_ambiguous_or_spurious_returns() {
    let invalid = |rows: &[Value]| assert!(summarize(rows, "rendered", "test").is_err());
    invalid(&[]);
    invalid(&[row("a"), row("a")]);
    let mut other = row("a");
    other["view"] = json!("lead");
    other["tee_mm"] = json!(1);
    invalid(&[row("a"), other]);
    for (k, v) in [
        ("tee_mm", json!(103)),
        ("detected", json!(1)),
        ("extra", json!(-1)),
        ("duration_s", json!(-1)),
        ("frame_error", json!("NaN")),
    ] {
        let mut r = row("a");
        r[k] = v;
        invalid(&[r]);
    }
    let mut r = row("a");
    r["detected"] = json!(false);
    r["frame_error"] = json!(0);
    invalid(&[r.clone()]);
    r["frame_error"] = Value::Null;
    r["readings"] = json!({"ball_mph":{"value":100,"source":"image"}});
    invalid(&[r]);
    let mut r = row("a");
    r["kind"] = json!("whiff");
    r["frame_error"] = json!(1);
    invalid(&[r]);
}
#[test]
fn early_alarm_accepted_count_and_rolling_pts() -> Result<()> {
    let alarms =
        [1, 12, 80].map(|t| json!({"trigger":t,"accepted":true,"frame":10.25,"reason":"accepted"}));
    let hit = match_alarms(&alarms, "strike", Some([10.; 2]), 1., None)?;
    assert_eq!(hit["extra"], 2);
    assert_eq!(hit["false_timing_accepts"], 2);
    assert_eq!(hit["frame_error"], 0.25);
    let strike = |a: &[Value]| match_alarms(a, "strike", Some([10., 11.]), 1., None);
    assert_eq!(strike(&alarms)?["frame_error"], 0.);
    assert_eq!(strike(&alarms[..1])?["detected"], false);
    let other = match_alarms(&alarms, "practice", None, 1., None)?;
    assert_eq!(other["extra"], 2);
    assert_eq!(other["false_timing_accepts"], 3);
    assert!(other["frame_error"].is_null());
    let times: Vec<_> = (0..20)
        .map(|i| (if i < 11 { i } else { i + 2 }) as f64 / HZ)
        .collect();
    let pt = match_alarms(&alarms[1..2], "strike", Some([10.; 2]), 1., Some(&times))?;
    assert!((number(&pt["frame_error"])? - 0.75).abs() < 1e-10);
    Ok(())
}
#[test]
fn frozen_scores_for_both_arms() -> Result<()> {
    let Some(dir) = std::env::var_os("LEAD_TEMPORAL") else {
        return Ok(());
    };
    let root = Path::new(&dir);
    let truth = root.join("provenance/real/truth.json");
    for split in ["dev", "test", "real"] {
        let report = score(root, split, Some(&truth))?;
        for (k, v) in map(&report)? {
            let saved = load(&root.join(format!("scores/{split}/{k}.json")))?;
            crate::venue::camera_study::compare(v, &saved, k)?;
        }
        eprintln!("matched both temporal arms on {split}");
    }
    Ok(())
}
