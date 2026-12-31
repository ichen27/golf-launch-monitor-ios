use super::*;
use crate::{
    spin_evidence::tests::{archive_root, close, compare_fields},
    test_support::Temp,
};
use std::path::PathBuf;

fn fixture() -> Data {
    let x = (0..12)
        .map(|i| {
            [
                100. + i as f64,
                20.,
                0.,
                80.,
                -3.,
                0.,
                26.,
                0.,
                i as f64 - 6.,
                0.,
            ]
        })
        .collect::<Vec<_>>();
    let y = x
        .iter()
        .map(|v| [480. * transverse(v), -0.2 * v[8]])
        .collect();
    Data { x, y }
}

fn session(data: &Data) -> Session {
    let n = data.x.len();
    Session {
        day: "2026-03-01".into(),
        attempts: n,
        id: (0..n as i64).collect(),
        phone: data.x.clone(),
        reference: data.x.clone(),
        replay: data.y.clone(),
        truth: data.y.clone(),
        motion: vec![[f64::NAN; 3]; n],
        landing: vec![[f64::NAN; 2]; n],
    }
}

#[test]
fn face_normal_and_signed_motion_plane() -> Result<()> {
    let mut data = fixture();
    for v in &data.x {
        assert!((transverse(v) - v[0] * 6_f64.to_radians().sin()).abs() < 1e-10);
        assert!((plane(v, false) - plane(v, true)).abs() < 1e-9);
    }
    assert!((coefficient(&data)? - 480.).abs() < 1e-9);
    data.x[1][5] = -4.;
    data.x[2][5] = 4.;
    assert!(plane(&data.x[1], false) > 0.);
    assert!((plane(&data.x[1], false) + plane(&data.x[2], false)).abs() < 1e-10);
    data.x[3][4] = 20.;
    assert!(plane(&data.x[3], false).is_nan());
    Ok(())
}

#[test]
fn inverse_is_circular_and_rejects_unphysical_input() {
    let a = fixture();
    let mut x = a.x.clone();
    for ((v, &truth), expected) in x.iter_mut().zip(&a.y).zip(&a.x) {
        v[6..8].fill(f64::NAN);
        let implied = inferred_orientation(*v, truth[0], 480.);
        close(&[implied], &[*expected], 1e-9);
        assert!((480. * transverse(&implied) - truth[0]).abs() < 1e-9);
    }
    x[3][4] = 20.;
    for (v, rate) in x.iter().zip([f64::NAN, -1., 1e6, a.y[3][0]]) {
        assert!(inferred_orientation(*v, rate, 480.)[6..8]
            .iter()
            .all(|v| v.is_nan()));
    }
}

#[test]
fn filter_preserves_launch_strike_and_no_reads() -> Result<()> {
    let a = fixture();
    let mut obs = a.x.clone();
    for v in &mut obs {
        v[6] += 2.;
    }
    obs[0][6] = f64::NAN;
    obs[1][0] = f64::NAN;
    let (filtered, p) = candidates(&a, &obs)?;
    for (x, y) in filtered.iter().zip(&obs) {
        for j in [0, 1, 2, 8, 9] {
            assert_eq!(x[j].to_bits(), y[j].to_bits());
        }
    }
    assert_eq!(filtered[2][6], 26.);
    assert!(filtered[0][6].is_nan());
    assert!(p["filtered"][0][0].is_nan());
    assert!(p["raw"][0][1].is_finite());
    for group in p.values() {
        assert!(group[1].iter().all(|v| v.is_nan()));
    }
    assert!(denoise(&a.x, &obs, [0.; 10]).is_err());
    Ok(())
}

#[test]
fn coupling_uses_common_rows_only() -> Result<()> {
    let mut data = fixture();
    let mut obs = data.x.clone();
    data.x[0][6] = f64::NAN;
    obs[1][7] = f64::NAN;
    data.x[2][4] = f64::NAN;
    obs[2][0] += 5.;
    let (report, rows) = coupling(&obs, &data.x, &data.y, 480.)?;
    assert_eq!(report["rate_pairs"], 10);
    assert_eq!(report["axis_pairs"], 10);
    let get = |key: &str| report[key].as_f64().unwrap();
    assert_eq!(get("reference_rate_mae"), 0.);
    assert!(get("phone_rate_mae") > 0.);
    assert!((get("phone_rate_mae") - get("phone_speed_only_mae")).abs() < 1e-9);
    assert!(get("phone_angle_only_mae") < 1e-9);
    assert!(get("separation_mae") < 1e-9);
    assert!(get("median_degrees_per_100_rpm") > 0.);
    assert!(rows[..2].iter().flatten().all(|v| v.is_nan()));
    assert!(rows[2..].iter().flatten().all(|v| v.is_finite()));
    Ok(())
}

#[test]
fn forward_uses_only_prior_dates() -> Result<()> {
    let mut data = fixture();
    let dates = ["2026-04-01", "2026-02-01", "2026-03-01"]
        .map(|s| s.parse().unwrap())
        .repeat(4);
    for i in (0..12).step_by(3) {
        data.y[i][0] *= 10.;
    }
    let report = &forward(&dates, &data)?["measured"];
    let folds = &report["dates"];
    assert_eq!(folds["2026-03-01"]["train"], 4);
    assert_eq!(folds["2026-04-01"]["train"], 8);
    assert!(
        folds["2026-03-01"]["spin"]["raw"]["mae"][0]
            .as_f64()
            .unwrap()
            < 1e-10
    );
    assert!(
        folds["2026-04-01"]["spin"]["raw"]["mae"][0]
            .as_f64()
            .unwrap()
            > 1000.
    );
    assert_eq!(report["pooled"]["raw"]["total"], 8);
    Ok(())
}

#[test]
fn session_labels_and_reverse_pose_stay_out_of_spin() -> Result<()> {
    let train = fixture();
    let dates = (0..12)
        .map(|i| {
            if i < 6 { "2026-01-01" } else { "2026-02-01" }
                .parse::<Date>()
                .unwrap()
        })
        .collect::<Vec<_>>();
    let mut s = session(&train);
    let before = study(&dates, &train, &s, None)?;
    for v in s.reference.iter_mut().flatten() {
        *v += 2.;
    }
    for v in s.truth.iter_mut().flatten() {
        *v += 10.;
    }
    for v in s.replay.iter_mut().flatten() {
        *v += 50.;
    }
    let after = study(&dates, &train, &s, None)?;
    for name in ["raw", "filtered", "forest", "constant"] {
        assert_eq!(before.guesses[name], after.guesses[name]);
    }
    assert_eq!(before.filtered, after.filtered);
    assert_ne!(before.implied, after.implied);
    for (i, p) in after.guesses["split"].iter().enumerate() {
        assert_eq!(p[0], s.replay[i][0]);
        assert_eq!(p[1], before.guesses["raw"][i][1]);
    }
    Ok(())
}

#[test]
fn hybrid_archive_checks_row_order_and_replay() -> Result<()> {
    let tmp = Temp::new().unwrap();
    let path = tmp.0.join("archive.npz");
    let mut s = session(&fixture());
    let mut w = Writer::create(&path)?;
    w.integers("id", &s.id)?;
    w.rows("hybrid", &s.truth)?;
    w.rows("replay", &s.replay)?;
    w.finish()?;
    assert_eq!(read_hybrid(&path, &s)?, s.truth);
    s.id.reverse();
    assert!(read_hybrid(&path, &s).is_err());
    s.id.reverse();
    s.replay[0][1] += 1.;
    assert!(read_hybrid(&path, &s).is_err());
    Ok(())
}

#[test]
#[ignore = "requires private primary export, historical spin session and delivery study"]
fn archived_delivery() -> Result<()> {
    let study = archive_root();
    let history = PathBuf::from(std::env::var_os("LEAD_EVIDENCE").unwrap())
        .join("sources-v1/1-Trackman-Shots.csv");
    let s = Session::load(&study.join("paired.npz"))?;
    let tmp = Temp::new().unwrap();
    let out = tmp.0.join("delivery");
    write(
        &history,
        &s,
        &out,
        Some(&study.join("final-study/spin.npz")),
    )?;
    let mut actual = Reader::open(&out.join("predictions.npz"))?;
    let split =
        crate::flight_calibration::report::axis_candidate(&out.join("predictions.npz"), &s)?;
    close(&split, &actual.rows("split")?, 0.);
    let expected = PathBuf::from(std::env::var_os("LEAD_AIR_REPLAY").ok_or("set LEAD_AIR_REPLAY")?)
        .join("predict");
    let mut prior = Reader::open(&expected.join("predictions.npz"))?;
    assert_eq!(actual.integers("id")?, prior.integers("id")?);
    for key in ["phone_inputs", "filtered_inputs", "implied_inputs"] {
        close(&actual.rows::<10>(key)?, &prior.rows(key)?, 1e-8);
    }
    for key in [
        "constant",
        "filtered",
        "raw",
        "hybrid",
        "paired_rate",
        "replay",
        "split",
        "forest",
    ] {
        close(&actual.rows::<2>(key)?, &prior.rows(key)?, 1e-7);
    }
    let summary = |path: &Path| {
        serde_json::from_slice::<Value>(&fs::read(path.join("summary.json")).unwrap()).unwrap()
    };
    compare_fields("delivery", &summary(&out), &summary(&expected), 1e-7);
    Ok(())
}
