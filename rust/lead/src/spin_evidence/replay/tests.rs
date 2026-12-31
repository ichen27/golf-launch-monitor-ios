use super::*;
use crate::impact::contact::random::Rng;
use std::path::PathBuf;
use Protocol::*;

fn fixture() -> Replay {
    let mut rng = Rng::new(122);
    let pose = (0..36)
        .map(|_| {
            let mut row: Pose = from_fn(|_| rng.normal());
            row[0] /= 1000.;
            row[1] /= 1000.;
            row
        })
        .collect::<Vec<_>>();
    let flight = (0..36)
        .map(|_| from_fn(|_| rng.normal()))
        .collect::<Vec<Row>>();
    let truth = pose
        .iter()
        .zip(&flight)
        .map(|(p, q)| {
            [
                p[0] * 1000.,
                p[1] * 1000.,
                3000. + 400. * q[0],
                wrap(179. + 3. * p[11]),
            ]
        })
        .collect();
    Replay {
        base: vec![[0., 0., 3000., 179.]; 36],
        truth,
        pose,
        flight,
        difference: None,
        launch: None,
        wood: None,
    }
}

#[test]
fn held_labels_do_not_enter_estimates() -> Result<()> {
    let data = fixture();
    for protocol in [Blocks, LastThird] {
        let (_, old) = data.predictions(protocol)?;
        let held = &protocol.splits(36)?.1[0].1;
        let mut missing = data.clone();
        for &i in held {
            missing.truth[i] = [f64::NAN; 4];
        }
        let (_, new) = missing.predictions(protocol)?;
        for &i in held {
            assert_eq!(old["combined"][i], new["combined"][i]);
        }
        let r = data.compare(protocol)?;
        assert_eq!(r["attempts"], if protocol == LastThird { 12 } else { 36 });
        let mae = |name: &str, j: usize| r["models"][name]["mae"][j].as_f64().unwrap();
        assert!(mae("combined", 0) < 1e-10);
        assert!(mae("combined", 2) < mae("baseline", 2));
        assert!(mae("baseline", 3) < 5.);
    }
    Ok(())
}

#[test]
fn missing_cues_and_targets_do_not_impute_frozen_rows() -> Result<()> {
    let mut data = fixture();
    data.pose[35][3] = f64::NAN;
    data.base[34][2..].fill(f64::NAN);
    data.flight[33] = [f64::NAN; 4];
    data.truth[32][..2].fill(f64::NAN);
    let (_, out) = data.predictions(LastThird)?;
    assert_eq!(out["combined"][35], data.base[35]);
    assert!(out["combined"][34][2..].iter().all(|x| x.is_nan()));
    assert_eq!(out["combined"][33][2], 3000.);
    let r = data.compare(LastThird)?;
    assert_eq!(r["models"]["combined"]["n"], json!([11, 11, 11, 11]));
    assert_eq!(r["pose_reads"], 11);
    assert_eq!(r["flight_reads"], 11);
    Ok(())
}

#[test]
fn chronological_dual_keeps_direct_strike_and_no_future_labels() -> Result<()> {
    let mut d = fixture();
    let mut diff = d.pose.clone();
    for row in &mut diff {
        row[1] = 0.012;
    }
    diff[18] = [f64::NAN; 18];
    d.difference = Some(diff);
    let (rows, old) = d.predictions(Rolling)?;
    assert_eq!(rows, (15..36).collect::<Vec<_>>());
    assert_eq!(old["dual"][17][1], 12.);
    assert_eq!(old["dual"][18][1..3], [0., 3000.]);
    assert_eq!(d.compare(Rolling)?["difference_reads"], 20);
    d.truth[15..].fill([f64::NAN; 4]);
    let (_, new) = d.predictions(Rolling)?;
    assert_eq!(old["dual"][15..21], new["dual"][15..21]);
    d.difference.as_mut().unwrap().truncate(5);
    assert!(d.predictions(Rolling).is_err());
    Ok(())
}

#[test]
fn geometric_tilt_has_no_training_requirement() -> Result<()> {
    let mut d = fixture();
    d.pose.fill([0.; 18]);
    d.pose[2] = [f64::NAN; 18];
    d.difference = Some(d.pose.clone());
    d.truth.fill([f64::NAN; 4]);
    let mut launch = vec![[103., 13., 0.]; 36];
    launch[0][1] = 0.;
    launch[1] = [f64::NAN; 3];
    d.launch = Some(launch);
    let (_, out) = d.predictions(Blocks)?;
    assert!(out["plane"][..3].iter().all(|r| r[3] == 179.));
    assert!(out["plane"][3..].iter().all(|r| r[3].abs() < 1e-8));
    assert!(out["blend"][3..].iter().all(|r| (r[3] - 89.5).abs() < 1e-8));
    assert!(out["dual_plane"].iter().all(|r| r[2] == 3000.));
    Ok(())
}

#[test]
fn gear_signs_in_millimetres_and_malformed_inputs() -> Result<()> {
    let mut data = fixture();
    data.pose.fill([0.; 18]);
    let mut other = data.pose.clone();
    data.pose[0][0] = 0.01;
    data.pose[1][0] = -0.01;
    for (pose, h) in other.iter_mut().zip([0.004, -0.002, 0.001]) {
        pose[1] = h;
    }
    let mut wood = vec![0.; 36];
    wood[1] = 1.;
    wood[2] = f64::NAN;
    data.wood = Some(wood);
    data.difference = Some(other);
    data.launch = Some(vec![[104., 20., 0.]; 36]);
    let (_, out) = data.predictions(Blocks)?;
    for (v, expected) in out["gear"]
        .iter()
        .zip([[2860., -1.2], [3070., 5.], [2965., 179.]])
    {
        assert!((v[2] - expected[0]).abs() < 1e-8 && (v[3] - expected[1]).abs() < 1e-8);
    }
    for ((both, dual), gear) in out["dual_gear"].iter().zip(&out["dual"]).zip(&out["gear"]) {
        assert_eq!(both[2], dual[2]);
        assert_eq!(both[3], gear[3]);
    }
    data.base.fill([f64::NAN; 4]);
    assert!(data.predictions(Blocks)?.1["gear"]
        .iter()
        .flatten()
        .all(|x| x.is_nan()));
    data.wood = Some(vec![2.; 36]);
    assert!(data.predictions(Blocks).is_err());
    for i in 0..5 {
        let mut bad = fixture();
        match i {
            0 => bad.base.truncate(35),
            1 => bad.truth.truncate(35),
            2 => bad.pose.truncate(35),
            3 => bad.flight.truncate(35),
            _ => bad.base[0][2] = -1.,
        }
        assert!(bad.compare(LastThird).is_err());
    }
    Ok(())
}

#[test]
fn rotation_regression_wraps_angle_and_keeps_missing_data() -> Result<()> {
    let mut rng = Rng::new(200);
    let mut cue = (0..75)
        .map(|_| from_fn(|_| rng.normal()))
        .collect::<Vec<Row>>();
    let mut base = vec![[0., 0., 3000., 179.]; 75];
    let mut truth = cue
        .iter()
        .map(|v| [10. * v[2], 0., 3000., -179.])
        .collect::<Vec<_>>();
    base[74][2..].fill(f64::NAN);
    truth[74][0] = f64::NAN;
    cue[72] = [f64::NAN; 4];
    let r = rotation(&base, &truth, &cue, LastThird)?;
    assert_eq!(r["attempts"], 25);
    assert_eq!(r["cue_reads"], 24);
    assert_eq!(r["baseline"]["n"], json!([24, 25, 24, 24]));
    assert_eq!(r["baseline"]["mae"][3], 2.);
    let m = &r["models"]["change"];
    assert_eq!(m["after_adjustment"]["n"], json!([23, 24, 23, 23]));
    assert!(m["all_shots"]["mae"][0].as_f64() < r["baseline"]["mae"][0].as_f64());
    assert_eq!(m["all_shots"]["joint_spin_passes"], 0);
    cue.fill([f64::NAN; 4]);
    let r = rotation(&base, &truth, &cue, Blocks)?;
    assert_eq!(r["models"]["change"]["all_shots"], r["baseline"]);
    assert_eq!(
        r["models"]["change"]["after_adjustment"]["mae"],
        json!([null, null, null, null])
    );
    Ok(())
}

#[test]
#[ignore = "requires the historical 51-shot paired pose and frozen offline summary"]
fn archived_pose_replay() -> Result<()> {
    let path = PathBuf::from(std::env::var_os("LEAD_SPIN_POSE").ok_or("set LEAD_SPIN_POSE")?);
    let d = Replay::load(&path)?;
    let old = super::super::dual::session::read(&path.with_file_name("final-offline.json"))?;
    let current = d.reports()?;
    super::super::tests::compare_fields("pose", &current, &old, 1e-8);
    Ok(())
}
