use super::*;
use crate::{
    impact::evaluation::contact_history,
    npz::{Reader, Writer},
    test_support::Temp,
};
use std::{fs, path::PathBuf};

pub(super) fn close<const N: usize>(a: &[[f64; N]], b: &[[f64; N]], tolerance: f64) {
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().flatten().zip(b.iter().flatten()) {
        assert!(
            (x - y).abs() <= tolerance || (x.is_nan() && y.is_nan()),
            "{} != {}",
            x,
            y
        );
    }
}

#[test]
fn history_uses_earlier_complete_unflagged_contacts() -> Result<()> {
    let tmp = Temp::new().unwrap();
    let path = tmp.0.join("history.csv");
    let mut csv=String::from("shot_key,activity_date_et,player_dexterity,reduced_accuracy,measurement_kind,ball_speed_mph,launch_angle_deg,launch_direction_deg,club_speed_mph,attack_angle_deg,club_path_deg,dynamic_loft_deg,face_angle_deg,impact_offset_mm,impact_height_mm,spin_rate_rpm,spin_axis_deg\n");
    for (key, day, hand, flag, kind, height) in [
        ("a", 1, "Right", "", "Measurement", "1"),
        ("b", 2, "Right", "", "Measurement", "1"),
        ("c", 3, "Right", "", "Measurement", "1"),
        ("d", 1, "Left", "", "Measurement", "1"),
        ("e", 1, "Right", "SpinRate", "Measurement", "1"),
        ("f", 1, "Right", "", "Measurement", ""),
    ] {
        csv.push_str(&format!(
            "{key},2025-01-0{day},{hand},{flag},{kind},1,1,1,1,1,1,1,1,1,{height},1,1\n"
        ));
    }
    fs::write(&path, &csv).unwrap();
    for require in [false, true] {
        if require {
            csv.push_str("g,2025-01-01,Right,,Prediction,1,1,1,1,1,1,1,1,1,1,1,1\nh,2025-01-01,Right,,,1,1,1,1,1,1,1,1,1,1,1,1\n");
            fs::write(&path, &csv).unwrap();
        }
        let rows = contact_history(&path, "2025-01-03".parse().unwrap(), require)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            rows.iter().map(|r| r.day.to_string()).collect::<Vec<_>>(),
            ["2025-01-01", "2025-01-02"]
        );
        assert!(rows.iter().all(|r| r.values == [1.; 12]));
    }
    Ok(())
}

#[test]
fn feature_boundaries() -> Result<()> {
    let x: Inputs = std::array::from_fn(|j| 1. + j as f64);
    let mut masked = x;
    masked[3..].fill(f64::NAN);
    assert_eq!(
        features(x, Subset::Launch),
        features(masked, Subset::Launch)
    );
    assert_eq!(eight_inputs(x)[7], 2.);
    let y = [[4100., 5.]; 8];
    assert!(estimate(&[x; 8], &y, Subset::Motion, &[masked; 8])?
        .iter()
        .flatten()
        .all(|x| x.is_nan()));
    close(
        &estimate(&[x; 8], &y, Subset::Launch, &[masked; 8])?,
        &y,
        1e-8,
    );
    masked = x;
    masked[6..8].fill(f64::NAN);
    assert_eq!(
        features(x, Subset::Strike),
        features(masked, Subset::Strike)
    );
    assert!((blend([2200., 179.], [2200., -179.])[1].abs() - 180.).abs() < 1e-12);
    Ok(())
}

#[test]
fn joint_uses_strict_errors_and_circular_axis() -> Result<()> {
    let y = [[2000., 179.]; 4];
    let mut p = [
        [2099., -180.5],
        [2100., 179.],
        [2000., 180.],
        [f64::NAN, 0.],
    ];
    let s = score(&p, &y)?;
    assert_eq!(s["joint"], 1);
    assert_eq!(s["reads"], 3);
    assert_eq!(s["total"], 4);
    assert_eq!(s["mae"][1], 0.5);
    p[1] = [f64::NAN; 2];
    assert_eq!(paired(&p, &y, &y)?["n"], 2);
    assert_eq!(paired(&p, &[[f64::NAN; 2]; 4], &y)?, Value::Null);
    assert!(score(&p, &y[..3]).is_err());
    Ok(())
}

#[test]
fn attribution_shares_interactions() -> Result<()> {
    let report = attribute_inputs(&[[0.; 10]; 5], &[[1.; 10]; 5], &[[10., 0.]; 5], |x| {
        Ok(x.iter().map(|r| [10. * r[0] * r[6], 0.]).collect())
    })?;
    assert_eq!(report["dynamic_loft"]["alone"], json!([10., 0.]));
    assert!(
        (report["dynamic_loft"]["average_reduction"][0]
            .as_f64()
            .unwrap()
            - 5.)
            .abs()
            < 1e-10
    );
    let sum = report
        .as_object()
        .unwrap()
        .values()
        .map(|s| s["average_reduction"][0].as_f64().unwrap())
        .sum::<f64>();
    assert!((sum - 10.).abs() < 1e-10);
    Ok(())
}

#[test]
fn first_landing_and_missing_shot() -> Result<()> {
    let shots = [[120., 17., 0.], [f64::NAN, 17., 0.]];
    let output = spin_flights(
        &shots,
        &BTreeMap::from([("center".into(), vec![[3000., 0.]; 2])]),
    )?;
    assert!(output["center"][0][0] > 100.);
    assert!(output["center"][0][1].abs() < 1e-9);
    assert!(output["center"][1].iter().all(|v| v.is_nan()));
    assert_eq!(landing_scores(&[[5., 3.]], &[[4., 0.]])?["radial_miss"], 3.);
    Ok(())
}

#[test]
fn pilot_rejects_wrong_split() -> Result<()> {
    let dir = Temp::new().unwrap();
    fs::write(
        dir.0.join("manifest.json"),
        r#"{"version":"spin-pilot-v1"}"#,
    )
    .unwrap();
    fs::write(dir.0.join("train.jsonl"), r#"{"split":"test"}"#).unwrap();
    assert!(pilot(&dir.0, &["train"])
        .err()
        .unwrap()
        .contains("wrong or repeated"));
    Ok(())
}

#[test]
fn join_conversions_independence_and_duplicate_detection() -> Result<()> {
    let tmp = Temp::new().unwrap();
    let names = [
        "camera.csv",
        "crosswalk.csv",
        "strokes.json",
        "pose.npz",
        "session.npz",
    ];
    let args = names.map(|name| tmp.0.join(name).to_str().unwrap().to_owned());
    let [camera, crosswalk, strokes, pose, output] = &args;
    let cams="\u{feff}trackman_no,dimple_no,replay_ball_mph,replay_elevation_deg,replay_direction_deg,replay_spin_rpm,replay_axis_deg,replay_club_mph,replay_attack_deg,replay_path_deg,trackman_ball_mph,trackman_elevation_deg,trackman_direction_deg,trackman_spin_rpm,trackman_axis_deg,trackman_carry_yd,trackman_carry_side_yd\n1,6,100,25,-1,6000,2,,,,100,25,-1,6300,2,100,10\n";
    let matches =
        "trackman_no,dimple_no,match_status,tm_measurement_id\n1,6,Matched,a\n2,,Unmatched,b\n";
    fs::write(camera, cams).unwrap();
    fs::write(crosswalk, matches).unwrap();
    let mut raw = json!({"strokes":[{"time":"2025-01-02T00:01:04Z","measurement":{"id":"b"}},{"time":"2025-01-02T00:01:01Z","measurement":{"id":"a","ballSpeed":44.704,"launchAngle":25,"launchDirection":-1,"clubSpeed":null,"attackAngle":null,"clubPath":2,"dynamicLoft":30,"faceAngle":2,"impactOffset":0.002,"impactHeight":-0.003,"spinRate":6300,"spinAxis":2,"carry":91.44,"carrySide":9.144}}]});
    fs::write(strokes, raw.to_string()).unwrap();
    let archive = |speed: f64| -> Result<()> {
        let mut w = Writer::create(Path::new(pose))?;
        w.rows("launch", &[[speed, 25., -1.]])?;
        w.rows::<18>("difference", &[std::array::from_fn(|j| j as f64)])?;
        w.rows::<18>("pose", &[std::array::from_fn(|j| j as f64 + 0.1)])?;
        w.finish()
    };
    archive(100.)?;
    run_session(&args)?;
    assert!(run_session(&args).is_err());
    let session = Session::load(Path::new(output))?;
    fs::remove_file(output).unwrap();
    assert_eq!(session.day, "2025-01-01");
    assert_eq!(session.attempts, 2);
    assert_eq!(session.id, [1]);
    assert_eq!(session.reference[0][8..], [2., -3.]);
    assert!(session.motion[0].iter().all(|v| v.is_nan()));
    close(
        &session.phone,
        &[[100., 25., -1., 5., 6., 7., 3., 2., 100., 1000.]],
        1e-9,
    );
    raw["strokes"][1]["measurement"]["dynamicLoft"] = json!(55);
    raw["strokes"][1]["measurement"]["spinRate"] = json!(9000);
    fs::write(strokes, raw.to_string()).unwrap();
    assert!(run_session(&args).is_err());
    fs::write(camera, cams.replace("6300", "9000")).unwrap();
    run_session(&args)?;
    assert_eq!(Session::load(Path::new(output))?.phone, session.phone);
    fs::remove_file(output).unwrap();
    fs::write(crosswalk, matches.replace("Unmatched,b", "Unmatched,a")).unwrap();
    assert!(run_session(&args).is_err());
    fs::write(crosswalk, matches).unwrap();
    fs::remove_file(pose).unwrap();
    archive(101.)?;
    assert!(run_session(&args).is_err());
    Ok(())
}

pub(super) fn archive_root() -> PathBuf {
    PathBuf::from(std::env::var_os("LEAD_SPIN_SESSION").unwrap())
}

#[test]
#[ignore = "requires archived camera CSV, pose and primary measurements"]
fn archived_join() -> Result<()> {
    let tmp = Temp::new().unwrap();
    let csv = PathBuf::from(std::env::var_os("LEAD_SPIN_CSV").unwrap());
    let out = tmp.0.join("session.npz");
    let args = [
        csv.join("Camera-readings.csv"),
        csv.join("Shot-crosswalk.csv"),
        std::env::var_os("LEAD_SPIN_RAW").unwrap().into(),
        std::env::var_os("LEAD_SPIN_POSE").unwrap().into(),
        out.clone(),
    ]
    .map(|p| p.to_string_lossy().to_string());
    run_session(&args)?;
    let s = Session::load(&out)?;
    let a = Session::load(&archive_root().join("paired.npz"))?;
    assert_eq!(s.day, a.day);
    assert_eq!(s.attempts, 77);
    assert_eq!(s.attempts, a.attempts);
    assert_eq!(s.id.len(), 51);
    assert_eq!(s.id, a.id);
    close(&s.phone, &a.phone, 1e-10);
    close(&s.reference, &a.reference, 1e-10);
    close(&s.motion, &a.motion, 1e-10);
    close(&s.truth, &a.truth, 1e-10);
    close(&s.replay, &a.replay, 1e-10);
    close(&s.landing, &a.landing, 1e-10);
    Ok(())
}

#[test]
#[ignore = "requires archived training and development pilot, and session"]
fn archived_pilot() -> Result<()> {
    let root = archive_root();
    let data = pilot(&root.join("pilot"), &["train", "dev"])?;
    assert_eq!(data["dev"].x.len(), 500);
    let train = &data["train"];
    assert_eq!(train.x.len(), 5000);
    let session = Session::load(&root.join("paired.npz"))?;
    let mut archive = Reader::open(&root.join("final-study/spin.npz"))?;
    let mut predictions = BTreeMap::new();
    for subset in Subset::ALL {
        let key = format!("sim_{}", subset.name());
        let predicted = estimate(&train.x, &train.y, subset, &session.phone)?;
        let expected = archive.rows::<2>(&key)?;
        close(&predicted, &expected, 1e-6);
        predictions.insert(key, predicted);
    }
    let launch: Vec<_> = session.phone.iter().map(|x| [x[0], x[1], x[2]]).collect();
    let mut landings = Reader::open(&root.join("final-study/landing.npz"))?;
    for (k, v) in spin_flights(&launch, &predictions)? {
        close(&v, &landings.rows::<2>(&k)?, 1e-6);
    }
    Ok(())
}

pub(super) fn compare_fields(path: &str, v: &Value, expected: &Value, tol: f64) {
    let mut mismatched = Vec::new();
    differences(&mut mismatched, path, v, expected, tol);
    assert!(
        mismatched.is_empty(),
        "{} differences\n{}",
        mismatched.len(),
        mismatched
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

fn differences(mismatched: &mut Vec<String>, path: &str, v: &Value, expected: &Value, tol: f64) {
    match v {
        Value::Object(obj) => {
            for (k, field) in obj {
                differences(mismatched, &format!("{path}.{k}"), field, &expected[k], tol);
            }
        }
        Value::Array(items) => {
            assert_eq!(
                Some(items.len()),
                expected.as_array().map(Vec::len),
                "{path}"
            );
            for (i, field) in items.iter().enumerate() {
                differences(
                    mismatched,
                    &format!("{path}[{i}]"),
                    field,
                    &expected[i],
                    tol,
                );
            }
        }
        Value::Number(n) => {
            let actual = n.as_f64().unwrap();
            let reference = expected.as_f64().unwrap_or(f64::NAN);
            // Refit the archived extra trees on each fold. Near ties can pick
            // different split features across floating-point implementations.
            // These bounds apply only to aggregate refit MAE. Per-shot arrays,
            // read counts, threshold counts and percentiles remain strict.
            let refit = path.starts_with("summary.by_date.")
                || path.starts_with("summary.simulated.")
                || (path.starts_with("delivery.forward.") && path.contains(".forest."));
            let tol = if refit && path.ends_with(".mae[0]") {
                0.12
            } else if refit && path.ends_with(".mae[1]") {
                0.008
            } else {
                tol
            };
            if !reference.is_finite() || (actual - reference).abs() > tol {
                mismatched.push(format!("{path}: {actual} != {reference}"));
            }
        }
        _ => assert_eq!(v, expected, "{path}"),
    }
}

#[test]
#[ignore = "requires historical primary shots, pilot and archived study"]
fn archived_summary() -> Result<()> {
    let root = archive_root();
    let history = PathBuf::from(std::env::var_os("LEAD_EVIDENCE").unwrap())
        .join("sources-v1/1-Trackman-Shots.csv");
    let s = Session::load(&root.join("paired.npz"))?;
    let study = evaluate(&history, &s, &root.join("pilot"), "dev", None)?;
    let archived = root.join("final-study");
    let summary: Value =
        serde_json::from_reader(fs::File::open(archived.join("summary.json")).unwrap()).unwrap();
    let mut spin = Reader::open(&archived.join("spin.npz"))?;
    let mut landing = Reader::open(&archived.join("landing.npz"))?;
    assert_eq!(study.id, spin.integers("id")?);
    assert_eq!(study.id, landing.integers("id")?);
    assert_eq!(study.report["history"], 216);
    assert_eq!(study.report["days"], 5);
    for (group, data, reference) in [
        ("spin", &study.spin, &mut spin),
        ("landing", &study.landing, &mut landing),
    ] {
        for (k, p) in data {
            let a = reference.rows::<2>(k)?;
            let max_delta = p
                .iter()
                .flatten()
                .zip(a.iter().flatten())
                .map(|(a, b)| (a - b).abs())
                .fold(0., f64::max);
            eprintln!("{group} {k} maximum change {max_delta:.10}");
            close(p, &a, 1e-6);
        }
    }
    compare_fields("summary", &study.report, &summary, 1e-6);
    let tmp = Temp::new().unwrap();
    let output = tmp.0.join("study");
    study.save(&output)?;
    assert!(study.save(&output).is_err());
    let mut saved = Reader::open(&output.join("spin.npz"))?;
    assert_eq!(saved.integers("id")?, s.id);
    close(
        &saved.rows::<2>("real_launch")?,
        &study.spin["real_launch"],
        0.,
    );
    Ok(())
}

use super::{
    simulation::simulated,
    transfer::{geometry, summary, Hybrid, MotionSpin},
};

#[test]
fn centered_contacts_and_exceptional_strikes() -> Result<()> {
    let a = simulated(870, 74101)?;
    let mut delta = vec![];
    for ((&row, &truth), &kind) in a.x.iter().zip(&a.y).zip(&a.kinds) {
        let ([rpm, axis], _) = geometry(row)?;
        if matches!(kind, "thin" | "shank") {
            delta.push((rpm - truth[0]).abs());
        } else {
            assert!((rpm - truth[0]).abs() < 1e-6);
        }
        assert!((axis - truth[1]).abs() < 1e-6);
    }
    assert!(delta.iter().sum::<f64>() / delta.len() as f64 > 100.);
    let model = Hybrid::fit(&a.x, &a.y)?;
    let test = simulated(435, 74151)?;
    let predicted = model.predict(&test.x)?;
    assert_eq!(predicted.len(), 435);
    assert!(predicted
        .iter()
        .all(|p| p[0] >= 0. && p.iter().all(|v| v.is_finite())));
    assert!(simulated(434, 74101).is_err());
    Ok(())
}

#[test]
fn spin_transfer_is_frame_invariant() -> Result<()> {
    let a = simulated(435, 74101)?;
    for row in a.x {
        let mut rotated = row;
        rotated[2] += 8.;
        rotated[5] += 8.;
        close(&[geometry(row)?.0], &[geometry(rotated)?.0], 1e-6);
    }
    Ok(())
}

#[test]
fn transfer_summary_requires_complete_shots() -> Result<()> {
    let truth = [[3000., 179.9], [5000., 0.], [4500., -2.]];
    let pred = [[3040., -179.9], [4900., 0.5], [4500., -1.]];
    let s = summary(&pred, &truth)?;
    assert_eq!(s["both"], 1);
    let avg: Pair = serde_json::from_value(s["mae"].clone()).unwrap();
    close(&[avg], &[[140. / 3., 1.7 / 3.]], 1e-8);
    assert!(summary(&pred[..1], &truth).is_err());
    assert!(geometry([0.; 8]).is_err());
    Ok(())
}

#[test]
fn motion_uses_six_measurements() -> Result<()> {
    let a = simulated(435, 74101)?;
    let b = simulated(435, 74151)?;
    let motion = |data: &[[f64; 8]]| {
        data.iter()
            .map(|x| std::array::from_fn(|j| x[j]))
            .collect::<Vec<_>>()
    };
    let model = MotionSpin::fit(&motion(&a.x), &a.y, 20, true)?;
    let p = model.predict(&motion(&b.x))?;
    assert_eq!(summary(&p, &b.y)?["n"], 435);
    assert!(p.iter().all(|v| v[0] >= 0.));
    assert!(model.predict(&[[0.; 6]]).is_err());
    Ok(())
}

fn frozen() -> Result<&'static Hybrid> {
    static MODEL: std::sync::OnceLock<Result<Hybrid>> = std::sync::OnceLock::new();
    MODEL
        .get_or_init(Hybrid::frozen)
        .as_ref()
        .map_err(Clone::clone)
}

#[test]
#[ignore = "large public regression refitting the 217500-event historical model"]
fn synthetic_development() -> Result<()> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/coverage/spin-transfer.json");
    let expected: Value = serde_json::from_reader(fs::File::open(path).unwrap()).unwrap();
    let report = transfer::benchmark(frozen()?, 17400, 74151)?;
    eprintln!("synthetic development {report}");
    compare_fields("development", &report, &expected["development"], 1e-6);
    Ok(())
}

#[test]
#[ignore = "refits the 217500-event historical model and checks archived study"]
fn archived_hybrid() -> Result<()> {
    let root = archive_root();
    let s = Session::load(&root.join("paired.npz"))?;
    let check = pilot(&root.join("pilot"), &["dev"])?;
    let model = frozen()?;
    let (pred, report) = model.previous_model(&s, &check["dev"], None)?;
    let mut archive = Reader::open(&root.join("final-study/spin.npz"))?;
    let y = archive.rows::<2>("hybrid")?;
    let max_delta = pred
        .iter()
        .flatten()
        .zip(y.iter().flatten())
        .map(|(a, b)| (a - b).abs())
        .fold(0., f64::max);
    eprintln!("historical hybrid maximum change {max_delta:.10}");
    close(&pred, &y, 1e-6);
    let summary: Value =
        serde_json::from_reader(fs::File::open(root.join("final-study/summary.json")).unwrap())
            .unwrap();
    compare_fields("hybrid", &report, &summary["hybrid"], 1e-6);
    Ok(())
}

#[test]
fn pilot_checks_hash_count_and_split_isolation() -> Result<()> {
    use sha2::{Digest, Sha256};
    let tmp = Temp::new().unwrap();
    let root = &tmp.0;
    let event = |split: &str, id: &str, family: &str, speed: f64| {
        format!(
            "{}\n",
            json!({
                "id":id,"family":family,"version":"spin-pilot-v1","split":split,
                "launch":{"speed":speed,"loft":25.,"direction":1.,"spin":2500.,"axis":179.},
                "contact":{"clubSpeed":80.,"attack":-2.,"path":3.,"dynamicLoft":28.,"face":0.,"side":-1.,"height":-2.}
            })
        )
    };
    let train = event("train", "a", "one", 120.);
    fs::write(root.join("train.jsonl"), &train).unwrap();
    let digest = |line: &str| format!("{:x}", Sha256::digest(line.as_bytes()));
    let load = |dev: String, count: usize| {
        fs::write(root.join("dev.jsonl"), &dev).unwrap();
        let m = json!({"version":"spin-pilot-v1","sha256":{"train":digest(&train),"dev":digest(&dev)},"counts":{"train":1,"dev":count}});
        fs::write(root.join("manifest.json"), m.to_string()).unwrap();
        pilot(root, &["train", "dev"])
    };
    assert!(load(event("dev", "a", "two", 100.), 1).is_err());
    assert!(load(event("dev", "b", "one", 100.), 1).is_err());
    assert!(load(event("dev", "b", "two", 120. + 1e-9), 1).is_err());
    assert!(load(event("dev", "b", "two", 0.), 1).is_err());
    assert!(load(event("dev", "b", "two", 100.), 2).is_err());
    let ok = load(event("dev", "b", "two", 100.), 1)?;
    assert_eq!(ok["train"].x[0][0], 120.);
    assert_eq!(ok["dev"].y[0], [2500., 179.]);
    fs::write(root.join("train.jsonl"), train.trim()).unwrap();
    assert!(pilot(root, &["train"]).is_err());
    Ok(())
}

#[test]
fn session_rejects_invalid_shapes_and_labels() -> Result<()> {
    let mut s = Session {
        day: "2025-03-01".into(),
        attempts: 2,
        id: vec![2, 3],
        phone: vec![[f64::NAN; 10]; 2],
        reference: vec![[0.; 10]; 2],
        truth: vec![[3000., 1.]; 2],
        landing: vec![[100., 0.]; 2],
        replay: vec![[f64::NAN; 2]; 2],
        motion: vec![[f64::NAN; 3]; 2],
    };
    s.validate()?;
    s.id[1] = 2;
    assert!(s.validate().is_err());
    s.id[1] = 3;
    s.attempts = 1;
    assert!(s.validate().is_err());
    s.attempts = 2;
    s.truth[0][0] = -3.;
    assert!(s.validate().is_err());
    s.truth[0][0] = 1.;
    s.truth[1][1] = f64::NAN;
    assert!(s.validate().is_err());
    s.truth[1][1] = 0.;
    s.motion[1][1] = f64::INFINITY;
    assert!(s.validate().is_err());
    s.motion.pop();
    assert!(s.validate().is_err());
    Ok(())
}
