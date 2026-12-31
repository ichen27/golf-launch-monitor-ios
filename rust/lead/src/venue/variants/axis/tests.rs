use super::*;
use crate::{
    npz::{Reader, Writer},
    pilot::tool::Tool,
};
use std::path::PathBuf;

fn sample() -> (Vec<f64>, Vec<Body>) {
    let t = (-160..=130).map(|i| i as f64 / 100.).collect::<Vec<_>>();
    let p = t
        .iter()
        .map(|&v| {
            let mut row: Body = from_fn(|i| V::Y * (0.02 * i as f64 + 0.9));
            row[3] = V::new(-0.2, 0.083, 0.);
            row[6] = V::new(0.2, 0.083, 0.);
            let x = if v < -0.3 {
                -0.5 * ((v + 1.2) / 0.9).max(0.)
            } else {
                ((v - 0.04) / 0.68).min(0.5)
            };
            let y = 0.8 + 0.65 * (-((v + 0.27) / 0.16).powi(2)).exp();
            row[16] = V::new(x, y, 0.);
            row[20] = row[16];
            row
        })
        .collect();
    (t, p)
}
#[test]
fn inertial_normalization_and_private_channels() -> Result<()> {
    let (t, p) = sample();
    let a = source::normalize(&t, &p)?;
    assert_eq!(a.time.len(), 593);
    assert_eq!(a.time[324], 0.);
    assert!((a.offset - 0.04).abs() < 1e-9 && (a.top + 0.31).abs() < 1e-9);
    for (j, height) in [(6, 1.26), (7, 1.28), (10, 1.18), (11, 1.20)] {
        assert!((a.xyz[0][j].y - height).abs() < 1e-9);
    }
    for (j, x) in [(16, 0.2), (20, -0.2)] {
        assert!(a.xyz[0][j].abs_diff_eq(V::new(x, 0., 0.155), 1e-9));
    }
    let rotated = p
        .iter()
        .map(|frame| frame.map(|v| M::from_rotation_y(-0.8) * v + V::new(1.7, -0.9, 0.2)))
        .collect::<Vec<_>>();
    let b = source::normalize(&t, &rotated)?;
    assert!(a
        .xyz
        .iter()
        .flatten()
        .zip(b.xyz.iter().flatten())
        .all(|(v, u)| v.abs_diff_eq(*u, 1e-8)));
    let temp = tempfile::tempdir()?;
    let src = temp.path().join("src.npz");
    let dst = temp.path().join("normalized.npz");
    let mut file = Writer::create(&src)?;
    file.float_array("time_s", &[t.len()], &t)?;
    file.float_array(
        "joints_m",
        &[p.len(), 21, 3],
        &p.iter()
            .flatten()
            .flat_map(|v| v.to_array())
            .collect::<Vec<_>>(),
    )?;
    file.string("extra", "omit")?;
    file.finish()?;
    source::prepare(&src, &dst)?;
    assert!(Reader::open(&dst)?.keys_exact(&["t", "xyz", "top_s", "hand_offset_s"]));
    assert!(source::prepare(&src, &src).is_err());
    Ok(())
}

#[test]
fn reject_gaps_ambiguous_clock_and_incomplete_tracks() {
    let (mut t, mut p) = sample();
    assert!(source::normalize(&t[50..], &p[50..]).is_err());
    assert!(source::normalize(&t, &p[..p.len() - 1]).is_err());
    t.swap(30, 31);
    assert!(source::normalize(&t, &p).is_err());
    t.swap(30, 31);
    let mut clipped = p.clone();
    for row in &mut clipped {
        row[6].x = 20.;
    }
    assert!(source::normalize(&t, &clipped).is_err());
    let mut truncated = t.clone();
    truncated.drain(148..158);
    clipped.drain(148..158);
    assert!(source::normalize(&truncated, &clipped)
        .unwrap_err()
        .to_string()
        .contains("gap"));
    for row in &mut p {
        row[16].y = 0.8;
        row[20].y = 0.8;
    }
    assert!(source::normalize(&t, &p)
        .unwrap_err()
        .to_string()
        .contains("apex"));
    for row in &mut p {
        row[16].x = 0.;
        row[20].x = 0.;
    }
    assert!(source::normalize(&t, &p)
        .unwrap_err()
        .to_string()
        .contains("crossing"));
    p[0][1].z = f64::NAN;
    assert!(source::normalize(&t, &p).is_err());
    assert!(solve(&t, &p, &[V::ZERO]).is_err());
}

#[test]
fn shaft_wrap_ordered_markers_and_square_pelvis() -> Result<()> {
    let t = (-324..=268).map(|i| i as f64 / FPS).collect::<Vec<_>>();
    let (axes, phase) = shaft_frame(&t)?;
    for a in &axes {
        assert!((*a * a.transpose()).abs_diff_eq(M::IDENTITY, 1e-12));
        assert!((a.determinant() - 1.).abs() < 1e-12);
    }
    for pair in axes.windows(2) {
        assert!(
            (pair[0] - pair[1])
                .to_cols_array()
                .iter()
                .map(|x| x * x)
                .sum::<f64>()
                .sqrt()
                < 0.3
        );
    }
    for (ms, expected) in [
        (-867., 151.),
        (-300., 45.),
        (400., 180.),
        (567., 270.),
        (800., 347.),
        (1100., 351.),
    ] {
        let k = (ms * FPS / 1000.).round() as isize + 324;
        let shaft = -axes[k as usize].z_axis;
        assert!((shaft.y.atan2(shaft.x).to_degrees().rem_euclid(360.) - expected).abs() < 8.);
    }
    assert!(phase[592] > 390. && axes[592].z_axis.x < -0.5 && axes[592].z_axis.y > 0.);
    let mut body = vec![[V::ZERO; 21]; t.len()];
    for (i, pose) in body.iter_mut().enumerate() {
        pose[13] = line(if i < 70 {
            0.
        } else if i < 260 {
            -53.
        } else if i < 410 {
            49.
        } else {
            137.
        }) * 0.2;
        pose[6].x = 0.39;
        pose[8].y = (i as f64 - 180.) * (i as f64 - 285.) * (i as f64 - 376.);
    }
    let (_, r) = torso(&t, &body)?;
    let hip = turn(&r.iter().map(|row| row[0].x_axis).collect::<Vec<_>>());
    for (k, target) in [(210, -53.), (324, 49.), (592, 137.)] {
        assert!((hip[k] - target).abs() < 0.2);
    }
    let swing = Swing {
        axes,
        phase,
        body,
        world: r,
        grip: vec![],
    };
    let events = swing.landmarks()?;
    assert_eq!(events[6], 324);
    assert!((t[events[3]] + 0.3).abs() < 0.02);
    for i in [1, 5, 7] {
        assert!(swing.axes[events[i]].z_axis.y.abs() < 0.04);
    }
    let n = V::new(0.91, 0.38, 0.03).normalize();
    let center = V::new(0., 0.012, 0.71);
    let ball = ball_center(center, n)?;
    assert_eq!(ball.y, RADIUS);
    assert!(((ball - center).dot(n) - RADIUS).abs() < 1e-10 && ball.x > center.x);
    Ok(())
}

#[test]
#[ignore = "requires DIMPLE_BODY, DIMPLE_IRON and native OpenUSD"]
fn reconstructed_iron_matches_exported_pose_and_launch() -> Result<()> {
    let input = PathBuf::from(std::env::var_os("DIMPLE_BODY").ok_or("missing DIMPLE_BODY")?);
    let reference = PathBuf::from(std::env::var_os("DIMPLE_IRON").ok_or("missing DIMPLE_IRON")?);
    let tmp = tempfile::tempdir()?;
    let dest = tmp.path();
    let normalized = dest.join("normalized.npz");
    source::prepare(&input, &normalized)?;
    fs::create_dir(dest.join("assets"))?;
    for name in ["assets/blue_R.usdc", "assets/7i_R.usdc"] {
        fs::copy(reference.join(name), dest.join(name))?;
    }
    let result = build(&normalized, dest)?;
    assert_eq!(result["events"], read(&reference.join("events.json"))?);
    assert_eq!(
        read(&dest.join("capture.json"))?,
        read(&reference.join("capture.json"))?
    );
    let shot = read(&reference.join("shot.json"))?;
    for channel in ["ball_m", "velocity_mps"] {
        let generated = point(&result["shot"][channel])?;
        let original = point(&shot[channel])?;
        assert!(
            generated.abs_diff_eq(original, 1e-7),
            "{channel} {generated} vs {original}"
        );
    }
    let path = |root: &Path| root.join("animated/Iron.usdc");
    let (p, r) = export::read_body(&path(dest))?;
    let (bp, br) = export::read_body(&path(&reference))?;
    let club = Tool::load(&path(dest))?;
    let base = Tool::load(&path(&reference))?;
    assert_eq!((p.len(), bp.len()), (593, 593));
    for i in 0..593 {
        for j in 0..21 {
            assert!(p[i][j].abs_diff_eq(bp[i][j], 3e-6), "position {i}/{j}");
            assert!(r[i][j].abs_diff_eq(br[i][j], 3e-6), "orientation {i}/{j}");
        }
        assert!(
            club.at(i as f64)?.abs_diff_eq(base.at(i as f64)?, 3e-6),
            "club pose {i}"
        );
    }
    Ok(())
}
