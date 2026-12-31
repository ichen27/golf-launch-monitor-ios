use super::*;
fn primary(split: &str, count: usize, law: Law) -> Result<Vec<Example>> {
    generate(split, count, &[law], |_, _, _, _| {
        Err("unexpected offset".into())
    })
}
fn ready(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
}
fn same(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(&a, &b)| a == b || a.is_nan() && b.is_nan())
}
#[test]
fn reserve_distinct_ranges_and_reject_invalid_panels() {
    for (i, name) in SPLITS.iter().enumerate() {
        assert_eq!(seed(name).unwrap(), (130 + i as u32) * 1_000_000);
    }
    assert!(seed("training").is_err());
    for n in [0, 100_001] {
        assert!(primary("train", n, Law::Primary).is_err());
    }
    assert!(recipe("unknown").is_err());
}
#[test]
fn grouped_events_and_identical_noise_under_control_contact() -> Result<()> {
    if !ready("node") {
        return Ok(());
    }
    let a = primary("train", 1320, Law::Primary)?;
    let b = primary("train", 1320, Law::Control)?;
    let short = primary("train", 53, Law::Primary)?;
    assert_eq!(a.len(), 4620);
    let mut mix = BTreeMap::new();
    let mut observed = [[false; 3]; 4];
    let mut whiffs = 0;
    let mut spin_changes = 0;
    let mut independent = false;
    let mut correlations = vec![];
    for (i, (l, r)) in a.iter().zip(&b).enumerate() {
        let (x, y) = (l.evidence, r.evidence);
        assert_eq!((l.event, l.club, l.position), (r.event, r.club, r.position));
        assert_eq!(x.source, y.source);
        assert!(same(&x.sigma, &y.sigma));
        if x.view == 0 {
            *mix.entry(l.club).or_insert(0) += 1;
            independent |= x.values[0].is_nan() && a[i + 1].values()[0].is_finite();
        }
        if let Some(prefix) = short.get(i) {
            assert!(same(&l.values(), &prefix.values()));
            assert_eq!(l.truth, prefix.truth);
        }
        if x.view == 3 {
            assert!(x.club < 2);
        }
        for j in 0..10 {
            assert_eq!(x.values[j].is_nan(), x.source[j] == "missing");
        }
        if x.view == 2 {
            assert!(x.values[9].is_nan());
        }
        match (l.truth, r.truth) {
            (Some(left), Some(right)) => {
                let readable = x.values[0].is_finite();
                observed[x.view][usize::from(readable)] = true;
                observed[x.view][2] |= readable && x.values[3].is_nan();
                assert_eq!(&left[3..10], &right[3..10]);
                spin_changes += usize::from((left[10] - right[10]).abs() > 500.);
                for j in 0..10 {
                    if x.accepted(j) {
                        assert!(((x.values[j] - left[j]) - (y.values[j] - right[j])).abs() < 1e-12);
                    }
                }
                if x.view == 0 && x.values[3].is_finite() {
                    let diff: [f64; 6] = std::array::from_fn(|k| x.values[k] - left[k]);
                    correlations.push(diff);
                }
            }
            (None, None) => {
                whiffs += 1;
                assert!(x.values[..3].iter().all(|x| x.is_nan()));
            }
            _ => panic!("whiff classification changed across contact laws"),
        }
    }
    assert!(independent && whiffs > 0 && spin_changes > 0);
    assert!(observed.into_iter().flatten().all(|v| v));
    for club in CLUBS {
        assert_eq!(
            mix[&club],
            if CLUBS[..2].contains(&club) { 330 } else { 60 }
        );
    }
    for (i, j) in [(0, 3), (1, 5), (2, 4)] {
        let mean =
            |i: usize| correlations.iter().map(|x| x[i]).sum::<f64>() / correlations.len() as f64;
        let cov = |i: usize, j: usize| {
            let (a, b) = (mean(i), mean(j));
            correlations
                .iter()
                .map(|x| (x[i] - a) * (x[j] - b))
                .sum::<f64>()
        };
        assert!(cov(i, j) / (cov(i, i) * cov(j, j)).sqrt() > 0.2);
    }
    Ok(())
}
#[test]
fn fresh_confidence_uses_only_measurement_support() -> Result<()> {
    if !ready("node") {
        return Ok(());
    }
    let a = primary("dev3", 264, Law::Primary)?;
    let b = primary("dev3", 44, Law::Control)?;
    let c = generate("dev3", 264, &[Law::Offset], |_, _, _, _| {
        Ok([100., 15., 2., 5000., 1.])
    })?;
    for (i, row) in a.iter().enumerate() {
        let q = row.evidence.quality.unwrap();
        for other in [Some(&c[i]), b.get(i)].into_iter().flatten() {
            assert!(same(&q, &other.evidence.quality.unwrap()));
            assert!(same(&row.confidence(), &other.confidence()));
        }
        let mut hidden = row.evidence;
        hidden.values = [100.; 10];
        assert!(same(&row.confidence(), &hidden.confidence()));
        for (column, value) in q.iter().enumerate() {
            if !hidden.accepted(column) {
                assert!(value.is_nan());
            }
        }
    }
    Ok(())
}
#[test]
fn native_contact_fixtures_mirror_and_missing_rows() -> Result<()> {
    assert!(contact(&[], &[])?.is_empty());
    assert!(contact(&["Driver"], &[]).is_err());
    if !ready("swiftc") {
        return Ok(());
    }
    let clubs = ["Driver", "7 iron", "Driver"];
    let d = [
        [102., 3., 2., 2., 14., 8., 7.],
        [82., 4., -5., 1., 26., -9., 3.],
        [102., 3., 2., 2., 14., 8., -7.],
    ];
    let mirror = d.map(|r| [r[0], -r[1], r[2], -r[3], r[4], -r[5], r[6]]);
    let mut names = clubs.repeat(2);
    let mut extra = vec!["PW 44°"; 13];
    extra[1] = "2 iron";
    names.extend(extra);
    let mut missing = vec![[72., 1., -5., 1., 45., -2., -3.]; 13];
    missing[2][5..].copy_from_slice(&[30., 13.]);
    missing[3][0] = f64::INFINITY;
    missing[4][2] = -16.;
    for i in 0..7 {
        missing[i + 5][i] = f64::NAN;
    }
    let all = contact(&names, &[d.to_vec(), mirror.to_vec(), missing].concat())?;
    for (i, expected) in [
        [145.347091, 13.914711, 3.792082],
        [107.209931, 21.412763, 1.3538],
        [146.987955, 10.832108, 3.796088],
    ]
    .into_iter()
    .enumerate()
    {
        for (x, y) in all[i].iter().zip(expected) {
            assert!((x - y).abs() < 1e-6);
        }
        for (j, scale) in [1., 1., -1., 1., -1.].into_iter().enumerate() {
            assert!((all[i][j] - all[i + 3][j] * scale).abs() < 1e-9);
        }
    }
    for (i, rpm, axis) in [(0, 1694.504, -13.107), (2, 2536.982, -9.020)] {
        assert!((all[i][3] - rpm).abs() < 0.001 && (all[i][4] - axis).abs() < 0.001);
    }
    assert!(all[7..18].iter().flatten().all(|v| v.is_nan()));
    assert_eq!(all[6], all[18]);
    Ok(())
}
#[test]
fn frozen_split_and_native_two_stage_fit() -> Result<()> {
    if !ready("swiftc") || !ready("node") {
        return Ok(());
    }
    let original = crate::tests::model(2);
    let (model, report) = reproduce(
        "confidence",
        928,
        1,
        |_, _, _, _| Ok([100., 15., 2., 5000., 1.]),
        |samples, epochs, seed| {
            assert_eq!(epochs, 1);
            assert_eq!(samples.x.len(), samples.y.len());
            assert!(samples
                .x
                .iter()
                .chain(&samples.y)
                .flatten()
                .all(|v| v.is_finite()));
            let (k, n, out) = match seed {
                971 => ("delivery", 67, 7),
                973 => ("correction", 79, 2),
                _ => panic!(),
            };
            assert!(samples.x.iter().all(|x| x.len() == n));
            assert!(samples.y.iter().all(|x| x.len() == out));
            Ok(original[k].clone())
        },
    )?;
    assert_eq!(model, original);
    assert!(report["deliveryRows"].as_u64().unwrap() > report["correctionRows"].as_u64().unwrap());
    let panel = primary("dev3", 44, Law::Primary)?;
    let (reports, agreement) = score(&model, &panel)?;
    assert_eq!(agreement.as_object().unwrap().len(), 6);
    for position in VIEWS {
        let r = &reports[position];
        let count = if position == "close" { 22 } else { 44 };
        assert_eq!(
            r["all"]["strikes"].as_u64().unwrap() + r["all"]["whiffs"].as_u64().unwrap(),
            count
        );
        assert_eq!(
            r["pairedPhysics"]["strikes"],
            r["pairedCorrected"]["strikes"]
        );
        assert!(r["all"]["deliveryByConfidence"].is_object());
    }
    Ok(())
}
