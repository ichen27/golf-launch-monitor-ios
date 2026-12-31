use super::*;
#[test]
fn no_cross_split_reuse_or_missing_paired_camera() -> Result<()> {
    let mut rows=AUDIT.iter().map(|(h,a)|json!({"seed":1200000,"cm":h,"angle":a,"inside":true,"target":[110,17,3],"miss":false,"empirical":false})).collect::<Vec<_>>();
    validate(&rows, "audit", false)?;
    assert!(validate(&rows, "audit", true).is_err());
    assert!(validate(&rows, "residual", false).is_err());
    assert!(validate(&rows[1..], "audit", false).is_err());
    rows.push(rows[0].clone());
    assert!(validate(&rows, "audit", false).is_err());
    rows.pop();
    rows[0]["target"] = json!([130, 14, 3]);
    assert!(validate(&rows, "audit", false).is_err());
    Ok(())
}
#[test]
fn residual_fit_and_no_read_accounting() -> Result<()> {
    tch::set_num_threads(1);
    let offset = [4., -0.3, 0.15];
    let model = fit_archived(&[[0.; 17]; 64], &[offset; 64])?;
    let row =
        json!({"miss":false,"nominal":[[96.,16.,1.,5.],vec![0.;17]],"target":[100.,15.7,1.15]});
    let stats = metrics(&[&row], &model, "nominal", offset)?;
    assert_eq!(stats["geometry"]["passed"], 0);
    assert_eq!(stats["corrected"]["passed"], 1);
    assert_eq!(stats["constant"]["passed"], 1);
    let no = json!({"miss":false,"nominal":[null,null]});
    let miss = json!({"miss":true,"nominal":[[95.,18.,1.,7.],null]});
    let result = metrics(&[&no, &miss], &model, "nominal", [0.; 3])?;
    assert_eq!(result["false_triggers"], 1);
    assert_eq!(result["read"], 0);
    assert_eq!(result["strikes"], 1);
    assert_eq!(result["geometry"], result["corrected"]);
    assert!(fit_archived(&[[0.; 17]; 49], &[offset; 49]).is_err());
    Ok(())
}
#[test]
#[ignore = "original launch studies on 900 training and 500 audit clips"]
fn original_geometry_and_learned_corrections() -> Result<()> {
    tch::set_num_threads(1);
    let root = std::path::PathBuf::from(std::env::var("LEAD_LAUNCH")?);
    let train: Vec<Value> = serde_json::from_slice(&fs::read(root.join("residual.json"))?)?;
    let audit: Vec<Value> = serde_json::from_slice(&fs::read(root.join("audit.json"))?)?;
    let report: Value = serde_json::from_slice(&fs::read(root.join("study.json"))?)?;
    let published = Adjustment::load(&root.join("study.npz"))?;
    validate(&audit, "audit", false)?;
    validate(&train, "residual", false)?;
    assert!(validate(&audit, "audit", true).is_err());
    assert!(validate(&train, "residual", true).is_err());
    let (fit, n, offset) = fit_rows(&train)?;
    assert_eq!(n, report["training_tracks"]);
    assert_eq!(train.len(), report["training_clips"]);
    for (a, b) in offset.into_iter().zip(serde_json::from_value::<[f64; 3]>(
        report["constant_offset"].clone(),
    )?) {
        assert!((a - b).abs() < 1e-11);
    }
    let mut max_error = 0_f64;
    for row in &audit {
        if !row["nominal"][0].is_null() {
            let y = serde_json::from_value(row["nominal"][0].clone())?;
            let x = serde_json::from_value(row["nominal"][1].clone())?;
            for (a, b) in published.adjust(x, y)?.into_iter().zip(fit.adjust(x, y)?) {
                max_error = max_error.max((a - b).abs());
            }
        }
    }
    eprintln!("refit max change {max_error}");
    assert!(max_error < 0.02);
    let values = evaluate(&audit, &published, offset)?;
    for (mode, groups) in values.as_object().unwrap() {
        for (name, counts) in groups.as_object().unwrap() {
            let saved = &report["results"][mode][name];
            for k in ["strikes", "misses", "read", "false_triggers"] {
                assert_eq!(counts[k], saved[k]);
            }
            for k in ["geometry", "corrected", "constant"] {
                assert_eq!(counts[k]["passed"], saved[k]["passed"]);
                for q in ["median_abs", "p90_abs"] {
                    for i in 0..3 {
                        assert!(
                            (counts[k][q][i].as_f64().unwrap() - saved[k][q][i].as_f64().unwrap())
                                .abs()
                                < 1e-8
                        );
                    }
                }
            }
        }
    }
    Ok(())
}
