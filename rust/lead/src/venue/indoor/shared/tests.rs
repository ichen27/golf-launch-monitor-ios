use super::*;
#[test]
fn native_shot_before_cutoff() -> Result<()> {
    let shot = json!({"fps":240,"impact":324,"top":251,"velocity_mps":[36.7,12.44,1.86]});
    for tick in [4_usize, 251, 323, 324, 325, 336] {
        let t = tick.saturating_sub(324) as f64 / 240.;
        let on = flight(&shot, tick)?.unwrap();
        assert!(on.abs_diff_eq(
            V::new(1.86 * t, 36.7 * t, R + 12.44 * t - 4.905 * t * t),
            1e-10
        ));
    }
    for tick in [337, 592] {
        assert!(flight(&shot, tick)?.is_none())
    }
    let info = json!({"id":"fixture","frames":593,"impact":324,"fps":240});
    let layer = stage("Home", &info, &shot)?;
    assert!(layer.contains("337: \"invisible\""));
    assert!(layer.contains("336: ("));
    assert!(stage("Extra", &info, &shot).is_err());
    Ok(())
}
#[test]
fn untrusted_club_cache_rejected() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("samples.npy");
    let matrices = [DMat4::IDENTITY, DMat4::from_translation(V::Z)];
    write_gear(&path, &matrices)?;
    assert_eq!(validate_gear(&path, &matrices)?, 0.);
    assert!(validate_gear(&path, &[DMat4::IDENTITY; 2]).is_err());
    assert!(validate_gear(&path, &[DMat4::IDENTITY]).is_err());
    Ok(())
}
#[test]
fn original_shared_motion_and_relocation() -> Result<()> {
    let Some(root) = std::env::var_os("LEAD_INDOOR_STUDIES").map(PathBuf::from) else {
        return Ok(());
    };
    let src = root.join("shared-golfer-20261218");
    let rig = src.join("Rig");
    let matrices = equipment(&rig.join("Actor.usda"))?;
    let diff = validate_gear(&src.join("equipment.npy"), &matrices)?;
    eprintln!(
        "{} archived transforms, peak absolute error {diff}",
        matrices.len()
    );
    let out = tempfile::tempdir()?;
    rig::copy_tree(&rig, &out.path().join("Rig"))?;
    build(out.path(), &root.join("omni-four-20261218/Scenes"))?;
    let report = check(out.path())?;
    assert_eq!(report["frames_per_set"], 593);
    let original = load(&src.join("check.json"))?;
    assert_eq!(original["rig_id"], report["rig_id"]);
    let peak = bounds::compare(&report["bounds"], &original["bounds"])?;
    assert!(peak < 1e-5, "maximum posed mesh error {peak} m");
    eprintln!("27 meshes × 5 poses, peak difference {peak} m");
    let path = out.path().join("Home.usda");
    fs::write(&path, fs::read_to_string(&path)?.replace("337:", "341:"))?;
    assert!(check(out.path()).is_err());
    Ok(())
}
#[test]
fn hidden_ball_bank_contains_no_ball() {
    for pose in optics::trail() {
        let layer = review::room(pose, [960, 540], false, false).unwrap();
        assert!(layer.contains("def Camera \"Lens\"") && !layer.contains("Ball.usdc"));
    }
}
