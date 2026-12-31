use super::*;
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

fn candidate(tick: usize, x: f64, y: f64, d: f64) -> Vec<f64> {
    let mut v = vec![0.; 107];
    v[..4].copy_from_slice(&[tick as f64, x, y, d]);
    v
}

#[test]
fn proposals_count_targets_once_and_require_valid_swift_layout() {
    let targets: Vec<_> = (0..COUNT)
        .map(|i| Frame {
            ball: [65., 90., 8.],
            club: [30., 50.],
            moving: i == 16,
            approach: i == 10,
        })
        .collect();
    let mut rows = vec![vec![]; COUNT];
    rows[10] = vec![candidate(10, 30., 50., 10.)];
    rows[16] = vec![candidate(16, 65., 90., 8.); 2];
    rows[15] = vec![candidate(15, 65., 90., 8.)];
    let counts = coverage(&rows, &targets).unwrap();
    assert_eq!(
        (counts.ball_matches, counts.club_matches, counts.proposals),
        (1, 1, 4)
    );
    rows[16] = vec![candidate(16, 65., 90., 2.5), candidate(16, 68., 90., 8.)];
    rows[10] = vec![candidate(10, 40., 50., 10.)];
    let counts = coverage(&rows, &targets).unwrap();
    assert_eq!((counts.ball_matches, counts.club_matches), (0, 0));
    for bad in [
        vec![0.; 106],
        candidate(16, 65., 90., 0.),
        candidate(15, 65., 90., 8.),
        candidate(16, f64::NAN, 90., 8.),
    ] {
        rows[16] = vec![bad];
        assert!(coverage(&rows, &targets).is_err());
    }
    rows[16].clear();
    rows.pop();
    assert!(coverage(&rows, &targets).is_err());
}

#[test]
fn header_contains_only_capture_clock_and_supplied_address() {
    let pixels = vec![2; COUNT * WIDTH * HEIGHT];
    let rest = [290., 320., 9.];
    let mut raw = Vec::new();
    send(&mut raw, &pixels, rest, 0.003).unwrap();
    let n = u32::from_le_bytes(raw[..4].try_into().unwrap()) as usize;
    let header: Value = serde_json::from_slice(&raw[4..4 + n]).unwrap();
    assert_eq!(header.as_object().unwrap().len(), 5);
    assert_eq!(header["times"][IMPACT], 0.);
    assert_eq!(header["times"][0], -12. / 240.);
    assert_eq!(header["times"][COUNT - 1], 24. / 240.);
    assert_eq!(header["rest"], json!(rest));
    assert_eq!(header["readout"], 0.003);
    assert_eq!(header["width"], 960);
    assert_eq!(header["height"], 540);
    assert_eq!(&raw[4 + n..], pixels);
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "lead-proposals-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn never_open_held_frames_or_obstruction_diagnostics() {
    let tmp = Temp::new();
    let dir = tmp.0.join("clip");
    fs::create_dir(&dir).unwrap();
    let mut record = json!({"motion_id":"s00_3","clock_hz":240,"schema":"dimple-lead-physics-review-v1","review_only":true,"diagnostic":false,"clip_id":"clip","split":"test"});
    fs::write(dir.join("manifest.json"), record.to_string()).unwrap();
    // No target or pixel files exist. Their absence must be irrelevant.
    let err = review(&tmp.0, |_, _, _| panic!("test request")).unwrap_err();
    assert!(err.to_string().contains("no training"));
    assert!(targets(&dir, &record)
        .err()
        .unwrap()
        .to_string()
        .contains("held-out"));
    record["split"] = json!("train");
    fs::write(dir.join("manifest.json"), record.to_string()).unwrap();
    assert!(manifest(&dir).is_err());
    record["motion_id"] = json!("s00_1");
    record["diagnostic"] = json!(true);
    fs::write(dir.join("manifest.json"), record.to_string()).unwrap();
    assert!(manifest(&dir).is_err());
    record["diagnostic"] = json!(false);
    fs::write(dir.join("manifest.json"), record.to_string()).unwrap();
    assert!(manifest(&dir).is_ok());
    fs::write(dir.join("targets.json"), "{}").unwrap();
    assert!(targets(&dir, &record)
        .err()
        .unwrap()
        .to_string()
        .contains("substituted"));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("targets.json", dir.join("other")).unwrap();
        assert!(manifest(&dir).is_err());
    }
}

#[test]
#[ignore = "requires private Lead pilot and its original Swift bridge"]
fn pilot_matches_the_saved_proposals() {
    let runs = PathBuf::from(std::env::var_os("LEAD_RUNS").expect("set LEAD_RUNS"));
    let pilot = runs.join("lead-pixels-01");
    let binary = std::env::var_os("LEAD_SWIFT_BRIDGE")
        .map(PathBuf::from)
        .unwrap_or_else(|| runs.join("../../coupled-only-1222/current/temporal"));
    let original: Value =
        serde_json::from_slice(&fs::read(pilot.join("swift.json")).unwrap()).unwrap();
    let expected = "4a803a8bfb63cdf4daec48f744a955e403181a9fb5573128cc7f19c94fc56e3e";
    assert_eq!(original["bridge_sha256"], expected);
    assert_eq!(digest(&fs::read(&binary).unwrap()), expected);
    let tmp = Temp::new();
    let report = tmp.0.join("components.json");
    let args =
        [pilot.join("clips"), binary, report.clone()].map(|p| p.to_str().unwrap().to_owned());
    run(&args).unwrap();
    assert!(run(&args).is_err());
    let actual: Value = serde_json::from_slice(&fs::read(&report).unwrap()).unwrap();
    assert_eq!(actual, original);
    assert_eq!(actual["test_excluded"], 5);
}
