use super::*;
fn reject(cases: &[Case]) -> Result<Vec<Output>> {
    Ok(vec![[MISSING; 9]; cases.len()])
}
#[test]
fn fixed_panel_denominators_and_aligned_inputs() -> Result<()> {
    let panels = archives()?;
    for ((name, view, rows), (strikes, whiffs, prior, passes, launch_only)) in
        panels.into_iter().zip([
            (288, 24, 255, 164, 2),
            (432, 36, 361, 18, 290),
            (144, 12, 122, 7, 87),
        ])
    {
        let predictions = infer(&rows, view, 1, |cases| {
            assert!(cases.iter().all(|c| c.weights.iter().all(|x| x.is_nan())));
            reject(cases)
        })?;
        infer(&rows, view, 2, |cases| {
            for case in cases {
                assert_eq!(case.view, view);
                assert!(case.quality.is_none());
                let expected = case.confidence();
                for (i, w) in expected.into_iter().enumerate() {
                    assert_eq!(case.weights[i].to_bits(), w.to_bits());
                    assert_eq!(
                        case.sigma[i].is_finite(),
                        view == 1 && i == 3 && case.values[3].is_finite()
                    );
                }
                if view == 1 {
                    assert!(case.values[4..].iter().all(|x| x.is_nan()));
                }
            }
            reject(cases)
        })?;
        let r = score(&rows, &predictions);
        assert_eq!(r["attempts"], strikes + whiffs);
        assert_eq!(r["strike_inputs"]["launch_only"], launch_only);
        let spin = &r["spin"];
        assert_eq!(spin["strikes"], strikes);
        assert_eq!(spin["whiffs"], whiffs);
        assert_eq!(spin["baseline"]["reads"], prior);
        assert_eq!(spin["baseline"]["passes"], passes);
        assert_eq!(spin["candidate"]["no_reads"], strikes);
        assert_eq!(spin["common"]["reads"], 0);
        assert!(spin["common"]["baseline"]["mae"]["rpm"].is_null());
        if name == "close" {
            assert_eq!(r["contact"]["baseline"]["passes"], 242);
            assert!(r["delivery"].get("attack_deg").is_none());
        }
    }
    Ok(())
}
#[test]
fn close_excludes_old_control_truth_and_spin() -> Result<()> {
    let mut rows = csv::Reader::from_path(root().join("examples/trail-impact/trials.csv"))?
        .deserialize::<Row>()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for row in &rows {
        for k in [
            "club_mph",
            "path_deg",
            "face_deg",
            "loft_deg",
            "lateral_mm",
            "height_mm",
        ] {
            let s = &row[&format!("read_{k}")];
            if !s.is_empty() {
                assert_ne!(s, &row[&format!("control_{k}")]);
            }
        }
    }
    let r = &mut rows[0];
    let a = close(r)?.case(3, 1).unwrap();
    for (k, v) in r.iter_mut() {
        if ["truth_", "control_", "previous_", "read_spin", "read_axis"]
            .iter()
            .any(|p| k.starts_with(p))
        {
            *v = "999".into();
        }
    }
    r.insert("whiff".into(), "1".into());
    let b = close(r)?.case(3, 1).unwrap();
    assert_eq!(a.values.map(f64::to_bits), b.values.map(f64::to_bits));
    assert_eq!(
        a.source,
        [
            "tracked",
            "tracked",
            "tracked",
            "estimated",
            "estimated",
            "missing",
            "estimated",
            "estimated",
            "estimated",
            "estimated"
        ]
    );
    assert_eq!(a.club, 1);
    Ok(())
}
#[test]
fn trail_rejects_low_support_and_unverified_angles() -> Result<()> {
    let truth = json!({"miss":true});
    let mut v = json!({"launch":{"mph":102,"elevation":9,"direction":-2},"club":{"speed":88,"path":4,"attack":-1,"speedError":5,"count":7},"pose_mm":[1,2],"orientation":[3,4],"motion":[5,6],"spin":{"rpm":7000,"axisDegrees":4}});
    let a = trail("Driver", &v, &truth)?.case(1, 2).unwrap();
    assert_eq!(a.values[..4], [102., 9., -2., 88.]);
    assert!(a.values[4..].iter().all(|x| x.is_nan()));
    assert_eq!(a.sigma[3], 5.);
    v["club"]["count"] = json!(4);
    assert!(trail("Driver", &v, &truth)?.case(1, 2).unwrap().values[3..]
        .iter()
        .all(|x| x.is_nan()));
    Ok(())
}
#[test]
fn wrapped_axis_common_hits_and_whiff_false_returns() -> Result<()> {
    let mut input = [MISSING; 10];
    input[..3].copy_from_slice(&[90., 18., 0.]);
    let output = |spin: [f64; 2]| {
        let mut o = [MISSING; 9];
        o[7..].copy_from_slice(&spin);
        o
    };
    let mut rows = vec![
        Attempt {
            club: 1,
            inputs: input,
            speed_error: MISSING,
            spin: [MISSING; 2],
            reference: Some(output([4900., 179.]))
        };
        5
    ];
    rows[0].spin = [5200., -176.];
    rows[1].spin = [4300., 179.];
    rows[3].inputs = [MISSING; 10];
    rows[4].reference = None;
    let predictions = infer(&rows, 1, 2, |cases| {
        assert_eq!(cases.len(), 4);
        Ok([[5000., -179.], [MISSING; 2], [5000., -170.], [5000., 1.]]
            .map(output)
            .to_vec())
    })?;
    let r = score(&rows, &predictions);
    let spin = &r["spin"];
    assert_eq!(spin["common"]["return_rate"], 0.25);
    assert_eq!(
        spin["common"]["baseline"]["mae"],
        json!({"rpm":300.,"axis_deg":5.})
    );
    assert_eq!(
        spin["common"]["candidate"]["mae"],
        json!({"rpm":100.,"axis_deg":2.})
    );
    assert_eq!(spin["candidate"]["whiff_returns"], 1);
    assert_eq!(spin["candidate"]["whiff_return_rate"], 1.);
    assert_eq!(spin["candidate"]["pass_rate_on_reads"], 0.5);
    assert_eq!(spin["baseline"]["pass_rate"], 0.25);
    assert_eq!(spin["candidate"]["pass_rate"], 0.25);
    assert_eq!(r["whiffs_with_launch"], 1);
    assert_eq!(r["strike_inputs"]["missing_launch"], 1);
    assert!(infer(&rows, 1, 1, |_| Ok(vec![])).is_err());
    assert!(infer(&rows, 1, 1, |_| Ok(vec![[f64::INFINITY; 9]; 4])).is_err());
    rows[3].reference = None;
    let empty = infer(&rows[3..4], 3, 1, |_| panic!("no launch"))?;
    assert!(score(&rows[3..4], &empty)["spin"]["candidate"]["return_rate"].is_null());
    Ok(())
}
#[test]
fn archived_model_report_does_not_require_training_labels() -> Result<()> {
    if Command::new("swiftc").arg("--version").output().is_err() {
        return Ok(());
    }
    let tmp = crate::tests::Temp::new();
    let path = tmp.0.join("v2.json");
    data::write_new(&path, &crate::tests::model(2))?;
    let report = report(&path)?;
    assert_eq!(report["panels"]["close"]["attempts"], 312);
    assert_eq!(report["panels"]["trail_grid_proxy"]["spin"]["strikes"], 432);
    Ok(())
}
