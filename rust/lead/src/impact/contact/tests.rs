use super::*;
use crate::impact::{clubhead::tests::sample, unit, BALL, MPH, RADIUS, RPM};
use std::{env, fs, path::PathBuf};

fn synthetic() -> (Vec<Value>, Vec<Launch>, Vec<String>) {
    let rows: Vec<_> = (0..24)
        .map(|i: i32| {
            sample(
                if i % 2 == 1 { "Driver" } else { "7Iron" },
                [
                    65 + i,
                    i % 5 - 3,
                    i % 9 - 4,
                    i % 7 - 2,
                    22 - i % 8,
                    (i % 8 - 3) * 5,
                    (i % 9 - 3) * 2,
                ]
                .map(f64::from),
            )
        })
        .collect();
    let labels = predict(&json!({"name":"unfit"}), &rows)
        .unwrap()
        .into_iter()
        .map(|v| {
            let mut y = v.unwrap();
            y[0] *= 0.94;
            y[3] *= 0.85;
            y
        })
        .collect();
    (rows, labels, (0..24).map(|i| (i / 8).to_string()).collect())
}

#[test]
fn joint_mask_serialization_alignment_and_no_target_access() {
    let (x, mut y, days) = synthetic();
    let mut dirty = x.clone();
    for input in &mut dirty {
        input["date"] = json!("hidden");
        input["launch"] = json!({"speed_mph":300.,"axis_deg":120.});
    }
    for h in [json!("Left"), Value::Null] {
        let mut item = x[0].clone();
        item["hand"] = h;
        dirty.push(item);
    }
    dirty.push(json!({"club":"7Iron","hand":"Right","delivery":{}}));
    for name in HYBRID.iter().copied().chain(ARCH.iter().map(|a| a.0)) {
        let mut targets = y.clone();
        if name != "impulse_gp" {
            for t in &mut targets[..6] {
                t[3] = f64::NAN;
            }
        }
        let state = fit(name, 11, &x, &targets, &days).unwrap();
        if name != "impulse_gp" {
            for t in &mut targets[..6] {
                t[4] = 170.;
            }
            assert_eq!(state, fit(name, 11, &x, &targets, &days).unwrap());
        }
        let restored = serde_json::from_str(&state.to_string()).unwrap();
        let clean = predict(&state, &x).unwrap();
        assert!(clean.iter().all(Option::is_some), "{name}");
        let mixed = predict(&restored, &dirty).unwrap();
        assert_eq!(clean, mixed[..x.len()]);
        assert!(mixed[x.len()..].iter().all(Option::is_none));
        assert!(predict(&state, &[]).unwrap().is_empty());
        if name.starts_with("impulse_") {
            let mae = clean
                .iter()
                .zip(&y)
                .map(|(v, t)| (v.unwrap()[0] - t[0]).abs())
                .sum::<f64>()
                / x.len() as f64;
            assert!(mae < 2., "{name} speed error {mae}");
        }
    }
    y[1][3] = f64::NAN;
    assert!(fit("impulse_gp", 11, &x, &y, &days).is_err());
    for &(name, _) in ARCH {
        assert!(fit(name, 11, &x, &y, &days[1..]).is_err());
        assert!(fit(name, 11, &x, &[[f64::NAN; 5]; 24], &days).is_err());
    }
}

#[test]
fn multiscale_dictionaries_are_bounded_and_seed_independent() {
    let (x, y, days) = synthetic();
    assert_eq!(
        fit("impulse_multiscale", 11, &x, &y, &days).unwrap(),
        fit("impulse_multiscale", 47, &x, &y, &days).unwrap()
    );
    let rows: Vec<_> = x.iter().map(|r| clubhead::read(r).unwrap()).collect();
    assert_eq!(Head::<1>::fit(&rows, &y, 0, 10).unwrap().0.len(), 10);
    for i in [1, 3] {
        assert_eq!(Head::<2>::fit(&rows, &y, i, 10).unwrap().0.len(), 10);
    }
}

#[test]
fn browser_controls_and_raw_offsets() {
    // Independent strike() outputs from course/range/impact.js at 7775645.
    let fixtures = [
        (
            "7Iron",
            [81., -4., 0., 0., 25., 0., 0.],
            [
                109.06234293417073,
                20.614278653871843,
                0.,
                4171.90268045236,
                0.,
            ],
        ),
        (
            "Driver",
            [95., 1., 2., -2., 14., 10., -4.],
            [
                134.36042408695528,
                12.102192755350016,
                -1.3969695802886193,
                2469.9464719547173,
                -22.13235327643065,
            ],
        ),
        (
            "7Iron",
            [88., -3., -8., 6., 29., -22., 7.],
            [
                107.96160528820094,
                23.907997225773993,
                3.4057273235985543,
                5021.34592030701,
                26.591632437867588,
            ],
        ),
        (
            "GapWedge",
            [73., -6., -2., 1., 44., 3., -2.],
            [
                73.74605876898204,
                34.705669157728636,
                0.2344614157544051,
                6039.784163111531,
                3.044781132275716,
            ],
        ),
    ];
    let browser = json!({"name":"physics"});
    for (club, d, y) in fixtures {
        let p = predict(&browser, &[sample(club, d)]).unwrap()[0].unwrap();
        for (a, b) in p.into_iter().zip(y) {
            assert!((a - b).abs() < 1e-9);
        }
    }
    let mut shots: Vec<_> = [0., 36., 52.]
        .map(|toe| sample("7Iron", [81., -4., 0., 0., 25., toe, 0.]))
        .to_vec();
    shots.push(sample("7Iron", [81., -30., 0., 0., 75., 0., 0.]));
    let raw = predict(&json!({"name":"unfit"}), &shots).unwrap();
    assert!(predict(&browser, &shots).unwrap()[1..]
        .iter()
        .all(Option::is_none));
    assert!(raw[0].unwrap()[0] > raw[1].unwrap()[0] && raw[1].unwrap()[0] > raw[2].unwrap()[0]);
    assert!(raw[3].is_none());
}

#[test]
fn extreme_changes_respect_recoil_energy_torque_and_friction() {
    let mut rng = random::Rng::new(12);
    for _ in 0..300 {
        let d = [
            18. + 107. * rng.uniform(),
            -4.,
            0.,
            30. * rng.uniform() - 15.,
            2. + 53. * rng.uniform(),
            86. * rng.uniform() - 43.,
            60. * rng.uniform() - 30.,
        ];
        let input = sample("7Iron", d);
        let r = clubhead::read(&input).unwrap();
        let y = r.nominal().contact(from_fn(|_| rng.normal() * 2.)).unwrap();
        let mass = r.mass / (1. + (d[5] / 50.).powi(2) + (d[6] / 38.).powi(2));
        let u = unit(y[2], y[1]);
        let v = u * y[0] * MPH;
        let lateral = unit(y[2] + 90., 0.);
        let (s, c) = y[4].to_radians().sin_cos();
        let omega = (s * u.cross(lateral) - c * lateral) * (y[3] / RPM);
        let initial = unit(d[2], d[1]) * d[0] * MPH;
        let impulse = BALL * v;
        let recoil = initial - impulse / mass;
        let inertia = 0.4 * BALL * RADIUS * RADIUS;
        let energy = BALL * v.length_squared()
            + mass * recoil.length_squared()
            + inertia * omega.length_squared();
        assert!(energy <= mass * initial.length_squared() + 1e-9);
        let t = inertia * omega.cross(u) / (RADIUS * impulse.length());
        let normal = t + u * (1. - t.length_squared()).sqrt();
        assert!((inertia * omega - (-RADIUS * normal).cross(impulse)).length() < 1e-12);
        assert!(normal.dot(unit(d[3], d[4])) >= 7f64.to_radians().cos() - 1e-10);
        let jn = impulse.dot(normal);
        assert!((impulse - jn * normal).length() <= 0.45 * jn + 1e-10);
        let e = (v - recoil).dot(normal) / initial.dot(normal);
        assert!((-1e-10..=1. + 1e-10).contains(&e));
    }
}

#[test]
#[ignore = "private evidence-v1 and architecture-03"]
fn refit_and_replay_held_dates() {
    let root = PathBuf::from(env::var("LEAD_EVIDENCE").unwrap());
    let run = root.join("runs/architecture-03");
    let load = |file: &str| -> Value {
        serde_json::from_slice(&fs::read(run.join(file)).unwrap()).unwrap()
    };
    let reference = load("transfer.json");
    let plan = load("folds.json");
    let frozen = load("frozen.json");
    let mut train = Vec::new();
    let mut test = Vec::new();
    for line in fs::read_to_string(root.join("evidence-v1/shots.jsonl"))
        .unwrap()
        .lines()
    {
        let r: Value = serde_json::from_str(line).unwrap();
        if r["impact_full_candidate"] != true || clubhead::read(&r).is_none() {
            continue;
        }
        let split = plan[r["key"].as_str().unwrap()][1].as_i64().unwrap();
        if split == -1 {
            test.push(r)
        } else {
            train.push(r)
        }
    }
    assert_eq!((train.len(), test.len()), (275, 103));
    let fields = [
        "speed_mph",
        "elevation_deg",
        "direction_deg",
        "spin_rpm",
        "axis_deg",
    ];
    let label = |r: &Value| fields.map(|k| r["launch"][k].as_f64().unwrap());
    let y: Vec<_> = train.iter().map(label).collect();
    let dates: Vec<_> = train
        .iter()
        .map(|r| r["date"].as_str().unwrap().to_string())
        .collect();
    let mut errors = Vec::new();
    for name in ["contact_gear"].into_iter().chain(ARCH.iter().map(|a| a.0)) {
        let state = fit(name, 11, &train, &y, &dates).unwrap();
        let archive = match name {
            "impulse_multiscale" => Some(&frozen["models"]["impact"]["state"]),
            "impulse_gp" => Some(&frozen["alternate_impact"]["state"]),
            _ => None,
        };
        for (kind, model) in [("fit", Some(&state)), ("frozen", archive)] {
            let Some(model) = model else { continue };
            let actual = predict(model, &test).unwrap();
            let expected = &reference["impact"][name]["overall"];
            assert_eq!(
                actual.iter().flatten().count() as u64,
                expected["reads"].as_u64().unwrap()
            );
            let delta: Launch = from_fn(|i| {
                let total = actual
                    .iter()
                    .zip(&test)
                    .map(|(v, r)| {
                        let e = v.unwrap()[i] - label(r)[i];
                        if i == 4 {
                            ((e + 180.).rem_euclid(360.) - 180.).abs()
                        } else {
                            e.abs()
                        }
                    })
                    .sum::<f64>();
                total / test.len() as f64 - expected[fields[i]]["mae"].as_f64().unwrap()
            });
            eprintln!("{name} {kind} MAE change {delta:?}");
            // Re-trained trees can pick another split on a floating-point tie.
            // Bound the change in held-date aggregate error in physical units.
            // Frozen alternatives are always subject to the strict replay test.
            let tolerance = match (name, kind) {
                ("impulse_gp", "fit") => [0.002, 0.002, 0.002, 0.1, 0.002],
                ("impulse_forest", "fit") => [0.01, 0.01, 0.01, 2., 0.01],
                _ => [1e-6; 5],
            };
            if delta.iter().zip(tolerance).any(|(e, t)| e.abs() > t) {
                errors.push(name);
            }
        }
    }
    assert!(errors.is_empty(), "{errors:?}");
}

// The browser is a validation oracle only. Production fits and predictions
// use no external runtime. Pass only supported delivery measurements.
#[test]
#[ignore = "private evidence-v1 and Node browser oracle"]
fn browser_parity_on_recorded_and_boundary_deliveries() {
    use std::process::{Command, Stdio};
    let root = PathBuf::from(env::var("LEAD_EVIDENCE").unwrap());
    let mut inputs: Vec<Value> = fs::read_to_string(root.join("evidence-v1/shots.jsonl"))
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .filter(|v| clubhead::read(v).is_some())
        .collect();
    let recorded = inputs.len();
    assert!(recorded > 500);
    for speed in [4.99, 5., 80., 150., 150.01] {
        for loft in [3.99, 4., 25., 75., 75.01] {
            for attack in [-15., 0., 12.] {
                for toe in [0., 32., 34.] {
                    inputs.push(sample("7Iron", [speed, attack, 0., 0., loft, toe, 0.]));
                }
            }
        }
    }
    let oracle: Vec<_> = inputs
        .iter()
        .map(|v| {
            let club = v["club"].as_str().unwrap();
            let name = match club {
                "Driver" => Some("Driver".to_owned()),
                "3Wood" | "5Wood" => Some(format!("{} wood", &club[..1])),
                "4Iron" | "5Iron" | "6Iron" | "7Iron" | "8Iron" | "9Iron" => {
                    Some(format!("{} iron", &club[..1]))
                }
                "PitchingWedge" => Some("PW".into()),
                "GapWedge" => Some("GW".into()),
                "SandWedge" => Some("SW".into()),
                "LobWedge" => Some("LW".into()),
                c if c.ends_with("Wedge") => {
                    let d = c.trim_end_matches("Wedge").parse::<i32>().unwrap();
                    Some(
                        if d < 54 {
                            "GW"
                        } else if d < 58 {
                            "SW"
                        } else {
                            "LW"
                        }
                        .into(),
                    )
                }
                _ => None,
            };
            let d = &v["delivery"];
            json!([
                name,
                d["club_mph"],
                d["attack_deg"],
                d["path_deg"],
                d["face_deg"],
                d["loft_deg"],
                d["toe_mm"],
                d["high_mm"]
            ])
        })
        .collect();
    let mut command = Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../vision/hybrid/impact_control.mjs"
        ))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(command.stdin.take().unwrap(), &oracle).unwrap();
    let output = command.wait_with_output().unwrap();
    assert!(output.status.success());
    let expected: Vec<[Option<f64>; 5]> = serde_json::from_slice(&output.stdout).unwrap();
    let actual = predict(&json!({"name":"physics"}), &inputs).unwrap();
    assert_eq!(expected.len(), actual.len());
    let mut reads = 0;
    let mut max = 0f64;
    for (p, t) in actual.into_iter().zip(expected) {
        if let Some(y) = p {
            reads += 1;
            for (u, v) in y.into_iter().zip(t) {
                max = max.max((u - v.unwrap()).abs());
            }
        } else {
            assert!(t.iter().all(Option::is_none));
        }
    }
    eprintln!("Browser comparison, {recorded} historical and {} boundary inputs, {reads} reads, maximum absolute change {max}",inputs.len()-recorded);
    assert!(max < 1e-8);
}
