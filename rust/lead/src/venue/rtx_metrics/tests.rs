use super::*;
use crate::venue::camera_study::compare;
use std::fs;
fn strike() -> Value {
    json!({"family":"family1","club":"7 iron","teeMM":2,"kind":"strike","event":{
        "launch":{"speed":100,"loft":18,"direction":-2,"spin":6000,"axis":179},
        "delivery":{"club":"7 iron","clubSpeed":75,"path":1,"attack":-4,"face":-3,"dynamicLoft":25,"side":-9,"height":4},
        "carry":148,"offline":-18,"elevation":0}})
}
#[test]
fn use_initial_launch_and_validate_club() -> Result<()> {
    let row = strike();
    assert_eq!(
        targets(&row)?,
        [100., 18., -2., 6000., 179., 75., 1., -4., -3., 25., -9., 4., 148., -18.]
    );
    for (k, v) in [("club", "PW"), ("kind", "whiff")] {
        let mut bad = row.clone();
        bad[k] = json!(v);
        assert!(targets(&bad).is_err());
    }
    Ok(())
}
#[test]
fn error_pairing_axis_no_read_and_controls() -> Result<()> {
    let mut control = strike();
    control["kind"] = json!("practice");
    let truth = Truth::from([
        ("a".into(), strike()),
        ("b".into(), strike()),
        ("c".into(), control),
    ]);
    let v = values(targets(&strike())?);
    let mut records = vec![];
    for k in ["a", "b", "c"] {
        let mut row = json!({"view":"trail","club":"7 iron","event_id":k,"values":v,"baseline":v});
        row["values"]["ball_mph"] = json!(99);
        row["values"]["axis_deg"] = json!(-179);
        row["baseline"]["ball_mph"] = json!(88);
        if k == "b" {
            row["values"] = Value::Null;
        }
        records.push(row);
    }
    let scores = summarize(&truth, &records, &["trail"])?;
    let trail = &scores["by_view"]["trail"];
    assert_eq!(trail["coverage"], 0.5);
    assert_eq!(trail["controls"], 1);
    assert_eq!(trail["control_outputs"], 1);
    let field = &trail["by_club"]["7 iron"]["metrics"]["ball_mph"];
    for (k, y) in [
        ("mae", 1.),
        ("p95", 1.),
        ("bias", -1.),
        ("baseline_mae", 12.),
    ] {
        assert_eq!(field[k], y);
    }
    assert_eq!(trail["metrics"]["axis_deg"]["mae"], 2.);
    let launch = &scores["measurement"]["panels"][0]["joint"]["launch"];
    assert_eq!(launch["supported_reads"], 0);
    assert_eq!(launch["no_read"], 1);
    assert!(summarize(&truth, &records[..2], &["trail"]).is_err());
    records.push(records[0].clone());
    assert!(summarize(&truth, &records, &["trail"]).is_err());
    Ok(())
}
#[test]
fn changed_prediction_rejected_before_labels() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("metrics");
    fs::create_dir(&dir)?;
    let mut manifest = json!({"fields":FIELDS,"files":{},"views":{}});
    for view in VIEWS {
        let file = format!("{view}.npz");
        let path = dir.join(&file);
        fs::write(&path, b"placeholder")?;
        manifest["files"][&file] = json!(digest(&path)?);
        manifest["views"][view] = json!({});
    }
    let training = dir.join("training.json");
    fs::write(&training, serde_json::to_vec(&manifest)?)?;
    let receipt = json!({"training.json":digest(&training)?,"predictions.json":"changed"});
    fs::write(dir.join("receipt.json"), serde_json::to_vec(&receipt)?)?;
    fs::write(dir.join("predictions.json"), b"[]")?;
    assert!(score(tmp.path())
        .unwrap_err()
        .to_string()
        .contains("changed metric predictions"));
    fs::write(dir.join("lead.npz"), b"changed")?;
    assert!(replay(tmp.path())
        .unwrap_err()
        .to_string()
        .contains("model changed"));
    Ok(())
}
#[test]
fn archived_measurements_and_blind_replay() -> Result<()> {
    let Some(dir) = std::env::var_os("LEAD_RTX_METRICS") else {
        return Ok(());
    };
    let root = Path::new(&dir);
    let saved = load(&root.join("metrics/predictions.json"))?;
    let actual = score(root)?;
    compare(
        &actual,
        &load(&root.join("metrics/scores.json"))?,
        "metrics",
    )?;
    for view in VIEWS {
        let _model = Model::load(&root.join(format!("metrics/{view}.npz")))?;
    }
    eprintln!("verified three frozen forests and all 702 archived estimates, grouped scores and paired intervals");
    if std::env::var_os("LEAD_RTX_VIDEO").is_some() {
        let predicted = replay(root)?;
        let key = |r: &Value| (r["event_id"].to_string(), r["view"].to_string());
        let rows: BTreeMap<_, _> = predicted.iter().map(|r| (key(r), r)).collect();
        assert_eq!(rows.len(), 702);
        let mut misses = 0;
        let mut maximum = 0f64;
        for r in list(&saved)? {
            let generated = rows[&key(r)];
            if compare(r, generated, "rgb").is_err() {
                misses += 1;
            }
            for k in FIELDS {
                if let Some(a) = r["values"][k].as_f64() {
                    maximum = maximum.max((a - number(&generated["values"][k])?).abs());
                }
            }
        }
        eprintln!(
            "RTX pixels to outputs: {misses} differing rows, maximum absolute delta {maximum}"
        );
        assert_eq!(misses, 0);
    }
    Ok(())
}
