use super::*;
use crate::{
    pilot::tool::usdcat,
    spin_evidence::dual::capture::club_name,
    venue::{
        temporal::plan::{engine, rig},
        Camera,
    },
    zones::disk::projection,
};
use serde_json::json;

pub(super) fn sample() -> Value {
    let rot = M::from_rotation_y(0.1);
    json!({"ball":[0.,0.,RADIUS+0.035],"spin":M::from_rotation_x(0.4).transpose().to_cols_array_2d(),
    "head":[-0.02,-0.002,0.05],"face":rot.transpose().to_cols_array_2d(),"shaft":[0.,-0.6,0.8]})
}
pub(super) fn scene() -> Value {
    json!({"camera":rig(327)["trail"],"club":"Driver","tee":0.035,"length":1.135,"light":"warm"})
}
pub(super) fn has_usd() -> bool {
    !matches!(
        std::process::Command::new("usdcat").arg("--help").output(),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound
    )
}
// Always inspect the actual authored layer. On OpenUSD hosts, require that
// the same assertions also hold after a native read and write.
fn stages(src: String) -> Result<Vec<String>> {
    if !has_usd() {
        return Ok(vec![src]);
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let file = dir.path().join("stage.usda");
    std::fs::write(&file, &src).map_err(|e| e.to_string())?;
    Ok(vec![src, usdcat(&file, None)?])
}
#[test]
fn mirrored_basis_projects_to_the_camera_including_roll() -> dimple_ios_tools::Result<()> {
    let shot = json!({"cameras":rig(997)});
    let pose = sample();
    for view in ["trail", "behind", "lead"] {
        let camera = &shot["cameras"][view];
        let mat = camera_transform(camera)?;
        assert!((mat.determinant() - 1.).abs() < 1e-12);
        let projection = projection(&shot, view)?;
        let c = Camera::new(
            mat,
            [192, 192],
            value(&camera["focal"])? * 0.06 / 192.,
            [0.06; 2],
        )?;
        for (wood, offset) in [(true, 0.046), (false, 0.041)] {
            let [ball, head, shaft] = pose_transforms(&pose, wood)?;
            for x in [ball, head, shaft] {
                assert!((x.determinant() - 1.).abs() < 1e-12)
            }
            for (m, key) in [(ball, "ball"), (head, "head")] {
                let world = m.w_axis.truncate();
                assert!(
                    c.project(world)
                        .pixel
                        .distance(projection(point(&pose[key])?).0)
                        < 1e-10
                );
            }
            assert!(
                shaft
                    .w_axis
                    .truncate()
                    .distance(head.transform_point3(V::new(-0.011, offset, 0.)))
                    < 1e-12
            );
            assert!(
                shaft
                    .z_axis
                    .truncate()
                    .distance(point(&pose["shaft"])? * FLIP)
                    < 1e-12
            );
            assert!(
                ball.z_axis
                    .truncate()
                    .distance(basis(&pose["spin"])?.z_axis * FLIP)
                    < 1e-12
            );
        }
    }
    let mut bad = sample();
    bad["shaft"] = json!(basis(&bad["face"])?.x_axis.to_array());
    assert!(pose_transforms(&bad, true).is_err());
    Ok(())
}
#[test]
fn shell_volume_and_outward_normals() -> Result<()> {
    for level in [false, true] {
        let pts = crown("Driver", level, Some(460.))?;
        assert!((volume_cc(&pts)? - 460.).abs() < 1e-10);
    }
    for k in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(crown("Driver", true, Some(k)).is_err())
    }
    let pts = crown("Driver", false, None)?;
    for i in 0..600 {
        let a = pts[i];
        let b = pts[i + 40];
        let c = pts[i / 40 * 40 + (i + 1) % 40 + 40];
        assert!((b - a).cross(c - a).dot(a + V::X * 0.041) > 0.);
    }
    Ok(())
}
#[test]
fn complete_picker_and_integer_support() -> dimple_ios_tools::Result<()> {
    let labels: Vec<String> = serde_json::from_value(engine(None)?)?;
    for label in &labels {
        let name = club_name(label)?;
        let model = spec(&name)?;
        let p = sole(&name, model.volume_cc, true, true)?;
        assert!(p.iter().all(|v| v.is_finite()));
        assert!(
            p.iter().map(|v| v.y).fold(f64::MIN, f64::max)
                - p.iter().map(|v| v.y).fold(f64::MAX, f64::min)
                > 0.060
        );
        assert!(
            0.84 < model.shaft_span_m
                && model.shaft_span_m < model.playing_m
                && model.playing_m < 1.2
        );
        for h in 0..=102 {
            assert_eq!(tee_height(&name, &json!({"tee_mm":h}))?, h as f64 / 1000.)
        }
        for bad in [
            json!(-1),
            json!(true),
            json!(false),
            json!(35.0),
            json!(0.5),
            json!(null),
            json!("1"),
            json!(103),
        ] {
            assert!(tee_height(&name, &json!({"tee_mm":bad})).is_err())
        }
    }
    for (k, n) in [("W", 3), ("H", 2), ("i", 2)] {
        for j in n..9 {
            assert!(
                spec(&format!("{j}{k}"))?.shaft_span_m
                    > spec(&format!("{}{k}", j + 1))?.shaft_span_m
            )
        }
    }
    for bad in ["GW 44°", "SW 52°", "LW 57°", "PW 70°"] {
        assert!(club_name(bad).is_err())
    }
    assert_eq!(tee_height("Driver", &json!({}))?, 0.035);
    assert_eq!(tee_height("3W", &json!({}))?, 0.);
    Ok(())
}
#[test]
fn motion_and_blade_in_authored_and_available_native_layers() -> Result<()> {
    let mut p = scene();
    let samples = [0., 0.5, 1.].map(|t| {
        let mut q = sample();
        q["ball"][0] = json!(t * 0.10);
        (t, q)
    });
    for club in ["Driver", "7i"] {
        p["club"] = json!(club);
        for stage in stages(build_animated(&p, &samples)?)? {
            assert!(
                stage.contains("metersPerUnit = 1") && stage.contains("timeCodesPerSecond = 240")
            );
            assert_eq!(
                stage
                    .matches("matrix4d xformOp:transform.timeSamples")
                    .count(),
                3
            );
            assert_eq!(stage.matches("0.5: (").count(), 3);
            assert!(stage.contains(if club == "Driver" {
                "def Mesh \"Crown\""
            } else {
                "def Mesh \"Blade\""
            }));
            assert!(stage.contains("double radius = 0.021335"));
        }
    }
    assert!(build_animated(&p, &[(0., sample()), (0., sample())]).is_err());
    Ok(())
}
#[test]
fn independent_room_and_photographic_range() -> Result<()> {
    let mut p = scene();
    p["room_only"] = json!(true);
    p["tee"] = json!(0.);
    p["scene"] =
        json!({"ball":"orange","finish":"satin","environment":"simulator","disturbance":"none"});
    for stage in stages(build_stage(&p)?)? {
        for key in [
            "def Mesh \"Towel\"",
            "def BasisCurves \"PowerLead\"",
            "maps/wood.jpg",
            "def Xform \"Ball\"",
            "def RectLight \"SideFill\"",
        ] {
            assert!(stage.contains(key), "missing {key}")
        }
        for key in [
            "def Xform \"Head\"",
            "def Xform \"Shaft\"",
            "def Cylinder \"Tee\"",
        ] {
            assert!(!stage.contains(key))
        }
    }
    p["room_only"] = json!(false);
    p["scene"] = json!({"seed":201,"environment":"range","ground":"tee-grass","lighting":"overcast","finish":"black","tee_mm":0,"ball":"yellow","disturbance":"none"});
    p["lie"] = json!({"variant":"original","support_m":0.});
    p["venue"] = json!("photographic-v1");
    p["equipment"] = json!(spec("Driver")?);
    for stage in stages(build_stage(&p)?)? {
        for key in [
            "def Mesh \"SurfaceGrass\"",
            "def Mesh \"Crown\"",
            "def Cylinder \"Port\"",
            "def Mesh \"Fringe\"",
            "def Mesh \"TurfTips\"",
            "def Cylinder \"BayPost0\"",
            "def Sphere \"Spare0_0\"",
            "def BasisCurves \"Cord\"",
            "maps/limpopo_golf_course_2k.hdr",
        ] {
            assert!(stage.contains(key), "missing {key}")
        }
    }
    p["tee"] = json!(0.02);
    assert!(build_stage(&p).is_err());
    Ok(())
}
fn pass(ground: &str, low: f64, delay: f64, shift: f64) -> Result<Value> {
    contact::interaction(
        &json!({"club":"7i","control":shift!=0.,"scene":{"ground":ground,"seed":313}}),
        None,
        false,
        |t| {
            (
                V::new(20. * t, shift, 0.010 + low + 120. * (t - delay).powi(2)),
                M::IDENTITY,
            )
        },
    )
}
#[test]
fn swept_contact_and_surface_response() -> Result<()> {
    assert_eq!(pass("fairway", 0.013, 0., 0.)?["kind"], "none");
    let brush = pass("fairway", 0.003, 0., 0.)?;
    assert_eq!(brush["kind"], "brush");
    assert_eq!(contact::response(&brush)?.count(), 0);
    let late = pass("fairway", -0.002, 0.006, 0.)?;
    assert!(value(&late["onset"])? > 0.);
    let heavy = pass("fairway", -0.012, -0.002, 0.)?;
    assert_eq!(heavy["kind"], "divot");
    assert!((value(&heavy["onset"])? + 0.012).abs() < 0.00002);
    assert!((value(&heavy["depth"])? - 0.012).abs() < 1e-7);
    assert!(contact::response(&heavy)?.count() > contact::response(&late)?.count());
    let mat = pass("mat", -0.014, 0., 0.)?;
    assert_eq!(mat["kind"], "brush");
    assert_eq!(contact::response(&mat)?.count(), 0);
    let sand = pass("sand", -0.018, 0.018, 0.)?;
    assert_eq!(sand["kind"], "sand-splash");
    assert!(value(&sand["path"].as_array().unwrap().last().unwrap()[0])? > 0.025);
    assert_eq!(sand["training_ok"], true);
    assert!(pass("fairway", f64::NAN, 0., 0.).is_err());
    Ok(())
}
#[test]
fn control_scrapes_along_its_own_path_and_particles_are_timed() -> Result<()> {
    let a = contact::response(&pass("fairway", -0.005, 0., 0.)?)?;
    let shifted = pass("fairway", -0.005, 0., -0.16)?;
    let b = contact::response(&shifted)?;
    for (p, q) in a.strip.as_flattened().iter().zip(b.strip.as_flattened()) {
        assert!((q.y - p.y - 0.16).abs() < 1e-10);
    }
    assert!(b.grains(b.times[0] - 0.001).iter().all(|v| v.z < 0.));
    let h = |t| b.grains(t).iter().map(|p| p.z).sum::<f64>();
    assert!(h(0.036) > h(0.013));
    assert_eq!(b.grains(0.036), contact::response(&shifted)?.grains(0.036));
    assert_eq!(pass("fairway", 0.016, 0., -0.16)?["kind"], "none");
    Ok(())
}
#[test]
fn excessive_immersion_is_reported_without_adjusting_the_motion() -> Result<()> {
    for (ground, depth, reason) in [
        ("mat", 0.003, "mat_overlap"),
        ("fairway", 0.026, "soil_overlap"),
        ("sand", 0.041, "sand_overlap"),
    ] {
        let case = pass(ground, -depth, 0., 0.)?;
        assert_eq!(case["training_ok"], false);
        assert_eq!(case["exclusions"], json!([reason]));
        assert!((value(&case["overlap"])? - depth).abs() < 1e-8);
    }
    let clipped = pass("mat", -0.014, 0.079, 0.)?;
    assert_eq!(
        clipped["exclusions"],
        json!(["mat_overlap", "contact_window_clipped"])
    );
    let drive = |cc| {
        contact::interaction(
            &json!({"club":"Driver","scene":{"ground":"mat","seed":331}}),
            cc,
            false,
            |t| (V::new(20. * t, 0., 0.019 + 120. * t * t), M::IDENTITY),
        )
    };
    let overlap = value(&drive(Some(460.))?["overlap"])?;
    assert_ne!(value(&drive(None)?["overlap"])?, overlap);
    let floor = sole("Driver", Some(460.), false, false)?
        .into_iter()
        .map(|p| p.z)
        .fold(f64::INFINITY, f64::min);
    assert!((overlap + 0.019 + floor).abs() < 1e-10);
    Ok(())
}
#[test]
fn contact_visibility_and_mark_progression() -> Result<()> {
    let mut plan = scene();
    plan["club"] = json!("7i");
    plan["interaction"] = pass("fairway", -0.012, -0.002, 0.)?;
    let times = [-0.018, -0.001, 0.025, 1.5];
    let frames = times
        .into_iter()
        .enumerate()
        .map(|(i, t)| {
            let mut p = sample();
            p["seconds"] = json!(t);
            (i as f64, p)
        })
        .collect::<Vec<_>>();
    for stage in stages(build_animated(&plan, &frames)?)? {
        let spray = stage
            .split("def Mesh \"Spray\"")
            .nth(1)
            .ok_or("no ejected particles")?;
        for (i, name) in ["invisible", "inherited", "inherited", "invisible"]
            .into_iter()
            .enumerate()
        {
            assert!(spray.contains(&format!("{i}: \"{name}\"")));
        }
    }
    let response = contact::response(&plan["interaction"])?;
    let end = |t| {
        response
            .mark(t)
            .iter()
            .map(|p| p.x)
            .fold(f64::NEG_INFINITY, f64::max)
    };
    assert!(end(-0.001) < end(0.025));
    Ok(())
}
