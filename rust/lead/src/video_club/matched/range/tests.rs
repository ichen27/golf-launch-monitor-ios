use super::*;
fn sample() -> Value {
    json!({"camera":{"eye":[-2,0.13,0.9],"focal":669,"width":960,"height":540,"matrix":[[0,1,0],[0,0,1],[1,0,0]],"fake_id":"private"},"phone":{"fps":240,"focal_px":669,"exposure_s":0.001},"other":"omit"})
}
fn shot() -> Value {
    json!({"impact":324,"fps":240,"ball_m":[0.03,0.021335,0.72],"velocity_mps":[36,12,2]})
}

#[test]
fn restricted_plan_and_ordered_sharp_bins() -> Result<()> {
    let plan = plan_for(&sample())?;
    assert_eq!(plan["camera"].as_object().unwrap().len(), 5);
    assert!(plan.get("other").is_none() && plan["camera"].get("fake_id").is_none());
    assert_eq!(
        plan["lights"].as_object().unwrap().len() * plan["shutter"].as_object().unwrap().len(),
        20
    );
    let mut bad = sample();
    bad["camera"]["matrix"][0][1] = json!(-1);
    assert!(plan_for(&bad).is_err());
    let mut bad = sample();
    bad["phone"]["exposure_s"] = json!(0.004);
    assert!(plan_for(&bad).is_err());
    let rows = requests(&plan, &shot(), false)?;
    assert_eq!(rows.len(), 200);
    assert_eq!(
        rows.iter().map(|v| &v.0).collect::<BTreeSet<_>>().len(),
        200
    );
    assert!(rows.windows(2).all(|p| p[0].1 < p[1].1));
    for (i, a) in rows.chunks(8).enumerate() {
        assert!((a.iter().map(|v| v.1).sum::<f64>() / 8. - 312. - i as f64).abs() < 1e-10)
    }
    assert_eq!(
        requests(&plan, &shot(), true)?
            .iter()
            .map(|v| v.1)
            .collect::<Vec<_>>(),
        [312., 324., 329.]
    );
    let mut wrong = plan.clone();
    wrong["offsets_s"] = json!(vec![0.; 8]);
    assert!(requests(&wrong, &shot(), false).is_err());
    let records: Vec<_> = rows
        .iter()
        .map(|(name, key)| json!({"light":"sun","sample":name,"key":key,"overview":false}))
        .collect();
    let capture = json!({"plan":plan,"shot":shot(),"renderer":"PathTracing","probe":false,"width":1920,"height":1080,"records":records});
    verify_capture(&plan, &capture, "sun")?;
    for (k, v) in [
        ("plan", json!({})),
        ("renderer", json!("RayTracedLighting")),
        ("probe", json!(true)),
        ("records", json!(records[..199])),
    ] {
        let mut bad = capture.clone();
        bad[k] = v;
        assert!(verify_capture(&plan, &bad, "sun").is_err())
    }
    let mut bad = capture;
    bad["records"][2]["key"] = json!(rows[2].1 + 0.25);
    assert!(verify_capture(&plan, &bad, "sun").is_err());
    Ok(())
}
#[test]
fn weighted_readout_and_box_filter() -> Result<()> {
    let plan = plan_for(&sample())?;
    let offsets = parse(&plan["offsets_s"])?;
    for (name, n) in [("short", 2), ("baseline", 4), ("long", 8)] {
        let w = row_weights(
            offsets,
            540,
            number(&plan["shutter"][name]["exposure_s"])?,
            0.,
        )?;
        for r in &w {
            for (i, x) in r.iter().enumerate() {
                let target = if (4 - n / 2..4 + n / 2).contains(&i) {
                    1. / n as f64
                } else {
                    0.
                };
                assert!((x - target).abs() < 1e-9)
            }
        }
    }
    let w = row_weights(offsets, 540, 0.001, 0.001)?;
    let rev = row_weights(offsets, 540, 0.001, -0.001)?;
    for (i, row) in w.iter().enumerate() {
        let mean = row.iter().zip(offsets).map(|(x, t)| x * t).sum::<f64>();
        assert!((mean - 0.001 * ((i as f64 + 0.5) / 540. - 0.5)).abs() < 1e-9);
        assert!(row
            .iter()
            .zip(rev[539 - i])
            .all(|(x, y)| (x - y).abs() < 1e-14));
    }
    assert!(row_weights(offsets, 540, 0.001, 0.003).is_err());
    let mut big = Frame::blank([6, 4], [255; 3]);
    big.pixels[0] = [0; 3];
    let small = half_size(&big)?;
    assert_eq!(small.size(), [3, 2]);
    assert_eq!(small.pixels[0], [191; 3]);
    assert!(small.pixels[1..].iter().all(|p| *p == [255; 3]));
    Ok(())
}
#[test]
fn projection_and_stale_transforms() -> Result<()> {
    let mut c = plan_for(&sample())?["camera"].clone();
    let shot = shot();
    let (m, f) = camera_pose(&c, &shot)?;
    assert!((m.determinant() - 1.).abs() < 1e-8);
    let lens = Camera::read(&c)?;
    for p in [V::Z * RADIUS, V::new(0.2, -0.1, 0.4), V::new(1., 0.3, 1.2)] {
        let xyz = m
            .inverse()
            .transform_point3(TO_STAGE * (V::new(p.x, p.z, p.y) + V::new(0.03, 0., 0.72)));
        let check =
            xyz.truncate() * P::new(-1., 1.) * (960. * f / 36. / xyz.z) + P::new(479.5, 269.5);
        assert!(lens.project(p)?.abs_diff_eq(check, 1e-8));
        assert!((lens.axes.z_axis.dot(p - lens.eye) + xyz.z).abs() < 1e-8)
    }
    c["eye"][2] = json!(0.58);
    let xy = Camera::read(&c)?.project(V::Z * RADIUS)?;
    let [x, y] = xy.to_array().map(|x| x.round_ties_even() as usize);
    let mut image = Frame::blank(SIZE, [0; 3]);
    image.rect(x - 5, y - 5, 11, 11, [245, 0, 0]);
    assert!(check_ball(&image, &c, &shot, 312.)? < 1.);
    assert!(check_ball(&image, &c, &shot, 329.)
        .unwrap_err()
        .contains("no orange"));
    image.pixels.rotate_right(4);
    assert!(check_ball(&image, &c, &shot, 312.)
        .unwrap_err()
        .contains("differ"));
    Ok(())
}
#[test]
#[ignore = "private archive of 1,000 sharp samples"]
fn archived_plan_and_checkpoints() -> Result<()> {
    let dir = rig::pose::archive()?
        .0
        .with_file_name("range-camera-20261218");
    let plan = read(&dir.join("plan.json"))?;
    let capture = read(&dir.join("capture.json"))?;
    let c = &plan["camera"];
    let made = plan_for(
        &json!({"camera":c,"phone":{"exposure_s":plan["shutter"]["baseline"]["exposure_s"],"focal_px":c["focal"],"fps":240}}),
    )?;
    assert_eq!(plan, made);
    let temp = tempfile::tempdir().map_err(error)?;
    let mut unpack = std::process::Command::new("tar");
    unpack
        .arg("-xf")
        .arg(dir.join("sharp-rtx.tar"))
        .arg("-C")
        .arg(temp.path());
    let mut checkpoints = Vec::new();
    for light in LIGHTS {
        verify_capture(&plan, &capture, light)?;
        for (name, t) in requests(&plan, &capture["shot"], false)? {
            if name.starts_with("00-") || name.starts_with("17-") {
                let file = format!("burst/{light}/{name}.png");
                unpack.arg(&file);
                checkpoints.push((file, t));
            }
        }
    }
    if !unpack.status().map_err(error)?.success() {
        return Err("missing sharp checkpoints".into());
    }
    let mut max = 0f64;
    for (name, t) in checkpoints {
        let image = Frame::read(&temp.path().join(name)).map_err(error)?;
        max = max.max(check_ball(&image, c, &capture["shot"], t)?);
    }
    eprintln!("verified 1000 exposure keys and 80 rendered checkpoints, maximum offset {max} px");
    Ok(())
}
