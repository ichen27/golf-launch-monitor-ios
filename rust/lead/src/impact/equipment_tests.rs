//! Synthetic checks of the opt-in specimen priors and independent response channels.

use super::*;
use crate::impact::clubhead::tests::{sample as make_shot, sampler};
use serde_json::json;

fn sample(club: &str, speed: f64, loft: f64, toe: f64, high: f64, face: f64) -> Value {
    make_shot(club, [speed, -4., 0., face, loft, toe, high])
}

fn centered(club: &str) -> Value {
    sample(club, 81., 25., 0., 0., 0.)
}

fn training_set() -> (Vec<Value>, Vec<Launch>) {
    let clubs = ["Driver", "7Iron", "PitchingWedge", "56Wedge"];
    let inputs: Vec<_> = (0..30)
        .map(|i| {
            sample(
                clubs[i % 4],
                55. + (i * 2) as f64,
                25.,
                (i % 7) as f64 - 3.,
                (i % 5) as f64 - 2.,
                (i % 3) as f64,
            )
        })
        .collect();
    let labels = inputs
        .iter()
        .map(|r| {
            let mut y = read(r).unwrap().nominal().contact([0.; 5]).unwrap();
            y[0] *= 0.95;
            y[3] *= 1.12;
            y
        })
        .collect();
    (inputs, labels)
}

#[test]
fn crossover_and_unknown_equipment() {
    assert!(head("2Hybrid").is_none());
    assert!(head("SandWedge").is_none());
    let known = |club| head(club).unwrap();
    assert_ne!(known("3Wood").surface, known("5Wood").surface);
    assert_ne!(known("7Iron").structure, known("8Iron").structure);
    assert_eq!(known("PitchingWedge").name, "2025 P790");
    assert_eq!(known("54Wedge").structure, known("56Wedge").structure);
    assert_eq!(known("54Wedge").surface, known("52Wedge").surface);
    assert_ne!(known("54Wedge").surface, known("56Wedge").surface);
    assert!((PRO_V1.kg - 0.04561722).abs() < 5e-8);
    assert!((PRO_V1.radius_m - 0.02134235).abs() < 5e-8);
}

#[test]
fn mass_and_radius_reach_projection() {
    let speeds = [0., -20., 20., 55.].map(|toe| {
        let mut input = sample("Driver", 100., 0., toe, 0., 0.);
        input["delivery"]["attack_deg"] = json!(0.);
        let row = read(&input).unwrap();
        let b = basis(&row, "specimen", &[]).unwrap();
        let speed = b.contact([0.; 5]).unwrap()[0];
        let inverse_mass = 1. / 0.2005 + (toe * 0.001).powi(2) / 0.0005242;
        let expected = 180. / (1. + PRO_V1.kg * inverse_mass);
        assert!((speed - expected).abs() < 1e-10);
        if toe == 0. {
            let nominal_speed = row.nominal().contact([0.; 5]).unwrap()[0];
            assert!((speed - nominal_speed).abs() > 1e-7);
        }
        speed
    });
    assert!(speeds[3] < speeds[2]);
    for (club, mass) in [("6Iron", 0.2558), ("7Iron", 0.266)] {
        let input = centered(club);
        let row = read(&input).unwrap();
        let b = basis(&row, "specimen", &[]).unwrap();
        // The locked solver uses a fixed ball mass, so undo its scaled inverse mass.
        let physical_head = PRO_V1.kg / (0.04593 * b.mobility.x_axis.x);
        assert!((physical_head - mass).abs() < 1e-12);
    }
}

#[test]
fn default_basis_preserves_locked_control() {
    let (inputs, _) = training_set();
    let name = "generic_response";
    assert_eq!(ball(name).radius_m, 0.021335);
    for input in &inputs {
        let row = read(input).unwrap();
        let before = row.nominal();
        let after = basis(&row, name, &[]).unwrap();
        assert!(before.shot.incoming.abs_diff_eq(after.shot.incoming, 1e-12));
        assert!(before.shot.axes.abs_diff_eq(after.shot.axes, 1e-12));
        assert!(before.mobility.abs_diff_eq(after.mobility, 1e-12));
        assert!(before.prior.abs_diff_eq(after.prior, 1e-12));
    }
}

#[test]
fn saved_models_missing_inputs_and_unseen_groups() {
    let (inputs, labels) = training_set();
    let original = labels.clone();
    let mut check = vec![
        centered("7Iron"),
        centered("unidentified"),
        centered("7Iron"),
        centered("5Wood"),
        centered("5Wood"),
    ];
    check[0]["hand"] = json!("Left");
    check[2]["delivery"]["face_deg"] = Value::Null;
    check[4]["date"] = json!("ignored");
    check[4]["launch"] = json!({});
    assert_eq!(VARIANTS.len(), 8);
    for name in VARIANTS {
        let fitted = fit(name, &inputs, &labels).unwrap();
        let bytes = serde_json::to_vec(&fitted).unwrap();
        let state: Model = serde_json::from_slice(&bytes).unwrap();
        assert!(predict(&state, &[]).unwrap().is_empty());
        let results = predict(&state, &check).unwrap();
        assert_eq!(results.len(), check.len());
        assert!(results[..3].iter().all(Option::is_none));
        let clean = results[3].unwrap();
        assert!(clean.iter().all(|v| v.is_finite()));
        assert_eq!(results[4], Some(clean));
        assert_eq!(predict(&fitted, &check[3..4]).unwrap(), vec![Some(clean)]);
        if name.starts_with("pooled_") {
            let r = read(&check[3]).unwrap();
            let adjusted = basis(&r, name, &state.curves).unwrap().prior;
            let prior = basis(&r, name, &[]).unwrap().prior;
            assert!(adjusted.abs_diff_eq(prior, 1e-12));
        }
    }
    assert_eq!(labels, original);
    assert!(fit("pooled_response", &inputs, &labels[..1]).is_err());
    assert!(fit("unknown", &inputs, &labels).is_err());
}

#[test]
fn rebound_shape_and_channel_isolation() {
    for (slope, expected) in [(-0.2, -0.05), (0.1, 0.)] {
        let targets: Vec<_> = (0..50)
            .map(|i| {
                let speed = 15. + 35. * f64::from(i) / 49.;
                ("head", speed, 1., 0.8 + slope * (speed - 35.) / 15.)
            })
            .collect();
        let fitted = fit_curve(&targets, 0, true).unwrap();
        assert!((fitted.coef[1] - expected).abs() < 5e-7);
    }
    let (inputs, labels) = training_set();
    let curves = |name| fit(name, &inputs, &labels).unwrap().curves;
    let both = curves("pooled_response");
    let [Some(normal), Some(grip)] = both.as_slice() else {
        panic!("both response channels must be fitted")
    };
    let rebound = curves("pooled_rebound");
    let friction = curves("pooled_grip");
    assert_eq!(rebound.len(), 2);
    assert_eq!(friction.len(), 2);
    assert_eq!(rebound[0].as_ref(), Some(normal));
    assert!(rebound[1].is_none());
    assert_eq!(friction[1].as_ref(), Some(grip));
    assert!(friction[0].is_none());
    assert!(normal.coef.iter().any(|v| v.abs() > 0.001));
}

#[test]
fn physical_energy_with_actual_ball_units() {
    let (inputs, labels) = training_set();
    let mut uniform = sampler(17);
    let clubs = ["Driver", "6Iron", "3Hybrid", "54Wedge"];
    let shots: Vec<_> = (0..150)
        .map(|_| {
            let speed = uniform(25., 125.);
            let loft = uniform(5., 58.);
            let toe = uniform(-50., 50.);
            let high = uniform(-24., 24.);
            let face = uniform(-12., 12.);
            let club = clubs[uniform(0., 4.) as usize];
            sample(club, speed, loft, toe, high, face)
        })
        .collect();
    for name in VARIANTS {
        let state = fit(name, &inputs, &labels).unwrap();
        let outputs = predict(&state, &shots).unwrap();
        assert_eq!(outputs.len(), shots.len());
        let b = ball(name);
        for (input, y) in shots.iter().zip(outputs) {
            let r = read(input).unwrap();
            let [speed, elevation, yaw, rpm, _] = y.unwrap();
            let mass = effective_mass(&r, name);
            let incoming = r.shot.incoming * (r.shot.delivery[0] * 0.44704);
            let v = unit(yaw, elevation) * (speed * 0.44704);
            let recoil = incoming - v * (b.kg / mass);
            // Account for rotation using the actual ball radius, not the solver radius.
            let spin = b.radius_m * rpm * std::f64::consts::PI / 30.;
            let before = mass * incoming.length_squared();
            let after = mass * recoil.length_squared()
                + b.kg * v.length_squared()
                + 0.4 * b.kg * spin.powi(2);
            assert!(after <= before + 1e-9, "{name} {input}");
        }
    }
}
