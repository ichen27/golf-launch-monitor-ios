use super::*;

#[test]
fn signed_outgoing_spin_incoming_only() -> Result<()> {
    let row = [
        12. / RADIUS,
        -4. / RADIUS,
        90.,
        -3. / RADIUS,
        2. / RADIUS,
        -75.,
    ];
    let mut calls = 0;
    let measured = evaluate_bounces(&[row], |v, w, s| {
        assert!(v.abs_diff_eq(V::new(12., 0., -4.), 1e-10));
        assert_eq!(w, -90. * V::Y);
        calls += 1;
        Ok((
            json!({"velocity":[-3.,0.,2.],"omega":[0.,75.,0.]}),
            json!({(s):[0.5,0.8,1.5]}),
        ))
    })?;
    assert_eq!(calls, 2);
    for k in ["Green", "Fairway"] {
        assert!(number(&measured[k]["rebound"]["velocity_error_mps"])?.abs() < 1e-8);
        assert!(number(&measured[k]["rebound"]["backspin_rpm"]["mae"])?.abs() < 1e-8);
        assert_eq!(measured[k]["rebound"]["backward_correct"], 1);
        assert!(measured[k]["standard"]["backspin_rpm"].is_null());
        assert_eq!(measured[k]["standard"]["backward_correct"], 0);
    }
    for rows in [vec![], vec![[0.; 6]], vec![[f64::NAN; 6]]] {
        assert!(evaluate_bounces(&rows, |_, _, _| unreachable!()).is_err());
    }
    let result = rolling_check(1.22)?;
    assert!((number(&result["initial_mps"])? - 1.837).abs() < 0.0005);
    assert!((number(&result["simulated_ft"])? - 4.385).abs() < 0.0005);
    assert!(number(&rolling_check(0.6)?["simulated_ft"])? > 4.385);
    Ok(())
}

#[test]
fn sparse_measurements_match_by_id_and_keep_failures() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path().join("sheets");
    templates(&folder)?;
    assert!(templates(&folder).is_err());
    assert!(score(&folder).is_err());
    let roster = folder.join("roster.csv");
    fs::write(&roster, "event_id,session_id\na,1\nb,1\nc,1\nd,2\n")?;
    let sheet = |name: &str, rows: &[(&str, &str, &str, &str)]| -> Result<()> {
        let mut w = csv::Writer::from_path(folder.join(format!("{name}.csv")))?;
        w.write_record(columns(false))?;
        for &(id, session, t, depth) in rows {
            let mut row = [""; 17];
            row[0] = id;
            row[1] = session;
            row[2] = t;
            row[6] = depth;
            w.write_record(row)?;
        }
        w.flush()?;
        Ok(())
    };
    sheet(
        "measured",
        &[
            ("a", "1", "3", "3"),
            ("b", "1", "", "2"),
            ("c", "1", "", "8"),
        ],
    )?;
    sheet(
        "predicted",
        &[
            ("b", "1", "", "6"),
            ("a", "1", "2", "1"),
            ("d", "2", "", "1"),
        ],
    )?;
    let result = score(&folder)?;
    assert_eq!(result["attempts"], 4);
    let fields = &result["fields"];
    let depth = &fields["depth_mm"];
    for (k, n) in [
        ("measured", 3),
        ("returned", 3),
        ("missing_predictions", 1),
        ("n", 2),
    ] {
        assert_eq!(depth[k], n);
    }
    assert_eq!(depth["bias"], 1.);
    assert_eq!(depth["mae"], 3.);
    assert_eq!(fields["entry_ms"]["bias"], -1.);
    for k in ["out_spin_rpm", "runout_m"] {
        assert!(fields[k]["mae"].is_null());
    }
    for row in [
        ("b", "2", "", ""),
        ("missing", "1", "", ""),
        ("b", "1", "", "-1"),
        ("b", "1", "", "NaN"),
    ] {
        sheet("predicted", &[row])?;
        assert!(score(&folder).is_err());
    }
    sheet("predicted", &[("b", "1", "", "1"); 2])?;
    assert!(score(&folder).is_err());
    Ok(())
}
#[test]
fn monitor_withholds_outcomes_and_counts_incomplete_rows() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("monitor.csv");
    fs::write(&file,"shot,golfer,club,ball_mps,launch_deg,backspin_rpm,sidespin_rpm,carry_m,total_m\n1,A,7-iron,32,18,4000,-110,80,95\n2,B,7-iron,36,17,4500,90,84,\n")?;
    let report = monitor::score_monitor(&file, |rows| {
        assert_eq!(rows, &[[32., 18., 4000., -110.]]);
        Ok(vec![[82., 92., 99.]])
    })?;
    assert_eq!(report["attempts"], 2);
    assert_eq!(report["scored"], 1);
    assert_eq!(report["standard"]["runout_yd"]["bias"], -5. / YARD);
    assert_eq!(report["rebound"]["runout_yd"]["bias"], 2. / YARD);
    fs::write(tmp.path().join("data_campaignA.csv"), "1,2,3,4,5,6")?;
    assert!(outdoor(tmp.path(), tmp.path())
        .unwrap_err()
        .to_string()
        .contains("campaign A"));
    Ok(())
}
#[test]
#[ignore = "requires DIMPLE_COURSE_ARC and BIBER_DATA"]
fn original_biber_campaigns() -> Result<()> {
    let result = outdoor(
        Path::new(&std::env::var("DIMPLE_COURSE_ARC")?),
        Path::new(&std::env::var("BIBER_DATA")?),
    )?;
    assert!((number(&result["launcher"]["simulated_yd"])? - 33.98).abs() < 0.005);
    assert_eq!(result["A"]["n"], 330);
    assert_eq!(result["B"]["n"], 693);
    let fairway = &result["B"]["Fairway"]["rebound"];
    assert!((number(&fairway["velocity_error_mps"])? - 2.87).abs() < 0.005);
    assert_eq!(fairway["backward_correct"], 16);
    assert!((number(&fairway["backspin_rpm"]["mae"])? - 740.).abs() < 0.5);
    Ok(())
}
