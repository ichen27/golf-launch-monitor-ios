//! Standalone Lead trajectory contracts. The isolated air and ground predictors
//! supply independent numerical checks for flat, straight fairway launches.
use super::*;
use crate::impact::{air, contact::random::Rng, scene_fit, turf};

const DRIVER: Launch = [158., 12., 0., 2650., 0.];
const IRON: Launch = [108., 20., 2., 6300., -7.];

#[test]
fn cutoff_excludes_future_labels_but_keeps_flights_without_total() {
    let mut rows = vec![];
    for (i, shot) in [DRIVER, IRON, [80., 34., 1., 8800., 0.]]
        .into_iter()
        .enumerate()
    {
        let (landing, _) = air::predict_with_speed(&air::Model::physics(), shot)
            .unwrap()
            .unwrap();
        let mut x = shot.to_vec();
        x.extend(landing);
        x.push(landing[0] + 12.);
        rows.push(json!({"date":format!("2025-01-0{}",i+1),"normalized":x}));
    }
    rows[2]["normalized"][10] = Value::Null;
    rows.push(json!({"date":"2025-01-05","normalized":["bad future data"]}));
    let state = scene_fit::fit_flight(&rows, "2025-01-03").unwrap();
    assert_eq!(state["air"]["rows"], 3);
    assert_eq!(state["ground"]["rows"], 2);
    assert_eq!(
        state["ground"]["dates"],
        json!(["2025-01-01", "2025-01-02"])
    );
    assert_eq!(state["air"]["dates"][2], "2025-01-03");
    let restored = serde_json::from_str(&state.to_string()).unwrap();
    trajectory(Some(&restored), DRIVER, &Conditions::default(), 240).unwrap();
    assert_eq!(
        scene_fit::fit_flight(&rows, "2025-01-04").unwrap()["ground"],
        state["ground"]
    );
    assert!(scene_fit::fit_flight(&rows, "2025-01-05").is_err());
}

#[test]
fn frozen_air_and_signed_rollout_agree_on_level_fairway() {
    let mut rng = Rng::new(4);
    let mut law = air::Model::physics();
    law.name = "rbf_ridge".into();
    law.weights = (0..90)
        .map(|_| vec![0.03 * rng.normal(), 0.03 * rng.normal()])
        .collect();
    let turf = json!({"name":"conditioned_turf_soft","weights":(0..64).map(|_|0.05*rng.normal()).collect::<Vec<_>>()});
    let model = json!({"air":{"state":law},"ground":{"state":turf}});
    for shot in [DRIVER, [52., 7., 0., 600., 0.], [70., 62., 0., 13000., 0.]] {
        let trace = trajectory(Some(&model), shot, &Conditions::default(), 240).unwrap();
        let summary = &trace["summary"];
        let landing = &trace["events"][1];
        assert_eq!(landing["kind"], "landing");
        let v = vector(&landing["incoming_mps"]).unwrap();
        let end = [
            summary["carry_yd"].as_f64().unwrap(),
            summary["carry_side_yd"].as_f64().unwrap(),
            summary["apex_m"].as_f64().unwrap() / 0.3048,
            summary["hang_s"].as_f64().unwrap(),
            (-v.z).atan2(v.x.hypot(v.y)).to_degrees(),
            v.length(),
        ];
        let (ref_flight, speed) = air::predict_with_speed(&law, shot).unwrap().unwrap();
        for (a, b) in end.iter().zip(ref_flight.into_iter().chain([speed])) {
            assert!((a - b).abs() < 5e-4, "{a} vs {b}");
        }
        let mut x = [0.; 11];
        x[..5].copy_from_slice(&shot);
        x[5..].copy_from_slice(&end);
        let roll = turf::predict(&turf, &[x], false).unwrap()[0].unwrap();
        assert!((summary["total_yd"].as_f64().unwrap() - end[0] - roll).abs() < 1e-8);
        if shot[3] == 13000. {
            assert!(roll < 0.);
        }
    }
}

#[test]
fn cadence_changes_samples_without_changing_events() {
    let env = Conditions {
        tee_m: 0.01,
        ..Conditions::default()
    };
    let trace = trajectory(None, IRON, &env, 240).unwrap();
    let slow = trajectory(None, IRON, &env, 120).unwrap();
    assert_eq!(trace["events"], slow["events"]);
    assert_eq!(trace["summary"], slow["summary"]);
    assert_eq!(trace["fps"], 240);
    assert_eq!(slow["fps"], 120);
    let times = trace["times_s"].as_array().unwrap();
    let n = times.len();
    for (i, t) in times.iter().enumerate() {
        assert_eq!(t.as_f64(), Some(i as f64 / 240.));
        if i % 2 == 0 {
            assert_eq!(trace["positions_m"][i], slow["positions_m"][i / 2]);
        }
    }
    assert_eq!(trace["positions_m"][0], json!([0., 0., R + 0.01]));
    assert_eq!(trace["phases"][n - 1], "rest");
    assert_eq!(trace["positions_m"][n - 1], trace["summary"]["rest_m"]);
    assert_eq!(trace["velocities_mps"][n - 1], json!([0., 0., 0.]));
    let v = vector(&trace["velocities_mps"][0]).unwrap();
    let w = vector(&trace["angular_rates_rad_s"][0]).unwrap();
    let (sin, cos) = IRON[2].to_radians().sin_cos();
    let right = V::new(-sin, cos, 0.);
    assert!((v.length() - IRON[0] * 0.44704).abs() < 1e-10);
    assert!((w.length() - IRON[3] * PI / 30.).abs() < 1e-10);
    assert!(v.dot(w).abs() < 1e-10);
    assert!((w.normalize().dot(right) + IRON[4].to_radians().cos()).abs() < 1e-10);
    assert_eq!(trace["events"][0]["kind"], "launch");
    assert_eq!(trace["events"][1]["kind"], "landing");
    let frame = trace["events"][1]["time_s"].as_f64().unwrap() * 240.;
    assert!((frame - frame.round()).abs() > 1e-6);
    for event in trace["events"].as_array().unwrap().iter().skip(1) {
        assert!(event["time_s"].as_f64().unwrap() >= 0.);
        assert!((event["position_m"][2].as_f64().unwrap() - R).abs() < 1e-10);
    }
}

#[test]
fn weather_and_turf_affect_different_stages() {
    let base = trajectory(None, DRIVER, &Conditions::default(), 240).unwrap();
    let rough = trajectory(
        None,
        DRIVER,
        &Conditions {
            surface: "rough".into(),
            ..Conditions::default()
        },
        240,
    )
    .unwrap();
    assert_eq!(base["summary"]["landing_m"], rough["summary"]["landing_m"]);
    assert!(
        rough["summary"]["total_yd"].as_f64().unwrap()
            < base["summary"]["total_yd"].as_f64().unwrap()
    );
    let thin = trajectory(
        None,
        DRIVER,
        &Conditions {
            elevation_m: 2000.,
            ..Conditions::default()
        },
        240,
    )
    .unwrap();
    assert!(thin["environment"]["density_kg_m3"].as_f64().unwrap() < 1.184);
    assert!(
        thin["summary"]["carry_yd"].as_f64().unwrap()
            > base["summary"]["carry_yd"].as_f64().unwrap()
    );
    let wind = trajectory(
        None,
        DRIVER,
        &Conditions {
            wind_mps: [0., 5.],
            ..Conditions::default()
        },
        240,
    )
    .unwrap();
    assert_eq!(wind["velocities_mps"][0][1], 0.);
    assert!(wind["summary"]["carry_side_yd"].as_f64().unwrap() > 0.);
    for slope in [-0.05, 0.05] {
        let env = Conditions {
            slope,
            surface: "green".into(),
            ..Conditions::default()
        };
        let trace = trajectory(None, IRON, &env, 240).unwrap();
        for point in trace["positions_m"].as_array().unwrap() {
            let p = vector(point).unwrap();
            assert!(p.z - slope * p.x - R >= -1e-10);
        }
        for event in trace["events"].as_array().unwrap().iter().skip(1) {
            let p = vector(&event["position_m"]).unwrap();
            assert!((p.z - slope * p.x - R).abs() < 1e-10);
        }
    }
}

#[test]
fn absorbing_screen_stops_either_flight_or_roll_at_the_ball_radius() {
    let mut env = Conditions {
        net_m: Some(450.),
        ..Conditions::default()
    };
    let free = trajectory(None, DRIVER, &env, 240).unwrap();
    assert_eq!(free["summary"]["net_hit"], false);
    let end = free["summary"]["rest_m"][0].as_f64().unwrap();
    for distance in [3.17, end - 1.] {
        env.net_m = Some(distance);
        let trace = trajectory(None, DRIVER, &env, 240).unwrap();
        assert_eq!(trace["summary"]["net_hit"], true);
        let events = trace["events"].as_array().unwrap();
        let net = events.iter().find(|e| e["kind"] == "net").unwrap();
        assert_eq!(net["position_m"][0], distance - R);
        assert_eq!(net["outgoing_mps"], json!([0., 0., 0.]));
        assert_eq!(trace["summary"]["rest_m"][2], R);
        let velocities = trace["velocities_mps"].as_array().unwrap();
        assert_eq!(*velocities.last().unwrap(), json!([0., 0., 0.]));
        if distance == end - 1. {
            assert_eq!(trace["summary"]["landing_m"], free["summary"]["landing_m"]);
        }
    }
}

#[test]
fn rotating_contact_respects_energy_friction_and_torque() {
    let mut rng = Rng::new(44);
    for name in ["fairway", "rough", "green", "mat"] {
        let env = Conditions {
            surface: name.to_owned(),
            ..Conditions::default()
        };
        let [elasticity, damping, mu, a] = env.surface_parameters().unwrap();
        let turf = Turf {
            elasticity,
            damping,
            mu,
            a,
            b: 0.025,
        };
        for _ in 0..50 {
            let v = V::new(
                -40. + 85. * rng.uniform(),
                -20. + 40. * rng.uniform(),
                -32. * rng.uniform(),
            );
            let spin = V::from_array(std::array::from_fn(|_| -550. + 1100. * rng.uniform()));
            let (out, w) = turf.rebound(v, spin);
            let energy = |v: V, w: V| v.length_squared() + K * R * R * w.length_squared();
            assert!(energy(out, w) <= energy(v, spin) + 1e-10);
            let retain = 1. / (1. - damping * v.z);
            let j = (out - v * retain).with_z(0.);
            assert!(j.length() <= mu * (out.z - v.z) + 1e-10);
            let diff = w - spin * retain;
            assert!((diff.x - j.y / (K * R)).abs() < 1e-10);
            assert!((diff.y + j.x / (K * R)).abs() < 1e-10);
            assert!(diff.z.abs() < 1e-10);
        }
    }
}

#[test]
fn invalid_launch_frequency_and_environment_are_rejected() {
    for env in [
        Conditions {
            tee_m: -0.01,
            ..Conditions::default()
        },
        Conditions {
            net_m: Some(0.01),
            ..Conditions::default()
        },
        Conditions {
            net_m: Some(f64::NAN),
            ..Conditions::default()
        },
        Conditions {
            wind_mps: [0., f64::NAN],
            ..Conditions::default()
        },
        Conditions {
            elevation_m: 8500.,
            ..Conditions::default()
        },
        Conditions {
            surface: "unsupported".into(),
            ..Conditions::default()
        },
        Conditions {
            slope: 0.9,
            ..Conditions::default()
        },
    ] {
        assert!(trajectory(None, DRIVER, &env, 240).is_err());
    }
    let grade = Conditions {
        slope: 0.05,
        ..Conditions::default()
    };
    assert!(trajectory(None, [75., 1., 0., 400., 0.], &grade, 240).is_err());
    assert!(trajectory(None, [f64::NAN, 18., 0., 400., 0.], &grade, 240).is_err());
    assert!(trajectory(Some(&Value::Null), DRIVER, &grade, 240).is_err());
    for fps in [0, 23, 1001] {
        assert!(trajectory(None, DRIVER, &grade, fps).is_err());
    }
}
