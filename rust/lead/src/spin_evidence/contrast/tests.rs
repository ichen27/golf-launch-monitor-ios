use super::*;

fn camera(yaw: f64) -> BurstCamera {
    let (s, c) = 20_f64.to_radians().sin_cos();
    let (sy, cy) = yaw.to_radians().sin_cos();
    let up = V::new(0., c, -s);
    let target = V::new(sy, cy * s, cy * c);
    BurstCamera::new(
        700.,
        M::from_cols(target, up.cross(target), up),
        0.9,
        0.002,
        0.,
    )
    .unwrap()
}

#[test]
fn inverted_contrast_and_missing_frames_preserve_actual_timing() -> Result<()> {
    let eye = V::new(-2., -0.6, 0.9);
    let front = (V::new(0.5, 0., 0.42) - eye).normalize();
    let right = V::Z.cross(front).normalize();
    let m = M::from_cols(right, front.cross(right), front).transpose();
    let camera = BurstCamera::new(705., m, eye.z, 0.004, 0.)?;
    let project = |p: V| {
        let xyz = m * (V::Z * RADIUS + p - eye);
        CENTER + FLIP * xyz.truncate() * camera.focal / xyz.z
    };
    let origin = project(V::ZERO);
    let times: Vec<_> = (0..15)
        .filter(|&k| k != 4 && k != 9)
        .map(|k| k as f64 / 240.)
        .collect();
    let mut frames = vec![];
    for &time in &times {
        let mut dt = time;
        let mut pt = origin;
        for _ in 0..6 {
            let a = (dt - 0.002).max(0.);
            pt = project(V::new(43., 2., 14.) * a + V::new(-5., 0., -2.) * (a * a));
            dt = time + camera.readout * ((pt.y + 0.5) / 540. - 0.5);
        }
        let (contrast, green) = if time < 0.028 {
            (90., 190.)
        } else {
            (-90., 48.)
        };
        frames.push(vec![
            [pt.x, pt.y, 10., 13., contrast, green, 23.],
            [origin.x, origin.y, 10., 10., 70., 170., 23.],
        ]);
    }
    let path = link(&frames, &times, origin)?;
    assert!(path.len() >= 9 && path.last().unwrap()[5] < 0.);
    let result = estimate(camera, origin, &path, &times).ok_or("missing known launch")?;
    for (a, b) in result.iter().zip([101.26, 18.02, 2.66]) {
        assert!((a - b).abs() <= 1.);
    }
    assert!((result[3] - 0.002).abs() <= 0.0003);
    let uncal = estimate(
        BurstCamera {
            readout: 0.,
            ..camera
        },
        origin,
        &path,
        &times,
    )
    .unwrap();
    assert!((uncal[0] - 101.26).abs() > 3.);
    let report = profile(camera, origin, &path, &times);
    assert_eq!(report.as_array().unwrap().len(), 19);
    assert_eq!(report[9]["ms"], 0.);
    assert_eq!(report[9]["launch"], json!(uncal));
    assert_eq!(report[0]["ms"], -1000. / 240.);
    assert_eq!(report[18]["ms"], 1000. / 240.);
    assert_eq!(camera.readout, 0.004);
    Ok(())
}

#[test]
fn empty_track_and_bad_windows_abstain() -> Result<()> {
    let times: Vec<_> = (0..110).map(|x| x as f64 / 240.).collect();
    assert!(link(&vec![vec![]; 9], &times[..9], CENTER)?.is_empty());
    assert!(link(&[vec![], vec![]], &[1., 1.], CENTER).is_err());
    assert!(BurstCamera::new(500., M::IDENTITY, 0.9, 1., 0.).is_err());
    assert!(BurstCamera::neutral(500., V::Z, 0.9, 0., 0.).is_err());
    assert!(estimate(camera(0.), CENTER, &[], &[]).is_none());
    let empty = Observation {
        first: vec![],
        resting: vec![],
        track: vec![],
        times: vec![],
    };
    assert_eq!(replay(&empty, camera(0.), CENTER, None, true)?, Value::Null);
    for invalid in [
        vec![0.; 110],
        times[..50].to_vec(),
        times.iter().map(|t| 2. * t).collect(),
    ] {
        assert!(observe(Path::new("absent.mov"), &invalid, CENTER, 90, None).is_err());
    }
    assert!(observe(
        Path::new("absent.mov"),
        &times,
        CENTER,
        90,
        Some([200, 0, 180, 180])
    )
    .is_err());
    Ok(())
}

#[test]
fn both_polarities_at_native_and_analysis_resolution() -> Result<()> {
    for s in [1, 2] {
        let w = 90 * s;
        let background = vec![140; w * w * 3];
        let mut frame = background.clone();
        for (i, pixel) in frame.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            for (x, v) in [(25, 235), (65, 30)] {
                if (i % w).abs_diff(x * s).pow(2) + (i / w).abs_diff(30 * s).pow(2) < (6 * s).pow(2)
                {
                    pixel.fill(v);
                }
            }
        }
        let blobs = candidates(
            Bgr::new(&frame, w, w)?,
            Bgr::new(&background, w, w)?,
            s,
            P::ZERO,
        )?;
        for (x, sign) in [(25., 1.), (65., -1.)] {
            assert!(blobs
                .iter()
                .any(|row| (row[0] - x).abs() < 1. && row[4] * sign > 0.));
        }
    }
    Ok(())
}

fn image(s: usize, f: impl Fn(usize, usize) -> u8) -> Vec<u8> {
    (0..960 * 540 * s * s)
        .flat_map(|i| [f(i / s % 960, i / (960 * s * s)); 3])
        .collect()
}

#[test]
fn align_level_hem_ignores_moving_content_and_preserves_timing() -> Result<()> {
    let pixels = image(1, |x, y| {
        if y >= 252 || (410..455).contains(&x) {
            0
        } else if y < 245 && (300..550).contains(&x) {
            255
        } else {
            190
        }
    });
    let frame = Bgr::frame(&pixels)?;
    let base = camera(-7.);
    let aligned = align_screen(base, frame, [P::new(135., 257.), P::new(815., 248.)])?;
    assert!(aligned.rotation.abs_diff_eq(camera(0.).rotation, 1e-6));
    assert!(aligned.rotation.x_axis.dot(base.rotation.y_axis) > 0.);
    assert_eq!(
        (aligned.height, aligned.readout),
        (base.height, base.readout)
    );
    for y in [415., 539.] {
        assert!(
            align_screen(base, frame, [P::new(115., 250_f64.max(y)), P::new(815., y)]).is_err()
        );
    }
    Ok(())
}

#[test]
fn stationary_sphere_and_missing_ball() -> Result<()> {
    let mut data = vec![0; 1920 * 1080 * 3];
    for y in 500..580 {
        for x in 920..1000 {
            let l = 220. * (15.5 - (x as f64 - 959.5).hypot(y as f64 - 539.5)).clamp(0., 1.);
            let i = (y * 1920 + x) * 3;
            data[i..i + 3].fill(l as u8);
        }
    }
    let cam = camera(0.);
    let (corrected, point) = ball_height(cam, &[Bgr::frame(&data)?; 2], P::new(479., 269.), 7.)?;
    assert!(point.distance(CENTER) < 0.1);
    let distance = RADIUS * (2. * cam.focal).hypot(15.) / 15.;
    assert!((corrected.height - (RADIUS + distance * 20_f64.to_radians().sin())).abs() < 0.01);
    assert_eq!(corrected.rotation, cam.rotation);
    data.fill(0);
    let frame = Bgr::frame(&data)?;
    assert!(ball_height(cam, &[], CENTER, 7.).is_err());
    assert!(ball_height(cam, &[frame], P::ZERO, 7.).is_err());
    assert!(ball_height(cam, &[frame], CENTER, 7.).is_err());
    assert!(ball_height(cam, &[Bgr::frame(&data[..960 * 540 * 3])?], CENTER, 7.).is_err());
    Ok(())
}

#[test]
fn screen_search_rejects_foreground_and_ambiguous_seams() -> Result<()> {
    let cam = camera(0.);
    let center = P::new(500., 315.);
    for scale in [1, 2] {
        let pixels = image(scale, |x, y| {
            if (335..475).contains(&y) {
                213
            } else if (415..462).contains(&x) {
                0
            } else if (105..903).contains(&x) && y < 230 {
                if y < 224 {
                    242
                } else {
                    105
                }
            } else {
                33
            }
        });
        let frame = Bgr::frame(&pixels)?;
        assert!(propose_screen(frame, center)?
            .iter()
            .all(|v| (v.y - 230.).abs() < 2.));
        let target = heading(frame, cam, center).ok_or("missing level hem")?;
        assert!(V::from_array(target).distance(cam.rotation.x_axis) <= 1e-5);
    }
    let pixels = image(1, |_, y| {
        if y < 310 && !(180..230).contains(&y) {
            172
        } else {
            0
        }
    });
    let frame = Bgr::frame(&pixels)?;
    assert!(propose_screen(frame, P::new(400., 410.))
        .unwrap_err()
        .contains("competing"));
    for point in [P::new(-1., 20.), P::NAN] {
        assert!(propose_screen(frame, point).is_err());
    }
    for limit in [0, 310] {
        let data = image(1, |_, y| if y < limit { 172 } else { 0 });
        assert!(heading(Bgr::frame(&data)?, cam, center).is_none());
    }
    let pixels = image(1, |x, y| {
        if (y as f64) < 210. + x as f64 * 0.08 {
            190
        } else {
            20
        }
    });
    let expected = cam.transverse(P::new(0., 210.), P::new(900., 282.))?.x_axis;
    let actual =
        heading(Bgr::frame(&pixels)?, cam, P::new(420., 360.)).ok_or("missing angled hem")?;
    assert!(expected.distance(V::from_array(actual)) < 0.004);
    Ok(())
}

#[test]
fn separate_projected_slopes_with_gaps_and_outliers() -> Result<()> {
    use rotation::{rotation, Edge};
    let mut rows: Vec<_> = [-15., -7., -3., 3., 7., 11.]
        .into_iter()
        .map(|v| Edge {
            seconds: v / 1000.,
            x: 0.,
            y: 0.,
            angle: 3. + if v < 0. { 0.25 } else { -0.75 } * v,
            score: 12.,
        })
        .collect();
    rows.insert(
        3,
        Edge {
            seconds: -0.001,
            x: 0.,
            y: 0.,
            angle: 34.,
            score: 90.,
        },
    );
    rows.push(Edge {
        seconds: 0.015,
        x: 0.,
        y: 0.,
        angle: 21.,
        score: 1.,
    });
    let cue = rotation(&rows)?.unwrap();
    assert!((cue.change() + 1.).abs() < 1e-10 && (cue.excess() + 8.).abs() < 1e-10);
    assert!(rotation(&rows[..5])?.is_none());
    rows.push(*rows.last().unwrap());
    assert!(rotation(&rows).is_err());
    rows.pop();
    rows[1].angle = 32.;
    assert!(rotation(&rows)?.is_none());
    Ok(())
}

#[test]
fn moving_ridge_and_contact_intercepts_need_both_sides() -> Result<()> {
    let mut camera = camera(0.);
    camera.readout = 0.;
    let config = json!({"focal":700.,"rotation":camera.rotation.to_cols_array_2d(),"height_above_tee":0.9,"readout":0,"k1":0.01});
    assert!(rotation::replay(Path::new("absent.mov"), &config)
        .err()
        .unwrap()
        .contains("undistorted"));
    let times: Vec<_> = (-3..=3).map(|j| j as f64 / 240.).collect();
    let origin = P::new(745., 310.);
    let mut images = vec![];
    for &t in &times {
        let (point, scale, _) = rotation::arc(camera, CENTER, t, 80., false)?;
        let angle = (6. + t * 1000. * if t < 0. { 0.25 } else { -0.75 }).to_radians();
        let (s, c) = angle.sin_cos();
        images.push(
            (0..440 * 460)
                .map(|i| {
                    let d = P::new((i % 440) as f64, (i / 440) as f64) + origin - point;
                    if (d.x * c + d.y * s).abs() < 0.035 * scale
                        && (d.y * c - d.x * s).abs() < 0.004 * scale
                    {
                        245
                    } else {
                        85
                    }
                })
                .collect(),
        );
    }
    let bg = vec![85; 440 * 460];
    let mut burst = rotation::Burst {
        camera,
        ball: CENTER,
        times,
        origin,
        images,
        width: 440,
        height: 460,
    };
    let points = rotation::track(&burst, &bg, 80., false)?;
    assert_eq!(points.len(), 6);
    let r = rotation::rotation(&points)?.ok_or("missing projected motion")?;
    assert!((r.change() + 1.).abs() < 0.25, "change {}", r.change());
    burst.images.fill(bg.clone());
    assert!(rotation::track(&burst, &bg, 80., false)?.is_empty());
    assert!(motion::motion(&burst, 80., false)?.is_none());
    burst.times.reverse();
    assert!(rotation::track(&burst, &bg, 80., false).is_err());
    burst.times.fill(0.);
    assert!(motion::motion(&burst, 80., false).is_err());
    let mut rows = [-0.011, -0.006, 0.004, 0.01].map(|t| [t, 3. + 200. * t, 4. - 300. * t]);
    for (actual, expected) in motion::intercepts(&rows)
        .unwrap()
        .into_iter()
        .zip([3., 4., 3., 4.])
    {
        assert!((actual - expected).abs() < 1e-9);
    }
    assert!(motion::intercepts(&rows[..3]).is_none());
    rows[3] = [0.005, 1., 1.];
    assert!(motion::intercepts(&rows).is_none());
    Ok(())
}

fn club_camera() -> BurstCamera {
    BurstCamera {
        focal: 690.,
        readout: 0.004,
        ..camera(30.)
    }
}

#[test]
fn contact_anchor_and_rolling_scan_on_both_sides_of_impact() -> Result<()> {
    let cam = club_camera();
    let mut ctx = pose::setup(cam, CENTER, [108., 20., 1.], 84., false, 1.)?;
    let mut q = ctx.prior;
    q[11..14].copy_from_slice(&[7., -11., 23.]);
    let times = [-0.012, -0.00008, 0.00012, 0.011];
    let n = ctx.points.len();
    for readout in [-0.004, 0., 0.004] {
        let c = BurstCamera { readout, ..cam };
        let pixels = pose::project(c, &ctx, &times, &q);
        for k in [0, 22, 48, n - 1] {
            let mut t = times;
            for _ in 0..8 {
                let uv = pose::forward(c, &ctx, &t, &q);
                t = from_fn(|j| times[j] + readout * ((uv[j * n + k].y + 0.5) / 1080. - 0.5));
            }
            let uv = pose::forward(c, &ctx, &t, &q);
            for i in 0..times.len() {
                assert!((pixels[i * n + k] - uv[i * n + k]).abs().max_element() < 0.04);
            }
        }
    }
    q[0] = 0.015;
    q[1] = -0.006;
    q[4] = 8.;
    let center = V::new(RADIUS, q[0], q[1]);
    ctx.points = vec![center, V::ZERO];
    let uv = pose::forward(cam, &ctx, &[0.], &q);
    let zero = P::new(959.5, 539.5);
    assert!(uv[0].distance(zero) < 1e-9);
    let orient = glam::DQuat::from_euler(
        glam::EulerRot::ZYX,
        q[2].to_radians(),
        -q[3].to_radians(),
        q[4].to_radians(),
    );
    let pos = ctx.ball - cam.rotation * (orient * center);
    assert!(uv[1].distance(zero + pos.truncate() / pos.z * FLIP * 1380.) < 1e-9);
    Ok(())
}

#[test]
fn rigid_pose_abstains_without_moving_landmarks_before_and_after_contact() -> Result<()> {
    let camera = club_camera();
    let launch = [108., 20., 1.];
    let ctx = pose::setup(camera, CENTER, launch, 84., false, 1.)?;
    let times: Vec<_> = (-4..=4).map(|i| i as f64 / 240.).collect();
    let origin = P::new(500., 250.);
    let pixels = pose::project(camera, &ctx, &times, &ctx.prior);
    let mut images = vec![];
    for coordinates in pixels.chunks_exact(ctx.points.len()) {
        let mut frame = vec![115; 560 * 920];
        for (part, color, r) in [
            (2, 30, 7_i32),
            (3, 37, 4),
            (4, 25, 4),
            (1, 38, 3),
            (0, 251, 3),
        ] {
            for (&pixel, &k) in coordinates.iter().zip(&ctx.parts) {
                if part != k {
                    continue;
                }
                let p = pixel - origin;
                for y in -r..=r {
                    for x in -r..=r {
                        if x * x + y * y > r * r {
                            continue;
                        }
                        let i = x + p.x.round_ties_even() as i32;
                        let j = y + p.y.round_ties_even() as i32;
                        if (0..920).contains(&i) && (0..560).contains(&j) {
                            frame[(j * 920 + i) as usize] = color;
                        }
                    }
                }
            }
        }
        images.push(frame);
    }
    let mut burst = rotation::Burst {
        camera,
        ball: CENTER,
        times,
        origin,
        images,
        width: 920,
        height: 560,
    };
    let run = |burst: &rotation::Burst, options| pose::fit(burst, launch, 84., false, options);
    let p = run(&burst, Default::default())?.ok_or("missing known iron landmarks")?;
    assert!(p.parameters[0].abs() < 0.006, "offset {}", p.parameters[0]);
    assert!(run(
        &burst,
        pose::Options {
            scale: 0.,
            ..Default::default()
        }
    )
    .is_err());
    assert!(run(
        &burst,
        pose::Options {
            only: Some([false; 5]),
            ..Default::default()
        }
    )
    .is_err());
    burst.times.reverse();
    assert!(run(&burst, Default::default()).is_err());
    burst.times.reverse();
    for sign in [-1., 1.] {
        let original = burst.images.clone();
        for (frame, &t) in burst.images.iter_mut().zip(&burst.times) {
            if sign * t > 0. {
                frame.fill(115);
            }
        }
        assert!(run(&burst, Default::default())?.is_none());
        burst.images = original;
    }
    burst.images.truncate(5);
    burst.times.truncate(5);
    assert!(run(&burst, Default::default())?.is_none());
    for frame in &mut burst.images {
        frame.truncate(320 * 560);
    }
    burst.width = 320;
    assert!(run(&burst, Default::default())
        .err()
        .unwrap()
        .contains("crop"));
    Ok(())
}

#[test]
fn strict_gate_and_agreement_blend_do_not_mutate_originals() -> Result<()> {
    let settings = json!({"shot":{"grams":45.93}});
    let mut report = json!({"inputs_sha256":"abc","predictions":{"shot":[80.,14.,1.]},"details":{"shot":[9,0.02,0.59]}});
    let mut base = json!({"inputs_sha256":"abc","predictions":{"shot":null}});
    let read = |r: &Value, b: &Value, policy: &str| -> Result<Value> {
        Ok(benchmark::combine(r, b, &settings, policy)?["predictions"]["shot"].clone())
    };
    assert_eq!(
        read(&report, &base, "gated")?,
        report["predictions"]["shot"]
    );
    for (count, residual) in [
        (8, json!(0.01)),
        (9, json!(0.6)),
        (10, Value::Null),
        (12, json!(-1)),
    ] {
        let mut invalid = report.clone();
        invalid["details"]["shot"] = json!([count, 0.02, residual]);
        for policy in ["gated", "blend"] {
            assert_eq!(read(&invalid, &base, policy)?, Value::Null);
        }
        assert_eq!(
            read(&invalid, &base, "fallback")?,
            report["predictions"]["shot"]
        );
    }
    assert!(base["predictions"]["shot"].is_null());
    let foam = json!({"shot":{"grams":13}});
    assert!(benchmark::combine(&report, &base, &foam, "blend")?["predictions"]["shot"].is_null());
    let original = json!([83., 12.5, -0.5]);
    base["predictions"]["shot"] = original.clone();
    assert_eq!(read(&report, &base, "gated")?, original);
    assert_eq!(
        read(&report, &base, "blend")?,
        json!([82.25, 12.875, -0.125])
    );
    assert_eq!(base["predictions"]["shot"], original);
    report["predictions"]["shot"][2] = json!(1.01);
    assert_eq!(read(&report, &base, "blend")?, original);
    report["predictions"]["shot"] = Value::Null;
    assert_eq!(read(&report, &base, "blend")?, original);
    report["details"] = json!({});
    assert!(read(&report, &base, "gated").is_err());
    assert!(read(&report, &base, "typo").is_err());
    base["inputs_sha256"] = json!("different");
    assert!(read(&report, &base, "fallback").is_err());
    Ok(())
}

#[test]
fn headings_are_level_and_misses_remain_in_denominator() -> Result<()> {
    let cfg = json!({"eye":[-2.1,0.5,0.9],"aim":[0.6,0.1,0.4],"focal":700});
    let settings = json!({"a":{"camera":cfg},"b":{"camera":cfg}});
    let label = json!({"environment":"indoor","group":"foam"});
    let labels = json!({"a":label,"b":label});
    let c = benchmark::geometry(&cfg)?.calibration;
    let (s, co) = (-1.2_f64).to_radians().sin_cos();
    let vectors = json!({"a":null,"b":(c.rotation*V::new(co,s,0.)).to_array()});
    let report = benchmark::score(&vectors, &settings, &labels)?;
    let p = &report["indoor_foam"];
    assert_eq!(p["clips"], 2);
    assert_eq!(p["reads"], 1);
    assert_eq!(p["within_1_5"], 1);
    assert!((p["mean_deg"].as_f64().unwrap() - 1.2).abs() < 1e-9);
    for bad in [
        json!({"a":null}),
        json!({"a":null,"b":[0.,0.,0.]}),
        json!({"a":null,"b":c.rotation.z_axis.to_array()}),
    ] {
        assert!(benchmark::score(&bad, &settings, &labels).is_err());
    }
    Ok(())
}
