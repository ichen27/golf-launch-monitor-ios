use super::*;
fn record() -> Value {
    let pts: Vec<_> = (0..5)
        .map(|i| json!({"x":239.5+2.*i as f64,"y":149.5}))
        .collect();
    json!({"id":"07-0","m":{"matrix":[[0,1,0],[0,0,1],[1,0,0]],"eye":[-2.5,0,0.021335],"teeMM":0,"scan":0,"offset":[20,330],"address":[249.5,149.5],"focal":500},"learned":{"points":pts},"legacy":null})
}
#[test]
fn approach_projection_filters_and_scan() -> Result<()> {
    let mut r = record();
    let mut meta = r["m"].clone();
    let original = delivery::features(&meta, &r["learned"])?;
    assert_eq!(&original[..5], &[2.5, 1., 0., 0., 0.]);
    for (x, y) in original[5..11].iter().zip([0., 0., 0.01, 0., -0.03, 0.]) {
        assert!((*x - y).abs() < 1e-10)
    }
    meta["club"] = json!("Driver");
    meta["delivery"] = json!([400]);
    meta["launch"] = json!([0]);
    r["learned"]["rmsPixels"] = json!(99.);
    assert_eq!(original, delivery::features(&meta, &r["learned"])?);
    let a = approach::features(&meta, &r["learned"])?;
    meta["teeMM"] = json!(35.);
    assert_eq!(a, approach::features(&meta, &r["learned"])?);
    meta["teeMM"] = json!(0.);
    meta["scan"] = json!(0.004);
    assert!(
        (delivery::features(&meta, &r["learned"])?[7] - 0.01 / (1. - 240. * 0.004 * 2. / 540.))
            .abs()
            < 1e-10
    );
    for (key, value) in [
        ("scan", Value::Null),
        ("focal", json!(0)),
        ("matrix", json!(vec![vec![0; 3]; 3])),
        ("offset", json!([999, 4])),
    ] {
        let mut bad = meta.clone();
        bad[key] = value;
        assert!(delivery::features(&bad, &r["learned"]).is_err());
    }
    r["learned"]["points"].as_array_mut().unwrap().pop();
    assert!(delivery::features(&meta, &r["learned"]).is_err());
    assert!(approach::features(&meta, &r["learned"]).is_err());
    Ok(())
}
#[test]
fn five_frame_inputs_visible_center_and_swing_partition() -> Result<()> {
    let mut mask = vec![0; 20 * 30];
    for row in 6..12 {
        mask[row * 30 + 11..row * 30 + 20].fill(255)
    }
    assert_eq!(data::visible_center(&mask, 30), Some([15., 8.5]));
    mask[0] = 30;
    assert_eq!(data::visible_center(&mask, 30), None);
    assert_eq!(data::visible_center(&[255; 10], 1), None);
    let mut pixels = vec![0; 5 * 256 * 464];
    for row in pixels.as_chunks_mut::<{ 256 * 464 }>().0 {
        let k = 80 * 464 + 54;
        row[k..k + 2].copy_from_slice(&[5, 10]);
        row[k + 464..k + 466].copy_from_slice(&[12, 15]);
    }
    let (patch, origin) = data::patch(&pixels, [230.8, 146.2])?;
    assert_eq!(origin, [54, 80]);
    assert_eq!(patch.len(), 5 * 88 * 160);
    assert!(patch
        .as_chunks::<{ 88 * 160 }>()
        .0
        .iter()
        .all(|crop| crop[0] == 11));
    assert!(data::patch(&pixels[..4 * 256 * 464], [230.8, 146.2]).is_err());
    let ids: Vec<_> = (0..17).collect();
    let mut partition: Vec<_> = (0..4).flat_map(|k| data::partition(&ids, k)).collect();
    partition.sort();
    assert_eq!(partition, ids);
    Ok(())
}
#[test]
fn coverage_no_reads_and_legacy_fallback() -> Result<()> {
    for (x, y) in [
        (json!("NaN"), 1.),
        (json!(1), f64::INFINITY),
        (json!(464), 2.),
        (json!(0), -1.),
    ] {
        assert!(score::camera_point(&json!({"x":x,"y":y})).is_err())
    }
    let mut a = record();
    a["legacy"] = a["learned"].clone();
    let truth = trace_points(&a["legacy"])?;
    let mut b = a.clone();
    b["learned"] = Value::Null;
    let mut c = b.clone();
    c["legacy"] = Value::Null;
    a["learned"]["points"][4]["y"] = json!(155.5);
    let out = score::summarize(&[(&a, truth), (&b, truth), (&c, truth)])?;
    for (k, n) in [("good", 1), ("reads", 2), ("within6", 9), ("total", 15)] {
        assert_eq!(out["combined"][k], n)
    }
    assert_eq!(out["losses"], 2);
    assert!(score::distances(&json!({"points":[]}), &truth).is_err());
    let expected = json!({"reads":1,"labels":[1,0,1,1,1,0,0],"model":[2.,null,3.,3.,3.,null,null]});
    let y = [Some(1.), None, Some(0.), Some(0.), Some(0.), None, None];
    assert_eq!(
        delivery::errors(&[y], &[("model", vec![[3.; 7]])])?,
        expected
    );
    assert_eq!(
        delivery::errors(&[], &[("model", vec![])])?["model"],
        json!(vec![Value::Null; 7])
    );
    Ok(())
}
#[test]
fn duplicate_predictions_unmatched_labels_and_family_overlap() -> Result<()> {
    let dir = tempfile::tempdir().map_err(error)?;
    let root = dir.path();
    let pred = root.join("traces.jsonl");
    fs::write(&pred, format!("{0}\n{0}\n", record())).map_err(error)?;
    assert!(rows(&pred).is_err());
    let folder = root.join("answers");
    fs::create_dir(&folder).map_err(error)?;
    for k in ["a", "b", "c"] {
        save_json(
            &folder.join(format!("{k}.json")),
            &json!({"family":"dev","miss":k=="b","delivery":null,"values":(0..14).collect::<Vec<_>>()}),
        )?;
    }
    let records = approach::Records::from([
        ("a".into(), Some([1.; 28])),
        ("b".into(), Some([0.; 28])),
        ("c".into(), None),
    ]);
    let mut seen = BTreeSet::new();
    let table = approach::join(&records, &folder, &mut seen)?;
    assert_eq!(table.input.len(), 1);
    assert_eq!(table.target, [[3., 5., 7.]]);
    assert_eq!(
        table.counts,
        json!({"strikes":2,"qualified":1,"whiffs":1,"whiff_traces":1})
    );
    assert!(approach::join(&records, &folder, &mut seen).is_err());
    assert!(approach::join(&BTreeMap::new(), &folder, &mut BTreeSet::new()).is_err());
    let pts = records.keys().map(|k| (k.clone(), None)).collect();
    assert!(delivery::labels(&folder, &pts, &mut seen)
        .unwrap_err()
        .contains("overlap"));
    assert!(delivery::labels(&folder, &BTreeMap::new(), &mut seen).is_err());
    let fit = root.join("fit.json");
    save_json(&fit, &json!({"families":["dev"],"sha256":"other"}))?;
    save_json(&root.join("ClubDelivery.json"), &json!({}))?;
    assert!(delivery::score(root, root, None).is_err());
    let pred = records.keys().map(|k| (k.clone(), json!({}))).collect();
    assert!(score::synthetic(&pred, &folder, &fit)
        .unwrap_err()
        .contains("seen"));
    assert!(score::synthetic(&Rows::new(), &folder, &fit).is_err());
    Ok(())
}
#[test]
fn phone_controls_alternates_and_fallback() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(error)?;
    let root = tmp.path();
    let [pred, refs, base, marks, extra] =
        ["traces", "shots", "base", "marks", "controls"].map(|s| root.join(s));
    let mut net = delivery::Network {
        input_mean: [0.; 25],
        input_scale: [1.; 25],
        output_mean: [0.; 7],
        output_scale: [1.; 7],
        weights: vec![vec![vec![0.]; 25], vec![vec![1.]], vec![vec![1.; 7]]],
        biases: vec![vec![0.], vec![0.], vec![0.; 7]],
    };
    net.weights[0][1][0] = 1.;
    assert_eq!(net.predict(&[-1.; 25])?, [0.; 7]);
    let mut a = record();
    let mut b = a.clone();
    let mut c = a.clone();
    a["legacy"] = json!({});
    b["id"] = json!("08-0");
    b["legacy"] = b["learned"].take();
    c["id"] = json!("06-0");
    c["learned"] = Value::Null;
    fs::write(&pred, format!("{a}\n{b}\n{c}\n")).map_err(error)?;
    let fields: Value = DELIVERY
        .into_iter()
        .map(|k| (k.to_string(), json!(0)))
        .collect();
    save_json(
        &refs,
        &json!({"shots":[{"clip":7,"ref":fields},{"clip":8,"ref":fields},{"clip":null}]}),
    )?;
    let mut source = String::new();
    let mut csv = "id,k,x,y,extended_visible\n".to_string();
    for k in ["07-0", "08-0"] {
        source.push_str(&format!("{}\n", json!({"id":k,"values":vec![2;12]})));
        for (i, p) in trace_points(&a["learned"])?.iter().enumerate() {
            csv.push_str(&format!("{k},{i},{},{},1\n", p.x, p.y));
        }
    }
    fs::write(&base, source).map_err(error)?;
    fs::write(&marks, csv).map_err(error)?;
    fs::write(&extra, "06-0\n").map_err(error)?;
    let files = delivery::Phone {
        traces: &pred,
        answers: &refs,
        current: &base,
        centers: &marks,
        controls: &extra,
        alternate: Some(&pred),
    };
    let out = delivery::field(&net, files)?;
    assert_eq!(out["missingClip"], 1);
    assert_eq!(out["controlTracks"], 0);
    assert_eq!(out["paired"]["reads"], 1);
    assert_eq!(out["combined"]["reads"], 2);
    assert_eq!(out["paired"]["learned"], json!(vec![1.; 7]));
    assert_eq!(out["paired"]["current"], json!(vec![2.; 7]));
    assert_eq!(out["shared"]["learned"], out["shared"]["alternate"]);
    fs::write(&extra, "07-0\n").map_err(error)?;
    assert!(delivery::field(&net, files).is_err());
    Ok(())
}
fn archive() -> Result<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("LEAD_CLUB") {
        Ok(p.into())
    } else {
        Ok(rig::pose::archive()?
            .1
            .with_file_name("dimple-portrait-v4-1215")
            .join("club-v5"))
    }
}
fn matches(out: &Value, reference: &Value, location: &str) {
    match reference {
        Value::Object(row) => {
            for (k, v) in row {
                matches(&out[k], v, &format!("{location}/{k}"));
            }
        }
        Value::Array(items) => {
            let values = out.as_array().expect("array");
            assert!(values.len() >= items.len());
            for (k, v) in items.iter().enumerate() {
                matches(&values[k], v, &format!("{location}/{k}"));
            }
        }
        Value::Number(v) => assert!(
            (out.as_f64().unwrap_or(f64::NAN) - v.as_f64().unwrap()).abs() < 1e-8,
            "{location} {out} vs {reference}"
        ),
        _ => assert_eq!(out, reference, "{location}"),
    }
}
#[test]
#[ignore = "private historical captures, labels and frozen delivery network"]
fn archived_reports() -> Result<()> {
    let root = archive()?;
    let labels = root.join("../real-club-labels/labels.csv");
    let controls = root.join("controls.txt");
    let traces = root.join("phone.jsonl");
    let answers = root.join("../../dimple-square-replay-1215/polished/flight-250/score.json");
    let current = root.join("../verify/control.jsonl");
    let files = delivery::Phone {
        traces: &traces,
        answers: &answers,
        current: &current,
        centers: &labels,
        controls: &controls,
        alternate: None,
    };
    let phone = score::phone(&rows(&traces)?, &labels, &score::controls(&controls)?)?;
    matches(&phone, &read(&root.join("phone-summary.json"))?, "phone");
    let test = score::synthetic(
        &rows(&root.join("test.jsonl"))?,
        &root.join("extended/test/answers"),
        &root.join("cnn/fit.json"),
    )?;
    matches(&test, &read(&root.join("test-summary.json"))?, "test");
    let eval = delivery::score(&root, &root.join("delivery/frozen"), Some(files))?;
    matches(
        &eval,
        &read(&root.join("delivery/phone.eval.json"))?,
        "delivery",
    );
    let edited = root.join("adapted/crossfit.jsonl");
    let other = delivery::score(
        &root,
        &root.join("delivery/frozen"),
        Some(delivery::Phone {
            traces: &edited,
            alternate: Some(&traces),
            ..files
        }),
    )?;
    matches(
        &other,
        &read(&root.join("delivery/adapted/compare.json"))?,
        "crossfit",
    );
    eprintln!(
        "synthetic {} control and phone {:?}",
        test["whiff"]["attempts"], phone
    );
    Ok(())
}
#[test]
#[ignore = "private historical train and development split, release profile"]
fn archived_delivery_fit() -> Result<()> {
    let root = archive()?;
    let prior = read(&root.join("delivery/frozen/fit.json"))?;
    let tmp = tempfile::tempdir().map_err(error)?;
    let fit = delivery::fit_archived(&root, &tmp.path().join("delivery"))?;
    for key in [
        "fields",
        "train",
        "development",
        "median",
        "medianMAE",
        "families",
    ] {
        matches(&fit[key], &prior[key], key)
    }
    eprintln!(
        "delivery refit epochs {} MAE {} frozen {}",
        fit["epochs"], fit["devMAE"], prior["devMAE"]
    );
    for (a, b) in list(&fit["devMAE"])?.iter().zip(list(&prior["devMAE"])?) {
        assert!((number(a)? - number(b)?).abs() < 0.15);
    }
    Ok(())
}
#[cfg(target_os = "macos")]
#[test]
#[ignore = "private synthetic fixture, native CGL"]
fn archived_extended_camera() -> Result<()> {
    let root = archive()?;
    let tmp = tempfile::tempdir().map_err(error)?;
    data::generate_archived(tmp.path(), "test", 1, true, 4000)?;
    let folder = tmp.path().join("test");
    let ids = data::input_ids(&folder.join("inputs"))?;
    assert_eq!(ids.len(), 8);
    for id in ids {
        let file = format!("inputs/{id}.json");
        let (meta, image) = data::read_input(&folder.join(&file))?;
        let (old, previous) = data::read_input(&root.join("extended/test").join(&file))?;
        matches(&meta, &old, "camera");
        let mae = image
            .iter()
            .zip(previous)
            .map(|(a, b)| a.abs_diff(b) as usize)
            .sum::<usize>() as f64
            / image.len() as f64;
        let file = format!("answers/{id}.json");
        let label = read(&folder.join(&file))?;
        let reference = read(&root.join("extended/test").join(&file))?;
        for key in ["family", "club", "miss", "view", "delivery"] {
            matches(&label[key], &reference[key], key);
        }
        let diff = centers(&label, P::splat(-999.))?
            .into_iter()
            .zip(centers(&reference, P::splat(-999.))?)
            .map(|(a, b)| a.distance(b))
            .fold(0., f64::max);
        eprintln!(
            "test {} {} luma MAE {mae} max centroid error {diff}",
            label["view"], label["miss"]
        );
        assert!(mae < 2. && diff < 0.12);
    }
    Ok(())
}
