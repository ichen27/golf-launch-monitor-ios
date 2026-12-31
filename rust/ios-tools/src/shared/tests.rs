use super::*;
use crate::tests::{model, Temp};

#[test]
fn trust_and_provenance_never_create_observations() {
    let mut row = measurements::probes()[0];
    row.view = 2;
    row.sigma[8] = 4.;
    row.source[8] = "inferred";
    row.values[8] = 18.;
    row.weights = [1.; 10];
    let x = row.features(2).unwrap();
    assert_eq!(x.len(), 67);
    assert_eq!([x[18], x[28], x[65]], [0., -1., -1.]);
    row.source[8] = "missing";
    assert_eq!(row.features(2).unwrap(), x);
    row.source[8] = "projected";
    row.values[8] = 0.;
    let y = row.features(2).unwrap();
    assert_eq!([y[18], y[28], y[38], y[65]], [1., 0.5, 1., 1.]);
    assert_eq!(row.features(1).unwrap()[..], y[..57]);
    row.source[8] = "missing";
    row.view = 3;
    row.club = 2;
    assert!(row.features(1).is_none());
    row.club = 1;
    row.source[3..].fill("inferred");
    assert!(row.features(1).is_none());
    row.view = 2;
    assert!(row.features(1).is_some());
    row.values[0] = 201.;
    assert!(row.features(1).is_none());
}

#[test]
fn measured_error_quality_and_projection_weighting() {
    let mut row = measurements::probes()[0];
    let priors = [0, 1, 2, 3].map(|i| Case { view: i, ..row }.confidence());
    assert!(priors[0][3] > priors[0][6] && priors[3][6] > priors[3][3]);
    assert!(priors[1][6].is_nan() && priors[2][7].is_nan() && priors[3][5].is_nan());
    row.sigma[3..6].copy_from_slice(&[1., 3., 6.]);
    row.view = 1;
    let w = row.confidence();
    assert!(w[3] > w[4] && w[5] < w[4]);
    assert_eq!(w[4], 0.5);
    row.quality = Some([f64::NAN; 10]);
    row.quality.as_mut().unwrap()[3] = 0.4;
    assert_eq!(row.confidence()[3], w[3] * 0.4);
    row.view = 2;
    row.source[6] = "projected";
    row.sigma[5] = 0.01;
    row.quality.as_mut().unwrap()[6] = 1.5;
    assert_eq!(row.confidence()[6], priors[2][6] * 0.65);
    assert!(row.confidence()[5].is_nan());
    row.source[6] = "inferred";
    assert!(row.confidence()[6].is_nan());
}

#[test]
fn apply_residual_gain_before_contact_and_correction() -> Result<()> {
    let mut row = measurements::probes()[0];
    let mut net: Net = serde_json::from_value(model(2))?;
    net.delivery[2].bias.fill(0.5);
    row.weights = [0., 0., 0., 1., 0.75, 0.5, 0., f64::NAN, 1., 1.];
    row.source[8] = "inferred";
    let (x, head) = row.delivery(&net).unwrap();
    assert_eq!(head, [102., 3.5, 2.75, 3.5, 16.5, 5., 7.]);
    assert_eq!(
        row.predict(&net, x.clone(), head, [145., 14., 3.8, 2000., 0.])
            .unwrap()[..7],
        head
    );
    for ball in [
        [164., 14., 3.8, 2000., 0.],
        [145., 14., 3.8, 249., 0.],
        [145., 14., 3.8, 1000., 80.],
        [f64::NAN; 5],
    ] {
        assert!(row.predict(&net, x.clone(), head, ball).is_none());
    }
    net.version = 1;
    assert_eq!(row.delivery(&net).unwrap().1[0], 106.);
    Ok(())
}

#[test]
fn both_versioned_cohorts_have_stable_prefixes_and_blind_rows() -> Result<()> {
    assert!(measurements::cases(1, 0).is_err());
    assert!(measurements::cases(1, 100001).is_err());
    assert_eq!(measurements::probes().len(), 15);
    for version in [1, 2] {
        let rows = measurements::cases(version, 264)?;
        let short = measurements::cases(version, 44)?;
        assert_eq!(rows.len(), 264 * 7 / 2);
        assert_eq!(short.len(), 44 * 7 / 2);
        for (a, b) in rows.iter().zip(&short) {
            assert_eq!(a.encoded(), b.encoded());
        }
        for view in 0..4 {
            let v = rows.iter().filter(|r| r.view == view).collect::<Vec<_>>();
            assert!(v.iter().any(|r| !r.present(0)) && v.iter().any(|r| r.present(0)));
            for r in v {
                assert!(r.view != 3 || r.club < 2);
                assert_eq!(r.quality.is_some(), version == 2);
                for (i, s) in r.source.iter().enumerate() {
                    assert_eq!(r.values[i].is_nan(), *s == "missing");
                    if matches!(*s, "inferred" | "missing") {
                        assert!(r.weights[i].is_nan());
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn native_contact_and_both_swift_codable_models() -> Result<()> {
    if Command::new("swiftc").arg("--version").output().is_err() {
        return Ok(());
    }
    let dir = Temp::new();
    let tools = swift::Tools::build()?;
    let example = [
        (1, [102., 3., 2., 2., 14., 8., 7.]),
        (0, [82., 4., -5., 1., 26., -9., 3.]),
        (1, [102., 3., 2., 2., 14., 8., -7.]),
    ];
    let results = tools.forward(&example)?;
    let mirrored = tools.forward(&example.map(|(club, mut row)| {
        for i in [1, 3, 5] {
            row[i] *= -1.;
        }
        (club, row)
    }))?;
    for (i, expected) in [
        [145.347091, 13.914711, 3.792082],
        [107.209931, 21.412763, 1.3538],
        [146.987955, 10.832108, 3.796088],
    ]
    .iter()
    .enumerate()
    {
        for (j, &x) in expected.iter().enumerate() {
            assert!((results[i][j] - x).abs() < 1e-6);
        }
        for (j, &sign) in [1., 1., -1., 1., -1.].iter().enumerate() {
            assert!((mirrored[i][j] - results[i][j] * sign).abs() < 1e-7);
        }
    }
    assert!((results[0][3] - 1694.504).abs() < 0.001);
    assert!((results[2][4] + 9.020).abs() < 0.001);
    let mut missing = vec![example[0]; 10];
    for i in 0..7 {
        missing[i + 1].1[i] = f64::NAN;
    }
    missing[8].1[5] = 100.;
    let out = tools.forward(&missing)?;
    assert_eq!(out[0], out[9]);
    assert!(out[1..9].iter().flatten().all(|x| x.is_nan()));
    for version in [1, 2] {
        let mut v = model(version);
        v["delivery"][2]["bias"][1] = json!(0.25);
        v["correction"][2]["bias"][1] = json!(-0.015);
        v["modelID"] = json!(schema::fingerprint(
            &json!({"delivery":v["delivery"],"correction":v["correction"]})
        ));
        schema::shared(&v)?;
        let file = dir.0.join(format!("shared-{version}.json"));
        fs::write(&file, v.to_string())?;
        let outcome = compare(&file, 264, &v, &tools)?;
        assert_eq!(outcome["rows"], 939);
        assert!(outcome["predictions"].as_u64().unwrap() > 0);
        assert!(outcome["confidence"].as_u64().unwrap() > 0);
        assert!(outcome["maximum_difference"].as_f64().unwrap() < 1e-7);
        eprintln!("{outcome}");
    }
    Ok(())
}
