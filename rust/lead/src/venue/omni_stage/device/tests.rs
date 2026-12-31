use super::*;
#[test]
fn setup_and_ground_coordinates() -> Result<()> {
    let mut shot = json!({"capture":{"camera":"Back Camera","width":1920,"height":1080,"fps":240,"iso":240,"exposure":0.001},
        "calibration":{"focal":705,"height":0.85,"up":[0,1,0],"k1":0,"readout":0,"tee":0,"ball":{"x":500,"y":455},"target":{"x":510,"y":340}}});
    let setup = prescription(&shot)?;
    assert!(setup["measured_readout_s"].is_null() && setup["measured_distortion"].is_null());
    assert_eq!(value(&setup["phone"]["iso"])?, 240.);
    let camera = &setup["camera"];
    assert_eq!(camera["width"], 960);
    let target: [f64; 3] = serde_json::from_value(floor_points(camera, &json!([510, 340]))?)?;
    assert!(target[0] > 0. && target[1].abs() < 1e-12 && target[2].abs() < 1e-12);
    assert!(floor_points(camera, &json!([550, 80])).is_err());
    shot["capture"]["demo"] = json!(true);
    assert!(prescription(&shot).is_err());
    Ok(())
}
#[test]
fn presentation_time_and_contact_window() -> Result<()> {
    let pts: Vec<_> = (0..48)
        .map(|i| i as f64 / 240. + if i < 5 { 0. } else { 0.001 })
        .collect();
    let analysis = json!({"times":pts,"launch":{"impactSeconds":pts[21]+0.00025}});
    let frame = timeline(&analysis, &pts)?;
    assert_eq!(frame["anchor_frame"], 21);
    assert_eq!(frame["first_frame"], 15);
    assert_eq!(frame["last_frame"], 30);
    assert!((value(&frame["times_from_impact_s"][6])? + 0.00025).abs() < 1e-14);
    assert!(timeline(&analysis, &pts[1..]).is_err());
    assert!(timeline(
        &analysis,
        &pts.iter().map(|p| p + 0.001).collect::<Vec<_>>()
    )
    .is_err());
    Ok(())
}
#[test]
fn orange_ball_and_curved_edge() -> Result<()> {
    let mut image = vec![0; 64 * 64 * 3];
    for j in 0..64 {
        for i in 0..64 {
            if (i as i32 - 32).pow(2) + (j as i32 - 31).pow(2) <= 49 {
                let k = 3 * (64 * j + i);
                image[k..k + 3].copy_from_slice(&[210, 70, 10]);
            }
        }
    }
    let checks = orange_check(&image, 64, 64, P::new(32.5, 31.5))?;
    let rows = checks.as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for r in rows {
        assert!((value(&r["offset_px"])? - 0.5_f64.sqrt()).abs() < 1e-12);
        assert!((value(&r["area_diameter_px"])? - 14.).abs() < 0.4);
    }
    let mut pixels = vec![];
    for y in 0..140 {
        for x in 0..240 {
            let curve = 70. + 1.5 * (1. - ((x as f64 - 120.) / 100.).powi(2));
            pixels.push(30. + 170. / (1. + ((y as f64 - curve) / 0.45).exp()));
        }
    }
    let line = [[20., 70.], [220., 70.]];
    let result = edge_check(&pixels, 240, line, 670.)?;
    assert!((value(&result["bow_px"])? - 1.5).abs() < 0.1);
    assert!(value(&result["accepted"])? > 150.);
    pixels.iter_mut().for_each(|v| *v *= 0.01);
    assert!(edge_check(&pixels, 240, line, 670.)?.is_null());
    Ok(())
}
#[test]
fn rejects_test_data_before_accessing_shot() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for split in ["test", "blind", "train", "holdout"] {
        fs::write(
            dir.path().join("case.json"),
            json!({"split":split}).to_string(),
        )?;
        assert_eq!(
            inspect(dir.path(), &json!({})).unwrap_err().to_string(),
            "development-only input required"
        );
    }
    Ok(())
}
#[test]
#[ignore = "verified development seven-iron clip and original camera report"]
fn archived_development_setup() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("LEAD_DEVICE_ARCHIVE")?);
    let actual = inspect(
        Path::new(&std::env::var("LEAD_DEVICE")?),
        &load(&root.join("landmarks.json"))?,
    )?;
    let expected = load(&root.join("prescription.json"))?;
    fn compare(a: &Value, b: &Value, path: &str) {
        match b {
            Value::Object(fields) => {
                assert_eq!(a.as_object().unwrap().len(), fields.len(), "{path}");
                for (k, v) in fields {
                    compare(&a[k], v, &format!("{path}.{k}"));
                }
            }
            Value::Array(fields) => {
                assert_eq!(a.as_array().unwrap().len(), fields.len(), "{path}");
                for (k, v) in fields.iter().enumerate() {
                    compare(&a[k], v, &format!("{path}[{k}]"));
                }
            }
            Value::Number(n) => {
                let v = n.as_f64().unwrap();
                assert!((a.as_f64().unwrap() - v).abs() < 1e-8, "{path} {a} vs {b}");
            }
            _ => assert_eq!(a, b, "{path}"),
        }
    }
    compare(&actual, &expected, "device");
    Ok(())
}
