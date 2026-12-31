use super::*;
use crate::npz::Reader;
use golfer::{center, endpoints, mean};
use trial::{projected_ball, projected_rig, Settings};
const MIRROR: V = V::new(1., -1., 1.);
fn style() -> Value {
    json!({"shirt":[0.09,0.31,0.45],"skin":[0.42,0.21,0.12],"trousers":[0.02,0.06,0.09]})
}
fn fixture(t: f64) -> Body {
    let mut m = [0.; 22];
    m[..3].copy_from_slice(&[t * 0.5, -0.6, 0.85 + t * 0.7]);
    m[9..12].copy_from_slice(&[0., -0.6, 0.8]);
    m[18] = 0.2 + t;
    m[19] = 0.15 + t;
    body(t, &m, 1., false, true, V::ZERO)
}
fn replay() -> Result<WholeSwing> {
    let raw = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/engine-video/event.jsonl"
    ));
    let mut event: Value = serde_json::from_str(raw.lines().next().unwrap())?;
    let path = event["path"].as_array_mut().unwrap();
    let mut last = path.last().unwrap().clone();
    last[0] = json!(2.1);
    path.push(last);
    let arc = std::env::var("ARC_MATERIAL_CHECKOUT")?;
    WholeSwing::new(&event, Path::new(&arc), 7123, 1.78, 1.)
}
#[test]
fn two_display_windows_one_station_and_opposite_scan_axes() -> Result<()> {
    let cfg = Settings::default();
    for view in trial::VIEWS {
        let p = cfg.placement(view, true)?;
        let l = cfg.placement(view, false)?;
        assert_eq!(p.eye, l.eye);
        assert_eq!(p.matrix, l.matrix);
        assert_eq!((p.width, p.height), (1080, 1920));
        assert!(in_frame(&p, V::ZERO));
        let delta = V::from_array(p.project(V::ZERO)) - V::from_array(l.project(V::ZERO));
        assert!(delta.abs_diff_eq(V::new(-420., 420., 0.), 1e-9));
    }
    for (view, eye) in [
        ("side", [0., 2.5, 0.9]),
        ("hands", [-2.5, -0.48, 0.9]),
        ("rear", [0., -2.98, 0.9]),
    ] {
        assert!(cfg
            .placement(view, true)?
            .eye
            .abs_diff_eq(V::from_array(eye), 1e-9));
    }
    let p = cfg.placement("hands", true)?;
    let j = BTreeMap::from([
        ("head".to_owned(), V::new(0., -0.8, 1.65)),
        ("club".to_owned(), p.eye - V::X),
    ]);
    let report = projected_rig(&p, &j)?;
    assert_eq!(report["bodyInFrame"], true);
    assert_eq!(report["clubInFrame"], false);
    assert!(cfg.placement("bad", true).is_err());
    assert!(Settings {
        distance: f64::NAN,
        ..Settings::default()
    }
    .placement("rear", false)
    .is_err());
    for portrait in [true, false] {
        let c = Settings {
            readout: 0.004,
            ..Default::default()
        }
        .placement("hands", portrait)?;
        let ball = |t: f64| V::new(20. * t, 0., 0.2);
        let xy = projected_ball(&c, 0., ball);
        let dt = if portrait {
            0.5 - (xy[0] + 0.5) / c.width as f64
        } else {
            (xy[1] + 0.5) / c.height as f64 - 0.5
        };
        assert_eq!(dt < 0., portrait);
        assert!(V::from_array(xy).abs_diff_eq(V::from_array(c.project(ball(dt * 0.004))), 1e-5));
    }
    Ok(())
}
#[test]
fn planted_shoes_and_ellipse_round_trip() -> Result<()> {
    for t in [-0.02, 0., 0.46] {
        let subject = fixture(t);
        let mesh = player::player(&subject, 1., V::ONE);
        assert_eq!(mesh.ends, endpoints());
        assert!(mesh
            .normals
            .iter()
            .flatten()
            .all(|v| (v.length() - 1.).abs() < 1e-6));
        let mut raw = player::sample(&subject, 1., &style())?;
        assert!(serde_json::to_vec(&raw)?.len() * 256 < 20_000_000);
        let strips = golfer::surface(&raw, &mesh.ends)?;
        let (points, normals) = golfer::points_normals(&strips);
        assert_eq!(points.len(), 8100);
        assert!(normals.iter().all(|v| (v.length() - 1.).abs() < 1e-8));
        for (&p, q) in points.iter().zip(mesh.points.iter().flatten()) {
            if q.z > 0.5 {
                assert!(p.abs_diff_eq(*q * MIRROR, 1.3e-5));
            }
        }
        for sign in [-1., 1.] {
            let ground = points
                .iter()
                .filter(|p| p.x * sign > 0.)
                .map(|p| p.z)
                .fold(f64::INFINITY, f64::min);
            assert!(ground.abs() <= 1.3e-5);
        }
        raw["rings"].as_array_mut().unwrap().pop();
        assert!(golfer::surface(&raw, &mesh.ends).is_err());
        assert!(player::sample(&subject, 1., &json!({"shirt":[0.,null,1.]})).is_err());
    }
    Ok(())
}
#[test]
fn heel_pivot_and_garment_seams_are_anchored() -> Result<()> {
    let mut previous: Option<apparel::Panels> = None;
    for t in [-0.17, 0., 0.22, 0.46] {
        let raw = player::sample(&fixture(t), 1., &style())?;
        let source = golfer::surface(&raw, &endpoints())?;
        let mut plain = source.clone();
        let scale = apparel::tailor(&mut plain)?;
        let panels = apparel::details(&plain, scale, false)?;
        assert_eq!(panels.points.len(), panels.uv.len());
        assert_eq!(panels.faces.len(), panels.materials.len());
        assert!(panels.points.iter().all(|p| p.is_finite()));
        for face in &panels.faces {
            let [a, b, c] = [face[0], face[1], face[2]].map(|i| panels.points[i]);
            assert!((b - a).cross(c - a).length() > 1e-10);
        }
        for (a, b) in source
            .iter()
            .flatten()
            .flatten()
            .zip(plain.iter().flatten().flatten())
        {
            assert!(a.distance(*b) < 0.016);
        }
        if let Some(last) = previous {
            assert_eq!(panels.faces, last.faces);
            assert_eq!(panels.materials, last.materials);
            assert_ne!(panels.points, last.points);
        }
        previous = Some(panels);
        let mut fitted = source.clone();
        tailor::reshape(&mut fitted)?;
        apparel::tailor(&mut fitted)?;
        let (points, normals) = golfer::points_normals(&fitted);
        assert!(points.iter().all(|p| p.z >= -1e-7));
        assert!(normals.iter().all(|p| (p.length() - 1.).abs() < 1e-7));
        for i in [11, 26] {
            let sole = &fitted[i + 4];
            let heel = &fitted[i + 6];
            assert!(sole.iter().flatten().any(|p| p.z.abs() < 1e-7));
            assert!(heel.iter().flatten().all(|p| p.z > 0.));
            assert!(center(fitted[i + 3].last().unwrap()).abs_diff_eq(center(&heel[6]), 1e-6));
            assert!(mean(&fitted[i + 13]).abs_diff_eq(mean(&source[i + 13]), 1e-6));
            if t == 0. {
                assert!(sole.iter().flatten().filter(|p| p.z < 0.0015).count() > 30);
            }
            if i == 26 && t > 0.4 {
                assert!(sole[5][15].z - sole[5][5].z > 0.155);
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires ARC_MATERIAL_CHECKOUT and Node"]
fn contact_velocity_wrist_attachment_and_motion_series() -> Result<()> {
    let swing = replay()?;
    assert!(swing
        .pose(0.)
        .head
        .abs_diff_eq(swing.engine.pose(0.).head, 1e-6));
    assert!(swing.pose(0.).ball.abs_diff_eq(swing.engine.origin, 1e-8));
    let velocity = (swing.pose(1e-5).head - swing.pose(-1e-5).head) / 2e-5;
    assert!(
        velocity.abs_diff_eq(swing.velocity, 0.05),
        "{velocity:?} {:?}",
        swing.velocity
    );
    for t in [-1.3, swing.events["top"], -0.01, 0., 0.02, 0.1, 0.42, 0.7] {
        let b = swing.body(t);
        assert_eq!(b.joints.len(), 22);
        let raw = player::sample(&b, swing.scale, &style())?;
        let parts = golfer::surface(&raw, &endpoints())?;
        assert!((b.joints["leftWrist"].distance(b.joints["rightWrist"]) - 0.082).abs() < 1e-8);
        for (key, i) in [("leftWrist", 24), ("rightWrist", 39)] {
            let wrist = mean(&parts[i]) * MIRROR;
            assert!(wrist.abs_diff_eq(b.joints[key], 1e-5));
            use crate::venue::omni_stage::{pilot::pose_data, pose_transforms};
            let shaft = pose_transforms(&pose_data(swing.pose(t)), true)?[2];
            let v = wrist * MIRROR - shaft.w_axis.truncate();
            let axis = shaft.z_axis.truncate();
            assert!(v.cross(axis).length() < 0.014);
            assert!((0.0..0.25).contains(&(swing.grip_length - v.dot(axis))));
        }
    }
    let tmp = tempfile::tempdir()?;
    let samples = (0..960)
        .map(|i| swing.body(i as f64 / FPS - IMPACT))
        .collect::<Vec<_>>();
    let path = tmp.path().join("motion.npz");
    trial::kinematics(&path, &samples, &swing)?;
    let mut motion = Reader::open(&path)?;
    for (name, shape) in [
        ("positions", vec![960, 22, 3]),
        ("velocities", vec![960, 22, 3]),
        ("orientations", vec![960, 5, 3, 3]),
        ("flexionRate", vec![960, 4]),
    ] {
        let (dims, values) = motion.float_array(name)?;
        assert_eq!(dims, shape);
        assert!(values.iter().all(|x| x.is_finite()));
    }
    Ok(())
}

#[test]
#[ignore = "requires native OpenUSD and archived DIMPLE_GRASP"]
fn native_usd_golfer_and_smooth_grip_material_partitions() -> Result<()> {
    use crate::{
        local::geometry::{numbers, prims},
        pilot::tool::usdcat,
        video_club::export::save,
    };
    let work = tempfile::tempdir()?;
    fs::copy(
        std::env::var("DIMPLE_GRASP")?,
        work.path().join("grasp.npz"),
    )?;
    let mut plan = json!({"camera":crate::venue::temporal::plan::rig(327)["trail"],"club":"Driver","length":1.0,"light":"warm","tee":0.035,"room":true,"scene":{"golfer":style()},"tailored":true,"venue":true});
    let mut samples = vec![];
    for (i, t) in [0., 0.03].into_iter().enumerate() {
        let body = fixture(t);
        let raw = player::sample(&body, 1., &style())?;
        let shaft = V::new(0., -0.6, 0.8);
        let socket = body.joints["grip"] - 0.9 * shaft;
        let pose = json!({"ball":[0.,0.,0.05635],"spin":M::IDENTITY.to_cols_array_2d(),"head":[-0.02,-0.002,0.05],"face":M::IDENTITY.to_cols_array_2d(),"shaft":shaft.to_array(),"socket":socket.to_array(),"golfer":raw});
        samples.push((i as f64, pose));
    }
    for smooth in [false, true] {
        plan["smooth_grip"] = json!(smooth);
        let source = build_scene(&plan, work.path(), &samples)?;
        let file = work.path().join(format!("player-{smooth}.usdc"));
        save(&file, &source)?;
        let raw = usdcat(&file, None)?;
        let objects = prims(&raw)?;
        let mut meshes = vec!["Golfer", "Apparel"];
        if smooth {
            meshes.extend(["Hands/Cuffs", "Hands/Lead", "Hands/Trail", "Hands/Hold"]);
        }
        for name in meshes {
            let path = format!("/World/{name}");
            let mesh = objects
                .iter()
                .find(|p| p.path == path)
                .ok_or_else(|| format!("missing {path}"))?;
            assert_eq!(mesh.kind, "Mesh");
            let count = numbers::<usize>(mesh.get("faceVertexCounts")?)?.len();
            assert!(count > 0);
            if !matches!(name, "Hands/Lead" | "Hands/Trail" | "Hands/Hold") {
                let rows = mesh.samples["points.timeSamples"]
                    .lines()
                    .filter(|l| l.contains(':'))
                    .collect::<Vec<_>>();
                assert_eq!(rows.len(), 2);
                assert_ne!(
                    rows[0].split_once(':').unwrap().1,
                    rows[1].split_once(':').unwrap().1
                );
                assert!(mesh.samples.contains_key("extent.timeSamples"));
            }
            if name == "Golfer" {
                assert!(mesh.samples.contains_key("normals.timeSamples"));
                if smooth {
                    for i in numbers::<usize>(mesh.get("faceVertexIndices")?)? {
                        assert!(![24, 25, 39, 40]
                            .contains(&endpoints().partition_point(|&k| k < i / 20)));
                    }
                }
            }
            let mut indices = vec![];
            for p in objects
                .iter()
                .filter(|p| p.kind == "GeomSubset" && p.path.starts_with(&format!("{path}/")))
            {
                indices.extend(numbers::<usize>(p.get("indices")?)?);
            }
            if !matches!(name, "Hands/Lead" | "Hands/Trail") {
                indices.sort_unstable();
                assert_eq!(indices, (0..count).collect::<Vec<_>>(), "{name}");
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires native macOS CGL, Node and ARC_MATERIAL_CHECKOUT"]
fn body_map_shadows_and_camera_shader_respond_to_pose() -> Result<()> {
    use crate::spin_evidence::dual::scene::{Frame, Renderer};
    let swing = replay()?;
    let mut camera = Settings::default().placement("hands", false)?;
    camera.width /= 4;
    camera.height /= 4;
    camera.focal /= 4.;
    let renderer = Renderer::whole(&camera)?;
    let frame = Frame {
        samples: 1,
        clutter: 1,
        shaft_length: swing.grip_length,
        ..Frame::default()
    };
    let mut images = vec![];
    for t in [0., swing.events["top"], 0.] {
        let mesh = player::player(&swing.body(t), swing.scale, trial::COLORS[0]);
        let image = renderer.whole_frame(&camera, &swing, 0., frame, &mesh)?;
        assert_eq!(image.len(), camera.width * camera.height);
        images.push(image);
    }
    assert_eq!(images[0], images[2]);
    assert!(
        images[0]
            .iter()
            .zip(&images[1])
            .filter(|(a, b)| a != b)
            .count()
            > 300
    );
    Ok(())
}
