use super::*;

const SHOT: Shot = [125., 15., 0., 3200., 8.];

#[test]
fn closed_form_vacuum_and_low_launch() {
    let vacuum = simulate(SHOT, Air::Law(&|_, _| (0., 0.)), 0.01, 0., None).unwrap();
    let v = 125. * 0.44704;
    let t = 2. * v * 15_f64.to_radians().sin() / G;
    let distance = v * v * 30_f64.to_radians().sin() / G / 0.9144;
    assert!((vacuum.landing[0] - distance).abs() < 1e-9);
    assert!((vacuum.landing[3] - t).abs() < 1e-9);
    assert!((vacuum.landing[4] - 15.).abs() < 1e-9);
    let low = simulate([25., 0.1, 0., 0., 0.], Air::default(), 0.01, 0., None).unwrap();
    assert!(low.landing[0] > 0. && low.landing[3] > 0. && low.landing[3] < 0.01);
}

#[test]
fn batch_broadcasts_conditions_and_keeps_signed_forward() {
    let cases = [
        SHOT,
        [125., 15., 0., 3200., -8.],
        [125., 15., 0., 3200., 0.],
    ];
    let results = batch(&cases, &[Air::default()], 0.01, &[0.]).unwrap();
    assert!(results[0].landing[1] > 0.);
    assert_eq!(results[2].landing[1], 0.);
    assert_eq!(
        results[0],
        simulate(SHOT, Air::default(), 0.01, 0., None).unwrap()
    );
    let mut left = results[1];
    left.landing[1] *= -1.;
    assert_eq!(results[0], left);
    for sign in [-1., 1.] {
        let x = [140., 19., 89. * sign, 4000., 35. * sign];
        let result = simulate(x, Air::default(), 0.01, 0., None).unwrap();
        assert!(result.forward < 0. && result.landing[0] > 0.);
    }
    let balls = [
        Air::default(),
        Air::Foam(FoamAir::new(7., 42.6)),
        Air::Foam(FoamAir::new(11., 42.3)),
    ];
    let tees = [0.01, 0., 0.04];
    let mixed = batch(&cases, &balls, 0.01, &tees).unwrap();
    for i in 0..cases.len() {
        assert_eq!(
            mixed[i],
            simulate(cases[i], balls[i], 0.01, tees[i], None).unwrap()
        );
    }
}

#[test]
fn trace_and_convergence() {
    let mut path = Trace::new();
    let fine = simulate(SHOT, Air::default(), 1. / 240., 0.04, Some(&mut path)).unwrap();
    let coarse = simulate(SHOT, Air::default(), 0.05, 0.04, None).unwrap();
    for (a, b) in fine.landing.into_iter().zip(coarse.landing) {
        assert!((a - b).abs() < 0.05);
    }
    assert_eq!(path[0], [0., 0., 0., 0.04]);
    let [t, x, y, z] = *path.last().unwrap();
    assert_eq!(z, 0.);
    assert_eq!(t, fine.landing[3]);
    assert_eq!(x.hypot(y) / 0.9144, fine.landing[0]);
    assert!(path.windows(2).all(|p| p[1][0] > p[0][0]));
}

#[test]
fn invalid_launch_coefficients_tee_and_step_fail() {
    for x in [
        [120., 0., 0., 100., 0.],
        [f64::NAN, 10., 0., 0., 0.],
        [100., 5., 0., -5., 2.],
        [110., 6., 90., 200., 0.],
    ] {
        assert!(!valid_launch(x));
        assert!(batch(&[SHOT, x], &[Air::default()], 0.01, &[0.]).is_err());
    }
    assert!(batch(&[], &[Air::default()], 0.01, &[0.]).is_err());
    assert!(batch(&[SHOT], &[], 0.01, &[0.]).is_err());
    assert!(batch(&[SHOT], &[Air::default()], 0.01, &[0., 0.]).is_err());
    assert!(simulate(SHOT, Air::Regulation([0.; 5]), 0.01, 0., None).is_err());
    assert!(simulate(SHOT, Air::default(), 0.01, 0.1, None).is_err());
    assert!(simulate(SHOT, Air::default(), 0.11, 0., None).is_err());
    assert!(simulate(SHOT, Air::Foam(FoamAir::new(7., 42.6)), 0.02, 0., None).is_err());
}

#[test]
fn foam_response_and_swift_reference() {
    let standard = FoamAir::new(7., 42.6);
    let run = |f: FoamAir, rpm: f64, axis: f64| {
        simulate([90., 23., 0., rpm, axis], Air::Foam(f), 0.01, 0., None)
            .unwrap()
            .landing
    };
    let flight = |f| run(f, 4000., 0.);
    assert!(flight(standard)[2] > run(standard, 0., 0.)[2]);
    assert!(flight(FoamAir::new(13., 42.6))[0] > flight(FoamAir::new(4., 42.6))[0]);
    let right = run(standard, 4000., 15.)[1];
    assert!(right > 0. && right == -run(standard, 4000., -15.)[1]);
    assert!(
        flight(FoamAir {
            wind_right: 3.,
            ..standard
        })[1]
            > 0.
    );
    assert!(
        flight(FoamAir {
            wind_forward: 3.,
            ..standard
        })[0]
            > flight(FoamAir {
                wind_forward: -3.,
                ..standard
            })[0]
    );
    assert!(
        flight(FoamAir {
            decay: 0.,
            ..standard
        })[2]
            > flight(FoamAir {
                decay: 1.,
                ..standard
            })[2]
    );
    assert!(
        flight(FoamAir {
            surface: 1.,
            ..standard
        })[0]
            > flight(FoamAir {
                surface: 0.,
                ..standard
            })[0]
    );
    for bad in [
        FoamAir {
            grams: 0.,
            ..standard
        },
        FoamAir {
            diameter_mm: 47.,
            ..standard
        },
        FoamAir {
            surface: 1.2,
            ..standard
        },
        FoamAir {
            wind_forward: f64::NAN,
            ..standard
        },
        FoamAir {
            decay: -1.,
            ..standard
        },
    ] {
        assert!(Dynamics::new(SHOT, Air::Foam(bad)).is_err());
    }
    let x = [90., 23., 5., 4500., 15.];
    let air = Air::Foam(standard);
    let mut trace = Trace::new();
    let fast = simulate(x, air, 1. / 960., 0., Some(&mut trace)).unwrap();
    let fine = simulate(x, air, 1. / 1920., 0., None).unwrap();
    assert_eq!(trace.last().unwrap()[3], 0.);
    for (v, target) in trace[96][1..]
        .iter()
        .zip([3.3331479891, 0.3195349994, 1.4877803654])
    {
        assert!((v - target).abs() < 1e-8);
    }
    for (a, b) in fast.landing.into_iter().zip(fine.landing) {
        assert!((a - b).abs() < 0.0001);
    }
    let dynamics = Dynamics::new(x, air).unwrap();
    let (mut p, mut v) = (V::ZERO, dynamics.initial().velocity);
    for i in 0..96 {
        (p, v) = dynamics.step(p, v, i as f64 / 960., 1. / 960.).unwrap();
    }
    assert!((p - V::from_slice(&trace[96][1..])).length() < 1e-10);
}

#[test]
fn command_reproduces_foam_flight_and_rejects_ambiguous_profiles() {
    let argv = "90 23 5 4500 15 --foam-grams 7 --diameter-mm 42.6 --hz 960";
    let args = |s: &str| s.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    let shot = [90., 23., 5., 4500., 15.];
    let expected = simulate(shot, Air::Foam(FoamAir::new(7., 42.6)), 1. / 960., 0., None).unwrap();
    let output = cli::calculate(&args(argv)).unwrap();
    assert!((output["carry_yd"].as_f64().unwrap() - expected.landing[0]).abs() < 0.000051);
    for suffix in [
        "--foam-grams 7",
        "--diameter-mm 42.6",
        "--foam-grams 7 --diameter-mm 42.6 --model air.json",
        "--hz 0",
        "--hz NaN",
        "--hz 240 --hz 960",
    ] {
        assert!(cli::calculate(&args(&format!("90 23 5 4500 15 {suffix}"))).is_err());
    }
}

#[test]
fn command_loads_the_named_model_and_preserves_existing_traces() {
    let root = std::env::temp_dir().join(format!("lead-flight-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let file = root.join("coefficients.json");
    let trace = root.join("trajectory.csv");
    std::fs::write(&file, r#"{"coefficients":[0.17,0.32,0.07,1.9,4]}"#).unwrap();
    let mut args = SHOT.map(|x| x.to_string()).to_vec();
    assert!(cli::calculate(&args[..3]).is_err());
    let default = cli::calculate(&args).unwrap();
    // The public examples/shot.json uses this launch and the default model.
    for (field, expected) in OUTPUTS
        .into_iter()
        .zip([183.5456, 7.1563, 60.2075, 4.9653, 31.6992])
    {
        assert_eq!(default[field], expected);
    }
    args.extend([
        "--model".into(),
        file.display().to_string(),
        "--trace".into(),
        trace.display().to_string(),
    ]);
    let model = cli::calculate(&args).unwrap();
    assert_ne!(model["carry_yd"], default["carry_yd"]);
    assert_eq!(model.as_object().unwrap().len(), 5);
    let text = std::fs::read_to_string(&trace).unwrap();
    assert!(text.starts_with("seconds,forward_m,right_m,up_m\n0.00000000,"));
    assert!(text.lines().last().unwrap().ends_with(",0.00000000"));
    assert!(cli::calculate(&args).is_err());
    assert_eq!(text, std::fs::read_to_string(trace).unwrap());
    std::fs::remove_dir_all(root).unwrap();
}
