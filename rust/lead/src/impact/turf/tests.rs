use super::*;

fn flights() -> [Flight; 4] {
    [
        [150., 12., 0., 2700., 2., 235., 4., 85., 6., 32., 34.],
        [100., 22., 3., 5400., -10., 130., 10., 69., 5., 41., 29.],
        [80., 34., -2., 8800., 0., 78., -2., 56., 4., 53., 25.],
        [70., 8., 0., 500., 20., 48., 0., 5., 1., 12., 22.],
    ]
}

fn names() -> impl Iterator<Item = &'static str> {
    HYBRID.iter().copied().chain(ARCH.iter().map(|v| v.0))
}

fn sample_basis<'a>(name: &'a str, x: &[Flight]) -> Basis<'a> {
    let centers = if name == "turf_kernel" {
        landmarks(
            &x.iter()
                .map(|r| coordinates(&read(r).unwrap(), r))
                .collect::<Vec<_>>(),
        )
    } else {
        vec![]
    };
    Basis::new(name, centers, false).unwrap()
}

fn control(x: &[Flight]) -> Vec<f64> {
    let state = fit("fairway", 11, &[], &[], &[]).unwrap();
    predict(&state, x, false)
        .unwrap()
        .into_iter()
        .map(Option::unwrap)
        .collect()
}

#[test]
fn learn_replay_reflect_and_isolate_missing_rows() {
    let x = flights();
    let days = (0..4).map(|i| i.to_string()).collect::<Vec<_>>();
    let older = (0..4).map(|i| (i + 1).to_string()).collect::<Vec<_>>();
    let prior = control(&x);
    for name in names().skip(1) {
        let fraction = if name.starts_with("turf_") { 0.75 } else { 0.7 };
        let target: Vec<_> = prior.iter().map(|v| fraction * v).collect();
        let state = fit(name, 11, &x, &target, &days).unwrap();
        assert_eq!(state["converged"], true, "{name}");
        if name != "turf_mlp" {
            assert_eq!(state, fit(name, 47, &x, &target, &older).unwrap());
        }
        let restored: Value = serde_json::from_str(&state.to_string()).unwrap();
        let pred = predict(&restored, &x, false).unwrap();
        let loss = |v: &[f64]| {
            v.iter()
                .zip(&target)
                .map(|(p, y)| (p - y).abs())
                .sum::<f64>()
        };
        assert!(
            loss(&pred.iter().map(|p| p.unwrap()).collect::<Vec<_>>()) < loss(&prior),
            "{name}"
        );
        let mut other = x;
        for r in &mut other {
            r[2] *= -1.;
            r[4] *= -1.;
            r[6] *= -1.;
            for a in &mut r[5..8] {
                *a += 100.;
            }
        }
        assert_eq!(predict(&state, &other, false).unwrap(), pred);
        assert_eq!(predict(&state, &x[..1], false).unwrap(), pred[..1]);
        other[0][10] = f64::NAN;
        let result = predict(&state, &other, false).unwrap();
        assert_eq!(result[0], None);
        assert_eq!(result[1..], pred[1..]);
    }
}

#[test]
fn every_basis_starts_at_the_same_fairway_prior() {
    let x = flights();
    let prior = control(&x);
    for name in names() {
        let basis = sample_basis(name, &x);
        let start = basis.start(11);
        for (row, want) in x.iter().zip(&prior) {
            let input = basis.input(&read(row).unwrap(), row);
            assert_eq!(basis.model(&input, &start, None).unwrap(), *want);
            let mut extreme = start.clone();
            extreme[..4].copy_from_slice(&[-1e5, 1e5, -1e5, 1e5]);
            let at_bounds = ground::rollout(input.landing, [0.001, 0.95, 0.35, 0.095]).unwrap();
            assert!((basis.model(&input, &extreme, None).unwrap() - at_bounds).abs() < 1e-12);
        }
    }
}

#[test]
fn projected_jacobian() {
    let x = flights();
    let mut random = Rng::new(25);
    for name in names().skip(3) {
        let basis = sample_basis(name, &x);
        let n = basis.dimension();
        let weights: Vec<_> = (0..n).map(|_| random.normal() * 0.12).collect();
        let step: Vec<_> = (0..n).map(|_| random.normal() * 1e-7).collect();
        let shifted: Vec<_> = weights.iter().zip(&step).map(|(v, s)| v + s).collect();
        for row in &x {
            let input = basis.input(&read(row).unwrap(), row);
            let mut j = vec![0.; n];
            let base = basis.model(&input, &weights, Some(&mut j)).unwrap();
            let change = basis.model(&input, &shifted, None).unwrap() - base;
            let predicted = j.iter().zip(&step).map(|(a, b)| a * b).sum::<f64>();
            assert!(
                (predicted - change).abs() < 1e-10 + 2e-4 * change.abs(),
                "{name} {predicted} {change}"
            );
        }
    }
}

#[test]
fn smooth_tilt_preserves_physical_backspin() {
    let x = flights();
    let mut w = vec![0.; 64];
    w[4 + 3 * 12] = 0.5;
    let model = json!({"name":ground::NAME,"weights":w});
    assert_eq!(predict(&model, &x, false), predict(&model, &x, true));
    let low = [0., 1e-6, 50.].map(|rpm| {
        let mut v = x[0];
        v[3] = rpm;
        v[4] = 85.;
        v
    });
    let out = predict(&model, &low, true).unwrap();
    assert!((out[0].unwrap() - out[1].unwrap()).abs() < 1e-5);
    let z = low.map(|r| coordinates(&read(&r).unwrap(), &r));
    assert!(z[0].iter().zip(z[1]).all(|(a, b)| (a - b).abs() < 1e-8));
    let c = read(&low[2]).unwrap();
    let base = Basis::new(ground::NAME, vec![], true)
        .unwrap()
        .input(&c, &low[2]);
    assert_eq!(base.landing, c.landing);
    assert_eq!(base.features[12], (42.5 - 15.) / 25.);
    assert_ne!(base.features[12], c.basis[12]);
    assert!(
        (c.landing[2]
            + 50. * std::f64::consts::PI / 30.
                * 0.021335
                * 85_f64.to_radians().cos()
                * (-0.24_f64).exp())
        .abs()
            < 1e-12
    );
}

#[test]
fn invalid_inputs_and_states() {
    let mut x = flights();
    let state = fit("fairway", 11, &[], &[], &[]).unwrap();
    let expected = predict(&state, &x[..1], false).unwrap();
    x[1][0] = f64::NAN;
    x[2][8] = 0.;
    x[3][9] = -30.;
    let reads = predict(&state, &x, false).unwrap();
    assert_eq!(reads, [expected[0], None, None, None]);
    let days = vec![String::new(); 4];
    assert!(fit("global_l2", 11, &x, &[1.; 3], &days).is_err());
    assert!(fit("global_robust", 11, &x, &[f64::NAN; 4], &days).is_err());
    assert!(fit("unknown", 11, &x, &[1.; 4], &days).is_err());
    for invalid in [
        json!({"name":"turf_kernel","centers":[[1.]],"weights":[]}),
        json!({"name":"turf_kernel","centers":[],"weights":[]}),
        json!({"name":"turf_experts","centers":[],"weights":[]}),
        json!({"name":"fairway","weights":[null,0.,0.,0.]}),
    ] {
        assert!(predict(&invalid, &x, false).is_err());
    }
}

#[test]
fn isolated_ten_column_experiments_reconstruct_terminal_speed() {
    let raw = flights().map(|x| x[..10].try_into().unwrap());
    let ten = with_terminal(&raw).unwrap();
    let target: Vec<_> = control(&ten).iter().map(|x| 0.7 * x).collect();
    for (x, r) in ten.iter().zip(raw) {
        assert_eq!(x[..10], r);
        assert!(x[10] > 0. && x[10] < x[0] * crate::impact::MPH);
    }
    let mut bad = raw;
    bad[1][0] = f64::NAN;
    bad[2][8] = 0.;
    bad[3][9] = -30.;
    let prior = fit("fairway", 11, &[], &[], &[]).unwrap();
    let reads = predict(&prior, &with_terminal(&bad).unwrap(), false).unwrap();
    assert_eq!(reads, [Some(control(&ten)[0]), None, None, None]);
    let days = vec![String::new(); 4];
    for name in HYBRID.iter().skip(1) {
        let fit = fit(name, 11, &ten, &target, &days).unwrap();
        let y = predict(&fit, &ten, false).unwrap();
        let loss: f64 = y
            .iter()
            .zip(&target)
            .map(|(a, b)| (a.unwrap() - b).abs())
            .sum();
        assert!(
            loss < target.iter().map(|v| v.abs()).sum::<f64>() * 3. / 7.,
            "{name}"
        );
    }
}

#[test]
fn conditioned_roll_sensitivity_on_reconstructed_speed() {
    let raw = flights().map(|x| x[..10].try_into().unwrap());
    let ten = with_terminal(&raw).unwrap();
    let basis = sample_basis("conditioned_roll", &ten);
    let w: [f64; 44] = std::array::from_fn(|i| -0.1 + 0.2 * i as f64 / 43.);
    let step: [f64; 44] = std::array::from_fn(|i| (0.1 + 0.9 * i as f64 / 43.) * 1e-7);
    let shifted: [f64; 44] = std::array::from_fn(|i| w[i] + step[i]);
    for row in &ten {
        let input = basis.input(&read(row).unwrap(), row);
        let mut j = [0.; 44];
        let initial = basis.model(&input, &w, Some(&mut j)).unwrap();
        let delta = basis.model(&input, &shifted, None).unwrap() - initial;
        let predicted = j.iter().zip(step).map(|(a, b)| a * b).sum::<f64>();
        assert!((predicted - delta).abs() < 1e-10 + 1e-4 * delta.abs());
    }
}

#[test]
#[ignore = "requires private LEAD_EVIDENCE, dec29-04 and architecture-03"]
fn frozen_rollout_and_refits_on_held_out_dates() {
    use crate::impact::study::{digest, join, verified};
    use std::{env, fs, path::PathBuf};
    let root = PathBuf::from(env::var_os("LEAD_EVIDENCE").expect("set LEAD_EVIDENCE"));
    let reference = root.join("runs/architecture-03");
    let bytes = fs::read(reference.join("manifest.json")).unwrap();
    assert_eq!(
        digest(&bytes),
        "9fe11036c887adf6a41647acd74713e0d33a49a143a4fed47ea1d9a1ca40dd63"
    );
    let manifest: Value = serde_json::from_slice(&bytes).unwrap();
    let checked = |file: &str| {
        let data = fs::read(reference.join(file)).unwrap();
        verified(&data, &manifest["outputs"][file], file).unwrap();
        serde_json::from_slice::<Value>(&data).unwrap()
    };
    let report = checked("transfer.json");
    let frozen = checked("frozen.json");
    let raw = fs::read(root.join("evidence-v1/shots.jsonl")).unwrap();
    verified(&raw, &manifest["shots_sha256"], "shots").unwrap();
    let mut rows: Vec<Value> = serde_json::Deserializer::from_slice(&raw)
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();
    join(
        &mut rows,
        &root.join("evidence-v1/paths.txt"),
        &manifest["sources_sha256"],
    )
    .unwrap();
    let control = fs::read(root.join("runs/dec29-04/frozen.json")).unwrap();
    assert_eq!(
        digest(&control),
        "0edf1806add5cdd45b191928de0d8aea3ed1ef4ad31fba399dfa14ee2c0e771f"
    );
    let control: Value = serde_json::from_slice(&control).unwrap();
    let law = air::Model::deserialize(&control["models"]["air"]["state"]).unwrap();
    let (mut train, mut target, mut dates) = (vec![], vec![], vec![]);
    let (mut test, mut held) = (vec![], vec![]);
    for row in rows {
        if row["normalized"][10].is_null() {
            continue;
        }
        let mut x = Flight::deserialize(&row["normalized"]).unwrap();
        let y = x[10] - x[5];
        x[10] = air::predict_with_speed(&law, x[..5].try_into().unwrap())
            .unwrap()
            .unwrap()
            .1;
        let date = row["date"].as_str().unwrap();
        if date <= frozen["last_date"].as_str().unwrap() {
            train.push(x);
            target.push(y);
            dates.push(date.to_string());
        } else {
            test.push(x);
            held.push(y);
        }
    }
    assert_eq!((train.len(), test.len()), (409, 144));
    let archived = &frozen["models"]["ground"]["state"];
    for name in std::iter::once(ground::NAME).chain(ARCH.iter().map(|v| v.0)) {
        let state = fit(name, 11, &train, &target, &dates).unwrap();
        let pred = predict(&state, &test, false).unwrap();
        let expected = &report["ground"][name];
        assert_eq!(state["converged"], expected["finished"]);
        let reads = pred.iter().flatten().count();
        assert_eq!(expected["overall"]["reads"], reads);
        let mae = pred
            .iter()
            .zip(&held)
            .map(|(p, y)| (p.unwrap() - y).abs())
            .sum::<f64>()
            / reads as f64;
        let diff = mae - expected["overall"]["rollout_yd"]["mae"].as_f64().unwrap();
        eprintln!(
            "{name}, MAE drift {diff} yd, {} evaluations",
            state["evaluations"]
        );
        if name == ground::NAME {
            let old = predict(archived, &test, false).unwrap();
            assert!(old
                .iter()
                .zip(&pred)
                .all(|(a, b)| (a.unwrap() - b.unwrap()).abs() < 1e-4));
        }
        assert!(diff.abs() < 1e-5, "{name}: {diff}");
    }
}
