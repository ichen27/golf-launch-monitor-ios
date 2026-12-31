use super::*;

fn sample(t: f64, p: V, q: Q) -> Sample {
    [t, p.x, p.y, p.z, q.x, q.y, q.z, q.w]
}

fn path(n: usize, f: impl Fn(f64) -> (V, Q)) -> Vec<Sample> {
    (0..n)
        .map(|i| {
            let t = i as f64 * 0.002;
            let (p, q) = f(t);
            sample(t, p, q)
        })
        .collect()
}

#[test]
fn archived_deliveries_and_summary() -> Result<()> {
    let actual = report(&[])?;
    let expected: Value =
        serde_json::from_str(include_str!("../../../../examples/grip/comparison.json"))?;
    fn check(a: &Value, b: &Value, path: &str) {
        if let Some(fields) = b.as_object() {
            assert_eq!(fields.len(), a.as_object().unwrap().len());
            for (key, v) in fields {
                check(&a[key], v, &format!("{path}/{key}"));
            }
        } else if let Some(y) = b.as_f64() {
            let delta = (a.as_f64().unwrap() - y).abs();
            // The archive used DOP853 across knots. Allow 0.1 micrometers
            // for position offsets, ten times tighter than the demo's step check.
            let tolerance = if path.ends_with("_mm") { 1e-4 } else { 1e-5 };
            assert!(delta < tolerance, "{path} {a} vs {b}, error {delta}");
        } else {
            assert_eq!(a, b, "{path}");
        }
    }
    check(&actual, &expected, "report");
    let iron = &actual["cases"]["7 Iron"];
    assert!((iron["rigid"]["dynamic_loft_deg"].as_f64().unwrap() - 21.).abs() < 1e-8);
    assert!(iron["rigid"]["attack_deg"].as_f64().unwrap() < 0.);
    assert!(iron["peak_strain_j"].as_f64().unwrap() > 0.);
    assert!(iron["final_offset_mm"].as_f64().unwrap() > 1.);
    Ok(())
}

#[test]
fn vertical_shaft_and_uniform_grip_velocity() -> Result<()> {
    let v = V::new(1., -2., 0.4);
    for frame in replay(&path(15, |t| (v * t, Q::IDENTITY)), DRIVER, 0.002)? {
        for head in [frame.rigid, frame.flexible] {
            assert!(
                head.position_m
                    .distance(frame.time_s * v - DRIVER.length_m * V::Z)
                    < 1e-10
            );
            assert!(head.velocity_m_s.distance(v) < 1e-10);
        }
        assert!(frame.strain_j.abs() < 1e-9);
    }
    Ok(())
}

#[test]
fn world_frame_and_rotational_velocity() -> Result<()> {
    let orientation = |t: f64| Q::from_rotation_z(0.74) * Q::from_rotation_y(-10. * t);
    let samples = path(20, |t| (V::ZERO, orientation(t)));
    for frame in replay(&samples, DRIVER, 0.002)? {
        let ideal = orientation(frame.time_s) * (10. * DRIVER.length_m * V::X);
        assert!(frame.rigid.velocity_m_s.distance(ideal) < 1e-8);
        for head in [frame.rigid, frame.flexible] {
            let axis = head.orientation_xyzw * (DRIVER.length_m * V::NEG_Z);
            assert!(head.position_m.distance(axis) < 1e-7);
            assert!(head.velocity_m_s.dot(axis).abs() < 1e-6);
        }
    }
    Ok(())
}

#[test]
fn stationary_grip_energy_balance() -> Result<()> {
    let samples = path(111, |_| (V::ZERO, Q::from_rotation_y(PI / 2.)));
    for damping_ratio in [0., 0.12] {
        let frames = replay(
            &samples,
            Club {
                damping_ratio,
                ..DRIVER
            },
            0.002,
        )?;
        let energy: Vec<_> = frames
            .iter()
            .map(|f| {
                f.strain_j
                    + DRIVER.head_kg
                        * (0.5 * f.flexible.velocity_m_s.length_squared()
                            + 9.80665 * f.flexible.position_m.z)
            })
            .collect();
        if damping_ratio == 0. {
            assert!(energy.iter().all(|e| (e - energy[0]).abs() <= 1e-8));
        } else {
            assert!(energy.last().unwrap() < &energy[0]);
            assert!(energy.windows(2).all(|e| e[1] - e[0] <= 1e-8));
        }
    }
    Ok(())
}

#[test]
fn increased_stiffness_approaches_rigid_limit() -> Result<()> {
    let samples = path(30, |t| (25. * t * t * V::X, Q::IDENTITY));
    let normal = replay(&samples, DRIVER, 0.002)?;
    let stiff = replay(
        &samples,
        Club {
            frequency_hz: 90.,
            ..DRIVER
        },
        0.002,
    )?;
    for (a, b) in normal.iter().zip(&stiff) {
        assert_eq!(a.rigid.position_m, b.rigid.position_m);
        assert_eq!(a.rigid.velocity_m_s, b.rigid.velocity_m_s);
    }
    let norm = |frames: &[Frame], get: fn(Head) -> V| {
        frames
            .iter()
            .map(|f| get(f.flexible).distance_squared(get(f.rigid)))
            .sum::<f64>()
            .sqrt()
    };
    for field in [(|h: Head| h.position_m) as fn(Head) -> V, |h: Head| {
        h.velocity_m_s
    }] {
        assert!(norm(&stiff, field) < 0.1 * norm(&normal, field));
    }
    Ok(())
}

#[test]
fn step_convergence() -> Result<()> {
    for (name, club) in CLUBS {
        let data = synthetic(name)?;
        let a = replay(&data, club, 0.002)?;
        for step in [0.001, 0.0001] {
            let b = replay(&data, club, step)?;
            for (x, y) in a.iter().zip(b) {
                assert!(x.flexible.position_m.distance(y.flexible.position_m) < 1e-6);
                assert!(x.flexible.velocity_m_s.distance(y.flexible.velocity_m_s) < 1e-5);
            }
        }
    }
    Ok(())
}

#[test]
fn irregular_nonplanar_spline_has_continuous_angular_acceleration() -> Result<()> {
    let samples: Vec<_> = [0., 0.015, 0.04, 0.06, 0.10, 0.105]
        .into_iter()
        .enumerate()
        .map(|(i, t)| {
            let q = Q::from_rotation_x(16. * t) * Q::from_rotation_y(100. * t * t);
            sample(
                t,
                V::new(2. * t * t * t, 3. * t * t, t),
                if i % 2 == 0 { q } else { -q },
            )
        })
        .collect();
    let segs = spline::segments(&samples)?;
    for (i, s) in segs.iter().enumerate() {
        let t = samples[i][0];
        assert!(s.start.distance(V::new(6. * t * t, 6. * t, 1.)) < 1e-11);
        let mid = t + s.h / 2.;
        assert!(s.at(0.5).2.distance(V::new(12. * mid, 6., 0.)) < 1e-9);
    }
    for pair in segs.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        assert!(a.at(1.).1.distance(b.at(0.).1) < 1e-10);
        let eps = 1e-6;
        let left = (a.at(1.).1 - a.at(1. - eps).1) / (eps * a.h);
        let right = (b.at(eps).1 - b.at(0.).1) / (eps * b.h);
        assert!(left.distance(right) < 1e-3, "{left} {right}");
    }
    Ok(())
}

#[test]
fn csv_command_and_invalid_inputs() -> Result<()> {
    let file = std::env::temp_dir().join(format!("dimple-swing-{}.csv", std::process::id()));
    let samples = synthetic("Driver")?;
    let mut output = csv::Writer::from_path(&file)?;
    for sample in &samples {
        output.serialize(sample)?;
    }
    output.flush()?;
    let args = ["--club", "Driver", "--grip", file.to_str().unwrap()].map(str::to_string);
    let actual = report(&args)?;
    assert_eq!(actual["cases"]["Driver"], compare(&samples, DRIVER)?);
    assert_eq!(actual["summary"]["paths"], 1);
    assert_eq!(actual["source"], "supplied grip");
    assert!(report(&args[2..]).is_err());
    assert!(report(&["--club".into(), "unknown".into()]).is_err());
    std::fs::write(&file, "0,0,0,0,0,0,1\n")?;
    assert!(report(&args).is_err());
    std::fs::remove_file(file)?;
    for (i, j, x) in [(1, 0, 0.), (1, 1, f64::NAN), (0, 5, 42.), (110, 0, 11.)] {
        let mut bad = samples.clone();
        bad[i][j] = x;
        assert!(replay(&bad, DRIVER, 0.002).is_err());
    }
    assert!(replay(&samples[..3], DRIVER, 0.002).is_err());
    assert!(replay(
        &samples,
        Club {
            frequency_hz: -1.,
            ..DRIVER
        },
        0.002
    )
    .is_err());
    assert!(replay(&samples, DRIVER, f64::NAN).is_err());
    assert!(replay(
        &path(10, |t| (V::ZERO, Q::from_rotation_y(5000. * t * t))),
        DRIVER,
        0.002
    )
    .is_err());
    Ok(())
}
