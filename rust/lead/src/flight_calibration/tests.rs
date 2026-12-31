use super::*;
#[test]
fn bounded_mirror_invariant_weights() {
    assert_eq!(basis([18., 20., -3., 12000., 6.]), [0., 1., 0., 0.]);
    for [v, t, d, w, a] in [
        [18., 20., -3., 12000., 6.],
        [190., 25., 8., 100., -12.],
        [100., 15., 3., 4000., 10.],
    ] {
        let b = basis([v, t, d, w, a]);
        assert_eq!(b, basis([v, t, -d, w, -a]));
        assert!(b.iter().all(|v| *v >= 0.) && (b.iter().sum::<f64>() - 1.).abs() < 1e-14);
    }
}

#[test]
fn signed_landings_and_no_reads() -> Result<()> {
    let x = [
        [120., 17., 2., 4000., 10.],
        [120., 17., -2., 4000., -10.],
        [140., 19., 89., 4000., 35.],
        [140., 19., -89., 4000., -35.],
        [120., -10., 0., 4000., 0.],
        [f64::NAN, 17., 0., 4000., 0.],
    ];
    let scaled = engine(&x, &[[100.; 2]; 6])?;
    let profile = engine(&x, &[INITIAL; 6])?;
    let old = legacy(&x, INITIAL)?;
    for p in [&scaled, &profile, &old] {
        assert!(p[2][1] < 0. && p[3][1] < 0.);
        assert!(p[4..].iter().flatten().all(|v| v.is_nan()));
        for ((x, y), sign) in p[0].iter().zip(p[1]).zip([1., 1., -1.]) {
            assert!((x - y * sign).abs() < 1e-8);
        }
    }
    for (a, b) in profile[..4]
        .iter()
        .flatten()
        .zip(scaled[..4].iter().flatten())
    {
        assert!((a - b).abs() < 1e-8);
    }
    Ok(())
}
#[test]
fn recover_air_scales() -> Result<()> {
    let mut rng = crate::impact::contact::random::Rng::new(73);
    let shots: Vec<_> = (0..24)
        .map(|_| {
            std::array::from_fn(|i| {
                [65., 8., -8., 1400., -25.][i] + rng.uniform() * [80., 28., 16., 7100., 50.][i]
            })
        })
        .collect();
    let expected = [108., 117.];
    let goals: Vec<_> = engine(&shots, &[expected; 24])?
        .into_iter()
        .map(|[d, _, s]| [d, s])
        .collect();
    assert!(fit(&shots[..19], &goals[..19], false).is_err());
    let fixed = fit(&shots, &goals, false)?;
    for (&v, r) in fixed[0].iter().zip(expected) {
        assert!((v - r).abs() < 0.02);
    }
    let grid = fit(&shots, &goals, true)?;
    assert!(grid.iter().flatten().all(|v| (75.0..=125.).contains(v)));
    let settings: Vec<_> = shots.iter().map(|&s| apply(&basis(s), &grid)).collect();
    let result = engine(&shots, &settings)?;
    let mae = result
        .iter()
        .zip(&goals)
        .map(|(a, b)| (a[0] - b[0]).abs())
        .sum::<f64>()
        / 24.;
    assert!(mae < 0.3);
    Ok(())
}

#[test]
#[ignore = "requires the private primary export, paired phone cohort, and delivery freeze"]
fn historical_flight_study() -> Result<()> {
    let dir = |name| {
        std::env::var_os(name)
            .map(std::path::PathBuf::from)
            .ok_or_else(|| format!("set {name}"))
    };
    let flights = dir("LEAD_AIR_REPLAY")?;
    let s = Session::load(&dir("LEAD_SPIN_SESSION")?.join("paired.npz"))?;
    let csv = dir("LEAD_EVIDENCE")?.join("sources-v1/1-Trackman-Shots.csv");
    let tmp = crate::test_support::Temp::new().map_err(err)?;
    let out = tmp.0.join("air");
    // The Dec 15 archive used a different game solver (older_js). The
    // shared_refit comparison needs predictions from the same course revision.
    let reference = dir("LEAD_AIR_CURRENT")?;
    let summary = report::study(
        &csv,
        &s,
        Some(&flights.join("predict/predictions.npz")),
        &out,
    )?;
    let target: Value =
        serde_json::from_slice(&fs::read(reference.join("summary.json")).map_err(err)?)
            .map_err(err)?;
    assert_eq!(summary["pooled"]["total"], 273);
    assert_eq!(summary["session"]["total"], 51);
    assert_eq!(summary["folds"].as_object().unwrap().len(), 6);
    for arm in ["constant", "adaptive"] {
        assert_eq!(
            summary["session"]["settings"][arm],
            target["session"]["settings"][arm]
        );
    }
    for name in [
        "pooled",
        "session",
        "replay",
        "replay_reference_rate",
        "replay_reference_axis",
        "replay_reference_spin",
        "replay_split",
    ] {
        assert_eq!(summary[name]["reads"], target[name]["reads"]);
        assert_eq!(summary[name]["paired"], target[name]["paired"]);
        let file = format!("{}.npz", if name == "pooled" { "history" } else { name });
        let mut actual = Reader::open(&out.join(&file))?;
        let mut expected = Reader::open(&reference.join(&file))?;
        if name == "pooled" {
            assert_eq!(actual.strings("day")?, expected.strings("day")?);
        } else {
            assert_eq!(actual.integers("id")?, expected.integers("id")?);
        }
        let mut errors = vec![];
        for key in target[name]["reads"].as_object().unwrap().keys() {
            let a = actual.rows::<3>(key)?;
            let b = expected.rows::<3>(key)?;
            assert_eq!(a.len(), b.len());
            let mut worst = 0_f64;
            for (x, y) in a.iter().flatten().zip(b.iter().flatten()) {
                assert_eq!(x.is_finite(), y.is_finite());
                worst = worst.max((x - y).abs());
            }
            eprintln!("{name} {key} peak yard delta {worst}");
            if worst >= 0.01 {
                errors.push((key, worst));
            }
        }
        assert!(errors.is_empty(), "{name} peak yard deltas {errors:?}");
    }
    Ok(())
}
