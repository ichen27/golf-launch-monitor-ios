use super::*;
fn example() -> (Value, Value) {
    (
        json!({"engine":"arc-lab/materials-v2","fps":240,"positions_m":[[0,0,0],[0.1,0.02,0.04],[0.2,0.04,0.03],[1,1,1]],
        "events":[{"kind":"club","time":0},{"kind":"ground","time":2.5/240.,"position":[0.25,0.05,0],"incoming":[3,4,-5],"omegaIn":[0,-PI,0]},
        {"kind":"ground","time":3.5/240.,"position":[1,1,1]}]}),
        json!({"source":"synthetic","target":{"forward":0.22,"right":0.09,"peak":0.05,"hang":3./240.,"descent":42,"landingSpeedMps":50f64.sqrt(),"landingSpinRpm":29},
    "track":{"timeS":[0.5/240.,2.25/240.,2.5/240.,3./240.],"positionsM":[[0.05,0.01,0.02],[0.225,0.045,0.015],[0.25,0.05,0],[0.22,0.09,0]]}}),
    )
}
fn delivery() -> Value {
    json!({"ball":"golf","surface":"fairway","fps":240,"delivery":{"club":"7 Iron","clubSpeed":81,"dynamicLoft":25,"attack":-4,"path":0,"face":0,"side":0,"height":0}})
}
fn near(value: &Value, expected: f64) {
    assert!(
        (number(value).unwrap() - expected).abs() < 1e-10,
        "{value} != {expected}"
    );
}

#[test]
fn first_landing_excludes_bounces_and_preserves_fractional_keys() -> Result<()> {
    let (mut shot, mut reference) = example();
    let out = compare(&shot, &reference)?;
    assert_eq!(out["mode"], "club");
    near(&out["landing_miss_m"], 0.05);
    for (field, expected) in [
        ("hang", -0.5 / 240.),
        ("peak", -0.01),
        ("descent", 3.),
        ("landingSpeedMps", 0.),
        ("landingSpinRpm", 1.),
    ] {
        near(&out["signed_errors"][field], expected);
    }
    assert_eq!(out["track"]["compared"], 3);
    assert_eq!(out["track"]["past_simulated_landing"], 1);
    near(&out["track"]["max_distance_m"], 0.);
    shot["events"][1]["time"] = json!(31. / 240.);
    shot["positions_m"] = json!(vec![[0.1, 0.02, 0.04]; 32]);
    shot["positions_m"][0] = json!([0, 0, 0]);
    shot["positions_m"][31] = json!([5, 10, 12]);
    reference["target"]["hang"] = json!(31. / 240.);
    reference["track"] = json!({"timeS":[31./240.],"positionsM":[[0.25,0.05,0]]});
    let out = compare(&shot, &reference)?;
    near(&out["track"]["mean_distance_m"], 0.);
    near(&out["signed_errors"]["peak"], -0.01);
    Ok(())
}

#[test]
fn partial_observations_do_not_impute_missing_landmarks() -> Result<()> {
    let (shot, mut r) = example();
    r["source"] = json!("independent");
    r["target"] = json!({"hang":3./240.,"landingSpeedMps":6.});
    r["track"]["positionsM"][0][2] = json!(0.05);
    let result = compare(&shot, &r)?;
    assert!(result["landing_miss_m"].is_null());
    near(&result["track"]["mean_distance_m"], 0.01);
    near(&result["track"]["rms_distance_m"], 0.03 / 3f64.sqrt());
    near(&result["track"]["bias_m"][2], -0.01);
    r["track"] = json!({"timeS":[3./240.],"positionsM":[[0.22,0.09,0]]});
    assert_eq!(
        compare(&shot, &r)?["track"],
        json!({"observed":1,"compared":0,"past_simulated_landing":1})
    );
    r["target"].as_object_mut().unwrap().remove("hang");
    assert!(compare(&shot, &r).is_err());
    r.as_object_mut().unwrap().remove("track");
    near(
        &compare(&shot, &r)?["signed_errors"]["landingSpeedMps"],
        50f64.sqrt() - 6.,
    );
    Ok(())
}
#[test]
fn normalized_targets_are_complete_and_exclude_tracks() -> Result<()> {
    let (mut shot, mut r) = example();
    shot["events"].as_array_mut().unwrap().remove(0);
    r["source"] = json!("normalized");
    assert!(compare(&shot, &r).is_err());
    for name in ["landingSpeedMps", "landingSpinRpm"] {
        r["target"].as_object_mut().unwrap().remove(name);
    }
    assert!(compare(&shot, &r).is_err());
    r.as_object_mut().unwrap().remove("track");
    let scored = compare(&shot, &r)?;
    assert_eq!(scored["mode"], "supplied_launch");
    assert!(scored["track"].is_null());
    assert!(scored["signed_errors"].get("landingSpinRpm").is_none());
    for angle in [-90, -3, 0, 90] {
        r["target"]["descent"] = json!(angle);
        assert_eq!(compare(&shot, &r).is_ok(), angle > 0);
        for source in ["independent", "synthetic"] {
            let result = compare(&shot, &json!({"source":source,"target":{"descent":angle}}))?;
            near(&result["signed_errors"]["descent"], f64::from(45 - angle));
        }
    }
    Ok(())
}

#[test]
fn rejected_inputs_and_outputs() -> Result<()> {
    let req = delivery();
    validate_request(&req)?;
    let mut wind = req.clone();
    wind["air"] = json!({"wind":[0,1,-2],"density":1.1});
    validate_request(&wind)?;
    for (key, edit) in [
        ("launch", json!({})),
        ("target", json!({})),
        ("faceFrame", json!("unknown")),
        ("air", json!({"density":1.2,"pressureHpa":900})),
        ("air", json!({"wind":[5,1]})),
        ("air", json!({"windMph":20})),
        ("air", json!({"density":0.})),
    ] {
        let mut bad = req.clone();
        bad[key] = edit;
        assert!(validate_request(&bad).is_err());
    }
    wind["delivery"]["spinRate"] = json!(4000);
    assert!(validate_request(&wind).is_err());
    let (shot, r) = example();
    for (k, v) in [
        ("fps", json!(30)),
        ("engine", json!("Matched")),
        ("positions_m", json!([[0, 0, 0]])),
        ("events", json!([{"kind":"barrier"}])),
    ] {
        let mut invalid = shot.clone();
        invalid[k] = v;
        assert!(compare(&invalid, &r).is_err());
    }
    for times in [
        vec![0.],
        vec![0.001, 0.001],
        vec![0.002, 0.001],
        vec![0.05],
        vec![f64::NAN],
    ] {
        let mut bad = r.clone();
        bad["track"] = json!({"timeS":times,"positionsM":vec![[0,0,0];times.len()]});
        assert!(compare(&shot, &bad).is_err());
    }
    for (k, v) in [
        ("descent", json!(-91)),
        ("descent", json!(91)),
        ("hang", Value::Null),
        ("peak", json!(false)),
        ("landingSpinRpm", json!(-1)),
    ] {
        let mut bad = r.clone();
        bad["target"][k] = v;
        assert!(compare(&shot, &bad).is_err());
    }
    Ok(())
}

#[test]
fn pinned_wind_terrain_and_supplied_launch() -> Result<()> {
    let Some(path) = std::env::var_os("ARC_MATERIAL_CHECKOUT") else {
        return Ok(());
    };
    let arc = Path::new(&path);
    let mut req = delivery();
    let calm = simulate(arc, &req)?;
    req["air"] = json!({"wind":[0,4,0],"temperatureC":20,"pressureHpa":920,"humidityPct":50});
    let wind = simulate(arc, &req)?;
    assert_eq!(wind["launch"], calm["launch"]);
    near(&calm["properties"]["air"]["density"], 1.184);
    assert_eq!(wind["properties"]["air"]["wind"], json!([0, 4, 0]));
    assert!(number(&wind["properties"]["air"]["density"])? < 1.184);
    assert!(number(&wind["summary"]["sideM"])? > number(&calm["summary"]["sideM"])?);
    let batch = bridge(
        "trackman_forward.mjs",
        arc,
        &json!({"requests":[{"launch":{"speed":100,"loft":22,"direction":-1,"spin":5000,"axis":2}},{"delivery":req["delivery"]}]}),
    )?;
    for (i, mode) in ["supplied_launch", "club"].into_iter().enumerate() {
        let shot = &batch["simulations"][i];
        let out = compare(
            shot,
            &json!({"source":"normalized","target":{"forward":120,"right":-2,"peak":25,"hang":5,"descent":40}}),
        )?;
        assert_eq!(out["mode"], mode);
        near(
            &out["signed_errors"]["hang"],
            number(&shot["summary"]["hangS"])? - 5.,
        );
        assert!(
            (number(&out["signed_errors"]["peak"])? + 25. - number(&shot["summary"]["apexM"])?)
                .abs()
                < 0.0002
        );
    }
    let mut req = delivery();
    req["terrain"] = json!([[-1, 0], [0, 0], [2, 0], [300, 14]]);
    req["delivery"] = json!({"club":"Driver","clubSpeed":100,"dynamicLoft":4,"attack":-5,"path":0,"face":0,"side":0,"height":0});
    let shot = simulate(arc, &req)?;
    let hit = &shot["events"][1];
    let v = point(&hit["incoming"])?;
    assert!(v.z > 0.);
    let p = point(&hit["position"])?;
    let result = compare(
        &shot,
        &json!({"source":"synthetic","target":{"forward":p.x,"right":p.y,"peak":p.z,"hang":hit["time"],"descent":-v.z.atan2(v.x.hypot(v.y)).to_degrees()}}),
    )?;
    for error in result["signed_errors"].as_object().unwrap().values() {
        near(error, 0.);
    }
    Ok(())
}

pub(crate) fn example_equipment(arc: &Path) -> Result<Value> {
    let setups=Command::new("node").args(["--input-type=module","-e",
        "const {loadEngine}=await import(process.argv[2]); const {exampleSetups}=await loadEngine(process.argv[3]); console.log(JSON.stringify({setups:exampleSetups}))", "read-fixture"])
        .arg(Path::new(VISION).join("material_replay.mjs")).arg(arc).output()?;
    if !setups.status.success() {
        return Err(String::from_utf8_lossy(&setups.stderr).to_string().into());
    }
    Ok(serde_json::from_slice(&setups.stdout)?)
}

#[test]
fn pinned_curved_face_requires_a_frame_before_observations() -> Result<()> {
    let Some(path) = std::env::var_os("ARC_MATERIAL_CHECKOUT") else {
        return Ok(());
    };
    let arc = Path::new(&path);
    let study = example_equipment(arc)?;
    let req = json!({"ball":"golf","surface":"fairway","fps":240,"setupId":"wide-soft","golfStudy":study,"delivery":{"club":"Driver","clubSpeed":96,"side":19,"height":6,"attack":2,"path":0,"face":2,"dynamicLoft":17}});
    let tmp = tempfile::tempdir()?;
    let reference = tmp.path().join("reference.json");
    assert!(evaluate(arc, req.clone(), &reference)
        .unwrap_err()
        .to_string()
        .contains("curved head requires faceFrame"));
    let batch = bridge(
        "trackman_forward.mjs",
        arc,
        &json!({"study":study,"requests":[{"setupId":"wide-soft","delivery":req["delivery"]}]}),
    )?;
    let local = &batch["simulations"][0];
    let center = simulate(arc, &req)?;
    assert_ne!(center["launch"], local["launch"]);
    let mut req = req;
    req["faceFrame"] = json!("center");
    assert_eq!(simulate(arc, &req)?, center);
    req["faceFrame"] = json!("strike");
    let strike = simulate(arc, &req)?;
    assert_eq!(strike["events"], local["events"]);
    assert_eq!(strike["launch"], local["launch"]);
    let p = point(&local["events"][1]["position"])?;
    super::super::write(
        &reference,
        &json!({"source":"synthetic","target":{"forward":p.x,"right":p.y}}),
    )?;
    let report = evaluate(arc, req, &reference)?;
    assert_eq!(report["face_frame"], "strike");
    near(&report["landing_miss_m"], 0.);
    Ok(())
}
