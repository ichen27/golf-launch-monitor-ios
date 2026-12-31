use super::*;
use crate::{
    impact::contact::{forest::ForestSpec, random::Rng},
    launch::RADIUS,
    spin_evidence::{tests::close, Result},
    test_support::Temp,
};
use glam::DVec3 as V;
use serde_json::json;
use std::{array::from_fn, collections::BTreeMap, path::PathBuf};

#[test]
fn stations_recover_the_same_delivery() -> Result<()> {
    let event = json!({"id":"a","family":"iron-1"});
    assert_ne!(identifiers(&event, true)?, identifiers(&event, false)?);
    assert!(Camera::setup("rear", 1, 0., None).is_err());
    for mode in FORMATS {
        let cam = Camera::setup(mode, 412, 0.0038, None)?;
        let origin = V::Z * RADIUS;
        let [cx, cy, ..] = cam.project(origin);
        let offset = cam.crop_at([cx, cy]);
        let address = [cx - offset[0], cy - offset[1]];
        assert!(address[0] > 0. && address[1] > 0.);
        assert!(offset[0] + 464. <= cam.width as f64 && offset[1] + 192. <= cam.height as f64);
        let velocity = V::new(42., -2., 15.);
        let mut candidates = vec![vec![]; 16];
        for (i, frame) in candidates.iter_mut().enumerate().take(12).skip(7) {
            let time = (i as f64 - 6.1) / 240.;
            let mut dt = time;
            let mut xy = [0.; 3];
            for _ in 0..6 {
                let point = origin + velocity * dt * (1. - 0.003 * velocity.length() * dt)
                    - V::Z * (4.903325 * dt * dt);
                xy = cam.project(point);
                let scan = if mode == "portrait" {
                    0.5 - (xy[0] + 0.5) / cam.width as f64
                } else {
                    (xy[1] + 0.5) / cam.height as f64 - 0.5
                };
                dt = time + cam.readout * scan;
            }
            frame.push([xy[0] - offset[0], xy[1] - offset[1], xy[2], 0.95]);
        }
        let meta = json!({"mode":mode,"focal":cam.focal,"club":"7i","eye":cam.eye.to_array(),"matrix":cam.matrix.transpose().to_cols_array_2d(),"offset":offset,"address":address,"scan":cam.readout,"exposure":0.001,"station":station(mode)?});
        let frames = vec![0u8; 16 * 464 * 192];
        let row =
            extract(&meta, &frames, &candidates)?.ok_or("no track in synthetic camera test")?;
        assert!(
            (row[0] - velocity.length() / 0.44704).abs() < 1.,
            "{mode}: {}",
            row[0]
        );
        assert!((row[2] - (-2_f64).atan2(42.).to_degrees()).abs() < 0.5);
        assert!(row[19..].iter().all(|&v| v == 0.));
    }
    Ok(())
}

#[test]
fn still_ball_overrules_an_unrelated_path() {
    let mut rows = vec![vec![[10., 10., 10., 0.9]]; 16];
    for (i, r) in rows.iter_mut().enumerate().skip(7) {
        r.push([10. + 4. * (i - 5) as f64, 9., 9., 0.93]);
    }
    assert!(candidate_path(&rows, [10., 10.], 10.).is_none());
    for r in rows.iter_mut().skip(7) {
        r.remove(0);
    }
    assert_eq!(candidate_path(&rows, [10., 10.], 10.).unwrap().len(), 9);
}

#[test]
fn numeric_export_matches_forest_and_checks_orientation() -> Result<()> {
    let mut rng = Rng::new(39);
    let x = (0..180)
        .map(|_| from_fn::<_, 8, _>(|_| rng.normal()))
        .collect::<Vec<_>>();
    let y = (0..180)
        .map(|_| [rng.normal(), rng.normal()])
        .collect::<Vec<_>>();
    let spec = ForestSpec {
        size: 52,
        leaf_size: 4,
        candidates: 4,
        depth: 14,
        seed: SEED,
    };
    let model = spec.fit(&x, &y)?;
    let flat = FlatForest::fit(&x, &y, SEED, 4)?;
    for _ in 0..12 {
        let test = from_fn::<_, 8, _>(|_| rng.normal());
        close(&[flat.apply(&test)?], &[model.predict(&test)?], 1e-12);
    }
    let tmp = Temp::new().unwrap();
    let dir = &tmp.0;
    fs::create_dir(dir.join("ball")).unwrap();
    for file in &FILES[1..] {
        fs::write(dir.join(file), b"test").unwrap();
    }
    let store = Model {
        heads: BTreeMap::from([("axis".into(), flat)]),
        blend: [0.; 3],
        flight: json!({}),
    };
    store.save(dir, "horizontal")?;
    let (mut archive, blend, _) = load_frozen(dir, "horizontal")?;
    assert_eq!(blend, [0.; 3]);
    assert_eq!(archive.integers("axisRoots")?.len(), 52);
    assert_eq!(archive.matrix("axisNodes")?[0].len(), 6);
    assert!(load_frozen(dir, "portrait").is_err());
    fs::write(dir.join(FILES[1]), b"changed").unwrap();
    assert!(load_frozen(dir, "horizontal").is_err());
    Ok(())
}

#[test]
fn launch_control_excludes_delivery_and_strike() {
    let mut b = [1.; 10];
    b[3..].fill(3.);
    let row = [0.; 99];
    assert_eq!(
        spin_input([1.; 10], &row, false),
        spin_input(b, &row, false)
    );
    assert_ne!(spin_input([1.; 10], &row, true), spin_input(b, &row, true));
}

#[test]
fn count_no_reads_controls_and_wrapped_axes() -> Result<()> {
    let mut a = [0.; 14];
    a[11] = -179.;
    let mut b = a;
    b[11] = 179.;
    let answer = json!({"miss":false,"values":a});
    let pred = Some(Prediction {
        values: b,
        geometry: [0.; 3],
        launch_spin: [0., 179.],
        calibrated: [0.; 2],
    });
    let truth = Answers::from([
        ("a".into(), answer.clone()),
        ("b".into(), answer),
        ("c".into(), json!({"miss":true,"values":null})),
    ]);
    let p = Predictions::from([("a".into(), pred), ("b".into(), None), ("c".into(), pred)]);
    let h = Predictions::from([("a".into(), pred), ("b".into(), pred), ("c".into(), None)]);
    let s = summarize(&p, &truth)?;
    for (key, n) in [
        ("attempts", 2),
        ("noReads", 1),
        ("passed", 1),
        ("whiffs", 1),
        ("falseLaunches", 1),
    ] {
        assert_eq!(s[key], n);
    }
    assert_eq!(s["mae"]["axis"], 2.);
    assert_eq!(s["spinFromLaunch"], json!([0., 2.]));
    let results = paired(&p, &h, &truth)?;
    assert_eq!(results["common"], 1);
    assert_eq!(results["horizontalOnlyPass"], 1);
    assert!(paired(&Predictions::new(), &h, &truth).is_err());
    assert!(summarize(&Predictions::new(), &truth).is_err());
    Ok(())
}

#[test]
#[ignore = "requires frozen portrait delivery and detector files"]
fn archived_camera_models() -> Result<()> {
    let dir = if let Some(path) = std::env::var_os("LEAD_DUAL_MODEL") {
        PathBuf::from(path)
    } else {
        crate::portrait::archive_root()?
            .ancestors()
            .nth(2)
            .ok_or("set LEAD_DUAL_MODEL")?
            .join("models/dimple-portrait-v3/training")
    };
    for folder in [dir.clone(), dir.join("zone")] {
        let model = Model::load(&folder, "portrait")?;
        assert_eq!(model.heads.len(), 14);
        assert!(Model::load(&folder, "horizontal").is_err());
    }
    Ok(())
}
