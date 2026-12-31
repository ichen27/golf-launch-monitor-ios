//! Original five-coefficient calibration for the virtual range. This fit
//! uses the public regulation law, with no low-spin reweighting or priors.
use super::trust::Bounded;
use crate::launch::{simulate, Air, Coefficients, Shot, HIGH, INITIAL, LOW};

/// Fit carry and lateral displacement, optionally adding height, hang time
/// and descent angle. Inputs and labels are paired in their original order.
pub fn fit(x: &[Shot], y: &[[f64; 5]], landing_only: bool) -> Result<Coefficients, String> {
    // Distances in yards, height in feet, time in seconds, angle in degrees.
    let units = [3., 3., 4., 0.2, 3.];
    let count = if landing_only { 2 } else { 5 };
    if x.is_empty()
        || x.len() != y.len()
        || y.iter().any(|r| r[..count].iter().any(|v| !v.is_finite()))
    {
        return Err("expected paired launches and finite flight targets".into());
    }
    let solver = Bounded {
        low: LOW,
        high: HIGH,
        units: [1.; 5],
        delta: None,
        ftol: 1e-8,
    };
    solver.fit(INITIAL, |coefficients| {
        let mut errors = Vec::with_capacity(x.len() * count);
        for (&shot, target) in x.iter().zip(y) {
            let prediction = simulate(shot, Air::Regulation(coefficients), 0.05, 0., None)?.landing;
            for i in 0..count {
                errors.push((prediction[i] - target[i]) / units[i]);
            }
        }
        Ok(errors)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAUNCHES: [Shot; 3] = [
        [80., 30., 1., 8000., -12.],
        [110., 17., -2., 5000., 10.],
        [138., 12., 0., 2900., 12.],
    ];
    fn labels(shot: Shot, p: Coefficients) -> [f64; 5] {
        simulate(shot, Air::Regulation(p), 0.05, 0., None)
            .unwrap()
            .landing
    }

    #[test]
    fn landing_only_needs_no_other_targets() {
        let mut y = LAUNCHES.map(|shot| labels(shot, INITIAL));
        assert_eq!(fit(&LAUNCHES, &y, false).unwrap(), INITIAL);
        for row in &mut y {
            row[2..].fill(f64::NAN);
        }
        assert_eq!(fit(&LAUNCHES, &y, true).unwrap(), INITIAL);
        assert!(fit(&LAUNCHES, &y, false).is_err());
    }

    #[test]
    fn recovers_non_default_flight_law() {
        let mut rng = crate::impact::contact::random::Rng::new(73);
        let x: Vec<_> = (0..24)
            .map(|_| {
                [
                    65. + 80. * rng.uniform(),
                    8. + 28. * rng.uniform(),
                    -8. + 16. * rng.uniform(),
                    1400. + 7100. * rng.uniform(),
                    -25. + 50. * rng.uniform(),
                ]
            })
            .collect();
        let expected = [0.19, 0.23, 0.07, 1.8, 3.3];
        let y = x.iter().map(|&s| labels(s, expected)).collect::<Vec<_>>();
        for landing_only in [false, true] {
            let got = fit(&x, &y, landing_only).unwrap();
            for (a, b) in got.into_iter().zip(expected) {
                assert!((a - b).abs() < 1e-6, "{a} vs {b}");
            }
        }
    }

    #[test]
    fn spin_free_shots_leave_unobserved_lift_parameters_at_prior() {
        let x = LAUNCHES.map(|mut s| {
            s[3] = 0.;
            s
        });
        let y = x.map(|s| labels(s, [0.2, 0.23, 0.07, 1.8, 3.3]));
        let p = fit(&x, &y, false).unwrap();
        for i in [1, 3, 4] {
            assert_eq!(p[i], INITIAL[i]);
        }
        assert!((p[0] - 0.2).abs() < 1e-6 && (p[2] - 0.07).abs() < 1e-6);
    }

    #[test]
    fn malformed_inputs_fail_before_returning_coefficients() {
        assert!(fit(&[], &[], true).is_err());
        assert!(fit(&LAUNCHES, &[[0.; 5]; 2], false).is_err());
        assert!(fit(&LAUNCHES, &[[f64::NAN; 5]; 3], true).is_err());
        let mut x = LAUNCHES;
        x[1][1] = -1.;
        assert!(fit(&x, &[[0.; 5]; 3], false).is_err());
    }

    #[test]
    #[ignore = "requires LEAD_EVIDENCE and LEAD_REFERENCE_REPORT with the original six-date fit"]
    fn historical_five_parameter_fit() {
        use crate::impact::study::digest;
        use serde_json::Value;
        use std::{env, fs, path::PathBuf};
        let root = PathBuf::from(env::var_os("LEAD_EVIDENCE").unwrap());
        let path = root.join("sources-v1/1-Trackman-Shots.csv");
        let source = fs::read(&path).unwrap();
        let archive = fs::read(env::var_os("LEAD_REFERENCE_REPORT").unwrap()).unwrap();
        assert_eq!(
            digest(&source),
            "9cda9a77d70246d9edac7caf1e5034e2670e789e547acf79fdf561210089e796"
        );
        assert_eq!(
            digest(&archive),
            "960eee3655694d48f0d7e4fd12f3f6302fad1465f4427d732251814c8ac60f9d"
        );
        let reference: Value = serde_json::from_slice(&archive).unwrap();
        let expected: Coefficients =
            serde_json::from_value(reference["coefficients"].clone()).unwrap();
        let (x, y): (Vec<Shot>, Vec<Shot>) = crate::impact::evaluation::normalized_history(&path)
            .unwrap()
            .into_iter()
            .map(|r| (r.launch(), r.target()))
            .unzip();
        assert_eq!(x.len(), 274);
        assert_eq!(reference["shots"], x.len());
        let actual = fit(&x, &y, false).unwrap();
        let drift = actual
            .iter()
            .zip(expected)
            .map(|(a, b)| (a - b).abs())
            .fold(0., f64::max);
        eprintln!("Six-date refit, maximum coefficient change {drift}");
        assert!(drift < 1e-5);
    }
}
