use super::*;

pub(super) fn example(i: usize) -> Value {
    json!({"key":format!("s{i}"),"date":format!("2026-01-{:02}",i+1),"activity":"Range","club":"7Iron","hand":"Right",
        "delivery":{"club_mph":80.+i as f64,"attack_deg":-3.,"path_deg":2.,"face_deg":1.,"loft_deg":24.,"toe_mm":0.,"high_mm":1.},
        "launch":{"speed_mph":110.,"elevation_deg":17.,"direction_deg":1.,"spin_rpm":4820.,"axis_deg":0.},
        "normalized":[110.,17.,1.,4820.,0.,152.,2.,79.,5.,39.,168.],"impact_velocity_candidate":true,"impact_full_candidate":true})
}

pub(super) fn parse(data: &[Value]) -> Vec<Attempt<'_>> {
    let plan: Plan = data
        .iter()
        .enumerate()
        .map(|(i, r)| (r["date"].as_str().unwrap().into(), i as i32))
        .collect();
    data.iter()
        .map(|v| Attempt::parse(v, &plan).unwrap())
        .collect()
}

#[test]
fn variant_uniqueness_and_fixed_seeds() {
    for (stage, n, arch) in [
        (Stage::Impact, 22, 15),
        (Stage::Air, 6, 9),
        (Stage::Ground, 11, 7),
    ] {
        for (mode, count) in [(true, arch), (false, n)] {
            let variants = stage.variants(mode);
            assert_eq!(variants.iter().collect::<BTreeSet<_>>().len(), count);
            assert!(variants.iter().all(|v| SEEDS.contains(&v.1)));
        }
    }
}

#[test]
fn complete_dates_masked_spin_and_no_transfer_at_fit() -> Result<()> {
    let mut data = (0..6).map(example).collect::<Vec<_>>();
    data[2]["date"] = data[1]["date"].clone();
    data[0]["impact_full_candidate"] = json!(false);
    data[0]["launch"]["spin_rpm"] = json!(99999.);
    let folds = super::super::run::partition(&data, "2026-01-06")?;
    assert_eq!(folds["s2"], folds["s1"]);
    assert_eq!(folds["s5"].1, -1);
    let mut attempts = parse(&data);
    let target = Stage::Velocity.target(&attempts[0])?;
    assert!(target[3..].iter().all(|v| v.is_nan()));
    attempts[5].fold = -1;
    let rows = attempts.iter().collect::<Vec<_>>();
    assert!(compare::compare(Stage::Impact, &rows, true, "rbf_ridge").is_err());
    assert!(evaluation::evaluate(&rows, &json!({"last_date":"2026-01-06"}), None, None).is_err());
    let dev = &rows[..5];
    let all = fit(Stage::Impact, "contact_gear+velocity", 11, dev, None)?;
    let full = fit(Stage::Impact, "contact_gear", 11, dev, None)?;
    assert_eq!(all["rows"], 5);
    assert_eq!(full["rows"], 4);
    assert_eq!(all["dates"].as_array().unwrap().len(), 4);
    for fold in 0..5 {
        let training = dev
            .iter()
            .copied()
            .filter(|r| r.fold != fold)
            .collect::<Vec<_>>();
        let m = fit(Stage::Impact, "contact_gear", 11, &training, None)?;
        for row in dev.iter().filter(|r| r.fold == fold) {
            assert!(!m["dates"].as_array().unwrap().contains(&json!(row.date)));
        }
    }
    Ok(())
}

#[test]
fn circular_errors_shared_denominators_and_landing_geometry() -> Result<()> {
    let data = (0..3).map(example).collect::<Vec<_>>();
    let attempts = parse(&data);
    let rows = attempts.iter().collect::<Vec<_>>();
    let mut v = rows[0].impact.unwrap();
    let b = [Some(v), Some(v), None];
    let trial = [358., 2., 1.].map(|axis| {
        v[4] = axis;
        Some(v)
    });
    let m = report(Stage::Impact, &rows, &b, &trial)?;
    assert_eq!(m["paired"]["candidate"]["axis_deg"]["mae"], 2.);
    assert_eq!(m["paired"]["candidate"]["n"], 2);
    assert_eq!(m["control"]["overall"]["no_reads"], 1);
    assert_eq!(m["selected"]["groups"]["offset/mid/mid"]["n"], 3);
    let mut t = attempts[0].air.unwrap().1;
    t[0] = 5.;
    t[1] = 3.;
    let mut y = t;
    y[0] = 3.;
    let test = [Reading {
        raw: &data[0],
        date: attempts[0].date,
        target: y,
        predictions: [Some(t)],
    }];
    assert_eq!(
        stats::metrics(Stage::Air, &[&test[0]], 0)["landing_yd"]["mae"],
        4.
    );
    Ok(())
}

#[test]
fn isolated_and_connected_paths_keep_missing_rows_and_frame_mismatches() -> Result<()> {
    let mut data = (0..4).map(example).collect::<Vec<_>>();
    data[1]["hand"] = json!("Left");
    data[2]["normalized"][0] = json!(99.);
    data[3]["normalized"][10] = Value::Null;
    let mut attempts = parse(&data);
    for a in &mut attempts {
        a.fold = -1;
    }
    let rows = attempts.iter().collect::<Vec<_>>();
    let mut system = physics();
    system["last_date"] = json!("2025-12-31");
    let scores = evaluation::evaluate(&rows, &system, None, None)?;
    assert_eq!(scores["chain"]["joint"], 3);
    assert_eq!(scores["chain"]["same_launch"], 2);
    assert_eq!(scores["chain"]["hybrid"]["air"]["overall"]["reads"], 1);
    assert_eq!(scores["air"]["selected"]["overall"]["n"], 4);
    assert_eq!(scores["ground"]["selected"]["overall"]["n"], 3);
    let projected = inputs(&rows);
    assert!(projected
        .iter()
        .all(|r| r.as_object().unwrap().len() == 3 && r.get("launch").is_none()));
    let mut shots = pipeline(&system, &projected)?;
    let unknown = shots.remove(1).record();
    assert_eq!(unknown.as_object().unwrap().len(), 12);
    assert!(unknown.as_object().unwrap().values().all(|v| v.is_null()));
    let x = shots.remove(0).record();
    assert_eq!(x, pipeline(&system, &projected[..1])?.remove(0).record());
    assert_eq!(
        x["total_yd"],
        x["carry_yd"].as_f64().unwrap() + x["rollout_yd"].as_f64().unwrap()
    );
    Ok(())
}
