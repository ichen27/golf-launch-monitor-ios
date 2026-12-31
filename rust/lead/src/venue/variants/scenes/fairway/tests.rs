use super::*;
#[test]
fn level_lie_and_grass_clearance() {
    for i in -30..=30 {
        for j in -20..=20 {
            let x = i as f64 / 20.;
            let y = j as f64 / 20.;
            assert_eq!(height(x, y), 0.);
            assert!(sand(x, y) > 0.);
        }
    }
    let patches = blades();
    let gap = patches
        .iter()
        .flatten()
        .map(|p| p.x.hypot(p.y))
        .fold(f64::INFINITY, f64::min);
    assert!(gap > RADIUS && gap < RADIUS + 0.01);
    assert!(patches
        .iter()
        .all(|[a, _, c]| (0.0..0.012).contains(&(c.z - a.z))));
}
#[test]
fn flag_line_and_bunker_boundaries() -> Result<()> {
    let eye = point(&cameras()["behind"]["eye"])?;
    let a = V::new(eye.y, eye.x, eye.z);
    let b = V::new(PIN[0], PIN[1], height(PIN[0], PIN[1]));
    for i in 0..501 {
        let p = a.lerp(b, i as f64 / 501.);
        assert!(p.z > height(p.x, p.y));
    }
    for [x, y, _, _] in crate::venue::variants::turf::course::BUNKERS {
        assert!(sand(x, y) < 0.);
    }
    assert!(sand(PIN[0], PIN[1]) > 0.);
    Ok(())
}
#[test]
#[ignore = "release build and native OpenUSD for a complete static fairway"]
fn complete_set_reopens_after_relocation() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::create_dir(root.join("fairway"))?;
    for (i, name) in FILES.iter().take(3).enumerate() {
        fs::write(
            if i == 0 {
                root.join(name)
            } else {
                root.join("fairway").join(name)
            },
            "path fixture",
        )?;
    }
    export(root, &root.join("first"))?;
    fs::rename(root.join("first"), root.join("moved"))?;
    let moved = root.join("moved/Set.usdc");
    assert_eq!(dependencies(&moved, root)?.len(), 6);
    let data = usdcat(&moved, Some("/"))?;
    let nodes = prims(&data)?;
    let pole = nodes
        .iter()
        .find(|n| n.path == "/Fairway/Flagstick")
        .ok_or("missing flagstick")?;
    assert!((pole.get("height")?.parse::<f64>()? - 2.286).abs() < 1e-8);
    assert_eq!(pole.get("radius")?.parse::<f64>()?, 0.00635);
    assert!(nodes.iter().any(|p| p.path == "/Fairway/Terrain/Bunkers"));
    for p in &nodes {
        assert!(
            p.kind != "Camera"
                && !matches!(
                    p.path.rsplit('/').next(),
                    Some("Golfer" | "Ball" | "Tee" | "Equipment" | "Mat")
                )
        );
        if p.kind == "Mesh" {
            assert!(p.get("material:binding")?.starts_with("</Fairway/Looks/"));
        }
    }
    Ok(())
}
