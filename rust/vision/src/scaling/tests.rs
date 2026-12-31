use super::{
    data::{Samples, Split},
    *,
};

#[test]
fn checkpoint_roundtrip() -> Result<()> {
    tch::set_num_threads(1);
    let temp = tempfile::tempdir()?;
    let x = Tensor::randint(256, [2, 5, 32, 32, 3], (Kind::Uint8, Device::Cpu));
    let b = Tensor::from_slice(&[13f32, 0.93, 11., 0.9]).view([2, 2]);
    let model = Refiner::new("A", Device::Cpu)?;
    let y = model.predict(&x, &b, 1)?;
    model.save(&temp.path().join("A.pt"), 1)?;
    let loaded = Refiner::restore(temp.path(), "A", Device::Cpu)?;
    assert!(loaded.predict(&x, &b, 1)?.equal(&y));
    assert!(y.abs().max().double_value(&[]) <= 2.);
    assert!(Refiner::restore(temp.path(), "Z", Device::Cpu).is_err());
    Ok(())
}

#[test]
#[ignore = "released scaling study weights and archived development set"]
fn archived_refiners() -> Result<()> {
    tch::set_num_threads(2);
    let dir = std::path::PathBuf::from(std::env::var("LEAD_ROUNDS")?).join("scaling");
    assert!(Samples::read(&dir, Split::Dev).is_err());
    let data = Samples::load(&dir, Split::Dev, true)?;
    let target = data.targets.unwrap();
    assert_eq!(target.size(), [2300, 3]);
    let mut failures = vec![];
    for name in NAMES.into_iter().chain(["student"]) {
        let record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(format!("{name}.json")))?)?;
        let model = Refiner::restore(&dir, name, Device::Cpu)?;
        assert_eq!(record["parameters"], model.parameters());
        let y = model.predict(&data.images, &data.base, 64)?;
        let mae = Vec::<f32>::try_from((y - &target).abs().mean_dim(0, false, Kind::Float))?;
        let reference =
            &record["history"][record["best_epoch"].as_u64().unwrap() as usize - 1]["dev_mae_px"];
        let peak = mae
            .iter()
            .enumerate()
            .map(|(i, &v)| (v as f64 - reference[i].as_f64().unwrap()).abs())
            .fold(0., f64::max);
        eprintln!("{name}: MAE {mae:?}, max dev delta {peak}");
        if peak > 0.0001 || mae.iter().any(|v| !v.is_finite()) {
            failures.push(name)
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
    Ok(())
}
#[test]
fn aligned_edges_and_split_guards() -> Result<()> {
    let video = crate::ball::Video {
        frames: (0..5).map(|i| vec![i; 32 * 32 * 3]).collect(),
        truth: vec![],
        info: serde_json::Value::Null,
        w: 32,
        h: 32,
    };
    for (i, want) in [
        (0, [0, 0, 0, 1, 2]),
        (2, [0, 1, 2, 3, 4]),
        (4, [2, 3, 4, 4, 4]),
    ] {
        let values = data::window(&video, i, [15.5, 15.5])?;
        assert!(values.chunks(32 * 32 * 3).map(|p| p[0]).eq(want));
    }
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("train");
    std::fs::create_dir(&path)?;
    assert!(Samples::read(temp.path(), Split::Train).is_err());
    let mut f = lead::npz::Writer::create(&path.join("00000.npz"))?;
    f.string("curriculum", "bag-v3")?;
    f.integers("seeds", &[6400000])?;
    f.integers("counts", &[1])?;
    f.rows("rows", &[[0.; 8]])?;
    f.string("meta", "[]")?;
    f.bytes("x", &[1, 5, 32, 32, 3], &vec![0; 5 * 32 * 32 * 3])?;
    f.finish()?;
    assert!(Samples::read(temp.path(), Split::Train)
        .is_err_and(|e| e.to_string().contains("mixed split")));
    Ok(())
}

fn published(name: &str) -> Result<serde_json::Value> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/scaling");
    Ok(serde_json::from_slice(&std::fs::read(
        dir.join(format!("{name}.json")),
    )?)?)
}
#[test]
fn reports_are_paired_and_chart_matches() -> Result<()> {
    let training = published("training")?;
    let teachers = train::teachers(&training)?;
    assert_eq!(training["student"]["teachers"], serde_json::json!(teachers));
    let temp = tempfile::tempdir()?;
    std::fs::write(temp.path().join("A.pt"), "wrong")?;
    assert!(
        train::checkpoints(temp.path(), Device::Cpu, Some(&training))
            .is_err_and(|e| e.to_string().contains("unexpected checkpoint"))
    );
    let mut checked = 0;
    for line in include_str!("../../../../examples/scaling/SHA256SUMS").lines() {
        let mut fields = line.split_whitespace();
        let digest = fields.next().unwrap();
        let file = fields.next().unwrap();
        if file == "scaling-inputs.zip" {
            continue;
        }
        let name = file.strip_suffix(".pt").unwrap();
        assert_eq!(training[name]["sha256"], digest);
        checked += 1;
    }
    assert_eq!(checked, training.as_object().unwrap().len());
    for (split, first) in [("regression", 6400000), ("fresh", 6400240)] {
        let study = published(split)?;
        let models = study["results"].as_object().unwrap();
        assert_eq!(study["teachers"], training["student"]["teachers"]);
        assert_eq!(models.len(), 10);
        let baseline = models["baseline"]["shots"].as_array().unwrap();
        for (name, model) in models {
            let shots = model["shots"].as_array().unwrap();
            assert_eq!(shots.len(), 240);
            assert!(shots
                .iter()
                .enumerate()
                .all(|(i, s)| s["seed"] == first + i));
            let summary = score::summarize(shots)?;
            for key in [
                "total",
                "passed",
                "no_read",
                "long",
                "short",
                "control",
                "foam",
                "speed_boundary",
            ] {
                assert_eq!(summary[key], model["summary"][key], "{name} {key}");
            }
            if name != "baseline" {
                let comparison = score::comparison(shots, baseline)?;
                for key in ["gained", "lost", "paired_delta_95pct"] {
                    assert_eq!(comparison[key], model["summary"][key], "{name} {key}")
                }
            }
        }
        assert!(score::comparison(&baseline[1..], &baseline[..239]).is_err());
    }
    let mut fresh = published("fresh")?;
    let bench = published("benchmark")?;
    let svg = chart::render(&fresh["results"], &training, &bench)?;
    let original = include_str!("../../../../examples/scaling/comparison.svg");
    for (i, (a, b)) in svg.lines().zip(original.lines()).enumerate() {
        assert_eq!(a, b, "line {}", i + 1)
    }
    assert_eq!(svg, original);
    fresh["results"]["A"]["summary"]["no_read"] = serde_json::json!(240);
    assert!(chart::render(&fresh["results"], &training, &bench).is_err());
    Ok(())
}
#[test]
fn control_does_not_require_launch() -> Result<()> {
    let mut metadata = serde_json::json!({"frames":5,"seed":1,"camera":{"eye":[1.,2.,3.],"aim":[0.,0.,0.],"focal":500.},"exposure":0.001,"miss":true,"foam":false});
    let a = score::clip(&metadata, &[], &[], 5)?;
    metadata["miss"] = false.into();
    metadata["foam"] = true.into();
    let b = score::clip(&metadata, &[], &[], 5)?;
    let report = score::summarize(&[a, b])?;
    for k in ["control", "foam"] {
        assert_eq!(report[k]["total"], 1)
    }
    assert!(report["mae"].is_null());
    assert_eq!(report["total"], 0);
    Ok(())
}
