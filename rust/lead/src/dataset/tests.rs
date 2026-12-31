use super::*;
use crate::{
    archive::{HEIGHT, IMPACT, WIDTH},
    camera::{self, Exposure},
    impact::contact::random::Rng,
    launch::RADIUS,
    test_support::Temp,
};

fn fixture() -> Value {
    let mut random = Rng::new(5);
    let camera = camera::sample(|| random.uniform(), 0., false).unwrap();
    let times: Vec<_> = (0..COUNT)
        .map(|i| (i as f64 - IMPACT as f64 - 0.25) / HZ)
        .collect();
    let labels = camera::labels(
        &camera,
        &times,
        |t| Ok([35. * t.max(0.), 0., RADIUS + 6. * t.max(0.)]),
        |t| Ok([25. * t - RADIUS, 0., RADIUS]),
        Exposure::default(),
        Some(&[[true; 2]; COUNT]),
    )
    .unwrap();
    json!({"clip_id":"one","motion_id":"m1","split":"train","diagnostic":false,
        "camera":camera,"frames":labels})
}

#[test]
fn observation_is_independent_and_test_targets_are_sealed() {
    let root = Temp::new().unwrap();
    let mut scene = fixture();
    scene["split"] = json!("test");
    let image = vec![1; COUNT * HEIGHT * WIDTH];
    let dir = root.0.join("one");
    write_clip(&root.0, &scene, &image, "test").unwrap();
    fs::write(dir.join("targets.json"), "{}").unwrap();
    assert!(review_targets(&root.0, "one")
        .err()
        .unwrap()
        .contains("held-out"));
    assert!(review_score(&root.0, "one", &[], &[])
        .unwrap_err()
        .contains("frozen"));
    assert_eq!(pixels(&root.0, "one").unwrap(), image);
    assert!(audit(&root.0)
        .unwrap_err()
        .contains("substituted Lead targets"));
    assert!(write_clip(&root.0, &scene, &image, "test").is_err());
    scene["clip_id"] = json!("../escape");
    assert!(write_clip(&root.0, &scene, &image, "test").is_err());
    assert!(pixels(&root.0, "../escape").is_err());
}

#[test]
fn source_and_image_reuse_and_bad_pixels_fail() {
    let root = Temp::new().unwrap();
    let mut scene = fixture();
    let image = vec![2; COUNT * HEIGHT * WIDTH];
    write_clip(&root.0, &scene, &image, "test").unwrap();
    scene["clip_id"] = json!("two");
    scene["split"] = json!("dev");
    write_clip(&root.0, &scene, &image, "test").unwrap();
    assert!(audit(&root.0).unwrap_err().contains("crossed splits"));
    let file = root.0.join("two/manifest.json");
    let mut record = manifest(&root.0.join("two")).unwrap();
    record["motion_id"] = json!("m2");
    fs::write(&file, record.to_string()).unwrap();
    assert!(audit(&root.0).unwrap_err().contains("repeated pixel"));
    record["diagnostic"] = json!(true);
    fs::write(&file, record.to_string()).unwrap();
    assert!(audit(&root.0).unwrap_err().contains("separate folder"));
    assert!(review_targets(&root.0, "two").is_err());
    fs::write(root.0.join("one/pixels.npz"), "bad pixels").unwrap();
    assert!(pixels(&root.0, "one")
        .unwrap_err()
        .contains("substituted Lead pixels"));
}

#[test]
fn stale_geometry_or_visibility_never_creates_a_capture() {
    let root = Temp::new().unwrap();
    let mut scene = fixture();
    let image = vec![0; COUNT * HEIGHT * WIDTH];
    let x = scene["frames"][11]["club_px"][0].clone();
    scene["frames"][11]["club_px"][0] = json!(x.as_f64().unwrap() + 5.);
    assert!(write_clip(&root.0, &scene, &image, "test")
        .unwrap_err()
        .contains("projection"));
    scene["frames"][11]["club_px"][0] = x;
    scene["frames"][11]["club_visible"] = json!(false);
    assert!(write_clip(&root.0, &scene, &image, "test")
        .unwrap_err()
        .contains("target"));
    assert!(!root.0.join("one").exists());
    assert!(audit(&root.0).is_err());
}

#[test]
fn temporal_scores_never_bridge_gaps_and_count_all_targets() {
    let root = Temp::new().unwrap();
    let mut scene = fixture();
    scene["split"] = json!("dev");
    write_clip(&root.0, &scene, &vec![0; COUNT * HEIGHT * WIDTH], "test").unwrap();
    let record = manifest(&root.0.join("one")).unwrap();
    assert_eq!(record["impact_tick"], 0.25);
    let report = audit(&root.0).unwrap();
    assert_eq!(report["splits"], json!({"train":0,"dev":1,"test":0}));
    assert_eq!(report["coverage"]["test"], json!({}));
    let Targets {
        ball_px,
        club_px,
        ball_target,
        club_target,
    } = review_targets(&root.0, "one").unwrap();
    assert_eq!(ball_px.len(), COUNT);
    assert_eq!(club_px.len(), COUNT);
    let mut track: Vec<_> = ball_px.iter().map(|[x, y, _]| [x + 3., y + 4.]).collect();
    let missing = [[f64::NAN; 2]; COUNT];
    track[14] = [f64::NAN; 2];
    let report = review_score(&root.0, "one", &track, &missing).unwrap();
    let moving = ball_target.iter().filter(|&&b| b).count();
    let approach = club_target.iter().filter(|&&b| b).count();
    assert_eq!(report["ball"]["misses"], 1);
    assert_eq!(report["ball"]["pairs"], moving - 3);
    for key in ["mean_error_px", "p90_error_px"] {
        assert!((report["ball"][key].as_f64().unwrap() - 5.).abs() < 1e-9);
    }
    assert!(report["ball"]["mean_velocity_error_px_s"].as_f64().unwrap() < 1e-9);
    assert_eq!(report["club"]["misses"], approach);
    assert!(report["club"]["mean_velocity_error_px_s"].is_null());
    for pair in [[1., f64::NAN], [f64::INFINITY, 2.]] {
        track[14] = pair;
        assert!(review_score(&root.0, "one", &track, &missing).is_err());
    }
}

#[test]
#[ignore = "requires LEAD_RUNS/lead-pixels-01"]
fn audit_counts_match_all_original_review_and_diagnostic_captures() {
    let pilot = PathBuf::from(std::env::var_os("LEAD_RUNS").unwrap()).join("lead-pixels-01");
    let expected: Value =
        serde_json::from_slice(&fs::read(pilot.join("audit.json")).unwrap()).unwrap();
    for (folder, n) in [("clips", 22), ("home", 10)] {
        let report = audit(&pilot.join(folder)).unwrap();
        assert_eq!(report["clips"], n);
        assert_eq!(report, expected[folder]);
    }
}
