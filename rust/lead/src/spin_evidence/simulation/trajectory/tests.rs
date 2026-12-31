use super::*;
use crate::{
    launch::Air,
    spin_evidence::{dual::scene::Swing, simulation::curriculum::Revision},
};
use serde_json::{json, Value};
fn lens(readout: f64) -> Result<Lens> {
    Lens::new(
        V::new(-2.1, 1.4, 0.85),
        V::new(0.3, 0., 0.4),
        900.,
        0.,
        readout,
    )
}
fn observation(c: &Lens, p: V) -> Vec<f64> {
    let [x, y, d] = c.project(p);
    vec![x, y, d, 0.98]
}
#[test]
fn calibrated_foam_masses_recover_speed() -> Result<()> {
    let c = Lens::new(V::new(-2.5, 0.65, 0.9), V::new(0.2, 0., 0.4), 880., 0., 0.)?;
    let start = V::Z * 0.023335;
    let origin = V::from_array(c.project(start));
    let velocity = V::new(30., 0.8, 8.);
    let speed = velocity.length();
    for mass in [4., 7., 9., 13.] {
        let rate =
            0.5 * 1.184 * 0.35 * std::f64::consts::PI * 0.0213_f64.powi(2) * 1000. / mass * speed;
        let path = (9..27)
            .map(|frame| {
                let t = (frame as f64 - 7.5) / 240.;
                let position =
                    start + velocity * (rate * t).ln_1p() / rate - V::Z * (4.903325 * t * t);
                Point {
                    frame,
                    image: V::from_array(c.project(position)),
                    confidence: 0.99,
                    uncertainty: None,
                }
            })
            .collect::<Vec<_>>();
        let estimated = fit(&c, origin, &path, Some(mass))?.ok_or("missing calibrated launch")?;
        assert!((estimated[0] - speed / 0.44704).abs() < 0.0005);
    }
    assert!(fit(&c, origin, &[], Some(0.)).is_err());
    Ok(())
}

#[test]
fn static_and_moving_distractors() -> Result<()> {
    let c = lens(0.002)?;
    let rest = observation(&c, V::Z * RADIUS);
    let extra = observation(&c, V::new(0., 0.35, RADIUS));
    for frame in [vec![], vec![extra.clone()], vec![rest.clone(), extra]] {
        assert!(measure(&c, &vec![frame; 21], None)?.1.is_none());
    }
    let mut frames = vec![vec![rest]; 21];
    for (i, f) in frames.iter_mut().enumerate().skip(7) {
        let t = i as f64 - 6.;
        f.push(observation(&c, V::new(t * 0.09, 0., RADIUS + t * 0.02)));
    }
    let (track, est) = measure(&c, &frames, None)?;
    assert!(track.points.is_empty() && est.is_none());
    Ok(())
}
#[test]
fn delayed_recovery_and_impact_jitter() -> Result<()> {
    for (shot, t0, scan) in [
        ([69., 25., 3., 3900., 0.], 5.7, 0.002),
        ([101., 17., -6., 3000., 0.], 7.7, 0.),
    ] {
        let c = lens(scan)?;
        let swing = Swing::inferred(shot, Air::default(), false, false)?;
        let delayed = scan > 0.;
        let frames = (0..if delayed { 21 } else { 19 })
            .map(|i| {
                let [mut x, mut y, d, _] = c.observation(&swing, (i as f64 - t0) / 240.);
                if !delayed && i == 7 {
                    x += 1.2;
                    y -= 1.2;
                }
                if delayed && (5..13).contains(&i) {
                    vec![]
                } else {
                    vec![vec![x, y, d, if delayed { 0.98 } else { 0.97 }]]
                }
            })
            .collect::<Vec<_>>();
        let (track, est) = measure(&c, &frames, None)?;
        let est = est.ok_or("missed launch")?;
        if delayed {
            assert_eq!(track.points[0].frame, 13);
            assert!((est[3] - t0).abs() < 0.25);
        } else {
            assert!((track.points[0].frame as f64) < est[3]);
        }
        for j in 0..3 {
            assert!(
                (est[j] - shot[j]).abs() < if delayed { [3., 1.5, 1.5][j] } else { 1. },
                "{est:?}"
            );
        }
    }
    Ok(())
}
#[test]
fn ground_phase_and_invalid_foam_mass() -> Result<()> {
    let c = lens(0.)?;
    let frames = (0..33)
        .map(|i| {
            let t = (i as f64 - 6.4).max(0.) / 240.;
            let r = (t - 2. * 0.17 / 9.80665).max(0.);
            vec![observation(
                &c,
                V::new(
                    3.8 * (t - r - (-2.88 * r).exp_m1() / 2.88),
                    0.,
                    RADIUS + (0.17 * t - 4.903325 * t * t).max(0.),
                ),
            )]
        })
        .collect::<Vec<_>>();
    let est = measure(&c, &frames, None)?.1.unwrap();
    for j in 0..3 {
        assert!((est[j] - [8.51, 2.56, 0.][j]).abs() < 0.35, "{est:?}");
    }
    assert!(measure(&c, &frames, Some(2.9)).is_err());
    Ok(())
}
#[test]
fn denominators_include_misses() -> Result<()> {
    let rows = [
        json!({"kind":"regulation","passed":true,"long":false,"error":[1,0.3,0.4]}),
        json!({"kind":"regulation","passed":false,"long":true,"error":null}),
        json!({"kind":"control","estimate":[100,10,1]}),
        json!({"kind":"foam","points":6}),
    ];
    let r = score::summarize(&rows)?;
    assert_eq!(r["all"]["pass_rate"], 0.5);
    assert_eq!(r["all"]["no_read"], 1);
    assert_eq!(r["long"]["passed"], 0);
    assert_eq!(r["foam_tracks"], 1);
    assert_eq!(r["false_launches"], 1);
    assert!(score::interval(0, 0).is_none());
    assert!(score::interval(90, 100).unwrap()[0] < 0.9);
    Ok(())
}
#[test]
#[ignore = "original pre-compression trajectory data and frozen refinements"]
fn both_sealed_panels() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("LEAD_COVERAGE").map_err(|e| e.to_string())?)
        .join("trajectory");
    for split in ["development", "holdout"] {
        let report = score::evaluate_revision(
            &root,
            split,
            &root.join("refined").join(split),
            1.,
            33,
            2,
            Revision::BagV2,
        )?;
        let old: Value = serde_json::from_slice(
            &std::fs::read(root.join(format!("{split}-grouped.json")))
                .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let mut n = 0;
        let mut changed = vec![];
        let mut max = [0_f64; 3];
        for (a, b) in report["shots"]
            .as_array()
            .unwrap()
            .iter()
            .zip(old["shots"].as_array().unwrap())
        {
            n += 1;
            for key in [
                "seed",
                "kind",
                "points",
                "frames",
                "mass_group",
                "shot_type",
                "venue",
                "color",
            ] {
                assert_eq!(a[key], b[key], "{} {key}", a["seed"]);
            }
            if a["passed"] != b["passed"] || a["estimate"].is_null() != b["estimate"].is_null() {
                changed.push(a["seed"].clone());
            }
            if !a["estimate"].is_null() && !b["estimate"].is_null() {
                for (i, v) in max.iter_mut().enumerate() {
                    *v = v.max(
                        (a["estimate"][i].as_f64().unwrap() - b["estimate"][i].as_f64().unwrap())
                            .abs(),
                    );
                }
            }
        }
        eprintln!(
            "{split} {n} changed {changed:?}, maximum error {max:?}, summary {}",
            report["summary"]["all"]
        );
        assert_eq!(n, score::seeds(split)?.len());
        assert!(changed.is_empty() && max.iter().all(|&v| v < 0.01));
        for k in ["controls", "false_launches", "foam_tracks", "foam"] {
            assert_eq!(report["summary"][k], old["summary"][k]);
        }
    }
    Ok(())
}
