use super::*;
use std::{env, path::PathBuf};

pub(super) fn expansion() -> PathBuf {
    env::var_os("LEAD_PAIRED")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("LEAD_PACKAGE").unwrap()).join("../../Expansion")
        })
}
pub(super) fn visit() -> PathBuf {
    env::var_os("LEAD_FIELD_STUDY")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("LEAD_PACKAGE").unwrap()).join("../../../TrackMan/2026-12-20")
        })
}

#[test]
fn paired_inventory_never_routes_the_review_to_training() -> Result<()> {
    let rows = inventory();
    let opts = splits::Options {
        three_views: true,
        ..Default::default()
    };
    let audit = splits::check(&rows, &opts)?;
    assert_eq!(audit["families"], 541);
    assert_eq!(audit["three_view_groups"], 1204);
    assert_eq!(
        audit["manifest_sha256"],
        "44eff68574ad65351a42d901ee7ffea9ab3ab99462ce18696b814a292b9d2922"
    );
    assert!(rows
        .iter()
        .all(|r| r["dataset"] != "divot" || r["split"] == "dev"));
    assert!(inventory().iter().all(|row| row["dataset"] != "patch"
        || !CORRECTION.contains(&(row["seed"].as_u64().unwrap() as u32))));
    assert!(run(&["train".into(), "output".into()]).is_err());
    assert!(field::run(&["predict".into()]).is_err());
    let mut changed = rows[0].clone();
    changed["file"] = json!("FullShot/All-Behind.mp4");
    assert!(splits::check(&[changed], &opts).is_err());
    let mut bad = rows[0].clone();
    bad["split"] = json!("dev");
    bad["event_id"] = json!("extra");
    bad["seed"] = json!(999);
    assert!(splits::check(&[rows[0].clone(), bad], &opts).is_err());
    Ok(())
}

#[test]
fn same_shot_and_handedness_for_every_camera() -> Result<()> {
    let first = optics::sample(223, "lead", false)?;
    for view in VIEWS {
        let trial = optics::sample(223, view, false)?;
        assert_eq!(trial.velocity, first.velocity);
        assert_eq!(trial.shutter, first.shutter);
        let cam = trial.camera;
        let mount = cam.mount("dev", &[])?;
        let rest = point(&mount["rest"])?;
        let expected = optics::MID + P::new(rest.x, -rest.y) * cam.focal / rest.z;
        assert!(cam.project(optics::REST).pixel.distance(expected) < 1e-9);
        assert!((number(&mount["height"])? + point(&mount["up"])?.dot(rest) - RADIUS).abs() < 1e-9);
        assert_eq!(mount.as_object().unwrap().len(), 7);
        let control = optics::sample(223, view, true)?;
        assert_eq!(control.shutter, [[optics::REST; 5]; 27]);
    }
    let requests = [json!({"id":1}), json!({"id":2})];
    assert!(validate_outputs(&requests, &[]).is_err());
    assert!(validate_outputs(&requests, &[json!({"id":2}), json!({"id":1})]).is_err());
    validate_outputs(&requests, &requests)
}

#[test]
fn routing_and_one_valid_observation_per_tick() -> Result<()> {
    let mut pixels = vec![55; optics::NPIXELS];
    pixels[0] = 255;
    assert_eq!(optics::exposure_arm(&pixels)?, "mixed");
    pixels[..128 * 960].fill(205);
    assert_eq!(optics::exposure_arm(&pixels)?, "day");
    assert!(optics::Sensor::new(3, 0, "lit").is_err());
    let offers = [
        (1, 4., 6., 0.7),
        (1, 6., 7., 0.9),
        (2, 959.6, 10., 0.95),
        (3, 10., 539.8, 0.95),
        (4, 60., 10., 0.1),
    ]
    .map(|(tick, x, y, probability)| optics::Offer {
        tick,
        center: P::new(x, y),
        diameter: 8.,
        probability,
        correction: [0., 0., 1.],
    });
    assert_eq!(optics::observe(&offers), [[1. / 240., 6., 7., 8., 0.9]]);
    assert!(optics::observe(&[]).is_empty());
    Ok(())
}

#[test]
fn velocity_gate_portable_fit_cap_and_irrelevant_labels() -> Result<()> {
    let sensor = json!({"focal":740,"rest":[0,-0.9,3],"up":[0,1,0],"forward":[0,0,1]});
    let native = json!({"result":"tentative","count":5,"impact":0,"rms":0.45,"velocity":[35,2,9],
        "points":(1..6).map(|i|[i as f64/240.,0.,0.,0.]).collect::<Vec<_>>()});
    let target = json!([35.25, 1.9, 9.2]);
    let slow = (&sensor, &native, &target);
    assert!(velocity::fit([slow; 19]).is_err());
    let mut model = velocity::fit([slow; 20])?;
    assert_eq!(
        velocity::predict(&model, &Value::Null, &json!({"result":"noFit"}))?,
        None
    );
    let fit = velocity::predict(&model, &sensor, &native)?.unwrap();
    assert!(fit.distance(point(&target)?) < 1e-10);
    let mut fast = native.clone();
    fast["velocity"] = json!([49, 2, 9]);
    let ref_fast = json!([48.6, 2, 9]);
    let both = velocity::fit(
        [slow, (&sensor, &fast, &ref_fast)]
            .into_iter()
            .cycle()
            .take(30),
    )?;
    assert!(velocity::predict(&both, &sensor, &native)?.unwrap().x > 35.);
    let prediction = velocity::predict(&both, &sensor, &fast)?;
    assert!(prediction.unwrap().x < 49.);
    fast["truth"] = json!([20, 5, 7]);
    assert_eq!(prediction, velocity::predict(&both, &sensor, &fast)?);
    model["bias"] = json!([1e5, 1e5, -1e5]);
    for v in [4., 50.] {
        fast["velocity"] = json!([v, 0, 0]);
        let d = velocity::predict(&model, &sensor, &fast)?.unwrap() - v * V::X;
        assert!((d.length() - (0.05_f64 * v).min(1.25)).abs() < 1e-10);
    }
    fast["rms"] = Value::Null;
    assert!(velocity::predict(&model, &sensor, &fast).is_err());
    model["version"] = json!("stale");
    assert!(velocity::predict(&model, &sensor, &native).is_err());
    Ok(())
}

#[test]
#[ignore = "requires LEAD_PACKAGE and paired development archives"]
fn all_frozen_optical_attempts() -> Result<()> {
    let base = expansion();
    for (folder, sensor_only) in [("Baseline", false), ("Model", true)] {
        let source = base.join(folder);
        let actual = score::report(&source, sensor_only)?;
        compare(&actual, &read(&source.join("score.json"))?, folder);
        let params = read(&source.join("velocity.json"))?;
        let mut corrected = 0;
        for line in fs::read_to_string(source.join("predictions.jsonl"))?.lines() {
            let r: Value = serde_json::from_str(line)?;
            if !r["corrected"].is_null() {
                let v = velocity::predict(&params, &r["input"], &r["native"])?
                    .ok_or("missing correction")?;
                assert!(point(&r["corrected"])?.distance(v) < 1e-9);
                corrected += 1;
            }
        }
        assert!(corrected > 0);
        eprintln!(
            "{folder}: {} score groups, {corrected} velocity corrections",
            actual.as_object().unwrap().len()
        );
        for line in fs::read_to_string(source.join("labels.jsonl"))?.lines() {
            let r: Value = serde_json::from_str(line)?;
            if r["dataset"] != "sensor" || r["arm"] != "auto" {
                continue;
            }
            let trial = optics::sample(
                r["seed"].as_u64().unwrap() as u32,
                string(&r["view"])?,
                r["control"] == true,
            )?;
            assert!(point(&r["velocity"])?.distance(trial.velocity) < 1e-10);
            let camera = optics::Camera::read(&r["camera"])?;
            assert!(camera.eye.distance(trial.camera.eye) < 1e-9);
            assert!(camera.matrix.abs_diff_eq(trial.camera.matrix, 1e-9));
            for (path, record) in trial.shutter.iter().zip(list(&r["positions"])?) {
                assert!(path[2].distance(point(record)?) < 1e-10);
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires LEAD_PACKAGE, LEAD_ROOM_FRAMES and archived v2 paired results"]
fn offline_report_embeds_nine_images() -> Result<()> {
    let root = PathBuf::from(env::var_os("LEAD_PACKAGE").unwrap()).join("Release");
    let frames = PathBuf::from(env::var_os("LEAD_ROOM_FRAMES").unwrap());
    let folder = expansion().join("Baseline");
    let html = report::build(&root, &frames, &folder, &folder.join("visibility.json"))?;
    assert!(!html.contains("/*DATA*/null"));
    assert_eq!(html.matches(r#"":"/9j/"#).count(), 9);
    Ok(())
}

#[test]
#[ignore = "requires archived field and paired study, LEAD_PACKAGE"]
fn archived_phone_scores_preserve_all_attempts() -> Result<()> {
    let root = expansion().join("Field");
    let visit = visit();
    let centers = visit.join("Analysis/centers.csv");
    let matches = visit.join("Shot-matches.csv");
    for group in ["v2-paired", "expanded"] {
        let folder = root.join(group);
        let (records, scores) = field::evaluate(&matches, &folder, Some(&centers))?;
        compare(&scores, &read(&folder.join("score.json"))?, group);
        compare(&records, &read(&folder.join("details.json"))?, group);
        eprintln!(
            "{group} {} filmed + {} unfilmed",
            scores["combined"]["attempts"], scores["unfilmed"]
        );
    }
    Ok(())
}

fn airborne_case(side: f64, ticks: i32) -> Value {
    let observations = (-6..=ticks)
        .map(|i| {
            let t = f64::from(i.max(0)) / 240.;
            let depth = 3. + 42. * t;
            let y = RADIUS - 1. + 12. * t - 9.80665 * t * t / 2.;
            [
                f64::from(i) / 240.,
                479.5 + 720. * side * t / depth,
                269.5 - 720. * y / depth,
                2. * RADIUS * 720. / depth,
                1.,
            ]
        })
        .collect::<Vec<_>>();
    json!({"id":format!("side-{side}-{ticks}"),"height":1,"focal":720,"up":[0,1,0],"forward":[0,0,1],
       "rest":[0,RADIUS-1.,3],"observations":observations})
}

#[test]
fn swift_solver_preserves_signed_axes_and_rejects_invalid_mounts() -> Result<()> {
    let Some(bridge) = env::var_os("FLIGHT_OBSERVATIONS") else {
        return Ok(());
    };
    let solver = Path::new(&bridge);
    let mut empty = airborne_case(0., 24);
    empty["observations"] = json!([]);
    let result = geometry(
        solver,
        &[
            empty.clone(),
            airborne_case(-2., 24),
            airborne_case(2., 24),
            airborne_case(2., 8),
        ],
    )?;
    assert_eq!(
        result[0],
        json!({"id":empty["id"],"result":"noFit","points":[],"count":0})
    );
    assert_eq!(result[3]["result"], "tentative");
    for (row, side) in [(&result[1], -2.), (&result[2], 2.)] {
        assert_eq!(row["result"], "resolved");
        let pts = list(&row["points"])?;
        assert_eq!(row["count"], pts.len());
        let velocity = V::new(42., side, 12.);
        assert!(point(&row["velocity"])?.abs_diff_eq(velocity, 1e-4));
        let measured = V::new(
            number(&row["mph"])?,
            number(&row["elevation"])?,
            number(&row["direction"])?,
        );
        assert!(measured.abs_diff_eq(score::angles(velocity), 1e-6));
        let key: [f64; 4] = serde_json::from_value(pts.last().unwrap().clone())?;
        for (&v, expected) in key
            .iter()
            .zip([0.1, 4.2, side * 0.1, RADIUS + 1.2 - 9.80665 * 0.005])
        {
            assert!((v - expected).abs() < 1e-6);
        }
    }
    let shot = airborne_case(1., 24);
    let sample = &shot["observations"][0];
    for (k, v) in [
        ("up", json!([0, 0, 1])),
        ("rest", json!([0, 0])),
        ("height", json!(2)),
        ("observations", json!([sample, sample])),
        ("observations", json!([[0, 1, 2, 3]])),
        ("observations", json!([[0, 1, 2, 3, 4]])),
    ] {
        let mut bad = shot.clone();
        bad[k] = v;
        assert!(geometry(solver, &[bad])
            .unwrap_err()
            .to_string()
            .contains("line 1"));
    }
    Ok(())
}
