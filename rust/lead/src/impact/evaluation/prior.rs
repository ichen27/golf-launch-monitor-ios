//! Real-only v2 launch prior. Nothing from the latest date enters training,
//! including the three input ranges used by the phone to reject extrapolation.
use super::*;
use crate::impact::contact::forest::ForestSpec;
use dimple_camera_ci::models::{verify_spin, SPIN_SOURCE};
use sha2::{Digest, Sha256};
use std::{fs, io::Write};
const RECEIPT: &str = "spin-receipt.json";
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn write(path: &Path, data: &[u8]) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut fd = options.create_new(true).write(true).open(path)?;
    fd.write_all(data)?;
    fd.sync_all()?;
    Ok(())
}
pub fn export(records: &Path, out: &Path) -> Result<Value> {
    let dir = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let receipt = dir.join(RECEIPT);
    if out.exists() || receipt.exists() || out.file_name() == receipt.file_name() {
        return Err("choose a fresh spin export directory".into());
    }
    let fingerprint = hash(&fs::read(records)?);
    let rows = normalized_history(records)?;
    if fingerprint != hash(&fs::read(records)?) {
        return Err("records changed during export".into());
    }
    let held = rows.iter().map(|r| r.day).max().ok_or("missing holdout")?;
    let mut counts = BTreeMap::new();
    let mut features = vec![];
    let mut targets = vec![];
    let mut lower = [f64::INFINITY; 3];
    let mut upper = [f64::NEG_INFINITY; 3];
    for row in rows.iter().filter(|r| r.day != held) {
        *counts.entry(row.day.to_string()).or_insert(0usize) += 1;
        let [s, a, d, rpm, axis] = row.launch();
        let f = [s, a, d];
        for i in 0..3 {
            lower[i] = lower[i].min(f[i]);
            upper[i] = upper[i].max(f[i]);
        }
        features.push(f);
        let (sin, cos) = axis.to_radians().sin_cos();
        targets.push([rpm * cos, rpm * sin]);
    }
    let forest = ForestSpec {
        size: 120,
        seed: 42,
        leaf_size: 5,
        depth: features.len(),
        candidates: 3,
    }
    .fit(&features, &targets)?;
    let mut errors = vec![];
    for row in rows.iter().filter(|r| r.day == held) {
        let [s, a, d, rpm, _] = row.launch();
        let f = [s, a, d];
        if (0..3).all(|i| (lower[i]..=upper[i]).contains(&f[i])) {
            let [back, side] = forest.predict(&f)?;
            errors.push((back.hypot(side) - rpm).abs());
        }
    }
    let trees=forest.trees().map(|nodes|nodes.map(|node|json!({"feature":node.feature,"threshold":node.threshold,"left":node.left,"right":node.right,"back":node.values[0],"side":node.values[1]})).collect::<Vec<_>>()).collect::<Vec<_>>();
    let payload = json!({"version":2,"training_source":SPIN_SOURCE,"trees":trees,"lower":lower,"upper":upper});
    let raw = serde_json::to_vec(&payload)?;
    let manifest = json!({"training_source":SPIN_SOURCE,"sha256":hash(&raw),"records_sha256":fingerprint,
          "train_counts":counts,"holdout":held.to_string(),"holdout_rows":rows.len()-features.len()});
    fs::create_dir_all(dir)?;
    let stage = tempfile::tempdir_in(dir)?;
    let staged = stage.path().join("SpinModels.json");
    write(&staged, &raw)?;
    write(
        &stage.path().join(RECEIPT),
        &serde_json::to_vec_pretty(&manifest)?,
    )?;
    verify_spin(&staged)?;
    fs::hard_link(&staged, out)?;
    if let Err(e) = fs::hard_link(stage.path().join(RECEIPT), &receipt) {
        fs::remove_file(out)?;
        return Err(e.into());
    }
    verify_spin(out)?;
    Ok(
        json!({"train":features.len(),"holdout":held.to_string(),"holdout_rows":rows.len()-features.len(),"in_bounds":errors.len(),
          "magnitude_mae_rpm":(!errors.is_empty()).then(||errors.iter().sum::<f64>()/errors.len()as f64)}),
    )
}
pub fn run(args: &[String]) -> Result<()> {
    let [csv, out] = args else {
        return Err("expected spin-prior TRACKMAN.csv NEW_DIRECTORY/SpinModels.json".into());
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&export(Path::new(csv), Path::new(out))?)?
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excludes_flagged_records_and_holds_out_last_day() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let csv = temp.path().join("records.csv");
        let mut previous = None;
        for speed in [140., 170.] {
            let mut w = csv::Writer::from_path(&csv)?;
            let mut keys = vec![
                "shot_key".to_string(),
                "activity_date_et".into(),
                "activity".into(),
                "reduced_accuracy".into(),
            ];
            keys.extend(
                INPUTS
                    .iter()
                    .chain(&OUTPUTS)
                    .map(|k| format!("normalized_{k}")),
            );
            w.write_record(keys)?;
            for (i, (day, s, flag)) in [
                (2, 92., "[]"),
                (1, 88., ""),
                (3, speed, ""),
                (1, 182., "warning"),
            ]
            .into_iter()
            .enumerate()
            {
                w.write_record([
                    i.to_string(),
                    format!("2026-01-{day:02}"),
                    "Virtual range".into(),
                    flag.into(),
                    s.to_string(),
                    "15".into(),
                    "1".into(),
                    "3500".into(),
                    "0".into(),
                    "1".into(),
                    "1".into(),
                    "1".into(),
                    "1".into(),
                    "1".into(),
                ])?;
            }
            w.flush()?;
            let dir = temp.path().join(speed.to_string());
            let out = dir.join("SpinModels.json");
            let result = export(&csv, &out)?;
            assert_eq!(result["in_bounds"], 0);
            let m = verify_spin(&out)?;
            assert_eq!(m["upper"], json!([92., 15., 1.]));
            if let Some(last) = previous {
                assert_eq!(m, last)
            }
            previous = Some(m);
            let receipt: Value = serde_json::from_slice(&fs::read(dir.join(RECEIPT))?)?;
            assert_eq!(
                receipt["train_counts"],
                json!({"2026-01-01":1,"2026-01-02":1})
            );
            assert!(export(&csv, &out).is_err());
        }
        Ok(())
    }
    #[test]
    #[ignore = "real shot CSV and original approved-spin training baseline"]
    fn all_published_nodes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("SpinModels.json");
        let csv =
            Path::new(&std::env::var("LEAD_EVIDENCE")?).join("sources-v1/1-Trackman-Shots.csv");
        let expected = verify_spin(Path::new(&std::env::var("LEAD_SPIN_PRIOR")?))?;
        let result = export(&csv, &file)?;
        let actual = verify_spin(&file)?;
        eprintln!("real launch prior {result}");
        assert_eq!(result["in_bounds"], 64);
        assert_eq!(result["train"], 159);
        assert_eq!(result["holdout_rows"], 115);
        let mut nodes = 0;
        let mut peak = 0f64;
        for i in 0..120 {
            let (a, b) = (&actual["trees"][i], &expected["trees"][i]);
            let n = a.as_array().unwrap().len();
            assert_eq!(n, b.as_array().unwrap().len(), "tree {i}");
            for j in 0..n {
                nodes += 1;
                for k in ["feature", "left", "right"] {
                    assert_eq!(a[j][k], b[j][k], "{i} {j} {k}")
                }
                for k in ["threshold", "back", "side"] {
                    peak = peak.max((a[j][k].as_f64().unwrap() - b[j][k].as_f64().unwrap()).abs());
                }
            }
        }
        eprintln!("{nodes} nodes maximum absolute difference {peak}");
        assert!(peak < 1e-9);
        assert!((result["magnitude_mae_rpm"].as_f64().unwrap() - 2155.241164166865).abs() < 1e-9);
        Ok(())
    }
}
