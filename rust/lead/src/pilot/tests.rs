use super::*;
use crate::test_support::Temp;
use std::collections::BTreeSet;

#[test]
fn plan_locks_motions_and_practice_pairs() {
    let mut rows = vec![];
    for (n, club, tee) in [(0, "Driver", 0.02), (6, "7i", 0.)] {
        for i in 0..4 {
            rows.push(json!({"id":format!("s{n:02}_{i}"),"club":club,"tee_m":tee,"venues":["Range","Fairway","Home","Bay"]}));
        }
    }
    let specs = cases(&rows, 2, 2930, true).unwrap();
    assert_eq!(specs.len(), 32);
    assert_eq!(specs.iter().filter(|s| s["hit"] == true).count(), 24);
    let distinct = |key: &str| {
        specs
            .iter()
            .map(|s| s[key].to_string())
            .collect::<BTreeSet<_>>()
            .len()
    };
    assert_eq!(distinct("clip_id"), 32);
    assert_eq!(distinct("venue"), 4);
    assert_eq!(distinct("motion_id"), 8);
    for spec in &specs {
        assert_eq!(spec["camera"]["view"], "lead");
        assert_eq!(spec["diagnostic"], spec["venue"] == "Home");
        archive::check_split(spec["motion_id"].as_str().unwrap(), &spec["split"]).unwrap();
    }
    assert!(cases(&rows[..7], 2, 2930, true).is_err());
    assert!(cases(&rows, 0, 2930, true).is_err());
    assert!(cases(&rows, 2, u64::MAX, true).is_err());
}

#[test]
fn clock_and_receipt_guards() {
    assert!(delivery(&json!({"delivery":{"fps":30}})).is_err());
    let tmp = Temp::new().unwrap();
    fs::write(
        tmp.0.join("receipt.json"),
        json!({"schema":SCHEMA,"fit_sha256":"changed"}).to_string(),
    )
    .unwrap();
    fs::write(tmp.0.join("fit.json"), "{}").unwrap();
    assert!(restore(&tmp.0).is_err());
    let path = json!({"times_s":[0.,1./240.],"positions_m":[[0.,0.,0.03],[0.,0.,0.026]],"events":[{"time_s":0.002,"position_m":[0.,0.,RADIUS]}]});
    assert_eq!(flight::position(&path, 0.002).unwrap()[2], RADIUS);
}

fn diff(a: &Value, b: &Value) -> f64 {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => (x.as_f64().unwrap() - y.as_f64().unwrap()).abs(),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).map(|(a, b)| diff(a, b)).fold(0., f64::max)
        }
        (Value::Object(x), Value::Object(y)) if x.keys().eq(y.keys()) => {
            x.iter().map(|(k, v)| diff(v, &y[k])).fold(0., f64::max)
        }
        _ if a == b => 0.,
        _ => f64::INFINITY,
    }
}

#[test]
#[ignore = "requires LEAD_RUNS, LEAD_PACKAGE and native usdcat"]
fn archived_pilot() -> Result<()> {
    let package = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap());
    let runs = PathBuf::from(std::env::var_os("LEAD_RUNS").unwrap());
    let pilot = Pilot::load(&package, &runs.join("lead-fit-02"))?;
    let specs = cases(list(&pilot.plan["shots"])?, 2, 2930, true)?;
    let mut worst = BTreeMap::<String, f64>::new();
    for spec in specs {
        let id = string(&spec["clip_id"])?;
        let path = runs.join("lead-scenes-01/scenes").join(id);
        let expected = json_file(&path.join("scene.json"))?;
        for (k, v) in spec.as_object().unwrap() {
            assert!(
                diff(v, &expected[k]) < 1e-10,
                "{id} {k} {v} vs {}",
                expected[k]
            );
        }
        let scene = pilot.scene(&spec, "response")?;
        let meta = scene.metadata()?;
        let mut check = |k: &str, v: &Value, w: &Value| {
            let d = diff(v, w);
            let old = worst.entry(k.to_owned()).or_default();
            if d > *old {
                *old = d;
            }
        };
        for (k, v) in meta.as_object().unwrap() {
            check(k, v, &expected["club"][k]);
        }
        for (i, frame) in scene.frames.iter().enumerate() {
            for (k, v) in frame.as_object().unwrap() {
                check(k, v, &expected["frames"][i][k]);
            }
        }
        if spec["hit"] == true {
            for mode in ["speed", "control"] {
                launch(&pilot.bundle, string(&spec["head"])?, &scene.delivery, mode)?;
            }
        }
    }
    eprintln!("peak deltas {worst:?}");
    for (k, v) in worst {
        let tolerance = match k.as_str() {
            "club_landmark_velocities_mps" => 0.05,
            "club_px" => 0.02,
            "club_local_to_usd" | "club_m" => 2e-6,
            _ => 1e-7,
        };
        assert!(v < tolerance, "{k} differed by {v}");
    }
    Ok(())
}
