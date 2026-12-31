use super::*;
use crate::local::geometry::{prims, vector};

#[test]
fn shelf_clearance_sun_and_missing_assets() -> Result<()> {
    let root = tempfile::tempdir().map_err(error)?;
    let eye = V::new(-1.84, 0.9, 0.95);
    let home = V::new(0.032, RADIUS, 0.78);
    assert!(install(root.path(), V::ZERO, eye, None, None).is_err());
    assert!(install(root.path(), home, eye, Some("absent"), None).is_err());
    assert!(install(root.path(), home, eye, Some("dusk"), None).is_err());
    assert!(install(root.path(), home, V::ZERO, None, None).is_err());
    assert!(light(None, [0., -5., 500., 500., 4500.]).is_err());
    for params in [
        [0_f64, 30., 650., 530., 4000.],
        [270., 60., 1200., 650., 6150.],
        [40., 60., 0., 1150., 7000.],
    ] {
        let az = params[0].to_radians();
        let alt = params[1].to_radians();
        assert!((aim(params)? * V::Z).abs_diff_eq(
            V::new(az.cos() * alt.cos(), az.sin() * alt.cos(), alt.sin()),
            1e-8
        ));
        let sky = light(None, params)?;
        assert!(
            sky.contains("xformOp:rotateZ = 84")
                && sky.contains(&format!("inputs:intensity = {}", params[3]))
        );
    }
    for i in 0..4 {
        let ([x0, x1, y0, y1], seams) = PADS[i];
        let [x, y, z] = TEES[i];
        assert!(x1.min(y1) < 2. && (-x0).min(x1).min(-y0).min(y1) > 0.2);
        assert!((x0..x1).contains(&x) && (y0..y1).contains(&y) && z > 0.025 && x.hypot(y) > 0.12);
        assert!(seams.iter().all(|v| v.abs() > 0.035));
        assert!([&[y0][..], seams, &[y1]]
            .concat()
            .windows(2)
            .all(|v| v[1] - v[0] > 0.05));
        assert_eq!(
            BALL_COLORS[i],
            if matches!(i, 1 | 2) { YELLOW } else { WHITE }
        );
        let sky = light(Some(i), LIGHTS[i])?;
        assert_eq!(sky.contains("sunset"), i == 3);
        assert!(sky.contains(&format!("inputs:intensity = {}", LIGHTS[i][2])));
        assert!(light(Some(i), [270., 40., 48., 910., 6100.])?.contains("inputs:intensity = 910"));
    }
    Ok(())
}
#[test]
fn public_assets_grounded_lane_and_accessories() -> Result<()> {
    let root = tempfile::tempdir().map_err(error)?;
    let maps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/omniverse/fidelity/maps");
    let dest = prepare(root.path(), &maps, None, None, None)?;
    assert_eq!(
        fs::read(dest.join("carpet").join(COLOR)).map_err(error)?,
        fs::read(maps.join("Grass005_1K-JPG_Color.jpg")).map_err(error)?
    );
    let mut s = Layer::default();
    let mut b = Layer::default();
    plain::bay(&mut s, &mut b, V::new(0.032, -0.78, RADIUS));
    let parts = prims(&s.world)?;
    let find = |name: &str| {
        parts
            .iter()
            .find(|p| p.path == name)
            .ok_or("missing range mesh")
    };
    let (lane, _) = find("/Station2Cover1")?.shape()?;
    assert_eq!(lane.len(), 4);
    let mean = lane.iter().map(|p| V::from(p.map(f64::from))).sum::<V>() / 4.;
    assert!(mean.abs_diff_eq(V::new(0.032, -0.78, 0.), 1e-6));
    let (pile, _) = find("/Pile")?.shape()?;
    assert!(pile.iter().all(|p| (p[1] + 0.78).abs() > 0.03));
    let balls = parts
        .iter()
        .filter(|p| p.kind == "Sphere")
        .collect::<Vec<_>>();
    assert!(balls.len() > 10);
    for p in balls {
        let [r] = vector(p.get("radius")?)?;
        assert_eq!(r * 2., 0.04267);
        assert!((p.transform()?.w_axis.y + 0.78).abs() > 0.45)
    }
    for i in 0..4 {
        let mut s = Layer::default();
        let mut b = Layer::default();
        equipment::props(&mut s, &mut b, i);
        assert_eq!(s.world.contains("Mesh \"Screen\""), matches!(i, 0 | 3));
        assert_eq!(b.world.contains("Cube \"Tray\""), matches!(i, 1 | 3));
        assert_eq!(s.world.contains("Sphere \"Ball0\""), matches!(i, 2 | 3));
        assert_eq!(s.world.contains("Mesh \"Canopy\""), i == 0);
    }
    Ok(())
}

#[test]
#[ignore = "private reference USD sets, requires usdcat"]
fn archived_meshes() -> Result<()> {
    let root = rig::pose::archive()?.0;
    let temp = tempfile::tempdir().map_err(error)?;
    for style in [
        None,
        Some("daylight"),
        Some("overcast"),
        Some("olive"),
        Some("dusk"),
    ] {
        let study = root.with_file_name(if style.is_some() {
            "range-matched-20261218"
        } else {
            "range-camera-20261218"
        });
        let shot = read(&study.join("shot.json"))?;
        let folder = study.join("Scene");
        let home = super::super::super::vector(&shot["ball_m"])?;
        let scene = install(&folder, home, V::Y, style, None)?;
        let src=format!("#usda 1.0\n(\n metersPerUnit = 1\n upAxis = \"Z\"\n)\ndef Xform \"World\" {{\n{scene}\n}}\n");
        let path = temp.path().join("case.usda");
        fs::write(&path, src).map_err(error)?;
        let actual = usdcat(&path, None)?;
        let expected = usdcat(
            &folder.join(format!("{}.usdc", style.unwrap_or("Range"))),
            Some("/World/Range"),
        )?;
        let made = prims(&actual)?;
        let frozen = prims(&expected)?;
        let mut count = 0;
        let mut gap = 0f64;
        let mut vertices = 0;
        let selected = |p: &&crate::local::geometry::Prim<'_>| {
            p.path.starts_with("/World/Range/")
                && matches!(p.kind, "Mesh" | "Sphere" | "Cylinder" | "Cube")
        };
        for p in frozen.iter().filter(selected) {
            let q = made
                .iter()
                .find(|v| v.path == p.path)
                .ok_or_else(|| format!("missing {}", p.path))?;
            assert_eq!(p.kind, q.kind);
            if p.kind == "Mesh" {
                let (a, ta) = p.shape()?;
                let (b, tb) = q.shape()?;
                assert_eq!(a.len(), b.len(), "{} vertices", p.path);
                assert!(ta == tb, "{} topology", p.path);
                vertices += a.len();
                for (x, y) in a.iter().zip(&b) {
                    for j in 0..3 {
                        gap = gap.max((x[j] - y[j]).abs() as f64);
                    }
                }
            } else {
                let a = p.transform()?;
                let b = q.transform()?;
                assert!(a.w_axis.abs_diff_eq(b.w_axis, 2e-6), "{} position", p.path);
            }
            count += 1;
        }
        assert_eq!(count, made.iter().filter(selected).count());
        eprintln!("{style:?}: {count} prims, {vertices} vertices, maximum drift {gap} m");
        assert!(count > 10 && vertices > 100000 && gap < 2e-5);
    }
    Ok(())
}
