use super::*;
use crate::motion::Pose;
use glam::DQuat;

#[test]
fn retiming_preserves_address_contact_and_finish() -> Result<()> {
    for rate in EXPANSION.map(|m| m.2).into_iter().chain(motion::RATES) {
        let t = motion::clock(rate)?;
        assert_eq!([t[0], t[324], t[592]], [0., 324., 592.]);
        assert!(((t[325] - t[323]) * 0.5 - rate).abs() < 5e-5);
    }
    assert!(motion::clock(-0.5).is_err());
    assert!(motion::clock(f64::NAN).is_err());
    Ok(())
}
#[test]
fn all_tee_schedules_stay_separate() -> Result<()> {
    for club in CLUBS {
        for k in 0..4 {
            let base = strike_heights(club, k, Tee::Original)?;
            let driver = strike_heights(club, k, Tee::Driver)?;
            if club == "Driver" {
                assert_eq!(
                    driver,
                    if k == 0 || k == 3 {
                        (0.035, 0.020)
                    } else {
                        (0.04, 0.024)
                    }
                );
                assert_eq!(base, (0.020, 0.003));
            } else {
                assert_eq!(driver, base);
            }
            for schedule in [Tee::Lead, Tee::High] {
                assert_eq!(strike_heights(club, k, schedule)?.1, 0.003);
            }
        }
    }
    assert!(strike_heights("Driver", 4, Tee::Lead).is_err());
    assert!(strike_heights("Unknown", 0, Tee::Driver).is_err());
    Ok(())
}
#[test]
fn both_heads_use_their_own_face_frame() -> Result<()> {
    for (club, mass) in [("7i", 0.266), ("PW", 0.291)] {
        let (center, b) = face(club, false)?;
        let ring = [[-4., -1.], [4., -1.], [4., 3.], [-4., 3.]]
            .map(|[h, v]| center + (h * b.row(1) + v * b.row(2)) / 100.);
        let frames = [-1., 0., 1.].map(|i| Pose {
            p: V::new(30., -2., 3.) * (i / 240.),
            q: DQuat::IDENTITY,
        });
        let ball = center - 0.005 * b.row(1) + 0.002 * b.row(2) + RADIUS * b.row(0);
        let out = delivery::measure(club, &ring, frames, ball)?;
        assert_eq!(out["effective_mass_kg"], mass);
        assert!((number(&out["toe_mm"])? - 5.).abs() < 1e-7);
        assert!((number(&out["high_mm"])? - 2.).abs() < 1e-7);
        assert!(point(&out["club_velocity_world_mps"])?.abs_diff_eq(V::new(30., -3., -2.), 1e-8));
        assert!(delivery::measure(club, &ring, frames, ball + 0.001 * b.row(0)).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "requires LEAD_PACKAGE and native OpenUSD"]
fn all_pinned_clubs_and_driver_postures_preserve_wrists_and_clearance() -> Result<()> {
    let package = std::path::PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap());
    let root = package.join("Release/Rig");
    let src = motion::Source::read(&root.join("animated/Iron.usdc"))?;
    let origin = point(&read(&root.join("shot.json"))?["ball_m"])?;
    let plan = read(&package.join("Variants/plan.json"))?;
    for (j, name) in CLUBS.into_iter().enumerate() {
        let tool = package.join(format!("Variants/{name}_R.usdc"));
        let head = export::head_vertices(&tool)?;
        let blade = delivery::points(&tool, name)?;
        for i in 0..4 {
            let row = &plan["shots"][4 * j + i];
            for tee_kind in [Tee::Original, Tee::Driver] {
                if tee_kind == Tee::Driver && name != "Driver" {
                    continue;
                }
                let (tee, sole) = strike_heights(name, i, tee_kind)?;
                let ball = origin + V::Y * tee;
                let request = motion::Motion {
                    club: name,
                    rate: motion::RATES[i],
                    aim: motion::AIMS[(j + i) % 4],
                    ball,
                    sole,
                    vertices: &head,
                };
                let frames = request.solve(&src)?;
                let (gap, height) = motion::validate_frames(&frames, &head)?;
                let grips = std::array::from_fn(|k| frames[IMPACT + k - 1].grip);
                let measured = delivery::measure(name, &blade, grips, ball)?;
                if tee_kind == Tee::Original {
                    assert_eq!(row["club"], name);
                    assert!(
                        (number(&row["max_wrist_gap_mm"])? - gap).abs() < 0.01,
                        "{name} {i} {gap}"
                    );
                    assert!(
                        (number(&row["min_sole_mm"])? - height).abs() < 0.01,
                        "{name} {i} {height}"
                    );
                    for key in [
                        "club_speed_mps",
                        "attack_deg",
                        "face_deg",
                        "path_deg",
                        "dynamic_loft_deg",
                        "toe_mm",
                        "high_mm",
                    ] {
                        let a = number(&measured[key])?;
                        let b = number(&row["delivery"][key])?;
                        assert!((a - b).abs() < 0.002, "{name} {i} {key} {a} {b}");
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires DIMPLE_IRON"]
fn all_finger_landmarks_and_opening_frames() -> Result<()> {
    fn compare(a: &Value, b: &Value) {
        match (a, b) {
            (Value::Number(a), Value::Number(b)) => assert!(
                (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1.1e-9,
                "{a} / {b}"
            ),
            (Value::Array(a), Value::Array(b)) => {
                assert_eq!(a.len(), b.len());
                for (u, v) in a.iter().zip(b) {
                    compare(u, v);
                }
            }
            (Value::Object(a), Value::Object(b)) => {
                assert_eq!(a.len(), b.len());
                for (key, v) in a {
                    compare(v, &b[key]);
                }
            }
            _ => assert_eq!(a, b),
        }
    }
    // The earlier skeleton pilot used different wrist centers. Compare the
    // fitted overlap with the revised iron-delivery scene used for the rig.
    let source = std::env::var_os("DIMPLE_IRON")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            let root = std::path::PathBuf::from(std::env::var_os("DIMPLE_FOUR")?);
            Some(
                root.parent()?
                    .parent()?
                    .join("iron-delivery-20261218/Study"),
            )
        })
        .ok_or("missing DIMPLE_IRON")?;
    compare(&fingers::frame()?, &read(&source.join("hand_frame.json"))?);
    Ok(())
}
