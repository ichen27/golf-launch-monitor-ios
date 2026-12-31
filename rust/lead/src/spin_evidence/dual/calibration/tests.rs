use super::*;

#[test]
fn known_pose_and_independent_target() -> Result<()> {
    let mark = |x: f64, y: f64| [x, y, 499.5 + 500. * y / (2. + x), 399.5 + 500. / (2. + x)];
    let marks = [-0.5, 0., 0.5]
        .into_iter()
        .flat_map(|x| [mark(x, -0.3), mark(x, 0.3)])
        .collect::<Vec<_>>();
    let mut checks = [mark(-0.45, 0.), mark(0.45, 0.)];
    let fit = geometry([1000, 800], 500., &marks, &checks)?;
    let eye = V::from_array(serde_json::from_value(fit["eyeMeters"].clone()).unwrap());
    assert!(eye.distance(V::new(-2., 0., 1.)) < 1e-6);
    assert!(geometry([1000, 800], 500., &marks, &[marks[0], marks[2]]).is_err());
    checks[1][2] += 12.;
    assert!(geometry([1000, 800], 500., &marks, &checks).is_err());
    Ok(())
}

#[test]
fn signed_delay_requires_phase_diversity_and_consistency() -> Result<()> {
    let times = (0..96).map(|i| i as f64 / 240.).collect::<Vec<_>>();
    let profiles = |a: f64, b: f64| {
        times
            .iter()
            .map(|&t| {
                let delay = if t < 0.2 { a } else { b };
                (0..160)
                    .map(|i| 120. + 45. * (TAU * 317. * (t + i as f64 / 160. * delay)).sin())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    for d in [0., 0.0029, -0.0029] {
        let r = timing(&times, &profiles(d, d), 317., 240., true)?;
        assert!((number(&r, "scanSeconds")? - d).abs() < 1e-9);
        assert_eq!(r["scanAxis"], "-x");
    }
    for (hz, data) in [
        (317., vec![vec![0.; 160]; 96]),
        (240., profiles(0.0025, 0.0025)),
        (317., profiles(0.008, 0.008)),
        (317., profiles(0.001, 0.003)),
    ] {
        assert!(timing(&times, &data, hz, 240., false).is_err());
    }
    Ok(())
}

#[test]
fn recovery_under_jitter_quantization_and_missing_frames() -> Result<()> {
    let result = trial(8, 613)?;
    for row in result.as_object().unwrap().values() {
        assert_eq!(row["accepted"], 8, "{row}");
        for (metric, bound) in [("headingDeg", 0.3), ("readoutUs", 5.), ("positionMm", 20.)] {
            assert!(number(&row["errors"][metric], "mean")? < bound, "{row}");
        }
    }
    Ok(())
}
