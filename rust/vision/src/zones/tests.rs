use super::*;
fn shot() -> Value {
    let axes = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
    let pose = json!({"ball":[0,0,2],"head":[-0.35,0,2],"face":axes,"shaft":[0,1,0]});
    let mut shot = json!({"cameras":{"trail":{"eye":[0,0,0],"matrix":axes,"focal":600,"width":192,"height":192}},"frames":vec![pose;27]});
    let f = &mut shot["frames"];
    f[4]["ball"] = json!([0, 0, -1]);
    f[16]["socket"] = json!([0, -0.3, 2]);
    f[17]["head"] = json!([0.04, 0, 2]);
    f[19]["ball"] = json!([0.05, 0, 2]);
    f[20]["ball"] = json!([1, 0, 2]);
    shot
}
#[test]
fn count_all_misses_and_controls() -> Result<()> {
    let keys = BTreeMap::from([("A".into(), json!({"shot":shot(),"club":"7i"}))]);
    let mut pred = json!({});
    for (name, _, _) in HEADS {
        let mut panel: Panel = [None; 18];
        panel[0] = Some([96.5, 95.5, 11.801, 0.8]);
        panel[1] = panel[0];
        panel[10] = Some([110.5, 105.5, 12.801, 0.7]);
        pred["A"]["trail"][name] = json!(panel);
    }
    let report = evaluate(&keys, &pred, &["trail"])?;
    let view = &report["trail"];
    assert_eq!(view["excluded"]["possible_cover"], 2);
    for (name, _, _) in HEADS {
        let row = &view["models"][name];
        let all = &row["all"];
        assert_eq!(all["eligible"], 14);
        assert_eq!(all["returned"], 2);
        assert_eq!(all["no_read"], 12);
        assert_eq!(all["center_error_px"], 5.5);
        assert!((all["diameter_mae_px"].as_f64().unwrap() - 0.5).abs() < 1e-10);
        assert_eq!(row["by_club"]["7i"]["within_3px"], 1);
        assert_eq!(row["false_on_empty"], 1);
        assert!(row["rest"]["center_error_px"].is_null());
    }
    pred["A"]["trail"]["BallNet"].as_array_mut().unwrap().pop();
    assert!(evaluate(&keys, &pred, &["trail"]).is_err());
    assert!(evaluate(&keys, &pred, &["lead", "trail"]).is_err());
    Ok(())
}
#[test]
fn three_head_sampling_and_updates() -> Result<()> {
    tch::set_num_threads(2);
    let mut plate = vec![0; SIZE];
    for (i, pixel) in plate.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        if (i % SIDE).abs_diff(96).pow(2) + (i / SIDE).abs_diff(96).pow(2) < 40 {
            pixel.fill(255);
        }
    }
    let mut images = plate.repeat(27);
    images[4 * SIZE..5 * SIZE].fill(0);
    let mut s = fit::Samples::default();
    s.clip(&shot(), "trail", &images, &mut Rng::new(17041))?;
    assert_eq!(s.dense.labels.len(), 5);
    assert_eq!(s.detail.labels.len(), 8);
    assert!(s.ball.labels.iter().any(|x| x[0] == 0.) && s.ball.labels.iter().any(|x| x[0] == 1.));
    let model = |a| Model::new(a, Device::Cpu);
    let nets = Models {
        ball: model(Architecture::Setup),
        dense: model(Architecture::Dense),
        precision: model(Architecture::Precision),
    };
    fit::optimize(&nets.ball, s.ball, 1)?;
    fit::optimize(&nets.dense, s.dense, 1)?;
    fit::optimize(&nets.precision, s.detail, 1)?;
    let p = nets.infer(&images)?;
    assert!(p["BallNet"][1].is_null());
    for (key, _, _) in HEADS {
        assert_eq!(p[key].as_array().unwrap().len(), 18);
    }
    assert!(nets.infer(&images[1..]).is_err());
    let tmp = tempfile::tempdir()?;
    write(&tmp.path().join("receipt.json"), &json!({"training":"old"}))?;
    fs::write(tmp.path().join("training.json"), "changed")?;
    assert!(score(Path::new("missing"), tmp.path())
        .unwrap_err()
        .to_string()
        .contains("changed frozen"));
    Ok(())
}

fn compare(a: &Value, b: &Value, path: &str) {
    match b {
        Value::Object(obj) => {
            assert_eq!(a.as_object().unwrap().len(), obj.len(), "{path}");
            for (k, v) in obj {
                compare(&a[k], v, &format!("{path}/{k}"));
            }
        }
        Value::Number(n) => assert!(
            (a.as_f64().unwrap() - n.as_f64().unwrap()).abs() < 1e-9,
            "{path}: {a} {b}"
        ),
        _ => assert_eq!(a, b, "{path}"),
    }
}
#[test]
#[ignore = "original nine checkpoints and archived video"]
fn original_detector_coverage() -> Result<()> {
    tch::set_num_threads(2);
    let root = std::path::PathBuf::from(std::env::var("LEAD_RTX")?);
    let dir = root.join("ball");
    let load =
        |file: &str| -> Result<Value> { Ok(serde_json::from_slice(&fs::read(dir.join(file))?)?) };
    compare(&score(&root, &dir)?, &load("scores.json")?, "frozen");
    let pred = load("predictions.json")?;
    let mut models = BTreeMap::new();
    for v in VIEWS {
        models.insert(v, Models::load(&dir, v, Device::Cpu)?);
    }
    let mut n = 0;
    let mut worst = [0_f64; 3];
    let mut flips = [0; 3];
    rtx::clips(&root, "test", |id, v, images| {
        let guess = models[v].infer(images)?;
        for (k, (name, _, _)) in HEADS.into_iter().enumerate() {
            for j in 0..18 {
                let a = &guess[name][j];
                let b = &pred[id][v][name][j];
                n += 1;
                if a.is_null() != b.is_null() {
                    flips[k] += 1;
                    continue;
                }
                if a.is_null() {
                    continue;
                }
                for i in 0..4 {
                    worst[k] =
                        worst[k].max((a[i].as_f64().unwrap() - b[i].as_f64().unwrap()).abs());
                }
            }
        }
        Ok(())
    })?;
    eprintln!("zone replay {n} model-frame outputs, decision changes {flips:?}, max differences {worst:?}");
    assert_eq!(n, 234 * 3 * 18 * 3);
    assert_eq!(flips, [0; 3]);
    assert!(worst.iter().all(|&v| v < 0.01));
    Ok(())
}
#[test]
#[ignore = "requires original training clips and indoor plates"]
fn original_sampler_counts() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("LEAD_RTX")?);
    let log: Value = serde_json::from_slice(&fs::read(root.join("ball/training.json"))?)?;
    let (data, n) = fit::training(&root)?;
    assert_eq!(log["events"], n);
    for (v, s) in data {
        for ((name, _, _), n) in HEADS.into_iter().zip([
            s.ball.labels.len(),
            s.dense.labels.len(),
            s.detail.labels.len(),
        ]) {
            assert_eq!(
                log["models"][format!("{v}-{name}.pt")]["samples"],
                n,
                "{v} {name}"
            );
        }
    }
    Ok(())
}
