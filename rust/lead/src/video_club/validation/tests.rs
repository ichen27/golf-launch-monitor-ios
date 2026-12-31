use super::*;
#[test]
fn manifest_rejects_missing_and_duplicate_ids() -> Result<()> {
    let root = tempfile::tempdir().map_err(error)?;
    let dir = root.path();
    fs::create_dir(dir.join("animated")).map_err(error)?;
    fs::write(dir.join("animated/demo.usdc"), []).map_err(error)?;
    for row in ["", "other\n", "demo\ndemo\n"] {
        fs::write(dir.join("index.csv"), format!("id\n{row}")).map_err(error)?;
        assert!(manifest(dir).unwrap_err().contains("ID set"));
    }
    for y in [-1., 1.01, f64::NAN] {
        assert!(stage::rigid(M::from_diagonal(V::new(1., y, 1.))).is_err());
    }
    Ok(())
}
#[test]
fn moving_shaft_classifies_handle_and_distal_crossings() {
    for group in [0, 2] {
        let mut report = Crossings::default();
        for (i, z) in [0.064, -0.31, -1., -0.12].into_iter().enumerate() {
            let axes = M::from_rotation_y([15_f64, 40., 80., 90.][i].to_radians());
            let center = V::new(1., 0.8, 2.);
            let world = [[-0.02, -0.02], [0.02, -0.02], [0., 0.02]]
                .map(|[x, y]| center + axes * V::new(if i == 3 { x + 0.1 } else { x }, y, z));
            report.observe(
                i,
                &world,
                &[([0, 1, 2], group)],
                (center, axes),
                -0.85,
                0.10,
            );
        }
        let v = report.report();
        assert_eq!(v["handle_indices"], "0");
        assert_eq!(v["exposed_indices"], "1");
        assert_eq!(v["distal_indices"], if group == 2 { "1" } else { "0 1" });
        assert_eq!(v["crossing_keys"], 2);
    }
}
#[test]
fn sparse_skeleton_channel_rejected() -> Result<()> {
    let roots = [0., 0.02, 0.03, 0.04].map(|v| v * V::X);
    let world = [0_f64, 10., 20., 40.].map(|x| [M::from_rotation_y(x.to_radians()); 21]);
    let xyz = std::array::from_fn::<_, 4, _>(|i| rig::positions(roots[i], &world[i]));
    let source = rig::output::stage(30., &world, &xyz, &world.each_ref().map(rig::local), &roots)?;
    let r =
        json!({"frames":4,"fps":30.,"source_start":10,"source_end":13,"top_key":1,"impact_key":2});
    let pose = stage::decode(&source, &r, false)?;
    for (p, q) in pose.points.iter().flatten().zip(xyz.iter().flatten()) {
        assert!(p.abs_diff_eq(*q, 1e-6));
    }
    let sample = source
        .lines()
        .find(|l| l.trim_start().starts_with("2: "))
        .unwrap();
    let broken = source.replacen(sample, "", 1);
    assert!(stage::decode(&broken, &r, false)
        .err()
        .is_some_and(|s| s.contains("sparse skeleton channel")));
    Ok(())
}
#[test]
#[ignore = "requires the archived 142 paired motions and native usdcat"]
fn archived_validation() -> Result<()> {
    let (root, labels) = rig::pose::archive()?;
    let dir = root.parent().unwrap().join("video-clubs-20261218");
    let original = read_csv(&dir.join("checks/validation.csv"))?;
    let tmp = tempfile::tempdir().map_err(error)?;
    let summary = validate(&dir, &labels.join("proof/Motion"), tmp.path())?;
    let after = read_csv(&tmp.path().join("validation.csv"))?;
    assert!(summary.contains("9823 authored keys"));
    assert_eq!(after.len(), 142);
    let mut mismatched = BTreeMap::<String, usize>::new();
    for (v, w) in after.iter().zip(&original) {
        for &k in FIELDS {
            let diff = if let (Ok(a), Ok(b)) = (number(&v[k]), number(&w[k])) {
                (a - b).abs() > 0.003
            } else {
                v[k] != w[k]
            };
            if diff {
                *mismatched.entry(k.into()).or_default() += 1;
            }
        }
    }
    eprintln!("validation across {} authored clips, numeric differences >0.003 or discrete differences {mismatched:?}",after.len());
    assert!(mismatched.is_empty());
    Ok(())
}
