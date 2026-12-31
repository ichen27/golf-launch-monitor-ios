use super::*;
fn shot() -> Value {
    json!({"fps":240,"impact":324,"ball_m":[0.029,RADIUS,0.83],"velocity_mps":[37.5,12.5,1.5]})
}
#[test]
fn fixed_views_and_both_clocks() -> Result<()> {
    let c = cameras();
    let shot = shot();
    assert!(
        number(&c["lead"]["eye"][0])? > 0.
            && number(&c["behind"]["eye"][1])? < 0.
            && number(&c["trail"]["eye"][1])? > 0.
    );
    assert!((number(&c["lead"]["matrix"][2][2])? + 58f64.to_radians().sin()).abs() < 1e-9);
    let rows = schedule(&shot, "daylight", false)?;
    assert_eq!(rows.len(), 86);
    assert_eq!(rows[40]["key"], 324);
    assert_eq!(rows[73]["key"], 324);
    for id in STATIONS {
        let camera = &c[id];
        let addr = ball_label(camera, &shot, 4.)?;
        assert_eq!(addr, ball_label(camera, &shot, 324.)?);
        assert_ne!(addr, ball_label(camera, &shot, 325.)?);
        assert_eq!(addr["in_frame"], true);
        assert!((10.0..20.0).contains(&number(&addr["diameter_px"])?));
        assert_eq!(ball_label(camera, &shot, 484.)?["in_frame"], id == "behind");
        let (matrix, f) = camera_pose(camera, &shot)?;
        let dims = P::new(number(&camera["width"])?, number(&camera["height"])?);
        assert_eq!(dims.x < dims.y, id == "behind");
        for row in &rows {
            let key = number(&row["key"])?;
            let label = ball_label(camera, &shot, key)?;
            if label["in_frame"] == true {
                let p = TO_STAGE * render::stage::ball_at(&shot, key, None)?.unwrap();
                let eye = matrix.inverse().transform_point3(p);
                let xy = (dims - 1.) * 0.5
                    + eye.truncate() * P::new(1., -1.) * (f * dims.x / 36. / -eye.z);
                assert!(xy.abs_diff_eq(point(&label["center_px"])?, 1e-4));
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "needs native OpenUSD"]
fn relocated_views_preserve_labels_and_dependencies() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(error)?;
    let root = tmp.path();
    fs::create_dir_all(root.join("Scene/venue")).map_err(error)?;
    fs::write(root.join("Scene/venue/SOURCES.md"), "fixture").map_err(error)?;
    let shot = shot();
    write_new(&root.join("shot.json"), &shot)?;
    let sphere = ball(&shot, Some("daylight"), None)?;
    export::save(
        &root.join("Scene/daylight.usdc"),
        &format!("{HEADER})\ndef Xform \"World\" {{\n{sphere}\n}}\n"),
    )?;
    views(root, &root.join("study"))?;
    let dest = root.join("relocated");
    fs::rename(root.join("study"), &dest).map_err(error)?;
    let file = dest.join("Scene/Views.usda");
    assert_eq!(dependencies(&file, &dest)?.len(), 2);
    let src = usdcat(&file, Some("/World"))?;
    let nodes = prims(&src)?;
    let labels = read(&dest.join("labels.json"))?;
    for (id, name) in STATIONS.into_iter().zip(["Trail", "Lead", "Behind"]) {
        let cam = &cameras()[id];
        let n = nodes
            .iter()
            .find(|p| p.path == format!("/World/{name}"))
            .ok_or("missing camera")?;
        let rows = list(&labels[id])?;
        assert_eq!(rows.len(), 86);
        let (m, f) = camera_pose(cam, &shot)?;
        assert!(m.abs_diff_eq(n.transform()?, 1e-7));
        assert!((f - attr::<1>(n.get("focalLength")?)?[0]).abs() < 1e-5);
    }
    let mut bad = shot.clone();
    bad["velocity_mps"][0] = json!(2.);
    assert!(verify_ball(&file, &bad, &schedule(&shot, "daylight", false)?).is_err());
    Ok(())
}

#[test]
#[ignore = "private source studies and native OpenUSD"]
fn portable_studies() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(error)?;
    let parent = rig::pose::archive()?.0;
    for (study, matched) in [
        ("range-camera-20261218", false),
        ("range-matched-20261218", true),
    ] {
        let root = parent.with_file_name(study);
        let new = tmp.path().join(study);
        let scene = new.join("Scene");
        export(&root, &scene, matched)?;
        if matched {
            fs::copy(root.join("shot.json"), new.join("shot.json")).map_err(error)?;
            views(&new, &tmp.path().join("views"))?;
        } else {
            let stage = scene.join("Range.usdc");
            let plan = read(&root.join("plan.json"))?;
            for (name, values) in plan["lights"].as_object().unwrap() {
                let test = scene.join("variant.usda");
                let layer=format!("{HEADER} subLayers = [@./Range.usdc@]\n)\nover \"World\" (variants = {{ string daylight = \"{name}\" }}) {{}}\n");
                fs::write(&test, layer).map_err(error)?;
                let src = usdcat(&test, Some("/World/Range/Sun,/World/Range/Sky"))?;
                let nodes = prims(&src)?;
                for (path, key, index) in [
                    ("Sun", "inputs:intensity", 2),
                    ("Sky", "inputs:intensity", 3),
                    ("Sun", "inputs:colorTemperature", 4),
                ] {
                    let n = nodes
                        .iter()
                        .find(|n| n.path == format!("/World/Range/{path}"))
                        .ok_or("missing variant light")?;
                    assert_eq!(attr::<1>(n.get(key)?)?[0], number(&values[index])?);
                }
            }
            assert!(stage.is_file());
        }
    }
    Ok(())
}
