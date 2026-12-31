use super::*;
use crate::launch::{simulate, Air, FoamAir};
use std::{collections::BTreeMap, path::Path};

type Test = std::result::Result<(), Box<dyn std::error::Error>>;
const PUBLISHED: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/coverage/bag-v3"
);
fn coverage() -> Value {
    serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/coverage/bag-v3/coverage.json"
    )))
    .unwrap()
}

#[test]
fn camera_blocks_match_published_schedules_and_bag() -> Test {
    let report = coverage();
    assert_eq!(report["curriculum"], VERSION);
    assert_eq!(report["shots"], json!(KINDS));
    assert_eq!((MIN_PAIRS, MIN_MOTION, MIN_VIDEO), (435, 870, 928));
    for (name, club) in NAMES.into_iter().zip(bag()) {
        assert_eq!(report["lofts"][name].as_f64(), Some(club.loft));
    }
    for (split, seed) in VIDEO {
        assert_eq!(video_split(seed)?, split);
        assert_eq!(video_split(seed + capacity(split) - 1)?, split);
        assert!(scenario(split, seed - 1).is_err());
        let trials = block(split, 0)?;
        let mut summary = counts(&trials, true)?;
        summary["start"] = json!(seed);
        assert_eq!(summary, report["first_camera_blocks"][split], "{split}");
        if !matches!(split, "field-train" | "field-test") {
            continue;
        }
        let mut csv = csv::Reader::from_path(Path::new(PUBLISHED).join(format!("{split}.csv")))?;
        let mut rows = csv.deserialize::<BTreeMap<String, String>>();
        for (index, trial) in trials.iter().enumerate() {
            let expected = rows.next().ok_or("missing camera row")??;
            let generated = trial.scenario(split, seed + index as u32);
            for (key, value) in expected {
                let v = &generated[&key];
                let matches = match v {
                    Value::String(s) => s == &value,
                    Value::Bool(b) => value == if *b { "True" } else { "False" },
                    _ => (v.as_f64().unwrap() - value.parse::<f64>()?).abs() < 5.1e-7,
                };
                assert!(matches, "{split} {index} {key} = {v}, expected {value}");
            }
        }
        assert!(rows.next().is_none());
    }
    Ok(())
}

fn examples(split: &str, rows: &[Trial]) -> Test {
    let mut csv = csv::Reader::from_path(Path::new(PUBLISHED).join(format!("{split}.csv")))?;
    let mut published = csv.deserialize::<BTreeMap<String, String>>();
    for (i, r) in rows.iter().take(MIN_PAIRS).enumerate() {
        let catalog = published.next().ok_or("missing paired row")??;
        let mut expected = r.scenario(split, i as u32);
        expected["grams"] = json!(r.grams);
        expected["diameter"] = json!(r.diameter);
        let foam = Air::Foam(FoamAir {
            grams: r.grams,
            diameter_mm: r.diameter,
            surface: r.texture,
            decay: r.decay,
            wind_forward: 0.,
            wind_right: 0.,
        });
        for (name, launch) in [
            ("practice", r.practice),
            ("regulation", r.regulation),
            ("observation", r.observation),
        ] {
            for (field, v) in ["mph", "launch", "azimuth", "rpm", "tilt"]
                .into_iter()
                .zip(launch)
            {
                expected[format!("{name}_{field}")] = json!(v);
            }
            if name != "observation" {
                let air = if name == "practice" {
                    foam
                } else {
                    Air::default()
                };
                expected[format!("{name}_still_yd")] =
                    json!(simulate(launch, air, 1. / 240., r.tee, None)?.landing[0]);
            }
        }
        for (key, value) in catalog {
            let actual = &expected[&key];
            if actual.is_string() {
                assert_eq!(actual, &value);
            } else {
                let tolerance = if key.ends_with("_yd") { 1.1e-4 } else { 5.1e-7 };
                assert!(
                    (actual.as_f64().unwrap() - value.parse::<f64>()?).abs() < tolerance,
                    "{split} row {i} {key}: {actual} vs {value}"
                );
            }
        }
    }
    assert!(published.next().is_none());
    Ok(())
}

#[test]
fn published_foam_regulation_motion_and_labels() -> Test {
    let report = coverage();
    for (split, n, seed, extended) in PAIRS {
        // The bag-v3 snapshot predates the expanded delivery study in 190f178.
        let archived_n = if split == "delivery-train" { 32768 } else { n };
        let trials = generate(
            archived_n,
            seed,
            Options {
                extended,
                ..Default::default()
            },
        )?;
        let mut summary = counts(&trials, false)?;
        summary["seed"] = json!(seed);
        summary["extended"] = json!(extended);
        assert_eq!(summary, report["paired_sets"][split], "{split}");
        if split.starts_with("foam-") {
            examples(split, &trials)?;
        }
    }
    Ok(())
}

#[test]
fn expanded_delivery_study_covers_short_chips() -> Test {
    for (split, n, seed, extended) in PAIRS {
        if !split.starts_with("delivery-") {
            continue;
        }
        if split == "delivery-train" {
            assert_eq!(n, 65536);
        }
        let trials = generate(
            n,
            seed,
            Options {
                extended,
                short_game: true,
                ..Default::default()
            },
        )?;
        assert_eq!(trials.len(), n);
        let speeds: Vec<_> = trials
            .iter()
            .filter(|t| t.assignment.kind == "chip")
            .map(|t| t.speed)
            .collect();
        assert!(speeds.iter().all(|s| (3.0..40.0).contains(s)));
        assert!(speeds.iter().any(|&s| s < 6.) && speeds.iter().any(|&s| s > 37.));
    }
    Ok(())
}

#[test]
fn spin_control_uses_the_same_delivery_and_regulation_arm() -> Test {
    let n = 1740;
    let seed = 74101;
    let original = super::super::simulated(n, seed)?;
    let trials = generate(
        n,
        seed,
        Options {
            extended: true,
            ..Default::default()
        },
    )?;
    for (i, t) in trials.iter().enumerate() {
        let [mph, elevation, yaw, rpm, axis] = t.regulation;
        assert_eq!(
            original.x[i],
            [
                mph,
                elevation,
                yaw,
                t.speed * t.loss,
                t.attack,
                t.path,
                t.loft,
                t.face - t.path
            ]
        );
        assert_eq!(original.y[i], [rpm, axis]);
        assert_eq!(original.kinds[i], t.assignment.kind);
    }
    Ok(())
}
#[test]
fn foam_batch_keeps_each_ball_and_indoor_air_condition() -> Test {
    let rows = generate(
        435,
        11512,
        Options {
            extended: true,
            ..Default::default()
        },
    )?;
    let mut shots = vec![];
    let mut conditions = vec![];
    let mut tee = vec![];
    for r in rows {
        assert!(r.absorbed_j > 0.);
        if matches!(r.assignment.venue, "room" | "simulator") {
            assert_eq!([r.air_forward, r.air_right], [0., 0.]);
        }
        shots.push(r.practice);
        conditions.push(Air::Foam(FoamAir {
            grams: r.grams,
            diameter_mm: r.diameter,
            surface: r.texture,
            wind_forward: r.air_forward,
            wind_right: r.air_right,
            decay: r.decay,
        }));
        tee.push(r.tee);
    }
    let landing = crate::launch::batch(&shots, &conditions, 0.01, &tee)?;
    assert_eq!(landing.len(), 435);
    assert!(landing
        .iter()
        .all(|row| row.landing[0] > 0. && row.landing.iter().all(|x| x.is_finite())));
    Ok(())
}

#[test]
fn contact_work_restitution_and_stiffness() -> Test {
    let mut previous = [0., 1., 0.];
    for speed in [10., 30., 50.] {
        let [strain, cor, absorbed] = compression(speed, 0.25, 0.007, 0.0426, 22000., 0.3, 1.5)?;
        let energy = 0.5 * speed.powi(2) / (1. / 0.25 + 1. / 0.007);
        assert!(
            (energy - 0.5 * 22000. * (strain * 0.0426).powi(2) * (1. + 8. * strain.powi(2))).abs()
                < 1e-10
        );
        assert!((energy - absorbed - energy * cor.powi(2)).abs() < 1e-10);
        assert!(strain > previous[0] && cor < previous[1] && absorbed > 0. && absorbed < energy);
        let [stiff, restitution, _] = compression(speed, 0.25, 0.007, 0.0426, 44000., 0.3, 1.5)?;
        assert!(stiff < strain && restitution > cor);
        previous = [strain, cor, absorbed];
    }
    assert!(compression(10., 0.25, 0.007, 0.0426, 22000., 1.1, 1.).is_err());
    Ok(())
}
#[test]
fn realized_coverage_and_bad_labels_fail_closed() -> Test {
    let trials = generate(435, 29, Default::default())?;
    for (kind, field) in [
        ("draw", "kind"),
        ("shank", "contact"),
        ("thin", "contact"),
        ("chunk", "loss"),
        ("open-face", "face"),
        ("slice", "axis"),
    ] {
        let mut bad = trials.clone();
        let r = bad.iter_mut().find(|t| t.assignment.kind == kind).unwrap();
        match field {
            "kind" => r.assignment.kind = "fade",
            "contact" => r.contact = "face",
            "loss" => r.loss = 1.,
            "face" => r.face = -90.,
            _ => r.practice[4] = -10.,
        }
        assert!(validate(&bad, false, false).is_err(), "{field}");
    }
    assert!(generate(434, 4, Options::default()).is_err());
    for seed in [8_000_000, 10_000_000] {
        assert!(generate(MIN_PAIRS, seed, Default::default()).is_err());
    }
    let trials = block("field-train", 0)?;
    for (i, r) in trials.iter().enumerate() {
        let seed = 6_100_000 + i as u32;
        let mut input = r.scenario("field-train", seed);
        if r.assignment.kind == "whiff" {
            assert!(r.verify(&input, "field-train", seed).is_err());
            input["shot"] = Value::Null;
        }
        r.verify(&input, "field-train", seed)?;
        if r.assignment.kind == "shank" {
            assert!(r.side <= -41.);
            for (key, v) in [
                ("shot", Value::Null),
                ("ground", json!("ice")),
                ("seed", json!(seed + 1)),
                ("private_plate", json!(true)),
                ("curriculum", json!("v1")),
            ] {
                let mut bad = input.clone();
                bad[key] = v;
                assert!(r.verify(&bad, "field-train", seed).is_err());
            }
        }
    }
    check_cache(VERSION, &[1, 1], &[1, 2], 2, 2)?;
    assert!(check_cache(VERSION, &[2, 0], &[1, 2], 2, 2).is_err());
    assert!(check_cache(VERSION, &[1, 1], &[1, 1], 2, 2).is_err());
    assert!(check_cache("old", &[1, 1], &[1, 2], 2, 2).is_err());
    Ok(())
}

#[test]
fn paired_foam_probe_keeps_inputs_when_delivery_labels_are_requested() -> Test {
    let options = Options {
        extended: true,
        allow_partial: true,
        ..Options::default()
    };
    let original = generate(64, 71234, options)?;
    let labeled = generate(64, 71234, options)?;
    let labels: Vec<[f64; 3]> = labeled.iter().map(Trial::delivery).collect();
    assert_eq!((original.len(), labels.len()), (64, 64));
    for ((a, b), delivery) in original.iter().zip(labeled).zip(labels) {
        assert_eq!(a.observation, b.observation);
        assert_eq!(a.regulation, b.regulation);
        assert_eq!(a.grams, b.grams);
        assert_eq!(a.diameter, b.diameter);
        assert_eq!(a.assignment.material, b.assignment.material);
        assert_eq!(delivery, [a.speed * a.loss, a.path, a.attack]);
    }
    Ok(())
}
