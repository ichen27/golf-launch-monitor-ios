use super::*;
use crate::spin_evidence::dual::scene::Swing;
use glam::DVec3 as V;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn ordered_jobs_and_all_frozen_training_labels() -> Result<()> {
    let archive: Value =
        serde_json::from_reader(fs::File::open("../../examples/shots/trials.json").map_err(err)?)
            .map_err(err)?;
    let expected = cases().into_iter().collect::<BTreeSet<_>>();
    assert_eq!(expected.len(), 890);
    assert_eq!(MATRIX.len(), 33);
    let mut seen = BTreeSet::new();
    let mut positives = 0;
    let mut valid = BTreeSet::new();
    for (panel, split, n) in [("training", "train", 4342), ("tests", "test", 979)] {
        let jobs = plan(split)?;
        let rows = archive[panel].as_array().unwrap();
        assert_eq!((jobs.len(), rows.len()), (n, n));
        let mut counts = BTreeMap::new();
        for ((seed, club, kind, foam), row) in jobs.iter().zip(rows) {
            assert!(seen.insert(seed.to_owned()));
            assert_eq!(row["seed"], *seed);
            assert_eq!(row["club"], *club);
            assert_eq!(row["kind"], *kind);
            *counts.entry((club.as_str(), kind.as_str())).or_insert(0) += 1;
            let data = sample(club, kind, *seed as u64, *foam, None, None)?;
            for k in ["foam", "miss"] {
                assert_eq!(data[k], row[k], "{seed} {k}");
            }
            if panel == "training" {
                for k in [
                    "full", "fraction", "speed", "path", "attack", "face", "loft", "side",
                    "height", "length", "tee", "loss", "wind", "grams",
                ] {
                    let d = data[k].as_f64().unwrap() - row[k].as_f64().unwrap();
                    assert!(d.abs() < 5.01e-7, "{seed} {k} delta {d}");
                }
                if data["miss"] == true {
                    // The sampler draws a potential launch to set clip length.
                    // The published scene suppresses it for practice swings.
                    assert!(row["shot"].is_null());
                    let swing = Swing::matrix(&data)?;
                    assert_eq!(swing.ball(0.025), swing.origin);
                } else {
                    for j in 0..5 {
                        let d =
                            data["shot"][j].as_f64().unwrap() - row["shot"][j].as_f64().unwrap();
                        assert!(d.abs() < 5.01e-7, "{seed} shot field {j} delta {d}");
                    }
                }
                let positive = row["positive"].as_u64().unwrap();
                positives += positive;
                if positive > 0 {
                    valid.insert((row["club"].as_str().unwrap(), row["kind"].as_str().unwrap()));
                }
            }
        }
        assert_eq!(counts.keys().copied().collect::<BTreeSet<_>>(), expected);
        assert!(counts
            .values()
            .all(|&n| n >= if split == "train" { 4 } else { 1 }));
    }
    assert_eq!(valid, expected);
    assert_eq!(positives, 96032);
    let tests = archive["tests"].as_array().unwrap();
    assert_eq!(
        tests
            .iter()
            .filter(|r| r["miss"] == false && r["tracked"] == true)
            .count(),
        867
    );
    assert!(!tests
        .iter()
        .any(|r| r["linked"] == true && r["miss"] == true));
    assert!(tests
        .iter()
        .all(|r| r["passed"] != true || r["foam"] == false && r["miss"] == false));
    Ok(())
}
#[test]
fn specialty_controls_and_foam() -> Result<()> {
    let shot = |name: &str, kind: &str| sample(name, kind, 4, false, None, None);
    for name in ["6i", "PW", "GW", "SW", "LW"] {
        let full = shot(name, "full")?;
        assert!(shot(name, "choke-down")?["length"].as_f64() < full["length"].as_f64());
        for pct in [10, 25, 35, 50, 60, 75, 90] {
            let v = shot(name, &format!("{pct}%"))?["speed"].as_f64().unwrap();
            assert!((v - full["speed"].as_f64().unwrap() * pct as f64 / 100.).abs() < 1e-10);
        }
    }
    for (kind, sign) in [("draw", -1.), ("hook", -1.), ("fade", 1.), ("slice", 1.)] {
        let s = shot("Driver", kind)?;
        let p = s["path"].as_f64().unwrap();
        assert!(
            s["shot"][4].as_f64().unwrap() * sign > 0.
                && p * sign < 0.
                && (s["face"].as_f64().unwrap() - p) * sign > 0.
        );
    }
    assert!(shot("6i", "shank")?["shot"][2].as_f64().unwrap() > 30.);
    assert!(shot("6i", "chunk")?["loss"].as_f64().unwrap() < 0.62);
    assert!(shot("LW", "flop")?["loft"].as_f64().unwrap() > 60.);
    assert!(shot("4i", "stinger")?["loft"].as_f64().unwrap() < 14.);
    assert!(sample("SW", "chip", 4, true, None, None)?["foam"] == true);
    let stress = sample("Driver", "400-yard", 27, true, None, None)?;
    assert!(
        stress["foam"] == false
            && stress["wind"] == 15
            && stress["shot"][0].as_f64().unwrap() > 205.
    );
    let miss = Swing::matrix(&shot("Driver", "whiff")?)?;
    assert!((0..109).all(|i| miss.ball(i as f64 / 960.) == miss.origin));
    Ok(())
}
fn check_pose(row: &Value) -> Result<()> {
    let swing = Swing::matrix(row)?;
    let pose = swing.pose(0.);
    let [r, x, h] = (pose.face.transpose() * (pose.ball - pose.head) * 1000.).to_array();
    assert!((r - swing.radius * 1000.).abs() < 1e-9);
    assert!((x - row["side"].as_f64().unwrap()).abs() < 1e-9);
    assert!((h - row["height"].as_f64().unwrap()).abs() < 1e-9);
    assert!(swing.ball(5. / 960.).x > 0.);
    if row.get("strike_profile").is_none() {
        return Ok(());
    }
    if swing.club == 0 {
        assert!((41_f64 / 64.).powi(2) + (x / 62.).powi(2) + (h / 30.).powi(2) < 1.);
        for i in 0..256 {
            let a = std::f64::consts::TAU * i as f64 / 255.;
            assert!(
                (pose.head * 1000. + pose.face * V::new(64. * a.cos() - 41., 0., 30. * a.sin())).z
                    > 0.
            );
        }
    } else {
        assert!(
            x.abs() < 42.6 - 4. * (x / 45.).powi(2)
                && h > -6.6
                && h < (if swing.club == 1 { 34.6 } else { 44.6 }) + x / 5.
        );
        assert!((pose.head * 1000. + pose.face * V::new(-20., 0., -10.)).z > 0.);
    }
    let base = pose.head
        - pose.face.y_axis * if swing.club == 0 { 0.046 } else { 0.041 }
        - pose.face.x_axis * 0.011;
    let closest = base + pose.shaft * (pose.ball - base).dot(pose.shaft).clamp(0., 0.066);
    assert!(pose.ball.distance(closest) > swing.radius + 0.0074);
    Ok(())
}
#[test]
fn joint_contact_preserves_delivery_and_hosel_clearance() -> Result<()> {
    let start = 89301200;
    let old = sample("7i", "heel", start + 9, false, None, None)?;
    assert!(old.get("strike_profile").is_none());
    for (j, v) in [
        92.32062965597,
        22.05647888118,
        -2.19857027173,
        2783.70043645,
        0.84608138362,
    ]
    .into_iter()
    .enumerate()
    {
        assert!((old["shot"][j].as_f64().unwrap() - v).abs() < 1e-7);
    }
    for (i, kind) in FACE_SLOTS.into_iter().enumerate() {
        check_pose(&sample("7i", kind, 378, false, None, None)?)?;
        let driver = |p, foam| sample("Driver", kind, start + i as u64, foam, None, p);
        let orig = driver(None, false)?;
        let mass = |s: &Value| {
            0.203
                / (1.
                    + (s["side"].as_f64().unwrap() / 50.).powi(2)
                    + (s["height"].as_f64().unwrap() / 38.).powi(2))
        };
        for p in STRIKE_PROFILES {
            let s = driver(Some(p), false)?;
            assert_eq!(s["source_kind"], kind);
            assert_eq!(s["kind"], "full");
            for k in [
                "seed", "path", "face", "speed", "attack", "loft", "length", "loss",
            ] {
                assert_eq!(orig[k], s[k]);
            }
            assert_ne!(mass(&s), mass(&orig));
            assert_ne!(s["shot"], orig["shot"]);
            let foam = driver(Some(p), true)?;
            for k in ["side", "height", "tee"] {
                assert_eq!(s[k], foam[k]);
            }
            assert_ne!(s["shot"], foam["shot"]);
        }
    }
    for i in 0..27 {
        let c = ["7i", "PW", "Driver", "4i", "6i", "9i", "3W", "5i", "8i"][i % 9];
        check_pose(&sample(
            c,
            FACE_SLOTS[i / 9],
            start + i as u64,
            i % 2 == 1,
            None,
            Some("challenge"),
        )?)?;
    }
    for k in ["shank", "thin", "whiff", "top"] {
        assert!(sample("7i", k, start, false, None, Some("challenge")).is_err());
    }
    for seed in [8000000, 10000100] {
        assert!(sample("7i", "full", seed, false, None, Some("centered")).is_err());
    }
    Ok(())
}
