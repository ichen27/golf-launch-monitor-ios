use super::*;
#[test]
fn wrapped_fingers_contact_bore_and_overlap() -> Result<()> {
    let hold = hold()?;
    for (side, paint, sign) in [("Lead", "Glove", 1.), ("Trail", "Skin", -1.)] {
        for digit in fingers::DIGITS {
            let name = format!("{side}{digit}");
            let (material, s) = &hold[&name];
            assert_eq!(*material, paint);
            if name != "TrailLittle" {
                assert!(sign * s.iter().flatten().map(|v| v.z).sum::<f64>() > 0.);
            }
            for shift in [15, 0, 1] {
                let mut closest = f64::INFINITY;
                for rows in s.windows(2) {
                    for i in 0..16 {
                        for k in 0..5 {
                            let p = rows[0][i].lerp(rows[1][(i + shift) % 16], k as f64 * 0.25);
                            closest = closest.min(p.x.hypot(p.y));
                        }
                    }
                }
                assert!(closest > 14.29, "{name}: {closest}");
                if digit != "Thumb" && name != "TrailLittle" {
                    assert!(closest < 14.70, "{name}: {closest}");
                    assert!(
                        s.iter().flatten().any(|p| p.x < -12.)
                            && s.iter().flatten().any(|p| p.x > 12.)
                    );
                }
            }
        }
    }
    let tip = hold["TrailLittle"].1.last().unwrap().iter().sum::<V>() / 16.;
    assert!(tip.z > 0. && tip.x.hypot(tip.y) > 36.);
    assert!(hold["LeadThumb"].1.iter().flatten().any(|p| p.z < -20.));
    Ok(())
}
#[test]
fn body_wrist_targets_and_dynamic_cuffs() -> Result<()> {
    let mut pose = json!({"socket":[0.,0.,0.],"shaft":[0.,0.,1.],"face":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]],"elbows":[[0.,0.,1.2],[0.,0.,1.2]]});
    let (center, axes) = frame(&pose, 1.)?;
    assert!((axes.determinant() - 1.).abs() < 1e-10);
    for (i, k) in wrist_targets(&pose, 1.)?.into_iter().enumerate() {
        assert!((axes * (k * MIRROR - center)).abs_diff_eq(WRISTS[i] * 0.001, 1e-12));
        let offsets = forearm_offsets(&pose, 1., i, &FRACTION)?;
        assert!(
            offsets[0].length() < 1e-10
                && offsets[4].length() < 1e-10
                && offsets[1].length() > 0.01
        );
    }
    for smooth in [false, true] {
        let placed = placed(&pose, 1., smooth)?;
        for (_, points) in placed.cuffs.values() {
            assert_eq!(points[0].len(), if smooth { 48 } else { 16 });
            assert!(points
                .iter()
                .flatten()
                .all(|p| p.x.hypot(p.y) >= 16. - 1e-10));
        }
    }
    pose["shaft"] = json!([1., 0., 0.]);
    assert!(frame(&pose, 1.).is_err());
    Ok(())
}

#[test]
#[ignore = "computes the complete archived 1 mm hand fields in release mode"]
fn closed_hand_bore_and_nails() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("grasp.npz");
    prepare(&file)?;
    let both = audit::load(&file)?;
    let result = audit::summary(&both)?;
    eprintln!("baked skin contacts {result}");
    assert_eq!(result["skin_edge_crossings"], 0);
    let gaps = result["finger_envelope_gap_mm"].as_object().unwrap();
    assert_eq!(gaps.len(), 9);
    for v in gaps.values() {
        assert!((0.0..0.15).contains(&number(v)?));
    }
    for key in ["little_glove_gap_mm", "thumb_palm_gap_mm"] {
        assert!((0.1..0.6).contains(&number(&result[key])?));
    }
    for mesh in &both {
        surface::closed(mesh);
        let mut outward = 0;
        for &[i, j, k] in &mesh.faces {
            let [a, b, c] = [i, j, k].map(|n| mesh.points[n] * 1000.);
            let radial = (a + b + c).with_z(0.).normalize();
            assert!([a, b, c].iter().all(|v| v.dot(radial) > 14.315));
            if (b - a).cross(c - a).dot(mesh.normals[i]) > 0. {
                outward += 1;
            }
        }
        assert!(outward as f64 / mesh.faces.len() as f64 > 0.999);
    }
    let skin = &both[1];
    let mut parts = hold()?;
    fit_nails(&mut parts, skin)?;
    for digit in fingers::DIGITS {
        let rings = &parts[&format!("Trail{digit}Nail")].1;
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for &v in rings.iter().flatten() {
            let distance = |i: usize| v.distance_squared(skin.points[i] * 1000.);
            let k = (0..skin.points.len())
                .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
                .unwrap();
            let depth = (v - skin.points[k] * 1000.).dot(skin.normals[k]);
            low = low.min(depth);
            high = high.max(depth);
        }
        assert!(
            low < -0.2 && low > -1.6 && high > 0.2 && high < 1.3,
            "{digit}: {low}..{high}"
        );
    }
    Ok(())
}
