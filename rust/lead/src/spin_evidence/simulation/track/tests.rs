use super::*;
use crate::{
    launch::{Air, Shot},
    spin_evidence::dual::scene::Swing,
};

fn rear() -> Result<Lens> {
    Lens::new(V::new(-2.5, 0., 0.85), V::new(0., 0., 0.38), 900., 0., 0.)
}
fn simulate(
    cam: &Lens,
    shot: Shot,
    impact: f64,
    n: usize,
    detailed: bool,
) -> Result<Vec<Vec<Detection>>> {
    let swing = Swing::inferred(shot, Air::default(), false, detailed)?;
    Ok((0..n)
        .map(|i| {
            let t = (i as f64 - impact) / 240.;
            let mut now = t;
            let mut p = [0.; 3];
            for _ in 0..6 {
                p = cam.project(swing.ball(now));
                now = t + cam.camera.readout * ((p[1] + 0.5) / 540. - 0.5);
            }
            if p[0] < 960. {
                vec![[p[0], p[1], p[2], 0.99]]
            } else {
                vec![]
            }
        })
        .collect())
}
const SHOT: Shot = [135., 11., 3., 2600., 5.];
#[test]
fn pinhole_contact_and_misses() -> Result<()> {
    for shot in [
        SHOT,
        [99., 20., -3., 4700., -9.],
        [66., 33., 6., 6500., 14.],
    ] {
        let hit = Swing::inferred(shot, Air::default(), false, false)?;
        let pose = hit.pose(0.);
        assert!((pose.ball - pose.head - pose.face.x_axis * RADIUS).length() < 1e-9);
        assert_eq!(pose.ball, hit.ball(-0.01));
        assert!(hit.ball(0.01).x > 0.1);
        let miss = Swing::inferred(shot, Air::default(), true, false)?;
        assert!(miss.pose(0.).head.distance(pose.ball) > 0.1);
        assert_eq!(pose.ball, miss.ball(0.01));
    }
    let cam = rear()?;
    let [x, y, d] = cam.project(cam.aim);
    assert!((x - 479.5).abs() + (y - 269.5).abs() < 1e-8);
    assert!(d > 0. && cam.project(V::new(1., 0., 0.38))[2] < d);
    Ok(())
}
#[test]
fn wide_diagonal_and_side_motion_ignore_highlight() -> Result<()> {
    for degrees in [0_f64, 30., 60., 90.] {
        let a = degrees.to_radians();
        let cam = Lens::new(
            V::new(-2.5 * a.cos(), 2.5 * a.sin(), 0.3),
            V::new(0.72 * a.sin(), 0., 0.4),
            865.,
            -0.05,
            0.0025,
        )?;
        let mut det = simulate(&cam, [142., 13., 5., 2300., -7.], 6.25, 15, true)?;
        let [x, y, d, _] = det[0][0];
        det[5] = vec![[x - 63., y - 52., d, 0.98]];
        let (path, estimate) = measure(&cam, &det, true, 5.)?;
        let [s, a, b, t] = estimate.ok_or_else(|| format!("no launch at {degrees}"))?;
        assert!(path[0][0] >= 7.);
        assert!(
            (s - 142.).abs() < 3.
                && (a - 13.).abs() <= 1.5
                && (b - 5.).abs() <= 1.5
                && (t - 6.25).abs() <= 0.05
        );
    }
    Ok(())
}
#[test]
fn resting_clutter_and_incomplete_bursts_abstain() -> Result<()> {
    let cam = Lens::new(V::new(0., 2.5, 0.1), V::new(0.72, 0., 0.33), 865., 0., 0.)?;
    let [x, y, d] = cam.project(V::Z * 0.025);
    let items = vec![[x, y, d, 0.98], [x + 121., y - 20., 13., 0.97]];
    assert!(measure(&cam, &vec![items; 20], true, 5.)?.1.is_none());
    let cam = rear()?;
    let [x, y, d] = cam.project(V::Z * RADIUS);
    for frames in [vec![vec![[x, y, d, 1.]]; 30], vec![vec![]; 30]] {
        assert!(measure(&cam, &frames, false, 5.)?.1.is_none());
    }
    Ok(())
}
#[test]
fn late_track_and_fitted_impact_time() -> Result<()> {
    let cam = rear()?;
    let mut det = simulate(&cam, [52., 17., -2.5, 1800., 1.], 6.5, 22, false)?;
    det[6..15].fill(vec![]);
    let (path, y) = measure(&cam, &det, true, 10.)?;
    let y = y.ok_or("late track not recovered")?;
    assert_eq!(path[0][0], 15.);
    assert!((y[3] - 6.5).abs() < 0.25 && (y[0] - 52.).abs() < 3.);
    assert!(measure(&cam, &det, true, 0.).is_err());
    let mut det = simulate(&cam, SHOT, 9.4, 20, false)?;
    det[9].clear();
    det[13].clear();
    let (path, y) = measure(&cam, &det, false, 5.)?;
    let y = y.ok_or("incomplete rear measurement")?;
    assert!(path.len() >= 8);
    assert!((y[3] - 9.4).abs() < 0.1 && (y[0] - 135.).abs() < 5.);
    Ok(())
}
#[test]
fn capped_corrections_reject_invalid_paths_and_nonphysical_updates() -> Result<()> {
    let cam = Lens::new(V::new(-2., 1., 0.3), V::new(0.3, 0., 0.4), 850., 0., 0.002)?;
    let mut path: Vec<_> = (0..7)
        .map(|i| {
            let i = i as f64;
            [i + 6., 300. + 40. * i, 400. - 15. * i, 16. - i]
        })
        .collect();
    let y = [120., 15., -4., 5.2];
    let center = features(&cam, &path, y)?;
    let model = Adjustment {
        center,
        scale: [1.; 17],
        w1: [[0.; 16]; 17],
        b1: [0.; 16],
        w2: [[0.; 3]; 16],
        b2: [100., -100., 100.],
    };
    assert_eq!(model.adjust(center, y)?, [126., 14., -3., 5.2]);
    let low = [98., 0.2, 6., 5.];
    assert_eq!(model.adjust(center, low)?, low);
    assert!(features(&cam, &path[..4], y).is_err());
    path.reverse();
    assert!(features(&cam, &path, y).is_err());
    let rear = Rear::fit(&[[0.; 11]; 12], &[[3., 1., 0.]; 12])?;
    assert!(rear.correct(&[], None)?.is_none());
    assert_eq!(rear.correct(&path, Some(y))?, Some([123., 16., -4., 5.2]));
    assert!(Rear::fit(&[[0.; 11]; 11], &[[3., 1., 0.]; 11]).is_err());
    Ok(())
}
