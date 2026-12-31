use super::*;
use crate::motion::{fk, read_body_range};

pub(super) fn example(n: usize) -> Vec<Landmarks> {
    (0..n)
        .map(|i| {
            let f = i as f64 / (n - 1).max(1) as f64;
            let t = PI * f;
            let mut p = [V::ZERO; 33];
            for (j, s) in [1., -1.].into_iter().enumerate() {
                p[7 + j] = V::new(s * 0.08, 1.62, 0.05);
                p[11 + j] = V::new(s * 0.195, 1.405, 0.125);
                p[13 + j] = V::new(s * 0.235, 1.215, 0.30);
                p[15 + j] = V::new(
                    0.16 * t.cos() + s * 0.0525,
                    1.04 + 0.17 * t.sin(),
                    0.41 + 0.05 * t.sin(),
                );
                p[17 + j] = p[15 + j] + V::new(0., -0.05, 0.05);
                p[19 + j] = p[15 + j] + V::new(0., -0.08, 0.06);
                p[23 + j] = V::new(s * 0.098, 0.9, 0.);
                p[25 + j] = V::new(s * 0.175, 0.50, 0.10);
                p[27 + j] = V::new(s * 0.198, 0.07, 0.);
                p[29 + j] = V::new(s * 0.198, 0., -0.05);
                p[31 + j] = V::new(s * 0.245, 0., 0.16);
            }
            p[0] = V::new(0., 1.62, 0.14);
            p.map(|v| M::from_rotation_y(-2. + 4. * f) * v + V::new(0.03 * t, 0., 0.02 * t))
        })
        .collect()
}
#[test]
fn pair_stays_together_at_both_reach_limits() -> Result<()> {
    let s = [0.195 * V::X, -0.195 * V::X];
    let wrists = [
        V::new(0., 0.4, 0.),
        V::new(0., 0.9, 0.1),
        V::new(0.82, 0.32, 0.),
        V::new(0.1425, 0., 0.),
        V::new(-0.1425, 0.01, 0.),
    ]
    .map(|p| [p + 0.0525 * V::X, p - 0.0525 * V::X]);
    let fit = grip(&[s; 5], &wrists)?;
    assert_eq!(fit[0], wrists[0]);
    for [a, b] in fit {
        assert!((a - b).abs_diff_eq(0.105 * V::X, 1e-9));
        for (x, y) in [a, b].into_iter().zip(s) {
            assert!((0.053..=0.599).contains(&x.distance(y)));
        }
    }
    Ok(())
}
#[test]
fn extension_transports_a_reversed_bend_hint() -> Result<()> {
    let hand = 0.595 * V::Z;
    let hint: Vec<V> = (-12_i32..=12)
        .map(|i| hand / 2. + 0.05 * f64::from(i.signum()) * V::X)
        .collect();
    let fit = limb(
        &[V::ZERO; 25],
        &hint,
        &[hand; 25],
        UPPER,
        LOWER,
        &[V::X; 25],
    )?;
    for &[a, b, n] in &fit {
        assert!((a + b).abs_diff_eq(hand, 1e-12));
        assert!((n.length() - 1.).abs() < 1e-12);
    }
    assert!(fit.windows(2).all(|v| v[0][2].dot(v[1][2]) > 0.));
    Ok(())
}
#[test]
fn foot_direction_is_continuous_through_vertical() -> Result<()> {
    let mut points = [example(48)[20]; 24];
    for (i, p) in points.iter_mut().enumerate() {
        let z = if (5..19).contains(&i) {
            0.02 - 0.04 * (i - 5) as f64 / 13.
        } else {
            0.08
        };
        p[31] = p[29] + V::new(0., -0.1, z);
    }
    let (roots, world) = orientations(&points)?;
    assert!(world
        .windows(2)
        .all(|v| v[0][15].z_axis.dot(v[1][15].z_axis) > 0.90));
    for ((p, r), w) in points.iter().zip(roots).zip(&world) {
        assert!(positions(r, w)[15].abs_diff_eq(p[27], 1e-8));
        assert!(r.abs_diff_eq((p[23] + p[24]) / 2., 1e-8));
    }
    Ok(())
}
#[test]
fn straight_arms_preserve_wrist_pair_and_bone_lengths() -> Result<()> {
    let mut points = example(48);
    for (i, p) in points.iter_mut().enumerate() {
        for j in 0..2 {
            p[15 + j].y -= 0.4 * (PI * i as f64 / 47.).sin();
            p[13 + j] = (p[11 + j] + p[15 + j]) / 2.;
        }
    }
    let (roots, world) = orientations(&points)?;
    assert!(world
        .iter()
        .flatten()
        .all(|m| (m.determinant() - 1.).abs() < 1e-8));
    for j in [8, 12] {
        let r = |w: &World| Q::from_mat3(&(w[j - 1].transpose() * w[j]));
        assert!(world
            .windows(2)
            .all(|v| r(&v[0]).angle_between(r(&v[1])).to_degrees() < 35.));
    }
    let mut err = 0_f64;
    for ((p, r), w) in points.iter().zip(roots).zip(&world) {
        let x = positions(r, w);
        assert!((x[8] - x[12]).abs_diff_eq(p[15] - p[16], 1e-8));
        err = err.max(p[15].distance(x[8])).max(p[16].distance(x[12]));
        for (j, len) in [(7, UPPER), (8, LOWER), (11, UPPER), (12, LOWER)] {
            assert!((x[j].distance(x[j - 1]) - len).abs() < 1e-9);
        }
    }
    assert!(err > 0.03);
    Ok(())
}
#[test]
fn malformed_clips_are_rejected() {
    for (p, fps) in [
        (example(1), 30.),
        (example(48), 0.),
        (vec![[V::ZERO; 33]; 3], 30.),
        (vec![[V::NAN; 33]; 3], 30.),
    ] {
        assert!(export_clip(&p, fps, Path::new("unused")).is_err())
    }
}

#[test]
fn reconstruct_bvh_and_usd_independently() -> Result<()> {
    let points = example(48);
    let (roots, world) = orientations(&points)?;
    let local: Vec<_> = world.iter().map(local).collect();
    let xyz: Vec<_> = world
        .iter()
        .zip(&roots)
        .map(|(w, &r)| positions(r, w))
        .collect();
    let bvh = output::bvh(&roots, &local, 29.97);
    let src = output::stage(29.97, &world, &xyz, &local, &roots)?;
    let frames = read_body_range(&src, 0, 48)?;
    let (header, body) = bvh.split_once("MOTION\n").unwrap();
    let mut parents = vec![];
    let mut stack = vec![];
    let mut offsets = vec![];
    for line in header.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        match fields[0] {
            "ROOT" | "JOINT" => {
                assert_eq!(NAMES[parents.len()], fields[1]);
                stack.push(parents.len());
                parents.push(stack.iter().rev().nth(1).copied().unwrap_or(0));
            }
            "End" => stack.push(usize::MAX),
            "}" => {
                stack.pop();
            }
            "OFFSET" if stack.last() != Some(&usize::MAX) => {
                offsets.push(0.01 * V::from_array(from_fn(|j| fields[j + 1].parse().unwrap())))
            }
            "CHANNELS" => assert!(line.ends_with("Zrotation Xrotation Yrotation")),
            _ => {}
        }
    }
    assert_eq!(parents.len(), 21);
    assert_eq!(offsets[0], V::ZERO);
    let mut lines = body.lines();
    assert_eq!(lines.next(), Some("Frames: 48"));
    let dt: f64 = lines
        .next()
        .unwrap()
        .split_whitespace()
        .last()
        .unwrap()
        .parse()
        .unwrap();
    assert!((dt - 1. / 29.97).abs() < 1e-10);
    for (i, row) in lines.enumerate() {
        let raw: Vec<f64> = row.split_whitespace().map(|a| a.parse().unwrap()).collect();
        assert_eq!(raw.len(), 66);
        let mut xyz = [V::from_slice(&raw) * 0.01; 21];
        let mut world = [M::IDENTITY; 21];
        let usd = fk(&frames[i]);
        for (j, v) in raw[3..].as_chunks::<3>().0.iter().enumerate() {
            let [z, x, y] = v.map(f64::to_radians);
            let p = parents[j];
            world[j] =
                world[p] * M::from_rotation_z(z) * M::from_rotation_x(x) * M::from_rotation_y(y);
            if j > 0 {
                xyz[j] = xyz[p] + world[p] * offsets[j];
            }
            assert!(xyz[j].abs_diff_eq(usd[j].p, 1e-6));
            assert!(world[j].abs_diff_eq(M::from_quat(usd[j].q), 1e-6));
            if i > 0 {
                assert!(frames[i - 1][j].q.dot(frames[i][j].q) >= 0.);
            }
        }
        for (j, k) in [(8, 15), (12, 16)] {
            assert!(xyz[j].abs_diff_eq(points[i][k], 1e-7));
        }
    }
    #[cfg(target_os = "macos")]
    {
        let dir = tempfile::tempdir().map_err(error)?;
        let report = export_clip(&points, 29.97, &dir.path().join("swing.v2"))?;
        assert!(dir.path().join("swing.v2.bvh").exists());
        assert!(
            number(&report["wrist_travel_m"])? > 0.55 && number(&report["root_travel_m"])? > 0.1
        );
        for (name, limit) in [
            ("max_bone_error_m", 1e-10),
            ("max_joint_step_deg", 25.),
            ("ankle_rmse_m", 1e-6),
            ("wrist_rmse_m", 1e-6),
        ] {
            assert!(number(&report[name])? < limit, "{report}");
        }
        let round_trip = crate::pilot::tool::usdcat(&dir.path().join("swing.v2.usdc"), None)?;
        let decoded = read_body_range(&round_trip, 0, 48)?;
        for (a, b) in decoded.iter().zip(&frames) {
            for (x, y) in fk(a).iter().zip(fk(b)) {
                assert!(x.p.abs_diff_eq(y.p, 1e-6));
            }
        }
    }
    Ok(())
}
