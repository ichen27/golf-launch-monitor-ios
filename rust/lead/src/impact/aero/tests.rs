use super::*;
use serde_json::json;

fn sample() -> (Vec<Launch>, Vec<Launch>) {
    let mut rows = Vec::new();
    let mut target = Vec::new();
    for speed in [70., 115., 150.] {
        for (up, rpm) in [(11., 1800.), (18., 3900.), (32., 6800.)] {
            for axis in [-32., 8., 21.] {
                let x = [speed, up, 2., rpm, axis];
                let mut y = air::simulate(x, [0.17, 0.32, 0.07, 1.9, 4., 0., 0.], [0.; 4], 0.01)
                    .unwrap()
                    .landing;
                if axis == -32. {
                    y[2..].fill(f64::NAN);
                }
                rows.push(x);
                target.push(y);
            }
        }
    }
    (rows, target)
}

#[test]
fn cubic_splines_clamp_and_partition_unity() {
    for step in 0..=300 {
        let b = spline(step as f64 / 100.);
        assert!(b.iter().all(|v| *v >= 0.));
        assert!((b.iter().sum::<f64>() - 1.).abs() < 1e-12);
        assert!(b.iter().filter(|&&v| v > 0.).count() <= 4);
    }
    assert_eq!(spline(0.)[0], 1.);
    assert_eq!(spline(3.)[SPLINES - 1], 1.);
}

#[test]
fn variable_projection_gradient_resolves_ridge_at_each_probe() {
    let mut rng = Rng::new(12);
    let (rows, _) = sample();
    for name in [Variant::NeuralOde, Variant::GatedOde] {
        let n = name.width() * INPUTS;
        let theta: Vec<_> = (0..n).map(|_| 0.2 * rng.normal()).collect();
        let direction: Vec<_> = (0..n).map(|_| rng.normal()).collect();
        let train = Training {
            name,
            coordinates: rows.iter().copied().map(Coordinates::new).collect(),
            local: rows
                .iter()
                .map(|_| Sensitivity {
                    jac: std::array::from_fn(|_| std::array::from_fn(|_| 40. * rng.normal())),
                    rhs: std::array::from_fn(|_| rng.normal()),
                })
                .collect(),
            prior: theta.iter().map(|x| x * 0.5).collect(),
            weights: vec![1.; rows.len()],
        };
        let (_, g) = train.objective(&theta).unwrap();
        let expected = g.iter().zip(&direction).map(|(g, d)| g * d).sum::<f64>();
        let probe = |t: f64| {
            let p: Vec<_> = theta
                .iter()
                .zip(&direction)
                .map(|(x, d)| x + t * d)
                .collect();
            train.objective(&p).unwrap().0
        };
        let numerical = (probe(1e-6) - probe(-1e-6)) / 2e-6;
        assert!(
            (expected - numerical).abs() < 1e-6 + 2e-5 * expected.abs(),
            "{name:?} {expected} vs {numerical}"
        );
    }
}

#[test]
fn replay_preserves_symmetry_missing_launches_and_terminal_speed() {
    let (rows, targets) = sample();
    let probes = [
        [110., 15., 8., 3100., 24.],
        [110., 15., -8., 3100., -24.],
        [120., 15., 0., 0., 0.],
        [120., 15., 0., 0., 84.],
        [170., 22., 0., 0., 0.],
        [170., 22., 0., 1e-6, 80.],
        [120., -1., 0., 3000., 0.],
        [100., 10., 0., f64::NAN, 0.],
    ];
    for &(name, deterministic) in ARCH {
        let model = fit(name, 11, &rows, &targets, &[]).unwrap();
        let again = serde_json::from_slice(&serde_json::to_vec(&model).unwrap()).unwrap();
        let out = predict(&again, &probes).unwrap();
        assert_eq!(out.len(), probes.len());
        assert_eq!(out[..6], predict(&model, &probes[..6]).unwrap());
        assert_eq!(out[6..], [None, None]);
        assert_eq!(predict(&again, &probes[6..]).unwrap(), [None, None]);
        let dates: Vec<_> = (0..rows.len()).map(|i| i.to_string()).collect();
        let same = fit(name, 11, &rows, &targets, &dates).unwrap();
        let changed = fit(name, 29, &rows, &targets, &dates).unwrap();
        assert_eq!(same, model);
        assert_eq!(model["weights"] == changed["weights"], deterministic);
        assert_eq!(model["hidden"] == changed["hidden"], deterministic);
        assert_eq!(out[2].unwrap()[1], 0.);
        assert_eq!(out[2], out[3]);
        let mut left = out[1].unwrap();
        left[1] *= -1.;
        for (a, b) in left.into_iter().zip(out[0].unwrap()) {
            assert!((a - b).abs() < 1e-10);
        }
        for (a, b) in out[4].unwrap().into_iter().zip(out[5].unwrap()) {
            assert!((a - b).abs() < 1e-5);
        }
        for (v, x) in out[..6].iter().zip(probes) {
            let y = v.unwrap();
            assert!(y.iter().all(|a| a.is_finite()));
            assert!(y[5] > 0. && y[5] < x[0] * MPH);
        }
        let mut invalid = model;
        invalid["weights"][0] = json!([0.]);
        assert!(predict(&invalid, &rows).is_err());
    }
}

#[test]
fn rejects_malformed_models_and_absent_labels() {
    let rows = [[125., 15., 3., 3200., 9.]];
    assert!(fit("unknown", 11, &rows, &rows, &[]).is_err());
    assert!(fit("neural_ode", 11, &rows, &[[f64::NAN; 5]], &[]).is_err());
    assert!(fit("gated_ode", 11, &rows, &[], &[]).is_err());
    assert!(predict(
        &json!({"name":"spline_dynamic","profile":[-1.,0.,0.,0.,0.,0.,0.],"weights":[]}),
        &rows
    )
    .is_err());
    let state = fit("physics", 0, &[], &[], &[]).unwrap();
    assert_eq!(
        predict(&state, &rows).unwrap()[0].unwrap()[5],
        air::predict_with_speed(&air::Model::physics(), rows[0])
            .unwrap()
            .unwrap()
            .1
    );
}

#[test]
#[ignore = "requires pinned private normalized inputs and archived air transfer scores"]
fn archived_frozen_and_refitted_air() {
    use crate::impact::study::{digest, join};
    use std::{env, fs, path::PathBuf};
    let root = PathBuf::from(env::var_os("LEAD_EVIDENCE").expect("set LEAD_EVIDENCE"));
    let run = root.join("runs/architecture-03");
    let bytes = fs::read(run.join("manifest.json")).unwrap();
    assert_eq!(
        digest(&bytes),
        "9fe11036c887adf6a41647acd74713e0d33a49a143a4fed47ea1d9a1ca40dd63"
    );
    let manifest: Value = serde_json::from_slice(&bytes).unwrap();
    let read = |name: &str| -> Value {
        let bytes = fs::read(run.join(name)).unwrap();
        assert_eq!(digest(&bytes), manifest["outputs"][name]);
        serde_json::from_slice(&bytes).unwrap()
    };
    let frozen = read("frozen.json");
    let transfer = read("transfer.json");
    let raw = fs::read(root.join("evidence-v1/shots.jsonl")).unwrap();
    assert_eq!(digest(&raw), manifest["shots_sha256"]);
    let mut rows: Vec<Value> = serde_json::Deserializer::from_slice(&raw)
        .into_iter()
        .collect::<std::result::Result<_, _>>()
        .unwrap();
    join(
        &mut rows,
        &root.join("evidence-v1/paths.txt"),
        &manifest["sources_sha256"],
    )
    .unwrap();
    let mut dev = (Vec::new(), Vec::new());
    let mut later = (Vec::new(), Vec::new());
    for row in rows {
        let norm = &row["normalized"];
        if norm.is_null() {
            continue;
        }
        let pair = if row["date"].as_str().unwrap() <= frozen["last_date"].as_str().unwrap() {
            &mut dev
        } else {
            &mut later
        };
        pair.0
            .push(std::array::from_fn(|i| norm[i].as_f64().unwrap()));
        pair.1.push(std::array::from_fn::<_, 5, _>(|i| {
            norm[i + 5].as_f64().unwrap()
        }));
    }
    assert_eq!((dev.0.len(), later.0.len()), (409, 144));
    let fields = [
        "carry_yd",
        "carry_side_yd",
        "max_height_ft",
        "hang_time_s",
        "landing_angle_deg",
    ];
    let compare = |name: &str, model: &Value, limit: f64| {
        let pred = predict(model, &later.0).unwrap();
        let expected = &transfer["air"][name]["overall"];
        assert_eq!(expected["reads"], pred.len());
        let mut worst = 0_f64;
        for (k, field) in fields.iter().enumerate() {
            let mae = pred
                .iter()
                .zip(&later.1)
                .map(|(p, y)| (p.unwrap()[k] - y[k]).abs())
                .sum::<f64>()
                / pred.len() as f64;
            worst = worst.max((mae - expected[*field]["mae"].as_f64().unwrap()).abs());
        }
        eprintln!(
            "{name} largest MAE difference across five outputs on 144 archived flights: {worst}"
        );
        assert!(worst < limit, "{name} {worst}");
    };
    compare("gated_ode", &frozen["models"]["air"]["state"], 1e-9);
    for &(name, _) in ARCH {
        let state = fit(name, 11, &dev.0, &dev.1, &[]).unwrap();
        compare(name, &state, 0.0001);
    }
}
