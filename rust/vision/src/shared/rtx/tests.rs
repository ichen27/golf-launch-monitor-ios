use super::*;
fn strike(c: &str, f: &str) -> Value {
    json!({"family":f,"kind":"strike","club":c,"teeMM":1,"event":{
        "launch":{"speed":101,"loft":15,"direction":0,"spin":5000,"axis":0},
        "delivery":{"club":c,"clubSpeed":80,"path":1,"attack":-2,"face":0,"dynamicLoft":20,"side":1,"height":-5},
        "carry":137,"offline":-5}})
}
fn zero_net(s: &Samples, _epochs: usize, _seed: i64) -> Result<Value> {
    let sizes = [s.x[0].len(), 64, 48, s.y[0].len()];
    Ok(Value::Array(
        sizes
            .windows(2)
            .map(|n| json!({"weights":vec![vec![0.;n[0]];n[1]],"bias":vec![0.;n[1]]}))
            .collect(),
    ))
}
#[test]
fn whole_families_and_correction_exclusion() -> Result<()> {
    let mut truth = Truth::new();
    let clubs: Vec<_> = PROFILES
        .into_iter()
        .map(str::to_string)
        .chain((0..26).map(|i| format!("extra-{i}")))
        .collect();
    for c in &clubs {
        for i in 0..30 {
            truth.insert(format!("{c}/{i}"), strike(c, &format!("{c}/{}", i / 2)));
        }
    }
    let folds = metrics::partition(&truth, &PROFILES)?;
    for c in &clubs {
        let mut covered = BTreeSet::new();
        for i in (0..30).step_by(2) {
            let f = folds[&format!("{c}/{i}")];
            assert_eq!(f, folds[&format!("{c}/{}", i + 1)]);
            covered.insert(f);
        }
        assert_eq!(covered, BTreeSet::from([0, 1, 2, 3]));
    }
    truth.get_mut("Driver/0").unwrap()["family"] = json!("7 iron/0");
    assert!(metrics::partition(&truth, &PROFILES).is_err());
    Ok(())
}
#[test]
fn delivery_correction_and_unsupported_profile() -> Result<()> {
    let truth = Truth::from([
        ("d".into(), strike("Driver", "f")),
        ("c".into(), strike("GW", "g")),
        ("u".into(), strike("GW 50°", "h")),
    ]);
    let mut rows = vec![];
    let mut params = json!({});
    for id in ["d", "c", "u"] {
        let row = &truth[id];
        params[id] = json!({"club":row["club"],"teeMM":1});
        for v in VIEWS {
            rows.push(json!({"event_id":id,"club":row["club"],"view":v,"values":metrics::values(metrics::targets(row)?)}));
        }
    }
    if std::process::Command::new("swiftc")
        .arg("--version")
        .output()
        .is_ok()
    {
        let folds = Folds::from([("d".into(), 0), ("c".into(), 3), ("u".into(), 3)]);
        let (_, report) = fit_rows(&rows, &truth, &folds, zero_net)?;
        assert_eq!(report["delivery"]["by_club"], json!({"Driver":3}));
        assert_eq!(report["correction"]["by_club"], json!({"GW":3}));
    }
    rows[0]["values"] = Value::Null;
    let result = infer(&params, &rows, |r| {
        Ok(vec![
            Some([80., 1., -2., 0., 20., 1., -5., 4900., 0.]);
            r.len()
        ])
    })?;
    assert_eq!(
        result
            .iter()
            .filter(|v| v["reason"] == "unsupported_club")
            .count(),
        3
    );
    let scores = summarize(&truth, &rows, &result)?;
    let v = &scores["by_view"]["behind"];
    assert_eq!(v["coverage"], 1. / 3.);
    assert_eq!(v["supported_coverage"], 0.5);
    assert_eq!(
        v["missing"],
        json!({"missing_video":1,"unsupported_club":1})
    );
    assert_eq!(v["metrics"]["spin_rpm"]["mae"], 100.);
    assert_eq!(v["metrics"]["spin_rpm"]["baseline_mae"], 0.);
    assert_eq!(v["metrics"].as_object().unwrap().len(), 9);
    assert!(summarize(&truth, &rows, &result[..8]).is_err());
    Ok(())
}
fn approx(actual: &Value, expected: &Value, context: &str) {
    match (actual, expected) {
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.len(), b.len(), "{context}");
            for (k, v) in a {
                approx(v, &b[k], &format!("{context}.{k}"));
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{context}");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                approx(x, y, &format!("{context}.{i}"));
            }
        }
        (Value::Number(a), Value::Number(b)) => {
            assert!(
                (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-5,
                "{context} {a} vs {b}"
            );
        }
        _ => assert_eq!(actual, expected, "{context}"),
    }
}
#[test]
fn saved_shared_impact() -> Result<()> {
    let Some(root) = std::env::var_os("LEAD_RTX_METRICS") else {
        return Ok(());
    };
    let root = Path::new(&root);
    let file = |k: &str| load(&root.join(format!("shared/{k}.json")));
    let actual = score(root)?;
    approx(&actual, &file("scores")?, "scores");
    let observed = replay(root)?;
    approx(&json!(observed), &file("predictions")?, "returns");
    let (_, counts) = reproduce(root)?;
    let manifest = file("training")?;
    for k in [
        "delivery",
        "correction",
        "invalid_inputs",
        "correction_rejected",
    ] {
        assert_eq!(counts[k], manifest[k], "{k}");
    }
    eprintln!("shared v1 reproduced all {} outputs and misses, scores, delivery and correction memberships",observed.len());
    Ok(())
}
