use super::*;
fn camera() -> Value {
    json!({"right":[1.,0.,0.],"up":[0.,1.,0.],"toward":[0.,0.,1.],"scale":200.,"center":[300.,480.],"crop_center":[300,300],"side_px":600})
}
fn setup(lefty: bool) -> Settings<'static> {
    Settings {
        top: 23,
        hit: 32,
        fps: 30.,
        club: "7i",
        lefty,
        events: Some([10, 15, 28, 35]),
        ..Default::default()
    }
}
fn fixture(lefty: bool) -> (Vec<Body>, Vec<World>) {
    (0..54)
        .map(|i| {
            let mut world = [M::IDENTITY; 21];
            world[..3].fill(M::from_rotation_x(17_f64.to_radians()));
            let t = i as f64 / 53.;
            for (k, s) in [(6, 1.), (10, -1.)] {
                let [x, y, z] = [t * 75., -33. * t, -70. + t * 65.].map(|v| (v * s).to_radians());
                world[k..k + 2].fill(M::from_euler(glam::EulerRot::XYZ, x, y, z));
            }
            let mut body = rig::positions(V::new(0., 0.86, 0.), &world);
            let f = (TAU * t).sin();
            let p = V::new(
                f * if lefty { 0.28 } else { -0.28 },
                0.8 + 0.6 * f * f,
                0.44,
            );
            let d = V::new(0.05, 0.01, 0.);
            body[8] = p + d;
            body[12] = p - d;
            (body, world)
        })
        .unzip()
}
fn synthetic(cfg: Settings<'_>) -> Result<Solution> {
    let (p, r) = fixture(cfg.lefty);
    solve(&p, &r, &cfg, &camera(), &[], &[V::new(0., 0., -0.83)])
}
fn verify(m: &Solution, lefty: bool) -> Result<()> {
    let mut q = Q::IDENTITY;
    for (i, p) in m.body.iter().enumerate() {
        for (k, d) in [8, 12].into_iter().zip(assets::wrist_offsets(lefty)) {
            assert!(p[k].abs_diff_eq(m.center[i] + m.axes[i] * d, 1e-5));
        }
        assert!((m.axes[i].determinant() - 1.).abs() < 1e-8);
        assert!(m.world[i]
            .iter()
            .all(|r| (r.determinant() - 1.).abs() < 1e-8));
        let prev = q;
        export::orient(m.axes[i], &mut q)?;
        assert!(q.dot(prev) >= 0.);
    }
    assert!(number(&m.stats["max_grip_gap_mm"])? < 0.01);
    assert!(m.stats["fitted_ray_median_deg"].is_null());
    assert_eq!(m.stats["impact_ray"], false);
    Ok(())
}
#[test]
fn ray_correction_preserves_depth() -> Result<()> {
    let x = [V::new(0., -0.8, 0.6); 11];
    let cam = camera();
    let ray = json!({"key":4,"dx":0.5,"dy":0.75_f64.sqrt(),"source":"manual","confidence":0.95});
    let r = std::slice::from_ref(&ray);
    let (out, n, _) = fit_rays(&x, &cam, r, &[V::X; 11], 9)?;
    assert_eq!(n, 1);
    assert!(out
        .iter()
        .all(|v| (v.z - 0.6).abs() < 1e-9 && (v.length() - 1.).abs() < 1e-9));
    assert!(ray_error(&out, &cam, r)?[0].abs() < 3.);
    assert!(fit_rays(&x, &cam, &[ray.clone(), ray], &x, 9).is_err());
    Ok(())
}
#[test]
fn phase_order_and_laterality() -> Result<()> {
    let hands: Vec<_> = fixture(false).0.into_iter().map(|x| x[8]).collect();
    let mut cfg = setup(false);
    cfg.club = "Driver";
    let a = reference(&cfg, &hands)?.shaft;
    cfg.lefty = true;
    let b = reference(&cfg, &hands)?.shaft;
    assert!(a
        .iter()
        .zip(b)
        .all(|(p, q)| (*p * V::new(-1., 1., 1.)).abs_diff_eq(q, 1e-9)));
    assert!(a[10].x < -0.94 && a[23].y > 0. && a[32].y < -0.8);
    cfg.events = Some([12, 11, 26, 33]);
    assert!(reference(&cfg, &hands).is_err());
    Ok(())
}
#[test]
fn marked_keys_preserve_unmarked_data_and_sockets() -> Result<()> {
    for lefty in [false, true] {
        let mut cfg = setup(lefty);
        let baseline = synthetic(cfg)?;
        verify(&baseline, lefty)?;
        cfg.review_keys = &[0, 20, 21, 53];
        cfg.recheck_keys = &[21];
        let changed = synthetic(cfg)?;
        verify(&changed, lefty)?;
        for i in 0..54 {
            if !cfg.review_keys.contains(&i) {
                assert_eq!(baseline.world[i], changed.world[i]);
                assert_eq!(baseline.center[i], changed.center[i]);
                assert_eq!(baseline.body[i], changed.body[i]);
                assert_eq!(baseline.axes[i], changed.axes[i]);
            }
        }
        cfg.review_keys = &[32];
        assert!(synthetic(cfg).is_err());
        cfg.review_keys = &[];
        cfg.recheck_keys = &[54];
        assert!(synthetic(cfg).is_err());
    }
    Ok(())
}
#[test]
fn address_backoff_preserves_strike_and_grip() -> Result<()> {
    for lefty in [false, true] {
        let mut cfg = setup(lefty);
        cfg.smooth = 1.;
        cfg.elbow_smooth = 2.;
        let old = synthetic(cfg)?;
        cfg.address_backoff_mm = 30.;
        let moved = synthetic(cfg)?;
        verify(&moved, lefty)?;
        assert!((moved.center[0].x - old.center[0].x + 0.030 * cfg.sign()).abs() < 1e-9);
        assert_eq!(moved.center[23..], old.center[23..]);
        assert_eq!(old.axes, moved.axes);
    }
    for (smooth, elbow_smooth, address_backoff_mm) in [(4.1, 0., 0.), (0., -1., 0.), (0., 0., 61.)]
    {
        assert!(synthetic(Settings {
            smooth,
            elbow_smooth,
            address_backoff_mm,
            ..setup(false)
        })
        .is_err())
    }
    Ok(())
}
#[test]
fn repeated_selection_fails_before_output() -> Result<()> {
    let dir = tempfile::tempdir().map_err(error)?;
    let p = dir.path();
    let rows = vec![json!({"id":"G0000"}); 2];
    assert!(export::build(p, &rows, &json!({}), &json!({}), p)
        .unwrap_err()
        .contains("repeated"));
    assert_eq!(fs::read_dir(p).map_err(error)?.count(), 0);
    Ok(())
}
#[test]
#[ignore = "native OpenUSD, 142 review motions and detailed counterparts"]
fn archived_club_solves() -> Result<()> {
    let (root, _) = rig::pose::archive()?;
    let swings = root.parent().ok_or("no motion archive parent")?;
    let motions = root.join("revised/motions");
    for folder in ["video-clubs-20261218", "video-detail-20261218/rig"] {
        let dir = swings.join(folder);
        let labels = read_csv(&dir.join("inputs/labels.csv"))?;
        let baseline = read_csv(&dir.join("index.csv"))?;
        let cameras = read(&dir.join("inputs/cameras.json"))?;
        let rays = read(&dir.join("inputs/directions.json"))?;
        let mut heads = std::collections::BTreeMap::new();
        let mut deltas = std::collections::BTreeMap::<String, f64>::new();
        let mut mismatch = vec![];
        assert_eq!(labels.len(), 142);
        assert_eq!(labels.len(), baseline.len());
        for (row, expected) in labels.iter().zip(&baseline) {
            let id = text(&row["id"])?;
            assert_eq!(row["id"], expected["id"]);
            let solved = export::fit_row(&motions, row, &cameras, &rays, &dir, &mut heads)
                .map_err(|e| format!("{id} {e}"))?;
            let mut failed = false;
            for (name, value) in solved.stats.as_object().unwrap() {
                if let Some(v) = value.as_f64() {
                    let delta = (v - number(&expected[name])?).abs();
                    let d = deltas.entry(name.clone()).or_default();
                    *d = d.max(delta);
                    if delta > 0.002 {
                        failed = true;
                    }
                } else if let Some(v) = value.as_bool() {
                    assert_eq!(expected[name], if v { "True" } else { "False" });
                }
            }
            if failed {
                mismatch.push(id);
            }
        }
        eprintln!(
            "{folder}: 142 solved, {} differences >0.002, maximum {deltas:?}, first {:?}",
            mismatch.len(),
            mismatch.iter().take(4).collect::<Vec<_>>()
        );
        assert!(mismatch.is_empty());
    }
    Ok(())
}

#[test]
fn relocated_stage_uses_both_wrists_and_an_evaluated_skin() -> Result<()> {
    if std::process::Command::new("usdcat")
        .arg("--help")
        .output()
        .is_err()
    {
        return Ok(());
    }
    let tmp = tempfile::tempdir().map_err(error)?;
    let dir = tmp.path().join("selection");
    let model = dir.join("assets/golfer.usdc");
    let gear = dir.join("assets/club.usdc");
    let grasp = tmp.path().join("grip.npz");
    assets::tests::grip(&grasp)?;
    assets::make_character(&model, "pine", false)?;
    assets::make_equipment(&gear, "7i", false, &grasp)?;
    let body = skin::Garment::open(&model, None)?;
    let bind = rig::positions(V::ZERO, &[M::IDENTITY; 21]);
    let probe = bind[2] + V::new(0.012, 0.02, 0.34);
    assert!(!body.clear(V::ZERO, &[M::IDENTITY; 21], probe, M::IDENTITY, 0.92));
    assert!(body.clear(V::X, &[M::IDENTITY; 21], probe, M::IDENTITY, 0.92));
    let (p, r) = fixture(false);
    let m = solve(
        &p,
        &r,
        &setup(false),
        &camera(),
        &[],
        &export::head_vertices(&gear)?,
    )?;
    export::write(
        &dir.join("animated/X.usdc"),
        &model,
        &gear,
        30.,
        &m.body,
        &m.world,
        &m.center,
        &m.axes,
    )?;
    let mut view = camera();
    view["top"] = json!(23);
    view["impact"] = json!(32);
    view["distance_m"] = json!(10.);
    save_json(&dir.join("views.json"), &json!({"X":view}))?;
    let moved = tmp.path().join("portable");
    fs::rename(dir, &moved).map_err(error)?;
    let id = "X";
    let path = moved.join("animated/X.usdc");
    let track = projection::transforms(&path)?;
    let src = crate::pilot::tool::usdcat(&path, Some("/Golfer/Skeleton,/Golfer/ClubAnimation"))?;
    let locals = crate::motion::read_body_range(&src, 0, 54)?;
    for k in [0, 23, 32, 53] {
        let pose = crate::motion::fk(&locals[k]);
        for (joint, d) in [8, 12].into_iter().zip(assets::wrist_offsets(false)) {
            assert!(pose[joint].p.abs_diff_eq(track[k].0 + track[k].1 * d, 1e-6));
        }
    }
    let marks = [json!({"key":23,"dx":1.,"dy":0.,"hand_x":12.,"hand_y":15.,"confidence":0.6})];
    let rows = projection::measure(&moved, id, &marks, &view, &view, "test")?;
    assert_eq!(rows[0]["projection"], "weak");
    assert_eq!(rows[1]["projection"], "pinhole");
    assert!(rows.iter().all(|v| v["head_px"].is_null()));
    let rays = m.axes.iter().map(|a| -a.z_axis).collect::<Vec<_>>();
    assert!((number(&rows[0]["shaft_deg"])? - ray_error(&rays, &view, &marks)?[0]).abs() < 0.0001);
    let output = tmp.path().join("render");
    let args = [
        moved.to_string_lossy().into_owned(),
        output.to_string_lossy().into_owned(),
        "--probe".into(),
        "--prepare".into(),
    ];
    let mut invalid = args.to_vec();
    invalid.extend(["--keys".to_owned(), "../X".into()]);
    assert!(render::run(&invalid).is_err());
    render::run(&args)?;
    let report = read(&output.join("prepared.json"))?;
    assert_eq!(list(&report["captures"])?.len(), 4);
    for (i, k) in [0, 23, 32, 53].into_iter().enumerate() {
        let stage = output.join(format!("X/passes/{i:04}/scene.usda"));
        let src = crate::pilot::tool::usdcat(&stage, Some("/World/PlayerX"))?;
        assert!(src.contains("normal3f[] normals = ["));
        assert!(src.contains("def Mesh \"Grooves\""));
        assert_eq!(report["captures"][i]["frame"], k);
    }
    Ok(())
}
