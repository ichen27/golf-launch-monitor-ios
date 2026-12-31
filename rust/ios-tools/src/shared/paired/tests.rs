use super::*;

fn observe(view: usize, raw: Value) -> Result<Observation> {
    let values = readings(POSITIONS[view], &raw)?;
    Ok(Observation { view, raw, values })
}

#[test]
fn launch_status_units_and_contact_origins() -> Result<()> {
    let shot = Some([120., 15., -5.]);
    for (truth, values, expected) in [
        (shot, json!([123., 13.5, -3.5]), "pass"),
        (shot, json!([124, 15, -5]), "outside"),
        (shot, json!([120, null, -5]), "no read"),
        (None, json!([null, null, null]), "quiet"),
        (None, json!([120, 15, -5]), "false launch"),
    ] {
        let raw = json!({"launch":{"mph":values[0],"elevation":values[1],"direction":values[2]}});
        assert_eq!(classify(truth, &readings("Trail", &raw)?), expected);
    }
    let lead = readings(
        "Lead",
        &json!({"speed_mps":44.704,"club_mps":22.352,"lateral_mm":8,"face_deg":1}),
    )?;
    assert!((lead[0].as_f64().unwrap() - 100.).abs() < 1e-12);
    assert!((lead[3].as_f64().unwrap() - 50.).abs() < 1e-12);
    assert!(lead[6].is_null() && lead[8].is_null());
    assert_eq!(delta("axis_deg", &json!(-179), &json!(179)), Some(2.));
    assert_eq!(delta("toe_mm", &Value::Null, &json!(0)), None);
    for obs in [
        observe(1, json!({"orientation":[2,3]}))?,
        observe(0, json!({"values":null}))?,
    ] {
        assert!(obs.values.iter().all(Value::is_null));
    }
    Ok(())
}
#[test]
fn label_free_projected_and_inferred_inputs() -> Result<()> {
    let mut r = json!({"face_deg":4,"lateral_mm":-3,"club_mps":32});
    let case = evidence(&observe(2, r.clone())?, 0)?;
    assert_eq!(case.source[6], "projected");
    assert_eq!(case.source[8], "projected");
    r["truth"] = json!({"club":"Driver"});
    r["spin_rpm"] = json!(3500);
    let other = evidence(&observe(2, r)?, 0)?;
    assert_eq!(case.encoded(), other.encoded());
    let mut r = json!({"club":{"speed":90,"count":8,"speedError":4,"path":0,"attack":1}});
    let trail = evidence(&observe(1, r.clone())?, 0)?;
    assert_eq!(trail.values[3], 90.);
    assert_eq!(trail.sigma[3], 4.);
    assert!(trail.values[4..].iter().all(|x| x.is_nan()));
    r["club"]["count"] = json!(2);
    assert!(evidence(&observe(1, r)?, 0)?.values[3].is_nan());
    let mut behind = json!({"station":vec![0;128],"values":(0..12).collect::<Vec<_>>()});
    behind["station"][56] = json!(1);
    assert_eq!(
        evidence(&observe(0, behind.clone())?, 0)?.source[3],
        "estimated"
    );
    behind["station"][39] = json!(1);
    assert_eq!(evidence(&observe(0, behind)?, 0)?.source[3], "inferred");
    assert!(evidence(&observe(0, json!({"station":null}))?, 0)?
        .values
        .iter()
        .all(|x| x.is_nan()));
    assert_eq!(club("7i"), 0);
    assert_eq!(club("5 Wood"), 3);
    assert_eq!(club("PW"), 9);
    Ok(())
}
#[test]
fn all_camera_attempts_and_common_spin_are_separate() -> Result<()> {
    let mut rows = vec![
        json!({"view":"Trail","status":"pass","ref_spin_rpm":4200,"ref_axis_deg":179,"error_axis_deg":2}),
        json!({"view":"Trail","status":"no read","ref_spin_rpm":4400,"ref_axis_deg":-5}),
        json!({"view":"Trail","status":"quiet","ref_spin_rpm":null}),
    ];
    let spins = Spins::from([
        (
            "camera".to_string(),
            vec![Some([4300., -179.]), None, Some([4200., 1.])],
        ),
        (
            "v1".to_string(),
            vec![Some([4400., 174.]), Some([5500., -5.]), None],
        ),
    ]);
    let report = spin_report(&mut rows, &spins);
    assert_eq!(report["Trail"]["camera"]["false_spin"], 1);
    assert_eq!(report["Trail"]["camera"]["common_mae"], json!([100., 2.]));
    assert_eq!(report["Trail"]["v1"]["common_passes"], 1);
    assert_eq!(report["Trail"]["v1"]["reads"], 2);
    assert_eq!(report["Trail"]["v1"]["common"], 1);
    assert!(report["Behind"]["v1"]["common_mae"].is_null());
    assert_eq!(summary(&rows)["Trail"]["counts"]["no read"], 1);
    assert_eq!(summary(&rows)["Trail"]["axis_deg"]["n"], 1);
    Ok(())
}
