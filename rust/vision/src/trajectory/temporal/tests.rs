use super::*;
use predict::{group, load_models, records, solve, Heads};
use std::path::PathBuf;
fn root() -> Result<PathBuf> {
    Ok(std::env::var("LEAD_TEMPORAL_V1")?.into())
}
fn reference() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/temporal")
}
fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn sample(n: usize) -> Value {
    let features = (0..n)
        .map(|i| {
            [
                i as f32,
                400. + i as f32,
                300. - i as f32,
                0.002,
                0.003,
                900.,
            ]
        })
        .collect::<Vec<_>>();
    json!({"track":vec![true;n],"features":features,"embedding":vec![vec![0.;198];n]})
}
#[test]
fn published_epoch_selection_and_paired_counts() -> Result<()> {
    let frozen = reference().join("frozen.json");
    let names = |v: &Value| {
        v.as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
    };
    let mut models = names(&read(&frozen)?["models"]);
    let runs = read(&reference().join("training.json"))?;
    assert_eq!(names(&runs), models);
    assert_eq!(models.len(), 22);
    for run in runs.as_object().unwrap().values() {
        let history = run["history"].as_array().unwrap();
        assert_eq!(history.len(), run["epochs"]);
        let sum = |v: &Value| {
            v["mae"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap())
                .sum::<f64>()
        };
        assert_eq!(
            run["selected"],
            history
                .iter()
                .min_by(|x, y| sum(x).total_cmp(&sum(y)))
                .unwrap()["epoch"]
        );
    }
    models.extend(["baseline".into(), "original".into()]);
    for (file, k) in [("development", 1), ("test", 5)] {
        let report = read(&reference().join(format!("{file}.json")))?;
        assert_eq!(report["freeze_sha256"], sha(&frozen)?);
        let scores = &report["scores"];
        assert_eq!(names(scores), models);
        let count = |r: &Value, k: &str| r[k].as_i64().unwrap();
        for row in scores.as_object().unwrap().values() {
            assert_eq!(row["control"]["whiffs"], 40 * k);
            for (key, n) in [("core", 240), ("stress", 60), ("foam", 60)] {
                let r = &row[key];
                assert_eq!(r["attempts"], n * k);
                assert_eq!(
                    count(r, "passed") + count(r, "inaccurate_reads") + count(r, "no_reads"),
                    n * k
                );
                let pair = &r["paired_success"];
                assert_eq!(
                    count(r, "passed") - count(&scores["baseline"][key], "passed"),
                    count(pair, "gains") - count(pair, "losses")
                );
            }
        }
        for seed in [417, 819] {
            let a = format!("transformer-96000-{seed}");
            let b = format!("transformer-4000-{seed}");
            let p = &report["paired"][format!("{a} vs {b}")]["core"];
            let net = count(&scores[a]["core"], "passed") - count(&scores[b]["core"], "passed");
            assert_eq!(net, count(p, "gains") - count(p, "losses"));
            assert!((p["delta"].as_f64().unwrap() - net as f64 / (240 * k) as f64).abs() < 1e-8);
        }
    }
    Ok(())
}
#[test]
fn manifest_and_stream_cannot_change_cohorts() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path().join("dev");
    fs::create_dir(&dir)?;
    let manifest = temp.path().join("manifest.json");
    fs::write(&manifest, r#"{"sample":{}}"#)?;
    let lock = json!({"count":1,"inputs_sha256":sha(&manifest)?});
    assert!(records(temp.path(), "dev", &lock, None).is_err());
    let target = dir.join("sample.json");
    let load = |stream| records(temp.path(), "dev", &lock, stream)?.collect::<Result<Vec<_>>>();
    fs::write(
        &target,
        json!({"uid":"sample","manifest":"wrong"}).to_string(),
    )?;
    assert!(load(Some(&manifest)).is_err());
    fs::write(
        &target,
        json!({"uid":"sample","manifest":sha(&manifest)?}).to_string(),
    )?;
    assert_eq!(load(None)?, load(Some(&manifest))?);
    assert!(solve(&json!({"track":[]}), None, true)?.is_none());
    Ok(())
}
#[test]
fn each_window_covers_every_point_and_masks_padding() -> Result<()> {
    for n in [4, 9, 11, 22, 33] {
        let meta: Vec<Feature> = serde_json::from_value(sample(n)["features"].clone())?;
        let mut seen = vec![false; n];
        for r in windows(n) {
            let rows = features(&meta[r.clone()], &vec![[0.; 198]; r.len()])?;
            assert!(rows[1][204] > 0. && rows[1][205] < 0.);
            for (i, row) in rows.iter().enumerate() {
                if i < r.len() {
                    seen[r.start + i] = true;
                    assert_eq!(row[203], 1.);
                } else {
                    assert_eq!(row, &[0.; 216]);
                }
            }
        }
        assert!(seen.iter().all(|v| *v));
    }
    Ok(())
}
#[test]
fn zero_head_and_frame_control() -> Result<()> {
    tch::set_num_threads(1);
    let tmp = tempfile::tempdir()?;
    for (kind, _) in &RUNS[..6] {
        let net = Head::new(kind, Device::Cpu)?;
        let y = net.corrections(&[sample(4), sample(0), sample(27)])?;
        assert!(y[1].is_none());
        assert_eq!(y[2], Some(vec![[0.; 3]; 27]));
        let path = tmp.path().join(format!("{kind}.pt"));
        net.save(&path)?;
        let mut other = Head::load(&path, kind)?;
        assert_eq!(other.corrections(&[sample(4)])?[0], y[0]);
        if *kind == "frame" {
            tch::no_grad(|| {
                let _ = other.project.ws.normal_(0., 1.);
            });
            let x = Tensor::ones([1, WIDTH as i64, 216], (Kind::Float, Device::Cpu));
            let normal = other.forward(&x);
            let _ = x.narrow(1, 1, 8).fill_(4.);
            let _ = x.narrow(2, 204, 12).fill_(6.);
            assert!(normal.get(0).get(0).allclose(
                &other.forward(&x).get(0).get(0),
                1e-5,
                1e-6,
                false
            ));
        }
    }
    Ok(())
}

fn compare(heads: &Heads, split: &str, limit: usize) -> Result<()> {
    let root = root()?;
    let mut rows = records(&root, split, &benchmark::lock(split)?, None)?.take(limit);
    let mut expected = BTreeMap::new();
    for key in heads.keys() {
        expected.insert(key, read(&root.join(format!("{split}-round/{key}.json")))?);
    }
    let mut n = 0;
    let mut peak = [0_f64; 3];
    loop {
        let rows = rows.by_ref().take(40).collect::<Result<Vec<_>>>()?;
        if rows.is_empty() {
            break;
        }
        let values = group(heads, &rows, 2)?;
        for key in heads.keys() {
            for row in &rows {
                let uid = row["uid"].as_str().unwrap();
                let a = &values[key][uid];
                let b = &expected[key]["predictions"][uid];
                assert_eq!(a.is_null(), b.is_null(), "{key} {uid}");
                if !a.is_null() {
                    for i in 0..3 {
                        peak[i] =
                            peak[i].max((a[i].as_f64().unwrap() - b[i].as_f64().unwrap()).abs());
                    }
                }
                n += 1;
            }
        }
    }
    eprintln!("{split} {n} paired estimates, max absolute differences {peak:?}");
    assert_eq!(n, limit * heads.len());
    assert!(peak[0] < 0.005 && peak[1] < 0.001 && peak[2] < 0.001);
    Ok(())
}
#[test]
#[ignore = "private frozen temporal checkpoints and masked observations"]
fn archived_heads() -> Result<()> {
    tch::set_num_threads(2);
    let heads = load_models(&root()?, &read(&reference().join("frozen.json"))?)?;
    compare(&heads, "dev", 40)
}
#[test]
#[ignore = "full private launch-v1 archive"]
fn complete_paired_observations() -> Result<()> {
    tch::set_num_threads(2);
    let heads = load_models(&root()?, &read(&reference().join("frozen.json"))?)?;
    compare(&heads, "dev", 400)?;
    compare(&heads, "test", 2000)
}
