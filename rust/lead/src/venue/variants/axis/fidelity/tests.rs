use super::*;

fn poses(turns: [f64; 5]) -> Vec<Body> {
    turns
        .into_iter()
        .map(|yaw| {
            let axis = M::from_rotation_y(yaw.to_radians()).x_axis;
            let mut j = [V::ZERO; 21];
            j[13] = 0.1 * axis;
            j[17] = -j[13];
            for (k, sign) in [(6, 1.), (10, -1.)] {
                j[k] = V::new(0., 0.5, 0.5) + sign * 0.2 * axis;
                j[k + 1] = j[k] - 0.25 * V::Y;
                j[k + 2] = j[k + 1] - 0.25 * V::Y;
            }
            j
        })
        .collect()
}

#[test]
fn arm_units_ignore_translation_and_scale() -> Result<()> {
    let mut p = poses([0., 10., 20., 30., 40.]);
    p[4][8] = p[4][7] + 0.25 * V::Z;
    let data = body_metrics(&p)?;
    let scaled = body_metrics(
        &p.iter()
            .map(|row| row.map(|v| 1.5 * v + V::new(4., 5., 6.)))
            .collect::<Vec<_>>(),
    )?;
    assert!(data[4].wrist.abs_diff_eq(V::new(0., -0.75, 0.25), 1e-8));
    assert!((data[4].angles[3] - 90.).abs() < 1e-8);
    for (a, b) in data.iter().zip(&scaled) {
        assert!(a.wrist.abs_diff_eq(b.wrist, 1e-7));
        assert!(a
            .angles
            .iter()
            .zip(b.angles)
            .all(|(a, b)| (a - b).abs() < 1e-7));
    }
    p[2][7] = p[2][6];
    assert!(body_metrics(&p).is_err());
    Ok(())
}

#[test]
fn split_counts_impact_once_and_rejects_shifted_clock() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = |name: &str| dir.path().join(name);
    let source = path("take.npz");
    let reference = poses([0., 10., 20., 30., 40.]);
    let clock = [-2., -1., 0., 1., 2.].map(|v| v / FPS);
    let mut file = crate::npz::Writer::create(&source)?;
    file.floats("t", &clock)?;
    file.float_array(
        "xyz",
        &[5, 21, 3],
        &reference
            .iter()
            .flatten()
            .flat_map(|v| v.to_array())
            .collect::<Vec<_>>(),
    )?;
    file.finish()?;
    let export = |name: &str, frame: &[Body], shift: f64| -> Result<()> {
        let mut w = csv::Writer::from_path(path(name))?;
        let mut fields = ["key", "position", "relative_s"]
            .map(str::to_owned)
            .to_vec();
        for joint in NAMES.into_iter().chain(["Clubhead"]) {
            for axis in ["x", "y", "z"] {
                fields.push(format!("{joint}_{axis}_m"));
            }
        }
        w.write_record(fields)?;
        for (i, &t) in clock.iter().enumerate() {
            let mut row = vec![
                i.to_string(),
                ["P1", "", "P7", "", "P10"][i].to_string(),
                (t + shift).to_string(),
            ];
            row.extend(
                frame[i]
                    .iter()
                    .copied()
                    .chain([2. * t * V::X])
                    .flat_map(|v| v.to_array().map(|n| n.to_string())),
            );
            w.write_record(row)?;
        }
        w.flush()?;
        Ok(())
    };
    export("prior.csv", &poses([0., 10., 5., 40., 20.]), 0.)?;
    export("new.csv", &reference, 0.)?;
    let report = compare(&source, &path("prior.csv"), &path("new.csv"))?;
    for (key, n, want) in [
        ("all", 5, 9.),
        ("through_p7", 3, 5.),
        ("after_p7", 2, 15.),
        ("p7", 1, 15.),
        ("p10", 1, 20.),
    ] {
        let segment = &report["segments"][key];
        assert_eq!(segment["keys"], n);
        assert!((segment["previous"]["pelvis_deg"].as_f64().unwrap() - want).abs() < 1e-8);
    }
    assert_eq!(
        report["modeled_speeds_centered"]["previous"]["clubhead"]["p7_mps"],
        2.
    );
    export("new.csv", &reference, 0.001)?;
    assert!(compare(&source, &path("prior.csv"), &path("new.csv")).is_err());
    Ok(())
}

#[test]
#[ignore = "requires DIMPLE_BODY, DIMPLE_NEUTRAL and DIMPLE_IRON"]
fn private_csv_metrics_match_the_iron_release() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("DIMPLE_IRON")?);
    let old = std::path::PathBuf::from(std::env::var("DIMPLE_NEUTRAL")?);
    let tmp = tempfile::tempdir()?;
    let src = tmp.path().join("take.npz");
    source::prepare(Path::new(&std::env::var("DIMPLE_BODY")?), &src)?;
    let actual = compare(&src, &old.join("motion.csv"), &root.join("motion.csv"))?;
    fn close(a: &Value, b: &Value) {
        match (a, b) {
            (Value::Array(x), Value::Array(y)) => {
                assert_eq!(x.len(), y.len());
                for (x, y) in x.iter().zip(y) {
                    close(x, y);
                }
            }
            (Value::Object(x), Value::Object(y)) => {
                assert_eq!(x.len(), y.len());
                for (key, v) in x {
                    close(v, &y[key]);
                }
            }
            (Value::Number(x), Value::Number(y)) => {
                assert!(
                    (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-5,
                    "{x} vs {y}"
                );
            }
            _ => assert_eq!(a, b),
        }
    }
    close(&actual, &read(&root.join("fidelity.json"))?);
    Ok(())
}
