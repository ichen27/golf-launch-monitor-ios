use super::*;
use crate::{npz::Writer, portrait::matrix::sample, spin_evidence::tests::compare_fields};

fn examples() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/benchmark"
    ))
}

#[test]
fn split_assignment_and_locks() -> Result<()> {
    let mut seeds = BTreeSet::new();
    for (split, blocks) in [("dev", 1), ("test", 5)] {
        let trials = plan(split, "example")?;
        let cfg = lock(split)?;
        assert_eq!(trials, plan(split, "example")?);
        assert_eq!(trials.len(), blocks * 400);
        assert_eq!(cfg["count"], trials.len());
        for mass in [4, 7, 9, 13] {
            assert_eq!(
                trials.iter().filter(|t| t.foam_grams == Some(mass)).count(),
                15 * blocks
            );
        }
        for t in &trials {
            assert!(seeds.insert(t.seed));
            assert!(t.seed >= 8_000_000);
            assert!((7..=11).contains(&t.lead));
            assert!(t.exposure > 0. && t.exposure <= 1. / 240.);
            assert_eq!(t.group == "control", t.kind == "whiff");
        }
        for (name, size) in [("core", 240), ("stress", 60), ("foam", 60), ("control", 40)] {
            for (inside, env) in [(true, "indoor"), (false, "outdoor")] {
                let mut counts = BTreeMap::new();
                for t in trials
                    .iter()
                    .filter(|t| t.group == name && t.inside == inside)
                {
                    *counts.entry(t.stratum).or_insert(0) += 1;
                }
                assert_eq!(counts.values().sum::<usize>(), size * blocks / 2);
                assert_eq!(cfg["coverage"][name]["environment"][env], size * blocks / 2);
                if name == "core" {
                    assert!(counts.values().all(|&n| n == 20 * blocks));
                }
            }
        }
    }
    assert_ne!(plan("test", "a")?, plan("test", "b")?);
    Ok(())
}

#[test]
fn public_development_assignment() -> Result<()> {
    let answers = locked(
        &examples().join("dev-answers.json"),
        &lock("dev")?["answers_sha256"],
    )?;
    let mut expected = BTreeMap::new();
    for row in map(&answers)?.values() {
        let grams = if row["group"] == "foam" {
            parse::<f64>(&row["grams"])?.round() as usize
        } else {
            0
        };
        let key = json!([
            row["group"],
            row["stratum"],
            row["kind"],
            row["club"],
            row["color"],
            row["angle"],
            row["cm"],
            row["environment"],
            grams,
            (parse::<f64>(&row["exposure_ms"])? * 1e9).round() as u64
        ]);
        *expected.entry(key.to_string()).or_insert(0) += 1;
    }
    let mut unmatched = vec![];
    for t in plan("dev", "example")? {
        let key = json!([
            t.group,
            t.stratum,
            t.kind,
            t.club,
            t.color,
            t.angle,
            t.cm,
            if t.inside { "indoor" } else { "outdoor" },
            t.foam_grams.unwrap_or_default(),
            (t.exposure * 1e12).round() as u64
        ]);
        if let Some(v) = expected.get_mut(&key.to_string()).filter(|n| **n > 0) {
            *v -= 1;
        } else {
            unmatched.push(key);
        }
    }
    assert!(
        unmatched.is_empty(),
        "{} unmatched trials, example {:?}, expected {:?}",
        unmatched.len(),
        unmatched.first(),
        expected.iter().find(|(_, n)| **n > 0)
    );
    Ok(())
}

#[test]
fn recorded_scores_for_all_development_clips() -> Result<()> {
    let cfg = lock("dev")?;
    let answers = locked(&examples().join("dev-answers.json"), &cfg["answers_sha256"])?;
    let example = read(&examples().join("dev-example.json"))?;
    let pred = launch::validate(&example, &answers, &cfg["inputs_sha256"])?;
    let result = score_launch(&answers, pred, None)?;
    let expected = read(&examples().join("dev-scores.json"))?;
    compare_fields("published", &result, &expected["scores"], 1e-12);
    compare_fields("replayed", &expected["scores"], &result, 1e-12);
    Ok(())
}

#[test]
fn inference_receives_only_setup_and_frames() -> Result<()> {
    let t = plan("dev", "example")?
        .into_iter()
        .find(|t| t.foam_grams == Some(7))
        .unwrap();
    let mut info = sample(&t.club, t.kind, t.seed, true, Some(7.), None)?;
    let fields = json!({"inside":t.inside,"cm":t.cm,"angle":t.angle,"color":t.color,"exposure":t.exposure,"start":-(t.lead as i64),"empirical":false,"crop":[0,0,960,540],"camera":{"eye":[-2,0,1],"aim":[0,0,0],"width":960,"height":540,"focal":840,"k1":0,"readout":0,"seed":t.seed},"light":"day"});
    info.as_object_mut().unwrap().extend(map(&fields)?.clone());
    let tmp = tempfile::tempdir().map_err(error)?;
    let dir = tmp.path();
    let raw = dir.join("raw.npz");
    let render = |info: &Value| -> Result<()> {
        let mut file = Writer::create(&raw)?;
        file.string("info", &info.to_string())?;
        file.bytes("images", &[20], &(0..20).collect::<Vec<_>>())?;
        file.integers("sizes", &[1; 20])?;
        let truth: Vec<[f64; 5]> = (0..20)
            .map(|i| std::array::from_fn(|k| (i * 5 + k) as f64))
            .collect();
        file.rows("truth", &truth)?;
        file.finish()
    };
    render(&info)?;
    let (bytes, setup, answer) = unpack(&raw, &t)?;
    assert_eq!(answer["grams"].as_f64(), Some(7.));
    assert!(setup["camera"].get("seed").is_none());
    assert!(map(&setup)?.keys().map(String::as_str).eq([
        "camera",
        "diameter_mm",
        "exposure_s",
        "fps",
        "frames",
        "grams",
        "sha256",
        "tee_m"
    ]));
    fs::remove_file(&raw).map_err(error)?;
    info["private_plate"] = json!(true);
    render(&info)?;
    assert!(unpack(&raw, &t).is_err());
    fs::remove_file(&raw).map_err(error)?;
    let uid = &setup["sha256"].as_str().unwrap()[..24];
    let clip = dir.join(format!("{uid}.npz"));
    fs::write(&clip, bytes).map_err(error)?;
    let mut reader = Reader::open(&clip)?;
    assert!(!reader.contains("truth") && !reader.contains("info"));
    assert_eq!(reader.integers("sizes")?, [1; 20]);
    assert_eq!(reader.bytes("images")?.1, (0..20).collect::<Vec<_>>());
    let manifest = dir.join("dev-inputs.json");
    let meta = json!({uid:setup});
    fs::write(&manifest, meta.to_string()).map_err(error)?;
    let cfg = json!({"count":1,"split":"dev","inputs_sha256":digest(&manifest)?});
    assert_eq!(inputs(dir, &cfg)?, meta);
    fs::write(&clip, b"changed").map_err(error)?;
    assert!(inputs(dir, &cfg).is_err());
    Ok(())
}

#[test]
fn prediction_integrity_and_simultaneous_limits() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(error)?;
    let bad = tmp.path().join("duplicate.json");
    for text in [r#"{"id":null,"id":null}"#, r#"{"id":[NaN,1,1]}"#] {
        fs::write(&bad, text).map_err(error)?;
        assert!(read(&bad).is_err());
    }
    for pred in [
        json!({}),
        json!({"id":null,"extra":null}),
        json!({"id":[true,0,0]}),
        json!({"id":[1,2]}),
        json!({"id":[null,0,1]}),
    ] {
        assert!(launch::validate(
            &json!({"inputs_sha256":"a","predictions":pred}),
            &json!({"id":{}}),
            &json!("a")
        )
        .is_err());
    }
    assert!(launch::validate(
        &json!({"inputs_sha256":"wrong","predictions":{"id":null}}),
        &json!({"id":{}}),
        &json!("a")
    )
    .is_err());
    let row =
        json!({"group":"core","stratum":"driver","environment":"indoor","reference":[100,12,-5]});
    let rows = vec![("a", &row), ("b", &row), ("c", &row)];
    assert!(launch::passed(&row, &json!([103, 10.5, -3.5]))?);
    for p in [
        json!([103.001, 12, -5]),
        json!([100, 13.501, -5]),
        json!([100, 12, -6.501]),
        Value::Null,
    ] {
        assert!(!launch::passed(&row, &p)?);
    }
    let pred = json!({"a":[100,12,-5],"b":null,"c":[106,12,-5]});
    let base = json!({"a":null,"b":null,"c":null});
    let result = launch::summary(&rows, &pred)?;
    for k in ["passed", "inaccurate_reads", "no_reads"] {
        assert_eq!(result[k], 1);
    }
    assert_eq!(result["mae"][0], json!(3.0));
    assert_eq!(
        launch::compare(&rows, &pred, &pred)?["paired95"],
        json!([0., 0.])
    );
    assert_eq!(launch::compare(&rows, &pred, &base)?["gains"], 1);
    assert!(launch::summary(&rows, &base)?["mae"].is_null());
    let whiff = json!({"group":"control","reference":null});
    let rows = vec![("a", &whiff), ("b", &whiff), ("c", &whiff)];
    assert_eq!(launch::summary(&rows, &pred)?["false_launches"], 2);
    Ok(())
}

#[test]
fn calibrated_off_axis_rest_and_row_time() -> Result<()> {
    let info = json!({"camera":{"eye":[-2.2,0.6,0.77],"aim":[0.15,0.1,0.27],"focal":830,"k1":-0.12,"readout":0.002},"fps":240,"diameter_mm":42.67,"tee_m":0.046});
    let (cam, raw, mount) = native::camera_setup("test", &info)?;
    let vector = |key: &str| -> Result<V> { Ok(V::from_array(parse(&mount[key])?)) };
    let up = vector("up")?;
    let rest = vector("rest")?;
    assert!((up.cross(vector("forward")?) - cam.rotation.y_axis).length() < 1e-12);
    assert!((cam.height + rest.dot(up) - (0.046 + RADIUS)).abs() < 1e-12);
    let after = native::pinhole(cam, &[[0.0283, raw[0], raw[1], raw[2], 0.82]]);
    assert_eq!(after.len(), 1);
    let expected = CENTER + rest.truncate() * FLIP * (cam.focal / rest.z);
    for (a, b) in after[0].into_iter().zip([
        0.0283,
        expected.x,
        expected.y,
        2. * RADIUS * cam.focal / rest.z,
        0.82,
    ]) {
        assert!((a - b).abs() < 1e-7);
    }
    assert!(native::pinhole(cam, &[[0., -2000., -4000., 12., 0.8]]).is_empty());
    Ok(())
}

#[test]
fn reversed_and_unresolved_are_no_reads() -> Result<()> {
    let mut fit =
        json!({"result":"resolved","velocity":[20,1,2],"mph":45,"elevation":5,"direction":2});
    assert_eq!(native::launch(&fit)?, Some([45., 5., 2.]));
    fit["velocity"] = json!([-20, 1, 2]);
    assert_eq!(native::launch(&fit)?, None);
    fit["velocity"] = json!([20, 1, 2]);
    fit["result"] = json!("tentative");
    assert_eq!(native::launch(&fit)?, None);
    assert_eq!(native::launch(&json!({"result":"noFit"}))?, None);
    Ok(())
}

#[test]
fn zipped_clips_must_be_complete_unique_and_intact() -> Result<()> {
    use sha2::{Digest, Sha256};
    let tmp = tempfile::tempdir().map_err(error)?;
    let root = tmp.path();
    let bytes = b"fixture";
    let metadata = json!({"a":{"sha256":format!("{:x}",Sha256::digest(bytes))}});
    let path = root.join("dev-inputs.json");
    fs::write(&path, metadata.to_string()).map_err(error)?;
    let cfg = json!({"split":"dev","count":1,"inputs_sha256":digest(&path)?});
    let check = || {
        native::archived_inputs(root, &cfg, |id, info, clip| {
            assert_eq!(id, "a");
            assert_eq!(info, &metadata["a"]);
            assert_eq!(clip, bytes);
            Ok(())
        })
    };
    let save = |index: usize, blob: &[u8]| -> Result<()> {
        let file = fs::File::create(root.join(format!("dev-{index}.zip"))).map_err(error)?;
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("a.npz", zip::write::SimpleFileOptions::default())
            .map_err(error)?;
        zip.write_all(blob).map_err(error)?;
        zip.finish().map_err(error)?;
        Ok(())
    };
    assert!(check().unwrap_err().contains("incomplete"));
    save(1, b"bad")?;
    assert!(check().unwrap_err().contains("corrupt"));
    save(1, bytes)?;
    check()?;
    save(2, bytes)?;
    assert!(check().unwrap_err().contains("duplicate"));
    Ok(())
}
