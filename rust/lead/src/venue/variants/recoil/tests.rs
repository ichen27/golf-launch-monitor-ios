use super::*;
#[test]
fn tee_origin_axis_and_camera_window() -> Result<()> {
    let positions = (0..500)
        .map(|i: usize| (V::new(40., 3., 15.) * (i.saturating_sub(IMPACT) as f64 / FPS)).to_array())
        .collect::<Vec<_>>();
    let shot = json!({"fps":240,"impact":324,"model":{"radius_m":RADIUS},"positions_m":positions,"position_axes":["forward","right","up"]});
    let origin = V::new(0.02, -0.8, 0.041335);
    let keys = ball_keys(origin, &shot)?;
    assert_eq!(keys.len(), 349);
    assert_eq!(keys[324], origin);
    assert!(keys[348].abs_diff_eq(origin + V::new(4., -0.3, 1.5), 1e-10));
    for (name, value) in [
        ("impact", json!(323)),
        ("fps", json!(120)),
        ("model", json!({"radius_m":0.04267})),
        ("position_axes", json!(["forward", "up", "right"])),
        ("positions_m", json!(&positions[..320])),
    ] {
        let mut bad = shot.clone();
        bad[name] = value;
        assert!(ball_keys(origin, &bad).is_err());
    }
    let mut bad = shot;
    bad["positions_m"][300][0] = json!(1.);
    assert!(ball_keys(origin, &bad).is_err());
    Ok(())
}
#[test]
fn failed_review_cleans_staging_and_allows_retry() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let package = tmp.path().join("package");
    fs::create_dir(&package)?;
    let out = tmp.path().join("review");
    assert!(review(&package, &package.join("new/child"), None).is_err());
    assert!(!package.join("new").exists());
    assert!(review(&package, &out, None).is_err());
    let bad = publish::<()>(&out, |dir| {
        fs::write(dir.join("temp.usda"), "bad")?;
        Err("rejected".into())
    });
    assert!(bad.is_err() && !out.exists());
    assert_eq!(fs::read_dir(tmp.path())?.count(), 1);
    publish(&out, |dir| Ok(fs::write(dir.join("final.usda"), "ok")?))?;
    assert!(publish(&out, |_| Ok(())).is_err());
    assert_eq!(fs::read_to_string(out.join("final.usda"))?, "ok");
    Ok(())
}

#[test]
#[ignore = "requires LEAD_PACKAGE and OpenUSD"]
fn sidecar_reopens_and_leaves_plan_unchanged() -> Result<()> {
    let package = std::path::PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap());
    let tmp = tempfile::tempdir()?;
    let out = tmp.path().join("review");
    let (hash, plan) = check::checked_plan(&package, check::Collection::Sweep)?;
    let row = &plan["shots"][0];
    let id = row["id"].as_str().unwrap();
    let receipt = review(&package, &out, Some(id))?;
    let delta = &receipt["results"][0];
    assert_eq!(receipt["review_only"], true);
    assert_eq!(receipt["results"].as_array().unwrap().len(), 1);
    assert!(number(&delta["before"]["post_tangent_error_mps"])? > 1.);
    assert!(number(&delta["after"]["post_tangent_error_mps"])? < 0.005);
    assert!(number(&delta["after"]["max_wrist_gap_mm"])? < 1.);
    assert!(number(&delta["after"]["min_sole_clearance_mm"])? >= 0.);
    assert_eq!(delta["response"]["coupling_ms"], 1);
    let file = out.join(format!("{id}.usdc"));
    let shot = read(&package.join(format!("Variants/{id}-flight.json")))?;
    let mut keys = ball_keys(
        stage(point(
            &read(&package.join("Release/Rig/shot.json"))?["ball_m"],
        )?) + V::Z * number(&row["tee_m"])?,
        &shot,
    )?;
    inspect::inspect(&file, row, &shot, Some((&keys, &hash)))?;
    keys[325] += V::X;
    assert!(inspect::inspect(&file, row, &shot, Some((&keys, &hash)))
        .unwrap_err()
        .to_string()
        .contains("ball path"));
    assert_eq!(
        (hash, plan),
        check::checked_plan(&package, check::Collection::Sweep)?
    );
    Ok(())
}
