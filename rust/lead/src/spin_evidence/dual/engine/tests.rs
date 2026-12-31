use super::*;
use crate::spin_evidence::dual::{capture, data::read_events, scene::Swing, session::read};

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/engine-video")
}

#[test]
fn camera_roll_and_pixel_centers() -> Result<()> {
    let mut cal = synthetic_profile().calibration;
    cal["up"] = json!([0.02, 0.93, -0.367]);
    cal["tee"] = json!(0.03);
    let cam = sensor(&cal)?;
    let [u, v, _] = cam.project(V::Z * (0.03 + RADIUS));
    assert!((u - 1050.5).abs() < 1e-9 && (v - 666.5).abs() < 1e-9);
    assert!((cam.eye.z - 0.9).abs() < 1e-9);
    assert!((cam.matrix * cam.matrix.transpose()).abs_diff_eq(DMat3::IDENTITY, 1e-9));
    let dir = cam.matrix.transpose() * V::new(636. - 479.5, 269.5 - 171., 680.);
    let target = cam.eye - dir * (cam.eye.z / dir.z);
    assert!(target.x > 0. && target.y.abs() < 1e-10);
    Ok(())
}

#[test]
fn allowlisted_profile_and_disjoint_camera_assignments() -> Result<()> {
    let p = synthetic_profile();
    let mut record = json!({"capture":p.capture,"calibration":p.calibration,"analysis":{"times":p.ticks.iter().map(|t|*t as f64/CLOCK).collect::<Vec<_>>(),"launch":{"secret":52}}});
    record["capture"]["secret"] = json!([1, 2, 3]);
    record["capture"]["camera"] = json!("Back Camera");
    record["calibration"]["player"] = json!("ignore");
    let profile = read_profile(&record)?;
    assert_eq!(profile.ticks, p.ticks);
    assert_eq!(profile.capture, p.capture);
    assert_eq!(profile.calibration, p.calibration);
    let splits = [json!({"split":"dev"}), json!({"split":"train"})];
    assert!(allocate(std::slice::from_ref(&profile), &splits).is_err());
    let mut cameras = [profile.clone(), profile];
    assert!(allocate(&cameras, &splits).is_err());
    cameras[1].ticks.pop();
    let pools = allocate(&cameras, &splits)?;
    assert_ne!(pools["train"], pools["dev"]);
    record["analysis"]["times"][2] = json!(0.);
    assert!(read_profile(&record).is_err());
    Ok(())
}

#[test]
fn signed_row_time_and_native_window() -> Result<()> {
    let ticks = (0..120)
        .map(|i| (250.4 * i as f64).round_ties_even() as i64 + if i > 26 { 250 } else { 0 })
        .collect::<Vec<_>>();
    for phase in [0.01, 0.5, 0.99] {
        let t = impact_time(&ticks, phase)?;
        assert_eq!(
            ticks
                .iter()
                .filter(|&&tick| tick as f64 / CLOCK > t)
                .count(),
            56
        );
        let end = (ticks[119] + 250) as f64 / CLOCK;
        assert!(t > end - 64.5 / 240. && t < end - 31.5 / 240.);
    }
    let mut c = sensor(&synthetic_profile().calibration)?;
    let event = read_events(&root().join("event.jsonl"))?.remove(0);
    let swing = Swing::engine(&event, 42, 0., false)?;
    let t = 0.003;
    let global = c.project(swing.ball(t));
    assert_eq!(swing.projected_ball(&c, t), global);
    for scan in [-0.00417, 0.00417] {
        c.readout = scan;
        let p = swing.projected_ball(&c, t);
        assert!(V::from_array(p).distance(V::from_array(global)) > 0.1);
        let dt = ((p[1] + 0.5) / 1080. - 0.5) * scan;
        let expected = c.project(swing.ball(t + dt));
        for (actual, target) in p.into_iter().zip(expected) {
            assert!(
                (actual - target).abs() <= 1e-5 + 1e-7 * target.abs(),
                "{actual} != {target}"
            );
        }
    }
    Ok(())
}

#[test]
fn treatment_factors_independent_of_signed_scan() -> Result<()> {
    let a = synthetic_profile();
    let mut b = a.clone();
    b.source = "other".into();
    let cameras = [&a, &b];
    let mut combo = BTreeSet::new();
    let mut colors = BTreeSet::new();
    let mut lights = BTreeSet::new();
    for i in 0..128 {
        let code = i.to_string();
        let (first, mut expected) = treatment(&code, &cameras, None, "mixed")?;
        let (other, edited) = treatment(&code, &cameras, Some(&[-4.17]), "dots")?;
        assert!(std::ptr::eq(first, other));
        assert_eq!(expected["readoutSource"], "configured");
        combo.insert((
            first.source.clone(),
            expected["marking"].to_string(),
            expected["inside"].to_string(),
        ));
        lights.insert(expected["light"].to_string());
        colors.insert(expected["color"].to_string());
        expected["readoutSource"] = json!("simulated");
        expected["readoutSeconds"] = json!(-0.00417);
        expected["marking"] = json!("dots");
        assert_eq!(expected, edited);
    }
    assert_eq!((combo.len(), lights.len(), colors.len()), (8, 6, 6));
    for bad in [&[][..], &[f64::NAN], &[5.]] {
        assert!(treatment("x", &cameras, Some(bad), "mixed").is_err());
    }
    Ok(())
}

#[test]
fn packaged_examples_keep_truth_separate() -> Result<()> {
    let root = root().join("capture");
    let profile = synthetic_profile();
    let data = fs::read_to_string(root.join("answers/train.jsonl")).map_err(error)?;
    assert_eq!(data.lines().count(), 2);
    for (i, line) in data.lines().enumerate() {
        let a: Value = serde_json::from_str(line).map_err(error)?;
        assert_eq!(a["miss"], i == 1);
        let code = digest(&json!(["engine-video-v1", "example", i, i == 1]));
        assert_eq!(a["id"], &code[..20]);
        assert_eq!(
            a["cameraID"],
            &digest(&json!([
                profile.calibration,
                profile.capture,
                profile.ticks
            ]))[..20]
        );
        let folder = root.join("inputs/train").join(&code[..20]);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        let setup = read(&folder.join("setup.json"))?;
        assert_eq!(
            setup,
            json!({"calibration":profile.calibration,"club":"Driver"})
        );
        assert!(folder.join("swing.mp4").metadata().unwrap().len() > 10000);
        assert_eq!(a["profile"], "synthetic");
        assert_eq!(a["launch"].is_null(), i == 1);
        assert_eq!(a["frames"].as_array().unwrap().len(), 120);
        let mut rng = crate::impact::contact::random::Rng::new(a["seed"].as_u64().unwrap());
        let (_, mat) = render::appearance("white", a["light"].as_str().unwrap(), &mut rng)?;
        assert_eq!(a["mat"], mat);
        if i == 0 {
            let t = impact_time(&profile.ticks[..120], rng.uniform())?;
            assert!((a["impactSeconds"].as_f64().unwrap() - t).abs() < 1e-12);
        }
    }
    Ok(())
}

#[test]
fn fractional_visibility_and_anonymous_replay_score() -> Result<()> {
    assert_eq!(
        visible_fraction([255, 0, 0, 0, 0], 2.),
        1. / std::f64::consts::PI
    );
    assert_eq!(visible_fraction([51; 5], 2.), visible_fraction([255], 2.));
    assert_eq!(visible_fraction([255], 0.), 0.);
    for (label, native) in [
        ("3 Wood", "3 wood"),
        ("7 Iron", "7 iron"),
        ("Pitching wedge", "PW"),
        ("LW", "LW"),
    ] {
        assert_eq!(capture::native_club(label)?, native);
    }
    let e = read_events(&root().join("event.jsonl"))?.remove(0);
    let l = &e["launch"];
    let shots = [
        json!({"id":"a","miss":false,"launch":l,"impactSeconds":0.2}),
        json!({"id":"b","miss":false,"launch":l,"impactSeconds":0.2}),
        json!({"id":"c","miss":true}),
    ];
    assert!(score(&shots, &json!({"a":{}})).is_err());
    let read = json!({"launch":{"mph":l["speed"],"elevation":l["loft"],"direction":l["direction"],"impactSeconds":0.2},
        "spin":{"source":"estimated","rpm":500,"axisDegrees":2}});
    let s = score(&shots, &json!({"a":read,"b":{},"c":read}))?;
    for (key, n) in [
        ("shots", 2),
        ("launchReads", 1),
        ("launchWithinLimits", 1),
        ("falseLaunches", 1),
    ] {
        assert_eq!(s[key], n);
    }
    assert_eq!(s["absoluteError"]["estimatedRpm"]["n"], 1);
    assert!(s["absoluteError"].get("opticalRpm").is_none());
    Ok(())
}

#[test]
fn split_scorer_requires_one_prediction_per_published_input() -> Result<()> {
    let key = root().join("capture/answers/train.jsonl");
    let dir = tempfile::tempdir().map_err(error)?;
    let lines = fs::read_to_string(&key).map_err(error)?;
    let names = lines
        .lines()
        .map(|line| {
            let row: Value = serde_json::from_str(line).unwrap();
            dir.path()
                .join(format!("{}.json", row["id"].as_str().unwrap()))
        })
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 2);
    let evaluate = || score_split(&key, dir.path());
    fs::write(&names[0], br#"{"launch":null}"#).map_err(error)?;
    assert!(evaluate().is_err());
    fs::write(&names[1], b"{}").map_err(error)?;
    fs::write(dir.path().join("notes.txt"), b"not a prediction").map_err(error)?;
    let report = evaluate()?;
    assert_eq!(report["shots"], 1);
    assert_eq!(report["whiffs"], 1);
    assert_eq!(report["launchReads"], 0);
    assert_eq!(report["falseLaunches"], 0);
    let extra = dir.path().join("extra.json");
    fs::write(&extra, b"{}").map_err(error)?;
    assert!(evaluate().is_err());
    fs::remove_file(extra).map_err(error)?;
    for malformed in ["null", "[]", "{", "{\"launch\":{\"impactSeconds\":0.5}}"] {
        fs::write(&names[0], malformed).map_err(error)?;
        assert!(evaluate().is_err(), "{malformed}");
    }
    assert!(run_score(&[]).is_err());
    Ok(())
}
