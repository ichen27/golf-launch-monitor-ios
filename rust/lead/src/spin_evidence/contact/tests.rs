use super::*;
use crate::spin_evidence::dual::session::read;
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf, process::Command};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn paired(smoke: bool) -> Result<tempfile::TempDir> {
    let temp = tempfile::tempdir().map_err(error)?;
    let mut generator = Command::new("node");
    generator
        .arg(root().join("course/contact_data.js"))
        .arg("--out")
        .arg(temp.path().join("data"));
    if smoke {
        generator.arg("--smoke");
    }
    let out = generator.output().map_err(error)?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    for split in SPLITS {
        let desc = write(&temp.path().join("joint"), split, smoke.then_some(8))?;
        if !smoke {
            let reference = read(&root().join(format!("examples/contact/{split}.json")))?;
            for (key, value) in reference.as_object().unwrap() {
                if key != "sha256" {
                    assert_eq!(&desc[key], value, "{split}.{key}");
                }
            }
        }
    }
    Ok(temp)
}

#[test]
fn joint_schedule_respects_limits_and_distribution() -> Result<()> {
    assert_eq!(panel::zone(-6., 4.), (1, 1));
    assert_eq!(panel::zone(6., -4.), (1, 1));
    assert_eq!(panel::zone(6.1, -4.1), (2, 0));
    for (n, seed, profile) in [
        (0, 1, "original"),
        (2, 7_999_999, "centered"),
        (1, 10_000_100, "challenge"),
        (1, 2, "unknown"),
    ] {
        assert!(joint_rows(n, seed, profile, |_, _| Ok(())).is_err());
    }
    let report = joint_report(900, START)?;
    assert_eq!(report["original"]["both"], 0);
    assert!(report["challenge"]["both"].as_u64() > report["centered"]["both"].as_u64());
    for name in ["centered", "challenge"] {
        let record = &report[name];
        let grid: [[usize; 3]; 3] = serde_json::from_value(record["grid"].clone()).unwrap();
        assert!(grid.iter().flatten().all(|&v| v > 0));
        assert_eq!(grid.iter().flatten().sum::<usize>(), 900);
        assert!(CLUBS
            .iter()
            .all(|v| record["by_club"][v]["both"].as_u64().unwrap() > 0));
        assert!(record["rejected_proposals"]
            .as_object()
            .unwrap()
            .values()
            .any(|v| v.as_u64().unwrap() > 0));
        let events = |n| {
            let mut rows = vec![];
            joint_rows(n, START, name, |_, row| {
                rows.push(row.clone());
                Ok(())
            })?;
            Ok::<_, String>(rows)
        };
        assert_eq!(events(9)?, events(27)?[..9]);
    }
    Ok(())
}

#[test]
fn distinct_splits_matched_delivery_and_exclusive_checksummed_output() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(error)?;
    let mut previous_end = 0;
    for (split, n) in [("train", 100000), ("dev", 10000), ("test", 10000)] {
        let a = panel(split, 32)?;
        for name in ["centered", "challenge"] {
            assert!(a[name]
                .iter()
                .zip(&a["original"])
                .all(|(x, y)| x[3..6] == y[3..6]));
            assert!(a[name]
                .iter()
                .zip(&a["original"])
                .any(|(x, y)| x[6..8] != y[6..8]));
        }
        assert!(panel(split, 0).is_err());
        assert!(panel(split, n + 1).is_err());
        let desc = write(tmp.path(), split, Some(12))?;
        let file = tmp.path().join(format!("{split}.npz"));
        assert_eq!(desc, read(&file.with_extension("json"))?);
        assert_eq!(desc["count"], 12);
        let seed = desc["first_seed"].as_u64().unwrap();
        assert!(seed >= previous_end);
        previous_end = seed + n as u64;
        assert!(Reader::open(&file)?
            .integers("seed")?
            .into_iter()
            .eq((seed as i64)..seed as i64 + 12));
        assert!(write(tmp.path(), split, Some(16)).is_err());
        assert_eq!(
            desc["sha256"],
            format!("{:x}", Sha256::digest(fs::read(&file).map_err(error)?))
        );
    }
    Ok(())
}

#[test]
fn signed_geometry_component_wrap_and_strict_pass_boundaries() -> Result<()> {
    let x = [114., 18., 5., 82., -4., 1., 13., -9.];
    let y = [114., 18., -5., 82., -4., -1., -13., -9.];
    let f = features(x)?;
    assert_eq!(f[..8], x);
    assert!(f[10] > 0.);
    assert_eq!(features(y)?[10], -f[10]);
    let p = prior(x)?;
    assert!(p[1] > 0.);
    let mirrored = prior(y)?;
    assert!((mirrored[0] - p[0]).abs() < 1e-9 && (mirrored[1] + p[1]).abs() < 1e-9);
    for r in [[5000., 90.], [2700., -90.], [3500., 179.9]] {
        let c = components(r);
        let a = polar(c);
        assert!((a[0] - r[0]).abs() < 1e-8 && (a[1] - r[1]).abs() < 1e-8);
        if r[1].abs() == 90. {
            assert!(c[0].abs() < 1e-8 && (c[1] - r[1].signum() * r[0]).abs() < 1e-8);
        }
    }
    let actual = [[3100., 179.9], [4000., -179.9], [5100., 0.]];
    let mut estimates = [[3060., -179.9], [4100., 179.9], [5100., -1.]];
    let scores = measure(&estimates, &actual)?;
    assert_eq!(
        scores,
        json!({"passes":1,"n":3,"mae":[46.6667,0.4667],"bias":[20.,-0.3333]})
    );
    estimates[0][1] = f64::NAN;
    assert!(measure(&estimates, &actual).is_err());
    assert!(measure(&[], &[]).is_err());
    assert!(measure(&[[-1., 0.]], &[[1., 0.]]).is_err());
    let input = [[108., 20., 1., 80., -3., 1., 0., 0.]; 16];
    let target = [[4000., 179.9], [4000., -179.9]].repeat(8);
    let pred = SpinModel::fit("linear", &input, &target, 243)?.predict(&input[..1])?[0];
    assert!((pred[0] - 4000.).abs() < 0.01 && (pred[1].abs() - 180.).abs() < 1e-9);
    assert!(features([f64::NAN; 8]).is_err());
    assert!(features([0.; 8]).is_err());
    for bad in [&target[..4], &[[-1.; 2]; 16], &[[f64::NAN; 2]; 16]] {
        assert!(SpinModel::fit("linear", &input, bad, 243).is_err());
    }
    Ok(())
}

#[test]
fn matched_observation_noise_and_development_selection() -> Result<()> {
    let rows = [[99., 18., 0., 68., -3., 0., 0., 0., 3200., 1.]; 12];
    let noisy = perturb(&rows, 34);
    for (_, subset) in EXACT {
        let selected = inputs(&rows, 34, subset)?;
        for (i, r) in selected.iter().enumerate() {
            for (j, &v) in r.iter().enumerate() {
                assert_eq!(
                    v,
                    if subset.contains(&j) {
                        rows[i][j]
                    } else {
                        noisy[i][j]
                    }
                );
            }
        }
    }
    let scores = [
        json!({"training":"free","family":"forest","dev":{"free":{"mae":[100,4]}}}),
        json!({"training":"free","family":"linear","dev":{"free":{"mae":[150,3]}}}),
        json!({"training":"range","family":"net"}),
    ];
    assert_eq!(dev_choice(&scores, "free")?, "linear");
    Ok(())
}

fn sample(n: usize) -> Frozen {
    let mut pose = [0.; 18];
    pose[0] = 0.005;
    pose[16] = 0.37;
    let mut difference = [0.; 18];
    difference[1] = -0.003;
    difference[5..8].copy_from_slice(&[85., -4., 1.]);
    difference[14..16].copy_from_slice(&[0.94, 1.]);
    Frozen {
        launch: vec![[100., 14., -3.]; n],
        base: vec![[5., -3., 4500., 2.]; n],
        pose: vec![pose; n],
        difference: vec![difference; n],
        flight: vec![[5.; 4]; n],
    }
}
fn fixed(inputs: &[Input]) -> Result<Vec<Pair>> {
    assert!(inputs
        .iter()
        .all(|x| *x == [100., 14., -3., 85., -4., 1., 5., -3.]));
    Ok(vec![[2500., -8.]; inputs.len()])
}
#[test]
fn missing_pose_keeps_baseline_and_missing_launch_stays_missing() -> Result<()> {
    let mut input = sample(4);
    input.difference[1] = [f64::NAN; 18];
    input.base[2][2..].fill(f64::NAN);
    input.flight[3] = [f64::NAN; 4];
    for r in &mut input.difference {
        r[15] = 2.;
    }
    let out = replay(&input, fixed, None)?;
    assert_eq!(out.used_pose, [true, false, false, true]);
    assert_eq!(out.used_flight, [true, false, false, false]);
    let p = out.predictions;
    for (k, rpm) in [("free", 2500.), ("cue", 4750.), ("blend", 3625.)] {
        for (row, launch) in p[k].iter().zip(input.launch.iter()) {
            assert_eq!(&row[..3], launch);
        }
        assert_eq!(p[k][1], p["baseline"][1]);
        assert!(p[k][2][3..].iter().all(|v| v.is_nan()));
        for i in [0, 3] {
            assert_eq!(p[k][i][3..], [rpm, -8.]);
        }
    }
    input.difference.fill([f64::NAN; 18]);
    let missing = replay(&input, |_| panic!("no valid rows"), None)?;
    assert!(!missing.used_pose.contains(&true));
    Ok(())
}

#[test]
fn historical_adaptation_requires_complete_targets_and_only_uses_prefix() -> Result<()> {
    let mut g = Rng::new(7);
    let mut history: [[f64; 5]; 20] = from_fn(|_| from_fn(|_| g.normal()));
    for r in &mut history {
        r[4] = r[0] * 400.;
    }
    history[0][1] = f64::NAN;
    let mut data = sample(4);
    data.pose[0].fill(f64::NAN);
    data.pose[2][16] = 10.;
    let p = replay(&data, fixed, Some(&history))?.predictions;
    assert_ne!(p["historical"][1][3], 4500.);
    assert_eq!(p["historical"][0], p["baseline"][0]);
    let mut prefix = sample(2);
    prefix.pose[0].fill(f64::NAN);
    let q = replay(&prefix, fixed, Some(&history))?.predictions;
    assert_eq!(p["historical"][..2], q["historical"]);
    history[2][4] = f64::NAN;
    assert!(replay(&data, fixed, Some(&history)).is_err());
    data.flight.pop();
    assert!(replay(&data, fixed, None).is_err());
    Ok(())
}

#[test]
fn paired_smoke_roundtrip_scores_all_models_and_keeps_archives_private() -> Result<()> {
    let tmp = paired(true)?;
    let dir = tmp.path();
    let data = load_splits(dir)?;
    let panel = &data["dev"];
    let mut csv = csv::Reader::from_path(dir.join("data/dev.csv")).map_err(error)?;
    for (i, record) in csv.deserialize::<[f64; 19]>().enumerate() {
        let r = record.map_err(error)?;
        for (key, j) in [("free", 9), ("range", 14)] {
            let table = &panel[key][i];
            assert_eq!(table[..3], r[j..j + 3]);
            assert_eq!(table[3..8], [r[2], r[4], r[6], r[7], r[8]]);
            assert_eq!(table[8..], r[j + 3..j + 5]);
        }
    }
    let a = perturb(&panel["free"], 61);
    let b = perturb(&panel["range"], 61);
    for i in 0..a.len() {
        for j in 0..8 {
            let x = a[i][j] - panel["free"][i][j];
            let y = b[i][j] - panel["range"][i][j];
            assert!((x - y).abs() < 1e-10);
        }
    }
    let phone = dir.join("phone.npz");
    let mut writer = Writer::create(&phone)?;
    writer.rows("x", &a[..2])?;
    writer.finish()?;
    for name in FAMILIES {
        let scores = compare(&data, name, "free", Some(&phone))?;
        assert_eq!(scores["count"], 8);
        let p: Vec<Pair> = serde_json::from_value(scores["predictions"].clone()).map_err(error)?;
        assert_eq!(p.len(), 2);
        for split in ["dev", "test"] {
            for source in SOURCES {
                assert_eq!(scores[split][source]["n"], 8);
            }
        }
    }
    let d = sample(4);
    let frozen = dir.join("frozen.npz");
    let mut writer = Writer::create(&frozen)?;
    writer.rows("launch", &d.launch)?;
    writer.rows("base", &d.base)?;
    writer.rows("pose", &d.pose)?;
    writer.rows("difference", &d.difference)?;
    writer.rows("flight", &d.flight)?;
    writer.finish()?;
    let output = dir.join("predictions.npz");
    export(dir, &frozen, &output, None)?;
    assert!(export(dir, &frozen, &output, None).is_err());
    let mut reader = Reader::open(&output)?;
    assert_eq!(
        reader.rows::<5>("baseline")?,
        [[100., 14., -3., 4500., 2.]; 4]
    );
    assert_eq!(reader.rows::<5>("free")?.len(), 4);
    Ok(())
}

#[test]
fn reject_bad_checksum_and_wrong_seed_after_rehash() -> Result<()> {
    let tmp = paired(true)?;
    let dir = tmp.path();
    for (path, split) in [("data/train.csv", "train"), ("joint/dev.npz", "dev")] {
        let path = dir.join(path);
        let mut data = fs::read(&path).map_err(error)?;
        data.push(b'x');
        fs::write(path, data).map_err(error)?;
        assert!(panels(dir, split).unwrap_err().contains("checksum"));
    }
    let path = dir.join("data/test.csv");
    let text = fs::read_to_string(&path)
        .map_err(error)?
        .replacen("122000000,", "120000000,", 1);
    fs::write(&path, &text).map_err(error)?;
    let file = dir.join("data/manifest.json");
    let mut info = read(&file)?;
    info["splits"]["test"]["sha256"] = json!(format!("{:x}", Sha256::digest(text)));
    fs::write(file, info.to_string()).map_err(error)?;
    assert!(panels(dir, "test").unwrap_err().contains("seed"));
    Ok(())
}

#[test]
#[ignore = "regenerate 100,000 shots per joint profile and the archived paired contact splits"]
fn archived_joint_coverage_and_contact_regression() -> Result<()> {
    let reference = read(&root().join("examples/coverage/joint-strikes.json"))?;
    assert_eq!(joint_report(100_000, START)?, reference);
    let tmp = paired(false)?;
    let data = load_splits(tmp.path())?;
    let reference = read(&root().join("examples/contact/benchmark.json"))?;
    for score in reference["scores"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["family"] == "linear")
    {
        let key = score["training"].as_str().unwrap();
        let actual = compare(&data, "linear", key, None)?;
        assert_eq!(actual, *score, "linear {key}");
    }
    Ok(())
}
