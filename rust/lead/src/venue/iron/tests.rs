use super::*;
use inverse::{reconstruct, Mode::Combined};

fn row(i: usize) -> Value {
    json!({"id":format!("s{i}"),"view":"trail","day":format!("2026-01-{i:02}"),
           "delivery":{"club":"7 Iron","clubSpeed":75,"dynamicLoft":22,"face":1,"path":2,"attack":-4,"side":-3,"height":1},
           "launch":{"speed":102,"loft":18,"direction":2}})
}
fn training() -> Vec<Value> {
    (1..=12).map(row).collect()
}

#[test]
fn direction_and_face_boundary() -> Result<()> {
    let model = inverse::fit(&training(), &[row(13)])?;
    let r = row(14);
    let motion = json!({"id":r["id"],"clubSpeed":84,"sensitivity_mph":6});
    let corrected = reconstruct(&r, &model, Some(&motion), None, Combined)?;
    assert!(original(&corrected["delivery"]).is_some());
    assert!(corrected["delivery"]["clubSpeed"].as_f64().unwrap() > 75.);
    for k in ["face", "path", "attack"] {
        assert_eq!(corrected["delivery"][k], r["delivery"][k]);
    }
    let x = bounded([74., 20., 0., 0.], [74., 20., 32., 17.]);
    assert!(((x[2] / 32.).hypot(x[3] / 17.) - 1.04).abs() < 2e-12);
    assert_eq!(x[2] / 32., x[3] / 17.);
    Ok(())
}
#[test]
fn held_out_days_and_no_spin_or_cross_view_evidence() -> Result<()> {
    let model = inverse::fit(&training(), &[row(13)])?;
    for k in ["view", "reference", "launch", "delivery"] {
        let mut r = row(14);
        match k {
            "view" => r[k] = json!("lead"),
            "reference" => r[k] = json!({}),
            _ => r[k]["spin"] = json!(4000),
        }
        assert!(reconstruct(&r, &model, None, None, Combined).is_err());
    }
    for i in [12, 13] {
        assert!(reconstruct(&row(i), &model, None, None, Combined).is_err());
    }
    assert!(inverse::fit(&training(), &[row(11)]).is_err());
    let mut overlap = row(14);
    overlap["day"] = row(12)["day"].clone();
    assert!(inverse::fit(&training(), &[overlap]).is_err());
    assert!(reconstruct(&row(14), &model, Some(&row(13)), None, Combined).is_err());
    let mut behind = row(14);
    behind["view"] = json!("behind");
    assert!(reconstruct(&behind, &model, None, Some(&row(14)), Combined).is_err());
    behind["trace"] = json!([1, 2]);
    assert!(reconstruct(&behind, &model, None, None, Combined).is_err());
    behind["trace"] = json!([75, 22, 2, 1, -4, -3, 1]);
    assert_eq!(
        reconstruct(&behind, &model, None, None, Combined)?["cues"],
        json!(FIELDS)
    );
    Ok(())
}
#[test]
fn missing_evidence_and_independent_column_support() -> Result<()> {
    let model = inverse::fit(&training(), &[row(13)])?;
    let mut r = row(15);
    r["launch"] = Value::Null;
    assert_eq!(
        reconstruct(&r, &model, None, None, Combined)?["delivery"],
        r["delivery"]
    );
    r["delivery"] = Value::Null;
    assert!(reconstruct(&r, &model, None, None, Combined)?["delivery"].is_null());
    assert!(history::fit(&[training(), training()].concat()).is_err());
    let mut data = training();
    for q in &mut data {
        q["delivery"]["clubSpeed"] = Value::Null;
        q["delivery"]["height"] = json!(5);
    }
    let archive = history::fit(&data)?;
    assert!(history::update(&row(14), &row(15), &archive).is_err());
    assert!(history::update(&row(11), &row(11), &archive).is_err());
    let r = history::update(&row(15), &row(15), &archive)?;
    assert_eq!(r["delivery"]["clubSpeed"].as_f64(), Some(75.));
    assert!(r["delivery"]["height"].as_f64().unwrap() > 1.);
    assert!(r["support"].get("clubSpeed").is_none());
    Ok(())
}
#[test]
fn calibration_privacy_inventory_integrity_and_no_replacement() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut rows = training();
    for (i, r) in rows.iter_mut().enumerate() {
        r["day"] = json!("2026-01-01");
        r["delivery"]["height"] = json!(6);
        r["delivery"]["side"] = json!(3);
        r["delivery"]["path"] = json!(-2);
        if i % 2 == 0 {
            r["delivery"]["clubSpeed"] = Value::Null;
        }
        if i % 3 == 0 {
            r["delivery"]["dynamicLoft"] = Value::Null;
        }
        r["launch"] = json!({"speed":100,"loft":17,"direction":1});
    }
    let mut manifest=(1..=13).map(|i|json!({
        "event_id":row(i)["id"],"family_id":row(i)["id"],"modality":"monitor","version":"1","dataset":"test",
        "split":if i<=12{"train"}else{"dev"},"session_id":if i<=12{"previous"}else{"new"},
        "day":if i<=12{"2026-01-01"}else{"2026-01-02"}
    })).collect::<Vec<_>>();
    let save = |rows: &[Value], manifest: &[Value]| -> Result<()> {
        fs::write(root.join("train.json"), serde_json::to_vec(&rows[..6])?)?;
        fs::write(root.join("dev.json"), serde_json::to_vec(&rows[6..])?)?;
        fs::write(
            root.join("historical.jsonl"),
            manifest
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )?;
        Ok(())
    };
    save(&rows, &manifest)?;
    let model = history::calibration(root)?;
    assert!(data::keys(&model, &["version", "samples", "modelID"]));
    assert_eq!(
        model["samples"][0],
        json!([3., 6., -4., 3., 17., null, null])
    );
    assert_eq!(model["samples"][1], json!([3., 6., -4., 3., 17., 0.75, 5.]));
    for (k, v) in [
        ("version", json!(2)),
        ("spin", json!(6000)),
        ("modelID", json!("wrong")),
    ] {
        let mut invalid = model.clone();
        invalid[k] = v;
        assert!(schema::iron(&invalid).is_err());
    }
    for v in [json!(0), json!(false), json!(2.), json!("0.72")] {
        let mut invalid = json!({"version":1,"samples":model["samples"]});
        invalid["samples"][0][5] = v;
        invalid["modelID"] = json!(schema::fingerprint(&invalid));
        assert!(schema::iron(&invalid).is_err());
    }
    let out = root.join("profile.json");
    let args = [root.display().to_string(), out.display().to_string()];
    run("iron-calibration", &args)?;
    assert!(run("iron-calibration", &args).is_err());
    assert_eq!(data::load(&out)?, model);
    rows[0]["launch"]["spin"] = json!(5000);
    save(&rows, &manifest)?;
    assert!(history::calibration(root).is_err());
    rows[0]["launch"].as_object_mut().unwrap().remove("spin");
    rows[0]["id"] = json!("unknown");
    save(&rows, &manifest)?;
    assert!(history::calibration(root).is_err());
    rows[0]["id"] = row(1)["id"].clone();
    manifest[12]["day"] = json!("2025-12-31");
    save(&rows, &manifest)?;
    assert!(history::calibration(root).is_err());
    manifest[12]["day"] = json!("2026-01-03");
    manifest[12]["session_id"] = json!("previous");
    save(&rows, &manifest)?;
    assert!(history::calibration(root).is_err());
    Ok(())
}

fn difference(a: &Value, b: &Value) -> f64 {
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len());
            x.iter()
                .zip(y)
                .map(|(l, r)| difference(l, r))
                .fold(0., f64::max)
        }
        (Value::Object(x), Value::Object(y)) => {
            assert!(x.keys().eq(y.keys()));
            x.iter()
                .map(|(k, l)| difference(l, &y[k]))
                .fold(0., f64::max)
        }
        (Value::Number(x), Value::Number(y)) => (x.as_f64().unwrap() - y.as_f64().unwrap()).abs(),
        _ => {
            assert!(a == b, "unexpected categorical difference");
            0.
        }
    }
}
#[test]
fn saved_calibration_and_both_frozen_replays() -> Result<()> {
    let Some(root) = std::env::var_os("LEAD_IRON_REPLAY") else {
        return Ok(());
    };
    let root = Path::new(&root);
    let profile = history::calibration(root)?;
    assert_eq!(profile["samples"].as_array().unwrap().len(), 59);
    for (name, actual, tolerance) in [
        ("frozen.json", inverse::replay(root)?, 0.0001),
        ("second/frozen.json", history::replay(root)?, 1e-10),
    ] {
        let original = data::load(&root.join(name))?;
        for k in ["model", "combined", "optics_only", "launch_only"] {
            if k != "model" {
                assert_eq!(actual[k].as_array().unwrap().len(), 26);
            }
            let max = difference(&original[k], &actual[k]);
            eprintln!("Seven-iron {name} {k} max absolute difference {max:e}");
            assert!(max < tolerance);
        }
    }
    Ok(())
}
