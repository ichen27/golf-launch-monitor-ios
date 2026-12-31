use super::*;
use std::path::PathBuf;

fn stance() -> Input {
    let time = (-100..=50).map(|k| f64::from(k) * 0.01).collect::<Vec<_>>();
    let mut pose = [V::ZERO; 21];
    for (i, z) in [(0, 1.), (3, 1.55), (4, 1.68)] {
        pose[i] = V::Z * z
    }
    for (offset, sign) in [(0, 1.), (4, -1.)] {
        for (j, x, y, z) in [
            (13, 0.1, 0., 1.),
            (14, 0.2, 0., 0.48),
            (15, 0.2, 0., 0.07),
            (16, 0.2, -0.15, 0.),
            (6, 0.2, 0., 1.4),
            (7, 0.22, 0., 1.1),
            (8, 0.12, 0., 0.86),
        ] {
            pose[j + offset] = V::new(x * sign, y, z)
        }
    }
    Input {
        joints: vec![pose; time.len()],
        time,
        kg: 80.,
        head: None,
    }
}
fn close(x: f64, y: f64) {
    assert!((x - y).abs() < 1e-8, "{x} does not match {y}")
}
#[test]
fn standing_translating_and_airborne() -> Result<()> {
    let mut body = stance();
    let still = body.solve(0.7, 0.03, None)?;
    assert_eq!(still.describe(body.kg)?["closed_fraction"], 1.);
    for (k, kg) in [("LeftGRF_N", 40.), ("LeftArm_N", 4.), ("LeftHand_N", 0.48)] {
        for p in &still.vectors[k] {
            close(p.z, kg * G)
        }
    }
    for (row, &t) in body.joints.iter_mut().zip(&body.time) {
        for p in row {
            p.z += 1.5 * t * t
        }
    }
    let moving = body.solve(0.7, 0.03, None)?;
    for i in 20..moving.time.len() - 20 {
        close(moving.vectors["required_N"][i].z, 80. * (G + 3.));
        close(moving.work[i], 0.);
    }
    let mut body = stance();
    for p in body.joints.iter_mut().flatten() {
        p.z += 0.2
    }
    let air = body.solve(0.7, 0.03, None)?;
    assert_eq!(air.describe(80.)?["closed_at_impact"], false);
    for p in &air.vectors["LeftGRF_N"] {
        assert_eq!(*p, V::ZERO)
    }
    for p in &air.vectors["residual_N"] {
        close(p.z, 80. * G)
    }
    Ok(())
}

#[test]
fn yaw_and_shear_share_the_friction_budget() {
    let contact = |x, yaw| {
        solve::support(
            V::new(x, 0., 100.),
            V::new(0., 0., yaw),
            [V::X * 0.2, -V::X * 0.2],
            [true, true],
            0.7,
        )
    };
    let [l, r] = contact(0., 5.);
    close(l.force.y, 12.5);
    close((l.force + r.force - V::Z * 100.).length(), 0.);
    close((l.moment + r.moment - V::Z * 5.).length(), 0.);
    let [l, r] = contact(100., 200.);
    close((l.force + r.force - V::new(70., 0., 100.)).length(), 0.);
    assert!((l.moment + r.moment).z < 1.);
}
#[test]
fn external_impulse_and_plate_override() -> Result<()> {
    let mut body = stance();
    let p = Plate {
        force: V::Z * 100.,
        ..Default::default()
    };
    let observed = body.solve(0.7, 0.03, Some(&vec![[p, p]; body.time.len()]))?;
    for i in 0..body.time.len() {
        close(observed.vectors["RightGRF_N"][i].z, 100.);
        close(observed.vectors["residual_N"][i].z, 80. * G - 200.);
    }
    body.head = Some(Head {
        kg: 0.266,
        path: vec![V::Z * 0.02; body.time.len()],
        impulses: vec![(0., -V::Z)],
    });
    let o = body.solve(0.7, 0.03, None)?;
    for (k, kg, total) in [
        ("required_N", 80.266, 1.),
        ("LeftHand_N", 0.48 + 0.133, 0.5),
    ] {
        close(
            o.vectors[k]
                .windows(2)
                .map(|w| ((w[0].z + w[1].z) * 0.5 - kg * G) * 0.01)
                .sum(),
            total,
        )
    }
    Ok(())
}
#[test]
fn reject_bad_clocks_and_align_by_single_crossing() -> Result<()> {
    let mut body = stance();
    let mut a = body.solve(0.7, 0.03, None)?;
    let mut b = body.solve(0.7, 0.03, None)?;
    for (i, &t) in body.time.iter().enumerate() {
        a.vectors.get_mut("hands_m").unwrap()[i] = V::X * (t - 0.05);
        b.vectors.get_mut("hands_m").unwrap()[i] = V::X * t;
    }
    let report = recording::alignment(&a, &b)?;
    for (key, value) in [
        ("hands_error_cm", 5.),
        ("crossing_lag_ms", 50.),
        ("shifted_hands_error_cm", 0.),
    ] {
        close(report[key].as_f64().unwrap(), value)
    }
    body.kg = -5.;
    assert!(body.solve(0.7, 0.03, None).is_err());
    body.kg = 80.;
    body.time.drain(60..70);
    body.joints.drain(60..70);
    assert_eq!(
        recording::recording(&body.time, &body.joints, 80.)
            .err()
            .unwrap()
            .to_string(),
        "clock_gap"
    );
    body.time.reverse();
    assert!(body.solve(0.7, 0.03, None).is_err());
    Ok(())
}

#[test]
#[ignore = "requires DIMPLE_DIVOT and DIMPLE_SPIN for historical swing and inverse dynamics"]
fn all_593_iron_keys_and_archived_sensitivity() -> Result<()> {
    let source = PathBuf::from(std::env::var("DIMPLE_DIVOT")?).join("Fairway/Swing.usdc");
    let expected = PathBuf::from(std::env::var("DIMPLE_SPIN")?).join("body/audit");
    let old = read(&expected.join("summary.json"))?;
    let tmp = tempfile::tempdir()?;
    let out = tmp.path().join("inverse");
    let report = analyze(&source, &out, None, None)?;
    assert_eq!(
        report["rig"]["impact_moments_Nm"]
            .as_object()
            .unwrap()
            .len(),
        14
    );
    assert_eq!(report["rig"]["samples"], 265);
    for key in [
        "closed_fraction",
        "vertical_peak_BW",
        "impact_vertical_BW",
        "impact_left_N",
        "impact_right_N",
        "work_error_J",
    ] {
        let d = (report["rig"][key].as_f64().unwrap() - old["rig"][key].as_f64().unwrap()).abs();
        eprintln!("rig {key} drift {d}");
        assert!(d < 0.001);
    }
    for ms in ["20", "30", "40"] {
        let key = "rig_filter_sigma_ms";
        assert_eq!(
            report[key][ms]["closed_at_impact"],
            old[key][ms]["closed_at_impact"]
        );
        for k in ["closed_fraction", "vertical_peak_BW", "impact_vertical_BW"] {
            assert!(
                (report[key][ms][k].as_f64().unwrap() - old[key][ms][k].as_f64().unwrap()).abs()
                    < 1e-4
            );
        }
    }
    let mut new = crate::npz::Reader::open(&out.join("rig.npz"))?;
    let mut reference = crate::npz::Reader::open(&expected.join("rig.npz"))?;
    for key in [
        "required_N",
        "residual_N",
        "hands_m",
        "LeftHand_Nm",
        "RightHand_Nm",
        "com_m",
    ] {
        let a = new.rows::<3>(key)?;
        let b = reference.rows::<3>(key)?;
        assert_eq!(a.len(), 593);
        assert_eq!(b.len(), a.len());
        let max = a
            .iter()
            .zip(&b)
            .map(|(p, q)| V::from_array(*p).distance(V::from_array(*q)))
            .fold(0., f64::max);
        eprintln!("rig {key} vector drift {max}");
        let tolerance = if key.ends_with("_N") { 0.01 } else { 0.005 };
        assert!(max < tolerance);
    }
    Ok(())
}

#[test]
#[ignore = "requires IMC_MANIFEST and the private DIMPLE_SPIN body/audit approvals"]
fn archived_motion_screening_and_relative_pressure() -> Result<()> {
    use reference::{field, Capture};
    let path = PathBuf::from(std::env::var("IMC_MANIFEST")?);
    let (root, rows) = reference::manifest(&path)?;
    let old = PathBuf::from(std::env::var("DIMPLE_SPIN")?).join("body/audit");
    let archived = read(&old.join("attempts.json"))?;
    let attempts = archived.as_array().unwrap();
    assert_eq!(rows.len(), 200);
    assert_eq!(rows.len(), attempts.len());
    let mut accepted = 0;
    let mut paired = 0;
    for (r, a) in rows.iter().zip(attempts) {
        assert_eq!(field(r, "shot")?, a["shot"]);
        let impact = field(r, "front_impact_unix_s")?.parse::<f64>()?;
        let f = Capture::open(&reference::local(&root, r, "imc_file")?)?;
        let (t, p) = f.positions(impact)?;
        // Mass is applied after the clock and geometry screens. The private
        // audit stores it only for accepted records.
        let mass = a["dynamics"]["mass_kg"].as_f64().unwrap_or(f64::NAN);
        match recording::recording(&t, &p, mass) {
            Err(e) => assert_eq!(a["rejected"], e.to_string()),
            Ok(body) => {
                accepted += 1;
                let out = body.solve(0.7, 0.030, None)?;
                let dynamics = out.describe(mass)?;
                for key in [
                    "closed_fraction",
                    "vertical_peak_BW",
                    "impact_vertical_BW",
                    "impact_left_N",
                    "impact_right_N",
                ] {
                    close(
                        dynamics[key].as_f64().unwrap(),
                        a["dynamics"][key].as_f64().unwrap(),
                    );
                }
                let pressure = recording::pressure(&f, impact, &out);
                assert_eq!(pressure["status"], a["pressure"]["status"]);
                if pressure["status"] == "paired" {
                    paired += 1;
                    assert_eq!(pressure["sample_count"], a["pressure"]["sample_count"]);
                    close(
                        pressure["adc_range"].as_f64().unwrap(),
                        a["pressure"]["adc_range"].as_f64().unwrap(),
                    );
                    close(
                        pressure["signed_r"].as_f64().unwrap(),
                        a["pressure"]["signed_r"].as_f64().unwrap(),
                    );
                }
            }
        }
    }
    assert_eq!((accepted, paired), (82, 80));
    Ok(())
}
