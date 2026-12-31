//! Joint response calibration, including recoil checks independent of the solver.

use super::*;
use crate::impact::clubhead::tests::{check_budget, sample, sampler, CASES};
use serde_json::json;

const DELIVERY: Delivery = [81., -4., 0., 0., 25., 0., 0.];

fn shots(count: usize, seed: u64) -> Vec<Value> {
    let mut uniform = sampler(seed);
    (0..count)
        .map(|i| {
            let speed = uniform(48., 113.);
            let attack = uniform(-7., 5.);
            let face = uniform(-9., 9.);
            let path = uniform(-8., 8.);
            let loft = uniform(7., 35.);
            let toe = uniform(-36., 36.);
            let high = uniform(-17., 18.);
            sample(
                if i % 2 == 0 { "7Iron" } else { "Driver" },
                [speed, attack, path, face, loft, toe, high],
            )
        })
        .collect()
}

fn training_set() -> (Vec<Value>, Vec<Launch>) {
    let rows = shots(32, 23);
    let labels = rows
        .iter()
        .map(|r| {
            clubhead::read(r)
                .unwrap()
                .nominal()
                .contact([0.; 5])
                .unwrap()
        })
        .collect();
    (rows, labels)
}

fn mechanics(delivery: Delivery, p: &Parameters) -> (f64, V2) {
    let head = Head::from_key("tsi3").unwrap();
    let shot = Shot::new(delivery, true).unwrap();
    shot.mechanics(head.mobility(shot.offset, [p[0], p[1]]), p)
}

#[test]
fn center_restitution_and_symmetry() {
    let strikes =
        |p: &Parameters| [0., -20., 20.].map(|toe| mechanics([80., 0., 0., 0., 0., toe, 0.], p));
    let mut p = CENTER;
    let [center, heel, toe] = strikes(&p);
    let mass_ratio = 0.04593 / 0.2025;
    assert!((center.0 - 1.8 / (1. + mass_ratio)).abs() < 1e-10);
    assert!(center.1.length() < 1e-12);
    assert!((heel.0 - toe.0).abs() < 1e-10);
    assert!((heel.1.x + toe.1.x).abs() < 1e-10 && toe.1.x < 0.);
    p[..2].fill(0.);
    for (gain, gear) in strikes(&p) {
        assert!((gain - center.0).abs() < 1e-10);
        assert!(gear.length() < 1e-12);
    }
    p[7] = -0.05;
    let [middle, left, right] = strikes(&p);
    assert!((middle.0 - center.0).abs() < 1e-10);
    for gain in [left.0, right.0] {
        assert!((gain - 1.75 / (1. + mass_ratio)).abs() < 1e-10);
    }
}

#[test]
fn tangent_coupling_and_grip() {
    let mut p = CENTER;
    p[..2].fill(0.);
    let (ratio, spin) = mechanics(DELIVERY, &p);
    assert!(ratio > 1.);
    assert!(spin.x.abs() < 1e-12);
    assert!((spin.y - 29_f64.to_radians().sin() / (3.5 + 0.04593 / 0.2025)).abs() < 1e-10);
    p[4] = 0.05;
    let (_, coupled) = mechanics(DELIVERY, &p);
    assert!(coupled.x > 0.);
    p[4] = 0.;
    p[3] = 0.6;
    let (_, weak) = mechanics(DELIVERY, &p);
    assert!((weak.y - 0.6 * spin.y).abs() < 1e-10);
}

#[test]
fn state_roundtrip_and_label_isolation() {
    let (rows, labels) = training_set();
    let original = labels.clone();
    let mut check = vec![sample("Driver", DELIVERY); 6];
    check[0]["club"] = json!("7Iron");
    check[1]["hand"] = Value::Null;
    check[2]["hand"] = json!("Left");
    check[3]["delivery"] = json!({});
    check[5]["launch"] = json!({"axis_deg": 89.});
    check[5]["date"] = json!("later");
    for variant in VARIANTS {
        let fitted = fit("tsi3", variant, &rows, &labels).unwrap();
        let bytes = serde_json::to_vec(&fitted).unwrap();
        let mut restored: Model = serde_json::from_slice(&bytes).unwrap();
        assert!(predict(&restored, &[]).unwrap().is_empty());
        let expected = predict(&fitted, &check[4..5]).unwrap()[0].unwrap();
        assert!(expected.iter().all(|v| v.is_finite()));
        let batch = predict(&restored, &check).unwrap();
        assert_eq!(batch.len(), check.len());
        assert!(batch[..4].iter().all(Option::is_none));
        assert_eq!(batch[4..], [Some(expected); 2], "{variant}");
        restored.parameters[0] = 1.01;
        assert!(predict(&restored, &check[4..5]).is_err());
    }
    assert_eq!(labels, original);
    assert!(fit("tsi3", "missing", &rows, &labels).is_err());
    let error = fit("tsi3", "combined", &rows[..1], &labels[..1])
        .err()
        .unwrap();
    assert!(error.contains("examples of this club"), "{error}");
}

#[test]
fn split_model_parity() {
    let (training, labels) = training_set();
    for (key, _) in CASES {
        let combined = fit_all(key, &training, &labels).unwrap();
        assert_eq!(combined.len(), VARIANTS.len());
        for (variant, shared) in VARIANTS.into_iter().zip(combined) {
            let independent = fit(key, variant, &training, &labels).unwrap();
            assert!(
                serde_json::to_vec(&shared).unwrap() == serde_json::to_vec(&independent).unwrap(),
                "shared and independent fits diverged for {key} {variant}"
            );
        }
    }
}

#[test]
fn impulse_energy_restitution_and_friction() {
    let (training, labels) = training_set();
    for (key, club) in CASES {
        let mut rows = shots(128, 71);
        for row in &mut rows {
            row["club"] = json!(club);
        }
        for shared in fit_all(key, &training, &labels).unwrap() {
            let predictions = predict(&shared, &rows).unwrap();
            assert_eq!(predictions.len(), rows.len());
            let fractions = [shared.parameters[0], shared.parameters[1]];
            for (row, output) in rows.iter().zip(predictions) {
                let delivery = clubhead::read(row).unwrap().shot.delivery;
                check_budget(key, "speed", fractions, delivery, output.unwrap());
            }
        }
    }
}
