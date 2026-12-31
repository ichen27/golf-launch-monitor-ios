use super::*;
fn stump() -> Tree {
    vec![
        [1., 2., 14., 0.375, 0., 0., 0., 0., 0., 0.],
        [-1., -1., -2., -2., 0., 0.9, 0., 0., 0.1, 0.],
        [-1., -1., -2., -2., 0., 0., 0., 0., 0.875, 0.125],
    ]
}
#[test]
fn absolute_offsets_and_exact_strike_probability_pruning() -> Result<()> {
    let mut t = stump();
    let data = encode(&vec![t.clone(); 48], "trail", false, 0.65)?;
    let header = |view: u32, width: u32, count: u32, threshold: f64| {
        let mut bytes = b"RTG1".to_vec();
        for n in [view, width, 48, count] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend(threshold.to_le_bytes());
        bytes
    };
    assert_eq!(data[..28], header(1, 429, 144, 0.65));
    assert_eq!(data[76..92], entry(14, 5, 0.375));
    assert_eq!(data[92..108], entry(-1, -1, 0.1));
    t[1][4..].copy_from_slice(&[0.125, 0., 0., 0., 0.875, 0.]);
    let packed = encode(&vec![t; 48], "lead", true, 0.6)?;
    assert_eq!(packed[..28], header(2, 33, 48, 0.6));
    assert_eq!(packed[28..44], entry(-1, -1, 0.875));
    Ok(())
}
#[test]
fn refuse_malformed_trigger_tables() {
    for (i, j, x) in [
        (0, 1, 1.),
        (0, 0, 3.),
        (0, 2, 33.),
        (0, 3, f64::NAN),
        (2, 8, 2.),
        (2, 2, 1.5),
    ] {
        let mut tree = stump();
        tree[i][j] = x;
        assert!(encode(&vec![tree; 48], "behind", true, 0.75).is_err());
    }
    let mut dangling = stump();
    dangling.push(dangling[2]);
    assert!(encode(&vec![dangling; 48], "lead", true, 0.5).is_err());
    assert!(encode(&vec![stump(); 47], "lead", true, 0.5).is_err());
    assert!(encode(&vec![stump(); 48], "lead", true, 0.).is_err());
}
#[test]
fn reject_changed_weights_and_malformed_registration() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fs::create_dir(root.join("register"))?;
    fs::write(root.join("register/behind.npz"), "wrong")?;
    write(
        &root.join("frozen.json"),
        &json!({"assets":{"register/behind.npz":"0".repeat(64)}}),
    )?;
    assert!(export_archived(root, &root.join("out"))
        .unwrap_err()
        .to_string()
        .contains("changed frozen"));
    let valid = registration("lead", 0.45, &[0.; 41], &[1.; 41], &[0.; 42])?;
    assert_eq!(valid.len(), 1008);
    assert!(registration("lead", 0., &[0.; 41], &[1.; 41], &[0.; 42]).is_err());
    assert!(registration("lead", 0.45, &[0.; 41], &[0.; 41], &[0.; 42]).is_err());
    assert!(registration("lead", 0.45, &[0.; 41], &[1.; 41], &[0.; 41]).is_err());
    assert!(registration("lead", 0.45, &[f64::NAN; 41], &[1.; 41], &[0.; 42]).is_err());
    Ok(())
}
#[test]
#[ignore = "requires the original 9 camera trigger exports"]
fn archived_trigger_bytes() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = PathBuf::from(std::env::var("LEAD_RTX")?);
    let reference = PathBuf::from(std::env::var("LEAD_JOINT")?).join("../pack");
    export_archived(&root, temp.path())?;
    for v in VIEWS {
        for key in ["register", "single", "temporal"] {
            let path = format!("temporal/{v}-{key}.bin");
            assert_eq!(
                digest(&temp.path().join(&path))?,
                digest(&reference.join(&path))?,
                "{path}"
            );
        }
    }
    Ok(())
}
#[test]
#[ignore = "requires the original movie bundle and private replay references"]
fn original_development_rgb_and_contacts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("fixtures");
    let root = PathBuf::from(std::env::var("LEAD_RTX")?);
    let reference = PathBuf::from(std::env::var("LEAD_RTX_FIXTURES")?);
    fixtures::prepare(&root, &out, true)?;
    assert!(fixtures::prepare(&root, &out, true).is_err());
    for key in ["manifest.json", "replay.json"] {
        let a = load(&reference.join(key))?;
        let b = load(&out.join(key))?;
        assert!(a == b, "changed {key}");
    }
    let manifest = load(&out.join("manifest.json"))?;
    let rows = manifest.as_array().unwrap();
    assert_eq!(rows.len(), 48);
    for row in rows {
        let name = row["name"].as_str().unwrap();
        assert_eq!(digest(&out.join(name))?, digest(&reference.join(name))?);
    }
    Ok(())
}
