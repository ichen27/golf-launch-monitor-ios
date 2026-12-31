use super::super::{CENTER, M};
use super::*;

fn synthetic(speed: f64) -> Result<(Burst, Vec<[f64; 4]>)> {
    let [pitch, yaw, tilt, attack] = [24_f64, 18., 57., -3.].map(f64::to_radians);
    let up = V::new(0., pitch.cos(), -pitch.sin());
    let forward = yaw.cos() * V::new(0., pitch.sin(), pitch.cos()) + V::X * yaw.sin();
    let camera = BurstCamera::new(
        690.,
        M::from_cols(forward, up.cross(forward), up),
        0.9,
        0.,
        0.,
    )?;
    let times: Vec<_> = (0..13).map(|i| (i as f64 - 5.6) / 240.).collect();
    let distance = (camera.height - 0.021335) / pitch.sin();
    let axis = V::new(attack.cos(), 0., attack.sin());
    let normal = axis
        .cross(V::new(0., -tilt.cos(), tilt.sin()).cross(axis))
        .normalize();
    let points = times
        .iter()
        .map(|&t| {
            let angle = t * (speed * 1609.344 / 3600.) / 1.5;
            let center = 1.5 * normal - V::X * 0.036;
            let p = center + 1.5 * (angle.sin() * axis - angle.cos() * normal);
            let v = camera.rotation * p + distance * V::Z;
            let xy = v.truncate() / v.z * P::new(1380., -1380.) + P::new(959.5, 539.5);
            [t, xy.x, xy.y, 0.03]
        })
        .collect();
    Ok((
        Burst {
            camera,
            times,
            origin: P::new(500., 240.),
            ball: CENTER,
            width: 940,
            height: 530,
            images: vec![vec![141; 940 * 530]; 13],
        },
        points,
    ))
}

#[test]
fn preserves_speed_and_rejects_inadequate_motion() -> Result<()> {
    for speed in [68., 80., 92.] {
        let (burst, p) = synthetic(speed)?;
        let report = fit_edges(burst.camera, burst.ball, &p[1..6])?;
        assert!((parse::<f64>(&report["clubSpeed"])? - speed).abs() < 0.20);
        assert!(parse::<f64>(&report["sensitivity_mph"])? > 1.);
    }
    let (b, p) = synthetic(80.)?;
    let fit = |p: &[[f64; 4]]| fit_edges(b.camera, b.ball, p);
    let mut data = p[1..6].to_vec();
    assert!(fit(&p).is_err());
    assert!(fit(&data[..3])?["clubSpeed"].is_null());
    data.reverse();
    assert!(fit(&data).is_err());
    data.reverse();
    data[2][1] += 100.;
    assert!(fit(&data)?["clubSpeed"].is_null());
    data.iter_mut().for_each(|v| v[3] = 0.);
    assert_eq!(fit(&data)?["reason"], "insufficient motion");
    Ok(())
}

#[test]
fn separates_timed_cavity_from_fixed_glints() -> Result<()> {
    let (mut burst, points) = synthetic(78.)?;
    for frame in &mut burst.images {
        for y in 230..235 {
            frame[y * 940 + 380..y * 940 + 400].fill(234);
        }
    }
    assert!(measure(&burst)?["clubSpeed"].is_null());
    for (frame, [t, x, y, _]) in burst.images.iter_mut().zip(points) {
        if t >= 0. {
            continue;
        }
        let x = (x - burst.origin.x).round_ties_even() as usize;
        let y = (y - burst.origin.y).round_ties_even() as usize;
        for i in y - 2..=y + 2 {
            for j in [x - 11, x + 11] {
                frame[i * 940 + j - 4..i * 940 + j + 5].fill(253);
            }
        }
    }
    let r = measure(&burst)?;
    assert_eq!(r["paired"], 5, "{r}");
    assert!((parse::<f64>(&r["clubSpeed"])? - 78.).abs() < 0.75);
    burst.camera.readout = 0.001;
    assert!(measure(&burst).unwrap_err().contains("mid-scan"));
    burst.camera.readout = 0.;
    burst.images.pop();
    assert!(measure(&burst).is_err());
    Ok(())
}

fn prepared() -> Result<(Burst, [f64; 3], Value)> {
    let up = V::new(0., 0.96, -0.28);
    let forward = V::new(0.28, 0.28 * 0.96, 0.96 * 0.96);
    let camera = BurstCamera::new(
        690.,
        M::from_cols(forward, up.cross(forward), up),
        0.9,
        0.,
        0.,
    )?;
    let burst = Burst {
        camera,
        times: (-5..=5).map(|i| i as f64 / 240.).collect(),
        origin: P::new(530., 340.),
        ball: P::new(479.5, 320.5),
        width: 920,
        height: 540,
        images: vec![vec![140; 920 * 540]; 11],
    };
    Ok((
        burst,
        [98., 17., 2.],
        json!({"club":"7 Iron","clubSpeed":78,"attack":-3,"face":1,"path":-1,"dynamicLoft":21,"side":0,"height":0}),
    ))
}

#[test]
fn invalid_or_poorly_supported_offsets() -> Result<()> {
    let (mut b, x, mut d) = prepared()?;
    assert!(refine(&b, [98., 17., f64::NAN], &d).is_err());
    d["club"] = json!("Driver");
    assert!(refine(&b, x, &d).is_err());
    d["club"] = json!("7 Iron");
    b.times[0] = 0.;
    assert!(refine(&b, x, &d).is_err());
    b.times = (-10..=0).map(|i| i as f64 / 240.).collect();
    assert!(refine(&b, x, &d)?.is_none());
    Ok(())
}

#[test]
fn opposite_side_drifts_do_not_bias_intercept() -> Result<()> {
    let truth = P::new(3., -4.);
    let mut rows = vec![];
    for i in -5..=5 {
        let t = i as f64 / 240.;
        let d = truth + t.min(0.) * P::new(40., -80.) + t.max(0.) * P::new(-60., 50.);
        for derivative in [P::X, -P::Y].into_iter().cycle().take(10) {
            rows.push(Edge {
                t,
                derivative,
                shift: derivative.dot(d),
                weight: 1.,
            });
        }
    }
    let (estimate, scale) = shift(&rows)?;
    assert!((estimate - truth).abs().max_element() < 0.2);
    assert!(scale.min_element() > 0. && scale.max_element() < 3.);
    Ok(())
}

// The extremes of all line segments crossing each scanline are the
// corresponding filled convex hull. Use only the blade and top lip.
fn shade(image: &mut [u8], w: usize, points: &[P]) {
    let mut bounds = vec![(w, 0); image.len() / w];
    for (i, &a) in points.iter().enumerate() {
        for &b in &points[i + 1..] {
            let steps = (a.y - b.y).abs() as usize;
            for k in 0..=steps {
                let p = a.lerp(b, k as f64 / steps.max(1) as f64).round();
                if p.y < 0. {
                    continue;
                }
                if let Some((left, right)) = bounds.get_mut(p.y as usize) {
                    *left = (*left).min(p.x as usize);
                    *right = (*right).max((p.x as usize + 1).min(w));
                }
            }
        }
    }
    for (line, (left, right)) in image.chunks_exact_mut(w).zip(bounds) {
        if left < right {
            line[left..right].fill(20);
        }
    }
}
#[test]
fn outline_needs_both_arrival_and_departure() -> Result<()> {
    let (mut burst, x, d) = prepared()?;
    let ctx = pose::setup(burst.camera, burst.ball, x, 78., false, 1.)?;
    let mut q = ctx.prior;
    q[..8].copy_from_slice(&[0.005, -0.005, 1., 21., 0., 78., -3., -1.]);
    let points = pose::project(burst.camera, &ctx, &burst.times, &q);
    for (frame, uv) in burst
        .images
        .iter_mut()
        .zip(points.chunks_exact(ctx.points.len()))
    {
        let blade: Vec<_> = uv
            .iter()
            .zip(&ctx.parts)
            .filter(|(_, k)| **k <= 1)
            .map(|(&p, _)| (p - burst.origin).round())
            .collect();
        shade(frame, burst.width, &blade);
    }
    let row = refine(&burst, x, &d)?.ok_or("missing offset estimate")?;
    assert!(parse::<f64>(&row["side"])? > 0. && parse::<f64>(&row["height"])? < 0.);
    assert!(parse::<usize>(&row["frames"])? >= 4);
    for i in [6, 0] {
        burst.images[i..].iter_mut().for_each(|x| x.fill(140));
        assert!(refine(&burst, x, &d)?.is_none());
    }
    Ok(())
}
