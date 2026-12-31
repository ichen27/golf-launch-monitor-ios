use super::*;
use lead::{
    launch::{INITIAL, RADIUS},
    spin_evidence::simulation::{direction, Contact},
};
use std::{collections::BTreeSet, fs, path::PathBuf};

#[test]
fn independent_rigid_collision_and_spin() {
    let normal = direction(0., 0.) * 0.96 + direction(0., 90.) * 0.28;
    let mut v = normal;
    v.x = 46.;
    v.y = 1.5;
    v.z = 0.25;
    let c = Contact {
        head_mass: 0.203,
        mass: 0.04593,
        radius: RADIUS,
        cor: 0.76,
        friction: 0.18,
        grip: 1.,
    };
    let (velocity, omega) = c.impact(v, normal).unwrap();
    let vn = v.dot(normal);
    let jn = 1.76 * vn / (1. / 0.04593 + 1. / 0.203);
    let tangent = v - vn * normal;
    let jt = tangent.normalize() * (tangent.length() / (3.5 / 0.04593 + 1. / 0.203)).min(0.18 * jn);
    let impulse = jn * normal + jt;
    let moment = (-RADIUS * normal).cross(impulse);
    assert!((velocity - impulse / 0.04593).length() < 1e-11);
    assert!((omega - moment / (0.4 * 0.04593 * RADIUS.powi(2))).length() < 1e-10);
}
#[test]
fn wide_low_extended_set_and_shift_only_affects_foam() -> Result<()> {
    let wide = generate(
        4000,
        905,
        Options {
            extended: true,
            ..Options::default()
        },
    )?;
    assert!(wide
        .iter()
        .all(|r| r.regulation[1] > 0. && r.regulation.iter().all(|v| v.is_finite())));
    assert!(
        wide.iter()
            .filter(|r| r.observation[1] > 0. && r.observation[1] < 5.)
            .count()
            > 30
    );
    for sign in [1., -1.] {
        assert!(
            wide.iter()
                .filter(|r| r.observation[2] * sign > 16.)
                .count()
                > 50
        );
    }
    let sample = |shift| {
        generate(
            100,
            159,
            Options {
                allow_partial: true,
                rebound_shift: shift,
                ..Options::default()
            },
        )
    };
    let mut seen = BTreeSet::new();
    for (a, b) in sample(0.)?.iter().zip(sample(0.15)?) {
        assert_eq!(a.regulation, b.regulation);
        assert!(b.observation[0] > a.observation[0]);
        assert!((3.0..=14.).contains(&a.grams) && (40.0..=45.).contains(&a.diameter));
        seen.insert(a.assignment.material);
    }
    assert_eq!(seen, BTreeSet::from([0, 1, 2, 3]));
    Ok(())
}
#[test]
fn hidden_spin_never_leaks_into_features() -> Result<()> {
    for mut r in generate(
        100,
        515,
        Options {
            allow_partial: true,
            ..Options::default()
        },
    )? {
        let x = inputs(&r, false)?;
        assert_eq!(&x[9..], &[0.; 3]);
        r.observation[3] += 300.;
        r.observation[4] += 300.;
        assert_eq!(x, inputs(&r, false)?);
        assert_ne!(x, inputs(&r, true)?);
    }
    assert!(fit_archived(MIN_PAIRS - 1, INITIAL, true).is_err());
    Ok(())
}

#[test]
fn decode_adds_back_only_the_three_observed_geometry_terms() -> Result<()> {
    let mut model = Model {
        curriculum: Some(VERSION.into()),
        version: 2,
        materials: MATERIALS.map(str::to_owned),
        layers: [[12, 48], [48, 32], [32, 5]]
            .map(|[n, k]| Layer {
                weights: vec![vec![0.; n]; k],
                bias: vec![0.; k],
            })
            .into(),
        mean: [0.; 12],
        scale: [1.; 12],
        output_mean: [5., 1., 2., 1000., -5.],
        output_scale: [1.; 5],
        coefficients: INITIAL,
        lower: [-200.; 3],
        upper: [200.; 3],
    };
    let mut row = generate(
        1,
        515,
        Options {
            allow_partial: true,
            ..Options::default()
        },
    )?
    .remove(0);
    row.observation = [90., 12., -3., 200., 1.];
    assert_eq!(
        model.estimate(&[row.clone()], false)?[0],
        ([95., 13., -1., 1000., -5.], true)
    );
    assert!(!model.estimate(&[row.clone()], true)?[0].1);
    row.observation[3] = 600.;
    row.observation[4] = -45.;
    assert!(model.estimate(&[row.clone()], true)?[0].1);
    model.upper[0] = 89.;
    assert!(!model.estimate(&[row], false)?[0].1);
    model.layers[2].weights.pop();
    assert!(model.predict([1.; 12]).is_err());
    Ok(())
}
#[test]
#[ignore = "archived 36k and 72k fits on the CPU tensor backend"]
fn two_training_panels_and_held_out_rebound_controls() -> Result<()> {
    for extended in [false, true] {
        let (m, report) = reproduce_archived(extended, None, INITIAL)?;
        let copy: Model = serde_json::from_slice(&serde_json::to_vec(&m)?)?;
        assert_eq!(copy.curriculum.as_deref(), Some(VERSION));
        assert_eq!(copy.version, if extended { 2 } else { 1 });
        assert_eq!(
            report["training_pairs"],
            if extended { 72000 } else { 36000 }
        );
        assert_eq!(report["tests"].as_object().unwrap().len(), 4);
        for panel in report["tests"].as_object().unwrap().values() {
            assert_eq!(panel["attempts"], 4000);
            let count = panel["returned"].as_u64().unwrap();
            assert!((1..=4000).contains(&count));
            assert!(panel["carry_within_10yd"].as_u64().unwrap() <= count);
            assert_eq!(panel["p90"].as_array().unwrap().len(), 7);
            assert_eq!(panel["mae"].as_array().unwrap().len(), 7);
        }
        eprintln!("bag-v3 control: {report}");
    }
    Ok(())
}
#[test]
#[ignore = "original private phone weights"]
fn compare_archived_predictions_to_independent_tensor_graph() -> Result<()> {
    let root = PathBuf::from(std::env::var("LEAD_FOAM_MODELS")?);
    for (extended, name) in [(false, "FoamModel.json"), (true, "FoamExtended.json")] {
        let model: Model = serde_json::from_slice(&fs::read(root.join(name))?)?;
        let rows = generate(
            4000,
            805,
            Options {
                extended,
                ..Options::default()
            },
        )?;
        for optical in [false, true] {
            let raw: Vec<_> = rows
                .iter()
                .map(|r| inputs(r, optical))
                .collect::<Result<_>>()?;
            let x =
                Tensor::from_slice(&raw.into_iter().flatten().collect::<Vec<_>>()).view([-1, 12]);
            let mut z = (&x - Tensor::from_slice(&model.mean)) / Tensor::from_slice(&model.scale);
            for (i, layer) in model.layers.iter().enumerate() {
                let weights = Tensor::from_slice(
                    &layer.weights.iter().flatten().copied().collect::<Vec<_>>(),
                )
                .view([layer.bias.len() as i64, -1]);
                z = z.matmul(&weights.transpose(0, 1)) + Tensor::from_slice(&layer.bias);
                if i < 2 {
                    z = z.silu()
                }
            }
            z = z * Tensor::from_slice(&model.output_scale)
                + Tensor::from_slice(&model.output_mean);
            let reference: Vec<Vec<f64>> = Vec::try_from(z)?;
            let estimates = model.estimate(&rows, optical)?;
            let mut worst = 0_f64;
            for ((mut expected, (y, _)), trial) in reference.into_iter().zip(estimates).zip(&rows) {
                for i in 0..5 {
                    if i < 3 {
                        expected[i] += trial.observation[i]
                    }
                    worst = worst.max((expected[i] - y[i]).abs());
                }
            }
            assert!(worst < 1e-7, "{name} optical={optical}: {worst}");
            eprintln!("{name} optical={optical}, 4000 predictions, max deviation {worst}");
        }
    }
    Ok(())
}
