use super::*;
use crate::venue::variants::{fingers, read};

#[test]
fn increasing_events_and_inert_html() -> Result<()> {
    let mut events = json!({});
    for i in 0..10 {
        events[format!("P{}", i + 1)] = json!(i);
    }
    assert_eq!(phases(&events, 10)?, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    events["P2"] = json!(0);
    assert!(phases(&events, 10).is_err());
    events["P2"] = json!(true);
    assert!(phases(&events, 10).is_err());
    let page = html(
        "library-token",
        "license-token",
        &json!({"joint":"</script>"}),
    )?;
    for text in ["library-token", "license-token", "\\u003c/script>"] {
        assert!(page.contains(text));
    }
    let tmp = tempfile::tempdir()?;
    let lib = tmp.path().join("three.min.js");
    fs::write(&lib, "edited")?;
    assert!(verified(&lib, SCRIPT).is_err());
    Ok(())
}

#[test]
fn link_lengths_and_wrist_sockets_are_fixed() -> Result<()> {
    let original = fingers::frame()?;
    let xyz: Vec<[f64; 3]> = serde_json::from_value(original["xyz_m"].clone())?;
    let matrix = DMat4::from_rotation_translation(DQuat::from_rotation_x(0.3), V::Y);
    let roots = [0, 25].map(|i| matrix.transform_point3(V::from_array(xyz[i])));
    let result = hand_frame(&original, &[matrix], &[roots])?;
    assert_eq!(result["child"].as_array().unwrap().len(), 48);
    for key in ["role", "parents", "radius_m", "names", "xyz_m"] {
        let mut bad = original.clone();
        bad[key].as_array_mut().unwrap().pop();
        assert!(hand_frame(&bad, &[matrix], &[roots]).is_err());
    }
    for node in [0, 13, 25, 49] {
        let mut bad = original.clone();
        bad["open_xyz_m"][30][node][2] = json!(0.5);
        assert!(hand_frame(&bad, &[matrix], &[roots]).is_err());
    }
    let mut bad = original.clone();
    bad["parents"][27] = json!(0);
    assert!(hand_frame(&bad, &[matrix], &[roots]).is_err());
    assert!(hand_frame(&original, &[DMat4::IDENTITY], &[roots]).is_err());
    Ok(())
}

#[test]
fn signed_plane_turn_and_bend_measurements() -> Result<()> {
    let mut xyz = [[V::ZERO; 21]; 3];
    for (i, row) in xyz.iter_mut().enumerate() {
        row[0] = [0., -0.02, 0.07][i] * V::X;
        for (idx, yaw) in [(6, [0_f64, -85., 17.]), (13, [0., -35., 34.])] {
            let axis = DQuat::from_rotation_y(yaw[i].to_radians()) * (0.2 * V::X);
            let mid = row[0]
                + if idx == 6 {
                    V::new(0., 0.4, 0.4)
                } else {
                    V::ZERO
                };
            row[idx] = mid + axis;
            row[idx + 4] = mid - axis;
        }
        for idx in [6, 10] {
            row[idx + 1] = row[idx] - 0.3 * V::Y;
            row[idx + 2] = row[idx + 1] - 0.3 * if idx == 6 { V::Y } else { V::X };
        }
    }
    let shaft = [V::new(0.3, 3f64.sqrt() * 0.5, -0.5); 3];
    let head = [
        V::new(0.2, 0.2, 1.),
        V::new(-0.4, -0.2, 1.),
        V::new(0.1, 0., 1.),
    ];
    let result = measures(&xyz, &shaft, &head, 0, 2)?;
    assert!((result.angle - 60.).abs() < 1e-6);
    assert!(result.series["shaft_deg"][2] < 60.);
    for (key, want) in [
        ("plane_cm", [10., -10., 0.]),
        ("shoulders_deg", [0., -85., 17.]),
        ("pelvis_deg", [0., -35., 34.]),
        ("spine_deg", [45.; 3]),
        ("lead_deg", [0.; 3]),
        ("trail_deg", [90.; 3]),
        ("shift_cm", [0., -2., 7.]),
    ] {
        for (&got, expected) in result.series[key].iter().zip(want) {
            assert!((got - expected).abs() < 1e-5, "{key} {got} {expected}");
        }
    }
    assert!(measures(&xyz, &shaft.map(|v| -v), &head, 0, 2).is_err());
    Ok(())
}

fn decode(data: &Value, key: &str) -> Result<Vec<f64>> {
    Ok(STANDARD
        .decode(data[key].as_str().ok_or("not packed")?)?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&v| f32::from_le_bytes(v) as f64)
        .collect())
}

#[test]
#[ignore = "requires native OpenUSD and DIMPLE_IRON fitted study"]
fn full_iron_study_rebuilds_csv_and_head_from_equipment_pose() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("DIMPLE_IRON")?);
    let value = sample(
        &root.join("animated/Iron.usdc"),
        &read(&root.join("events.json"))?,
        Some(&read(&root.join("shot.json"))?),
        Some(&read(&root.join("hand_frame.json"))?),
    )?;
    assert_eq!(value["n"], 593);
    assert_eq!(value["hands"]["child"].as_array().unwrap().len(), 48);
    assert!(value["meshes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m.get("weights").is_some()));
    let columns: Vec<String> = serde_json::from_value(value["columns"].clone())?;
    let rows = decode(&value, "data")?;
    let head = decode(&value, "head")?;
    let rotation = decode(&value, "rotation")?;
    let grip = decode(&value, "grip")?;
    let spot = crate::venue::point(&value["face"])?;
    let mut csv = csv::Reader::from_path(root.join("motion.csv"))?;
    assert!(csv
        .headers()?
        .iter()
        .skip(3)
        .eq(columns.iter().map(String::as_str)));
    let mut n = 0;
    let mut max = vec![0_f64; columns.len()];
    for row in csv.records() {
        let row = row?;
        for (j, cell) in row.iter().skip(3).enumerate() {
            let delta = (rows[n * columns.len() + j] - cell.parse::<f64>()?).abs();
            max[j] = max[j].max(delta);
        }
        let q = DQuat::from_slice(&rotation[4 * n..]).normalize();
        let p = q * spot + V::from_slice(&grip[3 * n..]);
        assert!(p.distance(V::from_slice(&head[3 * n..])) < 1e-6);
        n += 1;
    }
    assert_eq!(n, 593);
    let worst = max.iter().copied().fold(0., f64::max);
    eprintln!(
        "iron orbit, {n} frames × {} columns, max per-field deltas {:?} and {} m",
        columns.len(),
        &max[..8],
        max[8..].iter().copied().fold(0., f64::max)
    );
    assert!(worst < 0.001);
    Ok(())
}
