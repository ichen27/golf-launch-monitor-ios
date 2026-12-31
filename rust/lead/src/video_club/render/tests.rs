use super::*;
use crate::venue::media::Frame;

fn device(anchor: usize, irregular: bool) -> (Value, Vec<f64>) {
    let pts: Vec<_> = (0..447)
        .map(|i| i as f64 / 240. + if irregular && i >= 180 { 0.0008 } else { 0. })
        .collect();
    let t = pts[anchor] + 0.0001;
    (
        json!({"camera":{"width":960,"height":540,"eye":[-1.9,0.,1.],"focal":670.,"matrix":[[0.,1.,0.],[0.,0.,1.],[1.,0.,0.]]},
            "phone":{"width":960,"height":540,"fps":240,"exposure_s":0.001,"readout_s":0.},
            "timing":{"frame_count":pts.len(),"anchor_frame":anchor,"anchor_pts_s":pts[anchor],"app_impact_s":t,
                "times_from_impact_s":pts[anchor-6..anchor+10].iter().map(|p|p-t).collect::<Vec<_>>()}}),
        pts,
    )
}
fn view() -> Value {
    json!({"right":[1.,0.,0.],"up":[0.,1.,0.],"toward":[0.,0.,1.],"center":[332.,496.],"crop_center":[320,320],"scale":200.,"side_px":640,"distance_m":10.,"top":14,"impact":20,"fps":30.})
}
#[test]
fn camera_geometry_and_separate_flight_clock() -> Result<()> {
    let mut v = view();
    let ((p, r), f) = course_lens(&v)?;
    assert_eq!(f, 112.5);
    for (z, xy) in [(0., [412., 396.]), (2., [435., 415.])] {
        let loc = r.transpose() * (TO_STAGE * V::new(0.4, 0.5, z) - p);
        let uv = P::splat(320.) + P::new(loc.x, -loc.y) * 640. / 36. * f / (-loc.z);
        assert!(uv.abs_diff_eq(P::from_array(xy), 1e-10));
    }
    for (key, val) in [
        ("distance_m", json!(-1)),
        ("scale", json!(0)),
        ("toward", json!([0, 0, -1])),
        ("up", json!([1, 1, 0])),
    ] {
        let mut bad = v.clone();
        bad[key] = val;
        assert!(course_lens(&bad).is_err());
    }
    let mut range = [f64::INFINITY, f64::NEG_INFINITY];
    for i in -4..=4 {
        let x = i as f64 * 0.5;
        assert_eq!(course::contours(x, x), 0.);
        let y = course::contours(x, 12. - x);
        range = [range[0].min(y), range[1].max(y)];
    }
    assert!(range[1] - range[0] > 0.01);
    let home = V::Z * RADIUS;
    assert_eq!(RADIUS * 2., 0.04267);
    assert_eq!(flight(home, -1., V::ONE), home);
    assert!(flight(home, 0.1, V::new(30., 1., 12.))
        .abs_diff_eq(V::new(3., 0.1, 1.2 + RADIUS - 0.04905), 1e-13));
    assert_eq!(ball_position(-0.3, V::ONE)?, home);
    assert_eq!(ball_position(0.04, V::new(24., -1., 10.))?.x, 0.96);
    assert!(ball_position(0.1, V::ONE).is_err());
    assert_eq!(
        samples(&v, 25, "course", true)?,
        [0, 14, 20, 24].map(|i| (i, "", i as f64))
    );
    assert_eq!(samples(&v, 25, "course", false)?.len(), 25);
    assert!(samples(&v, 20, "course", true).is_err());
    v["distance_m"] = json!(8.);
    let ((p, r), f) = frame_grip(&v, V::new(0.5, 1., 0.25), 0.48)?;
    assert_eq!(f, 600.);
    assert!((p - 8. * r.z_axis).abs_diff_eq(V::new(0.5, -0.25, 1.), 1e-12));
    Ok(())
}
#[test]
fn presentation_timing_and_review_cadence() -> Result<()> {
    for anchor in [365, 389] {
        let (mut dev, pts) = device(anchor, true);
        let rows = pair::correspondence(&dev, &pts)?;
        assert_eq!(rows.len(), 205);
        assert!(rows
            .iter()
            .map(|r| index(&r["tick"]).unwrap())
            .eq(pair::ticks()));
        assert_eq!(rows[188]["real_frame"], anchor);
        assert_eq!(rows[0]["real_frame"], anchor - 360);
        assert!((number(&rows[0]["delta_ms"])? + 0.8).abs() < 1e-9);
        assert!(pair::correspondence(&dev, &pts[..446]).is_err());
        assert!(
            pair::correspondence(&dev, &pts.iter().rev().copied().collect::<Vec<_>>()).is_err()
        );
        assert!(
            pair::correspondence(&dev, &pts.iter().map(|v| v + 0.01).collect::<Vec<_>>()).is_err()
        );
        dev["timing"]["times_from_impact_s"][8] = json!(0.007);
        assert!(pair::correspondence(&dev, &pts).is_err());
    }
    let (dev, pts) = device(350, true);
    assert!(pair::correspondence(&dev, &pts).is_err());
    let events = pair::playlist();
    for (label, step) in [("1× speed", 8), ("¼ speed", 2)] {
        assert!(events
            .iter()
            .filter(|v| v.1 == label)
            .map(|v| v.0)
            .eq((72..448).step_by(step)));
    }
    assert!(events
        .iter()
        .filter(|v| v.1 == "1/16 speed")
        .all(|v| v.3 == 2));
    assert!(events.contains(&(432, "Impact", true, 50)));
    assert_eq!(pair::period(432, 432, 240.), "0 ms");
    let (dev, pts) = device(400, false);
    let fps = 30000. / 1001.;
    let rows = pair::align(&pts, &dev, 21, 66, 68, fps)?;
    assert!(rows
        .iter()
        .map(|v| index(&v["real_frame"]).unwrap())
        .eq((40..417).step_by(8)));
    assert!((number(&rows[0]["offset_ms"])? + 1501.5).abs() < 1e-9);
    assert_eq!(rows[45]["delta_ms"], 0.);
    assert!(pair::align(&pts, &dev, 2, 66, 68, fps).is_err());
    let events = phone::review_frames(66);
    assert!(events
        .iter()
        .filter(|v| v.1 == "1× speed")
        .map(|v| v.0)
        .eq(21..69));
    assert!(events.contains(&(66, "Strike estimate", true, 32)));
    let captures = samples(&json!({"impact":66,"top":57,"fps":fps}), 80, "phone", false)?
        .into_iter()
        .map(|(k, _, t)| json!({"key":"swing","frame":k,"sample":t}))
        .collect::<Vec<_>>();
    let report = json!({"captures":captures,"venue":"phone","width":1920,"height":1080,"renderer":"PathTracing","spp":16});
    assert_eq!(phone::check_captures(&report, &rows, 66)?["captures"], 62);
    for n in 0..3 {
        let mut bad = report.clone();
        let c = bad["captures"].as_array_mut().unwrap();
        match n {
            0 => {
                c.pop();
            }
            1 => c[0]["key"] = json!("other"),
            _ => c[60] = c[61].clone(),
        }
        assert!(phone::check_captures(&bad, &rows, 66).is_err());
    }
    Ok(())
}
#[test]
fn exposure_bounds_and_compensated_average() -> Result<()> {
    let a = (0..=255u8).collect::<Vec<_>>();
    let b = a.iter().rev().copied().collect::<Vec<_>>();
    let fps = 30000. / 1001.;
    assert_eq!(phone::integrate([&a, &a, &a], 0.000999, fps)?, a);
    assert_eq!(
        phone::integrate([&a, &b, &b], 0.000999, fps)?,
        phone::integrate([&b, &b, &a], 0.000999, fps)?
    );
    assert!(phone::integrate([&a, &b, &b], 1. / 30., fps).is_err());
    assert!(phone::integrate([&a, &b, &b[..23]], 0.001, 30.).is_err());
    let mid = [1., 110., 200.];
    let (same, ev) = phone::exposure_curve(mid, mid)?;
    assert_eq!(ev, 0.);
    assert_eq!(same.as_slice(), a);
    let (gain, ev) = phone::exposure_curve(mid, [1., 8., 19.])?;
    assert_eq!(ev, 3.5);
    assert!(phone::exposure_curve(mid, [0.; 3]).is_err());
    let tone = phone::tone_curve([50., 85., 213.], [19., 139., 246.])?;
    for table in [tone, gain] {
        assert_eq!((table[0], table[255]), (0, 255));
        assert!(table.windows(2).all(|p| p[0] <= p[1]));
    }
    assert!(tone.iter().zip(a).all(|(x, y)| x.abs_diff(y) <= 16));
    Ok(())
}
#[test]
fn isolated_edges_and_fixed_contact_scale() -> Result<()> {
    let mut grid = Frame::blank([320, 96], [0; 3]);
    assert!(pair::fit_edges(&grid, &grid, None).is_err());
    for (i, p) in grid.pixels.iter_mut().enumerate() {
        *p = [((i / 32) % 2 * 180 + 34) as u8; 3];
    }
    let ref_image = pair::soften(&grid, 0.9);
    let fit = pair::fit_edges(&ref_image, &grid, None)?;
    let sigma = number(&fit["sigma_px"])?;
    assert!((sigma - 0.9).abs() <= 0.05);
    assert_eq!(
        pair::fit_edges(&grid, &grid, Some(sigma))?["matched"],
        fit["matched"]
    );
    Ok(())
}
#[test]
fn relocated_room_and_staging() -> Result<()> {
    if std::process::Command::new("usdcat")
        .arg("--help")
        .output()
        .is_err()
    {
        return Ok(());
    }
    let tmp = tempfile::tempdir().map_err(error)?;
    let src = tmp.path().join("source");
    let out = tmp.path().join("room");
    fs::create_dir(&src).map_err(error)?;
    for name in phone::MAPS {
        fs::write(src.join(name), b"reference").map_err(error)?;
    }
    let (dev, _) = device(400, false);
    phone::build_room(&dev, &src, &out, 66)?;
    let moved = tmp.path().join("moved");
    fs::rename(out, &moved).map_err(error)?;
    let src = usdcat(&moved.join("room.usdc"), None)?;
    let nodes = prims(&src)?;
    for name in ["/World/Ball", "/World/Camera", "/World/DeskFold2"] {
        assert!(nodes.iter().any(|v| v.path == name), "{name}");
    }
    assert!(!nodes
        .iter()
        .any(|v| matches!(v.path.as_str(), "/World/Head" | "/World/Shaft")));
    for name in phone::MAPS {
        assert!(src.contains(&format!("@./maps/{name}@")));
    }
    Ok(())
}
#[test]
fn color_writer_and_review_crop() -> Result<()> {
    let d = tempfile::tempdir().map_err(error)?;
    let file = d.path().join("sharp-425-00.png");
    let mut src = Frame::blank([1920, 1080], [0, 128, 0]);
    src.rect(1280, 0, 640, 1080, [255, 0, 0]);
    pair::png(&file, &src)?;
    assert_eq!(&fs::read(&file).map_err(error)?[..8], b"\x89PNG\r\n\x1a\n");
    let f = pair::panel(425, d.path(), None)?;
    assert_eq!(f.size(), pair::CROP);
    assert!(f.pixels.iter().all(|v| v[0] == 0));
    let file = d.path().join("burst.npy");
    fs::write(&file, b"bad").map_err(error)?;
    assert!(pair::Burst::open(&file).is_err());
    let burst = pair::Burst {
        width: 960,
        height: 540,
        pixels: (0..16)
            .flat_map(|i| std::iter::repeat_n(i, 540 * 960 * 3))
            .collect(),
    };
    for k in [426, 432, 441] {
        let f = pair::panel(k, d.path(), Some(&burst))?;
        assert_eq!(f.size(), [640, 540]);
        assert_eq!(f.pixels[300 * 640 + 300], [(k - 426) as u8; 3]);
    }
    Ok(())
}
