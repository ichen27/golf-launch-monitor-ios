use super::*;
use crate::venue::P;

fn detectors() -> Result<Detectors> {
    let arm = |ratio| {
        let mut rows = vec![([0.; 17], None); 50];
        rows.extend([([1.; 17], Some([0.25, -0.5, ratio])); 50]);
        assert!(Arm::fit(&rows[..99]).is_err());
        Arm::fit(&rows)
    };
    Ok(Detectors {
        day: arm(1.)?,
        mixed: arm(1.25)?,
    })
}

#[test]
fn fitting_rejects_real_or_relabelled_images_before_reading_pixels() -> Result<()> {
    let mut train = inventory()
        .into_iter()
        .filter(|r| r["split"] == "train")
        .collect::<Vec<_>>();
    let first = train[0].clone();
    for (field, value) in [
        ("dataset", json!("divot")),
        ("seed", json!(super::super::ORIGINAL)),
        ("file", json!("FullShot/All-Behind.mp4")),
    ] {
        train[0] = first.clone();
        train[0][field] = value;
        assert!(Detectors::fit(&train).is_err());
    }
    let d = detectors()?;
    assert!(d
        .variant(
            &json!({"dataset":"divot","seed":1,"view":"lead","variant":"day"}),
            None
        )
        .is_err());
    assert_eq!(d.day.counts, json!({"disks":50,"candidates":100}));
    assert_eq!(d.mixed.refiner.trees().count(), 48);
    Ok(())
}

#[test]
fn exposure_selection_truncation_and_no_read_receipt() -> Result<()> {
    let detectors = detectors()?;
    let camera = optics::sample(123, "trail", false)?.camera;
    let mut row = json!({"split":"dev","event_id":"trial","view":"trail","variant":"day"});
    let pixels: Candidates = [(2, 0.), (16, 1.), (17, 1.)]
        .map(|(tick, x)| {
            (
                tick,
                optics::Proposal {
                    pixel: P::new(300., 120.),
                    diameter: 8.,
                    features: [x; 17],
                },
            )
        })
        .into();
    let jobs = detectors.requests(
        &row,
        &camera,
        (pixels.clone(), "mixed"),
        json!({"control":false}),
    )?;
    assert_eq!(jobs.len(), 4);
    assert_eq!(jobs[0].request["observations"][0][3], 8.);
    assert_eq!(
        jobs[1].request["observations"],
        jobs[2].request["observations"]
    );
    assert_eq!(
        jobs[2].request["observations"][0],
        json!([16. / 240., 300.25, 119.5, 10., 1.])
    );
    assert_eq!(jobs[2].request["observations"].as_array().unwrap().len(), 2);
    assert_eq!(jobs[3].request["observations"].as_array().unwrap().len(), 1);
    row["split"] = json!("train");
    let fitting = detectors.requests(&row, &camera, (pixels, "day"), Value::Null)?;
    assert_eq!(fitting.len(), 1);
    assert_eq!(fitting[0].label["arm"], "auto");
    assert_eq!(
        fitting[0].request["observations"],
        jobs[0].request["observations"]
    );
    let results = jobs
        .into_iter()
        .map(|j| {
            let response = json!({"id":j.request["id"],"result":"noFit","count":0});
            (j, response)
        })
        .collect::<Vec<_>>();
    let out = tempfile::tempdir()?;
    predictions(out.path(), results, &Value::Null)?;
    let path = out.path().join("predictions.jsonl");
    let receipt: Value =
        serde_json::from_reader(fs::File::open(out.path().join("predictions.json"))?)?;
    assert_eq!(receipt, json!({"count":4,"sha256":digest(&path)?}));
    assert_eq!(
        fs::read_to_string(out.path().join("labels.jsonl"))?
            .lines()
            .count(),
        4
    );
    for line in fs::read_to_string(path)?.lines() {
        let record: Value = serde_json::from_str(line)?;
        assert!(record["corrected"].is_null());
        assert!(record["input"].get("control").is_none());
        assert!(record.get("label").is_none());
        assert_eq!(record["input"]["id"], record["native"]["id"]);
    }
    Ok(())
}
