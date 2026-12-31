use super::{cut::*, debris::Parameters, *};
fn sample(depth: f64, twice: bool) -> Result<Cut> {
    let mut sweep = Sweep::new(0.010, 0.00065)?;
    for start in [0.002, 0.012].into_iter().take(if twice { 2 } else { 1 }) {
        for i in 0..20 {
            let y = 0.05 + i as f64 * DX;
            let pts = (-10..=10)
                .map(|k| {
                    let x = k as f64 * DX;
                    V::new(x, y, lie(x, y, 0.010) - depth)
                })
                .collect::<Vec<_>>();
            sweep.observe(start + 0.0001 * i as f64, &pts)?;
        }
    }
    sweep.finish()
}
#[test]
fn clearance_brush_and_repeat_skip_double_excavation() -> Result<()> {
    for d in [-0.003, 0.0005] {
        let field = sample(d, false)?;
        assert_eq!(field.volume(), 0.);
        assert!(fragments(&field, Soil::default())?.is_none());
        assert_eq!(field.soil_entry.is_none(), d < 0.);
    }
    let field = sample(0.00465, false)?;
    assert!((field.volume() - 420. * DX * DX * 0.004).abs() < 1e-14);
    assert_eq!(metrics(&field, None)["contact_ms"], 2.);
    assert!((field.remaining(0., 0.08) - lie(0., 0.08, 0.010) + 0.004).abs() < 1e-12);
    let twice = sample(0.008, true)?;
    assert_eq!(twice.volume(), sample(0.008, false)?.volume());
    assert!(twice.peak_time.iter().all(|&t| t < 0.004));
    let mut sweep = Sweep::new(0.01, 0.)?;
    sweep.observe(1., &[V::ZERO])?;
    assert!(sweep.observe(0., &[V::ZERO]).is_err());
    assert!(sweep.observe(2., &[-V::Z]).is_err());
    Ok(())
}
#[test]
fn deterministic_debris_balances_mass_and_energy() -> Result<()> {
    let field = sample(0.007, false)?;
    let c = fragments(&field, Soil::default())?.unwrap();
    assert!((c.pieces.iter().map(|p| p.mass).sum::<f64>() - field.volume() * 1150.).abs() < 1e-14);
    assert!((c.energy - 0.12 * field.volume() * 120000.).abs() < 1e-12);
    for p in &c.pieces {
        assert!(p.birth >= field.soil_entry.unwrap());
        assert!(p.velocity.length() < 0.55 * field.velocity.length());
    }
    assert_eq!(c, fragments(&field, Soil::default())?.unwrap());
    assert!(fragments(
        &field,
        Soil {
            fraction: 1.5,
            ..Default::default()
        }
    )
    .is_err());
    Ok(())
}
fn piece() -> Fragment {
    Fragment {
        birth: 0.,
        xyz: V::new(0., 0., 0.005),
        velocity: V::new(1., 0., 1.),
        mass: 0.001,
        area: 0.0001,
        radius: 0.005,
    }
}
#[test]
fn birth_and_quadratic_drag_integral() -> Result<()> {
    let cfg = Parameters {
        drag: 0.,
        ..Default::default()
    };
    let times = [-0.02, 0., 0.046, 0.047, 0.09, 0.12];
    let parts = [
        piece(),
        Fragment {
            birth: 0.046,
            xyz: V::new(1., 2., 0.005),
            velocity: V::new(0., -2., 1.5),
            ..piece()
        },
    ];
    let out = cfg.simulate(&times, &parts, |_, _| 0.)?;
    for (&t, row) in times.iter().zip(out) {
        for (p, x) in parts.into_iter().zip(row) {
            let dt = (t - p.birth).max(0.);
            assert!(x.abs_diff_eq(p.xyz + dt * p.velocity - 4.905 * dt * dt * V::Z, 1e-12));
        }
    }
    let parts = [0.001, 0.002].map(|mass| Fragment {
        mass,
        xyz: V::Z,
        velocity: 7. * V::X,
        ..piece()
    });
    let out = Parameters {
        gravity: 0.,
        ..Default::default()
    }
    .simulate(&[0.2], &parts, |_, _| 0.)?;
    for (&p, x) in parts.iter().zip(&out[0]) {
        let r = 0.5 * 1.225 * 0.9 * p.area / p.mass;
        assert!((x.x - (7. * 0.2 * r).ln_1p() / r).abs() < 1e-12);
    }
    assert!(out[0][0].x < out[0][1].x && out[0][1].x < 1.4);
    Ok(())
}
#[test]
fn slopes_friction_and_rest() -> Result<()> {
    let cfg = Parameters {
        drag: 0.,
        ..Default::default()
    };
    let t = (0..=200).map(|i| i as f64 / 200.).collect::<Vec<_>>();
    let out = cfg.simulate(&t, &[piece()], |_, _| 0.)?;
    assert!(out.iter().all(|p| p[0].z >= 0.005));
    let bounce = out[42..].iter().map(|p| p[0].z - 0.005).fold(0., f64::max);
    assert!(bounce > 0. && bounce < 0.003);
    assert_eq!(out[200], out[171]);
    assert!(out[200][0].x < 0.35);
    let frictionless = Parameters {
        friction: 0.,
        ..cfg
    }
    .simulate(&t, &[piece()], |_, _| 0.)?;
    assert!((frictionless[200][0].x - 1.).abs() < 1e-12);
    let slope = |x: f64, y: f64| 0.08 * x - 0.04 * y + 0.02;
    let out = Parameters::default().simulate(
        &t,
        &[Fragment {
            birth: 0.05,
            ..piece()
        }],
        slope,
    )?;
    assert_eq!(out[0][0], piece().xyz);
    assert!(out[10..]
        .iter()
        .all(|row| row[0].z - slope(row[0].x, row[0].y) >= 0.005 - 1e-12));
    assert_eq!(out[200], out[181]);
    assert_eq!(
        Parameters::default()
            .simulate(&[0., 0.1], &[], slope)?
            .len(),
        2
    );
    assert!(cfg.simulate(&[0., 0.2, 0.1], &[], slope).is_err());
    for bad in [
        Fragment {
            mass: 0.,
            ..piece()
        },
        Fragment {
            radius: -1.,
            ..piece()
        },
        Fragment {
            velocity: V::NAN,
            ..piece()
        },
    ] {
        assert!(cfg.simulate(&[0.], &[bad], slope).is_err());
    }
    assert!(cfg.simulate(&[0.], &[piece()], |_, _| f64::NAN).is_err());
    for bad in [
        Parameters { step: 0., ..cfg },
        Parameters { step: 0.1, ..cfg },
        Parameters {
            restitution: 2.,
            ..cfg
        },
    ] {
        assert!(bad.simulate(&[0.], &[piece()], slope).is_err());
    }
    Ok(())
}

#[test]
fn ground_frame_and_skid_on_uphill_green() -> Result<()> {
    use course::{ground_step, surface, terrain};
    let radius = 0.021335;
    for (f, r, expected) in [
        (103., 7.1, "Green"),
        (39., 10.8, "Bunker"),
        (0., 0., "Fairway"),
        (40., 35., "Rough"),
    ] {
        assert_eq!(surface(f, r), expected);
    }
    let (h, frame) = terrain(103., 7.1, radius)?;
    assert!((frame * frame.transpose()).abs_diff_eq(M::IDENTITY, 1e-10));
    assert!(((h + radius - 2.62) * frame.row(2).z - radius).abs() < 1e-10);
    assert!(frame.row(2).x < 0. && frame.row(2).y < 0.);
    assert!(terrain(200., 0., radius).is_err());
    let step = |v, w| {
        ground_step(
            v,
            w,
            frame * (-9.81 * V::Z),
            radius,
            "Green",
            1.22,
            1. / 240.,
        )
    };
    let (skid, spin, _) = step(V::X, V::ZERO)?;
    assert!(skid.x < 1. && spin.y > 0.);
    let up = step(V::X, V::Y / radius)?.0;
    let down = step(-V::X, -V::Y / radius)?.0;
    assert!(up.length() < down.length() && up.y < 0.);
    Ok(())
}
#[test]
fn early_touchdown_shorten_flight_without_retiming() -> Result<()> {
    let mut positions = vec![[0.; 3]; 2];
    for i in 0..481 {
        let t = i as f64 / 240.;
        positions.push([51.5 * t, 3.55 * t, 4.9 * t * (2. - t)]);
    }
    let mut arc = json!({"fps":240,"impact":2,"positions_m":positions,"model":{"spin_decay_percent_per_s":4,"radius_m":0.021335,"gravity_mps2":9.8},"ground":{"contacts":[{"incomingOmega":[0,-300,0],"t":2}]},"summary":{"hang_s":2}});
    let out = course::rollout(&arc, course::landing(&arc)?, |v, _, _| {
        Ok((
            json!({"velocity":[0.9,0.,-0.1*v.z],"omega":[0.,0.,0.]}),
            json!({"Green":[0.,0.,1.5],"Fairway":[0.,0.,1.5],"Bunker":[0.,0.,1.5],"Rough":[0.,0.,1.5]}),
        ))
    })?;
    let summary = &out["summary"];
    let contacts = out["ground"]["contacts"].as_array().unwrap();
    assert!(contacts.len() >= 2);
    let first = &contacts[0];
    let t = number(&summary["hang_s"])?;
    assert!(t < 2. && number(&summary["rest_s"])? > t && number(&summary["roll_yd"])? > 0.);
    assert!((point(&first["position_m"])?.x - 51.5 * t).abs() < 1e-8);
    assert!((point(&first["incomingOmega"])?.y + 300. * (0.04 * (2. - t)).exp()).abs() < 1e-8);
    assert!(point(&first["velocity"])?.dot(point(&first["normal"])?) > 0.);
    assert!(point(&first["incomingVelocity"])?.dot(point(&first["normal"])?) < 0.);
    let path = out["positions_m"].as_array().unwrap();
    assert_eq!(
        path.len(),
        summary["rest_tick"].as_u64().unwrap() as usize + 1
    );
    assert_eq!(path.last().unwrap(), &out["ground"]["rest_position_m"]);
    for row in path {
        let p = point(row)?;
        assert!(p.z >= course::height(p.y, p.x) - 1e-7);
    }
    arc["positions_m"].as_array_mut().unwrap().pop();
    assert!(course::landing(&arc).is_err());
    Ok(())
}
#[test]
#[ignore = "requires DIMPLE_DIVOT and DIMPLE_COURSE_ARC"]
fn arc_bounce_energy_and_all_course_samples() -> Result<()> {
    let checkout = std::path::PathBuf::from(std::env::var("DIMPLE_COURSE_ARC")?);
    let folder = std::path::PathBuf::from(std::env::var("DIMPLE_DIVOT")?);
    let mut solver = course::ArcSolver::new(&checkout)?;
    for name in ["Green", "Fairway"] {
        let (bounce, table) = solver.rebound(V::new(20., 0., -12.), V::new(0., -270., 0.), name)?;
        assert!(point(&bounce["velocity"])?.z > 0.);
        let loss = number(&bounce["absorbedJ"])?;
        assert!(loss > 0. && number(&table[name][2])? > 0.);
        assert!((number(&bounce["beforeJ"])? - number(&bounce["afterJ"])? - loss).abs() < 1e-10);
    }
    let plane = read(&folder.join("level.json"))?;
    let expected = read(&folder.join("physics.json"))?;
    let output = course::on_course(&plane, &checkout)?;
    let mut worst = 0_f64;
    let x = output["positions_m"].as_array().unwrap();
    let y = expected["positions_m"].as_array().unwrap();
    assert_eq!(x.len(), y.len());
    for (a, b) in x.iter().zip(y) {
        worst = worst.max(point(a)?.distance(point(b)?));
    }
    eprintln!("{} course samples, maximum {worst:.3e} m shift", x.len());
    assert!(worst < 1e-7);
    Ok(())
}
// The USD blade and orientation are float32. Bound the integrated error
// by a half-micron layer over the archived footprint, including edge cells.
// Event times, pass counts, footprint endpoints and fragment counts stay exact.
fn integrated_tolerance(old: &Value, key: &str, base: f64) -> Result<f64> {
    if !matches!(key, "volume_cm3" | "grams") {
        return Ok(base);
    }
    let x = number(&old["forward_mm"][1])? - number(&old["forward_mm"][0])?;
    let y = number(&old["width_mm"])?;
    let cell = cut::DX * 1000.;
    let volume_cm3 = (x + cell) * (y + cell) * 0.0005 / 1000.;
    Ok(base.max(if key == "grams" {
        volume_cm3 * 1.15
    } else {
        volume_cm3
    }))
}
#[test]
#[ignore = "requires DIMPLE_DIVOT and OpenUSD"]
fn reconstructed_iron_cuts_and_measured_fragment_budget() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("DIMPLE_DIVOT")?);
    let shot = read(&root.join("Rig/shot.json"))?;
    let release = read(&root.join("physics.json"))?;
    let (raised, _) = sole::sweep(&root.join("Fairway/Swing.usdc"), &shot, 0.010, false)?;
    let (flat, _) = sole::sweep(&root.join("Range/Swing.usdc"), &shot, 0., false)?;
    for (name, field) in [("flat", flat), ("turf", raised)] {
        let pieces = fragments(&field, Soil::default())?;
        let m = metrics(&field, pieces.as_ref());
        let old = &release[name];
        eprintln!("{name}: {m}");
        for key in ["fragments", "contact_ms", "forward_mm"] {
            assert_eq!(m[key], old[key], "{key}");
        }
        for key in [
            "rise_mm",
            "penetration_mm",
            "min_sole_mm",
            "depth_mm",
            "width_mm",
            "work_j",
            "ejection_j",
            "grams",
            "volume_cm3",
        ] {
            let shift = (number(&m[key])? - number(&old[key])?).abs();
            assert!(
                shift < integrated_tolerance(old, key, 0.001)?,
                "{key} shift {shift}"
            );
        }
    }
    Ok(())
}

#[test]
fn launch_plane_uses_forward_negative_right_and_vertical() -> Result<()> {
    let origin = V::new(1., 2., 3.);
    let mut path = vec![[0.; 3]; 625];
    path[325] = [4., 1., 2.];
    let mut arc = json!({"position_axes":["forward","right","up"],"positions_m":path,"impact":324,"fps":240,"summary":{"hang_s":1.}});
    let traj = stage::Trajectory::new(origin, &arc)?;
    assert_eq!(traj.path[324], origin);
    assert_eq!(traj.path[325], origin + V::new(4., -1., 2.));
    let tmp = tempfile::tempdir()?;
    let views = tmp.path().join("Views.usda");
    fs::write(
        &views,
        "#usda 1.0\n(\nendTimeCode = 592\n)\ndef Xform \"World\"\n{\n}\n",
    )?;
    let cameras = traj.bake(tmp.path(), true)?;
    let text = fs::read_to_string(&views)?;
    assert!(text.contains("endTimeCode = 624"));
    assert_eq!(cameras["follow"]["width"], 960);
    let points = crate::pilot::tool::channel::<3>(&text, "translate")?;
    assert_eq!(points[0], (324., origin.to_array()));
    assert_eq!(points[1], (325., [5., 1., 5.]));
    arc["positions_m"][323] = json!([1., 0., 0.]);
    assert!(stage::Trajectory::new(origin, &arc).is_err());
    Ok(())
}

fn mock_surface() -> String {
    // `prims` consumes the four-space hierarchy emitted by native usdcat.
    let mut src = String::from(
        r#"#usda 1.0
def Xform "Fairway"
{
    def Scope "Looks"
    {
    }
    def Scope "Terrain"
    {
        def Mesh "CutAway"
        {
            point3f[] points = [(-0.2,0,0),(-0.2,0.25,0),(0,0,0),(0,0.25,0),(0.2,0,0),(0.2,0.25,0),(0.4,0,0),(0.4,0.25,0)]
            int[] faceVertexIndices = [0,2,3,1,2,4,5,3,4,6,7,5]
            int[] faceVertexCounts = [4,4,4]
        }
    }
    def Scope "Turf"
    {
"#,
    );
    for i in 0..3 {
        src.push_str(&format!(r#"        def Mesh "Blades{i}"
        {{
            point3f[] points = [(-0.001,0.1,-0.0005),(0.001,0.1,-0.0005),(0,0.1,0.005),(0.299,0.1,-0.0005),(0.301,0.1,-0.0005),(0.3,0.1,0.005)]
            int[] faceVertexIndices = [0,1,2,3,4,5]
            int[] faceVertexCounts = [3,3]
        }}
"#));
    }
    src.push_str("    }\n}\n");
    src
}
#[test]
fn procedural_cut_uses_subframe_birth_and_matching_extents() -> Result<()> {
    use crate::local::geometry::{numbers, prims};
    let mut sweep = Sweep::new(0.010, 0.00065)?;
    sweep.observe(0., &[V::new(0., 0.05, 0.013)])?;
    sweep.observe(0.002, &[V::new(0., 0.1, 0.004)])?;
    let field = sweep.finish()?;
    let clumps = fragments(&field, Soil::default())?.unwrap();
    let result = surface::apply(mock_surface(), &field, Some(&clumps), 324., 240.)?;
    let objects = prims(&result)?;
    let get = |name: &str| {
        objects
            .iter()
            .find(|p| p.path.ends_with(&format!("/{name}")) && p.kind == "Mesh")
            .unwrap()
    };
    assert_eq!(
        numbers::<usize>(get("CutAway").get("faceVertexCounts")?)?,
        [4]
    );
    let sample = |name: &str| -> Result<Vec<(f64, Vec<f64>)>> {
        let mesh = get(name);
        let mut vec = vec![];
        for row in mesh.samples["points.timeSamples"]
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let (stamp, points) = row.split_once(':').ok_or("bad time sample")?;
            vec.push((stamp.parse()?, numbers(points)?));
        }
        assert_eq!(
            mesh.samples["extent.timeSamples"]
                .lines()
                .filter(|s| s.contains(':'))
                .count(),
            vec.len()
        );
        Ok(vec)
    };
    let sod = sample("Sod")?;
    for (k, &d) in field.depth.iter().enumerate() {
        assert!((sod[0].1[k * 3 + 2] - sod.last().unwrap().1[k * 3 + 2] - d).abs() < 1e-8);
    }
    let maximum = |row: &[f64]| {
        row.iter()
            .skip(2)
            .step_by(3)
            .copied()
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let soil = sample("Soil")?;
    assert!(maximum(&soil[0].1) < 0.01);
    for name in ["Grass0", "Grass1", "Grass2"] {
        let grass = sample(name)?;
        assert!((maximum(&grass[0].1) - 0.015).abs() < 1e-7);
        assert!(maximum(&grass.last().unwrap().1) < 0.00465);
    }
    for name in ["Earth", "Caps"] {
        let samples = sample(name)?;
        assert_eq!(samples.last().unwrap().0, 592.);
        assert!(samples
            .iter()
            .any(|r| r.0 == 324. + clumps.pieces[0].birth * 240.));
        let points = samples[0].1.as_chunks::<3>().0;
        assert!(points.iter().all(|p| *p == points[0]));
        let last = samples.last().unwrap().1.as_chunks::<3>().0;
        assert!(last.iter().any(|p| p[1] > points[0][1]));
    }
    assert!(surface::apply(result, &field, None, 324., 240.).is_err());
    Ok(())
}
#[test]
fn unstruck_level_and_raised_terrain() -> Result<()> {
    for rise in [0., 0.010] {
        let mut sweep = Sweep::new(rise, 0.00065)?;
        for t in [0., 0.002] {
            sweep.observe(t, &[V::new(0., 0.1, 0.02)])?;
        }
        let source = mock_surface();
        let result = surface::apply(source.clone(), &sweep.finish()?, None, 324., 240.)?;
        assert_eq!(result == source, rise == 0.);
        assert_eq!(result.contains("def Mesh \"Sod\""), rise > 0.);
        for n in ["Earth", "Soil"] {
            assert!(!result.contains(&format!("def Mesh \"{n}\"")));
        }
    }
    Ok(())
}
#[test]
#[ignore = "requires DIMPLE_FOUR, DIMPLE_DIVOT, OpenUSD and release build"]
fn dynamic_fairway_stage_matches_first_contact_and_pass_count() -> Result<()> {
    let source = std::path::PathBuf::from(std::env::var("DIMPLE_FOUR")?);
    let expected = std::path::PathBuf::from(std::env::var("DIMPLE_DIVOT")?);
    let release = read(&expected.join("physics.json"))?;
    let tmp = tempfile::tempdir()?;
    let target = tmp.path().join("baked");
    let report = stage::build(&source, &release, &target, 0.010, 78.)?;
    assert_eq!(report["passes"], release["passes"]);
    for name in ["flat", "turf"] {
        for key in ["contact_ms", "fragments", "forward_mm"] {
            assert_eq!(report[name][key], release[name][key], "{name} {key}");
        }
        for key in ["depth_mm", "grams", "work_j", "volume_cm3"] {
            let delta = (number(&report[name][key])? - number(&release[name][key])?).abs();
            assert!(
                delta < integrated_tolerance(&release[name], key, 0.002)?,
                "{name} {key} delta {delta}"
            );
        }
    }
    let view = target.join("Fairway/Views.usda");
    for path in [
        "/World/Follow",
        "/World/Actor/PlayerIron/Equipment/Head/Blade",
        "/World/Venue/Set/Response/Earth",
        "/World/ShotBall",
    ] {
        let stage = crate::pilot::tool::usdcat(&view, Some(path))?;
        let objects = crate::local::geometry::prims(&stage)?;
        let p = objects
            .iter()
            .find(|p| p.path == path)
            .ok_or_else(|| format!("missing {path}"))?;
        assert!(!p.samples.is_empty(), "{path}");
    }
    Ok(())
}
