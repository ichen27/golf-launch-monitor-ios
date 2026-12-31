use super::*;
use crate::npz::Writer;

#[test]
fn archive_requires_exact_inventory_and_order() -> Result<()> {
    let root = tempfile::tempdir().map_err(err)?;
    let dir = root.path();
    assert!(clips(dir, "field-train", false).is_err());
    assert!(run(&[dir.display().to_string()]).is_err());
    assert!(run(&[
        dir.display().to_string(),
        "--compare-transfer".into(),
        "x".into()
    ])
    .is_err());
    assert!(!dir.join("coverage.json").exists());
    let mut file = Writer::create(&dir.join("6100000.npz"))?;
    file.string("curriculum", VERSION)?;
    file.integers("counts", &[1, 2])?;
    file.integers("seeds", &[6100000, 6100001])?;
    file.bytes("x", &[3, 2], &[0; 6])?;
    file.floats("y", &[1., 2., 3.])?;
    file.finish()?;
    assert_eq!(shards(dir, &[6100000, 6100001])?, 3);
    assert!(shards(dir, &[6100001, 6100000]).is_err());
    assert!(shards(dir, &[6100000]).is_err());
    Ok(())
}

#[test]
fn matched_camera_coverage_includes_shutter_and_pose_controls() -> Result<()> {
    let configs = motion::configurations(13, "dev", true)?;
    assert_eq!(configs.len(), 37);
    let mut club = vec![];
    for (i, cfg) in &configs {
        assert_eq!(motion::configurations(*i, "test", false)?, [(*i, *cfg)]);
        let key = (cfg.pose, cfg.rate, cfg.shutter);
        if !club.contains(&key) {
            club.push(key);
        }
    }
    assert_eq!(club.len(), 17);
    assert_eq!(motion::configurations(0, "train", true)?.len(), 1);
    let root = tempfile::tempdir().map_err(err)?;
    fs::write(
        root.path().join("coverage.json"),
        json!({"split":"train","count":MIN_MOTION,"matched":false}).to_string(),
    )
    .map_err(err)?;
    assert!(motion::checked_bursts(root.path(), "club", "test").is_err());
    assert!(motion::checked_bursts(root.path(), "spin", "train")
        .unwrap_err()
        .contains("spin-0000-00.npz"));
    Ok(())
}
#[test]
#[ignore = "full numerical and image schedules"]
fn every_published_field_and_landing() -> Result<()> {
    let out = tempfile::tempdir().map_err(err)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/coverage/bag-v3");
    let mut expected: Value =
        serde_json::from_slice(&fs::read(root.join("coverage.json")).map_err(err)?).map_err(err)?;
    expected.as_object_mut().unwrap().remove("verified_files");
    let actual = report_original_bag(out.path())?;
    assert_eq!(actual, expected);
    let updated = tempfile::tempdir().map_err(err)?;
    let latest = report_archived(updated.path())?;
    assert_eq!(latest["paired_sets"]["delivery-train"]["rows"], 65536);
    for split in ["foam-train", "foam-eval", "field-train", "field-test"] {
        let path = format!("{split}.csv");
        let mut a = csv::Reader::from_path(out.path().join(&path)).map_err(err)?;
        let mut b = csv::Reader::from_path(root.join(path)).map_err(err)?;
        let fields = a.headers().map_err(err)?.clone();
        assert_eq!(&fields, b.headers().map_err(err)?);
        for (n, row) in b.records().enumerate() {
            let row = row.map_err(err)?;
            let produced = a.records().next().ok_or("Missing row")?.map_err(err)?;
            for (field, (x, y)) in fields.iter().zip(row.iter().zip(&produced)) {
                if x != y {
                    let delta =
                        (x.parse::<f64>().map_err(err)? - y.parse::<f64>().map_err(err)?).abs();
                    let tol = if field.ends_with("_yd") {
                        1.01e-4
                    } else {
                        1.01e-6
                    };
                    assert!(delta < tol, "{split} {field} {n}: {x} vs {y}");
                }
            }
        }
        assert!(a.records().next().is_none());
    }
    Ok(())
}
