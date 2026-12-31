use super::*;
#[test]
fn only_static_objects() {
    for (name, kind, hidden, groups) in [
        ("Blade", "MESH", false, vec!["Player and cameras"]),
        ("Skeleton", "ARMATURE", false, vec![]),
        ("Bay ball", "MESH", false, vec![]),
        ("Home ball", "MESH", false, vec![]),
        ("View Lead", "CAMERA", false, vec![]),
        ("Bottle", "MESH", true, vec![]),
    ] {
        assert!(!include(name, kind, hidden, &groups));
    }
    assert!(include("Spare white ball", "MESH", false, &[]));
    assert!(include("Screen bounce", "LIGHT", false, &[]));
}
#[test]
fn world_uv_on_floor_and_wall() -> Result<()> {
    let p = [V::ZERO, V::X * 1.15, V::Y * 1.15, V::Z * 1.15];
    let uv = surface_uv(&p, &[0, 1, 2, 0, 2, 3], &[3, 3], "Olive hitting carpet")?;
    assert_eq!(uv, [[0., 0.], [1., 0.], [0., 1.]].repeat(2));
    assert!(surface_uv(&p, &[0, 1, 7], &[3], "Desk oak").is_err());
    Ok(())
}
#[test]
fn reject_foreign_or_animated_input() -> Result<()> {
    let d = tempfile::tempdir()?;
    let file = d.path().join("Other.blend");
    fs::write(&file, "changed")?;
    assert!(install(&file, &d.path().join("out"), None, [3.5, 5.], 1.2).is_err());
    assert!(safe(d.path(), "../outside.jpg").is_err());
    assert!(valid("Home", 0., 1.2).is_err());
    assert!(valid("Bay", 1., f64::NAN).is_err());
    Ok(())
}
#[test]
fn relocated_screen_and_panel() -> Result<()> {
    if std::process::Command::new("usdcat")
        .arg("--help")
        .output()
        .is_err()
    {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let scene = json!({
 "lights":[{"name":"Camera fill","color":[1.,0.98,0.96],"transform":[[1,0,0,0],[0,1,0,-1],[0,0,1,2],[0,0,0,1]]}],
 "materials":{(SCREEN):{"color":[0.04,0.04,0.04],"roughness":0.96,"metal":0}},
 "objects":[{"name":"Screen","material":SCREEN,"file":"screen.npz"}]});
    save(&dir.join("Bay.json"), &scene)?;
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/range/unity/tour.png"),
        dir.join("screen.png"),
    )?;
    let mut w = npz::Writer::create(&dir.join("screen.npz"))?;
    w.rows("points", &[[0., 3., 0.], [1., 3., 0.], [0., 3., 1.]])?;
    w.rows("normals", &[[0., -1., 0.]; 3])?;
    w.rows("uv", &[[0., 0.], [1., 0.], [0., 1.]])?;
    w.integers("indices", &[0, 1, 2])?;
    w.integers("counts", &[3])?;
    w.finish()?;
    author(dir, dir, "Bay", 2., 1.2)?;
    let fresh = dir.join("relocated");
    fs::rename(dir.join("Bay"), &fresh)?;
    portable::validate(&fresh, 1)?;
    let s = usdcat(&fresh.join("Set.usdc"), None)?;
    for check in [
        "def RectLight \"Camera_fill\"",
        "(0, -1, 2, 1)",
        "float inputs:intensity = 1270",
        "float4 inputs:scale = (1.2, 1.2, 1.2, 1)",
        "@./maps/screen.png@",
        "</Set/Looks/Woven_impact_screen>",
    ] {
        assert!(s.contains(check), "{check}");
    }
    Ok(())
}
#[test]
fn fresh_static_exports() -> Result<()> {
    if std::process::Command::new("usdcat")
        .arg("--help")
        .output()
        .is_err()
    {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let source = r#"#usda 1.0
(
 defaultPrim = "Room"
 metersPerUnit = 1
 upAxis = "Z"
)
def Xform "Room" {
 def RectLight "Lamp" {
 float inputs:intensity = 5
 }
 def Mesh "Screen" {
 int[] faceVertexCounts = [3]
 int[] faceVertexIndices = [0,1,2]
 point3f[] points = [(0,3,0),(1,3,0),(0,3,1)]
 rel material:binding = </Room/Cloth>
 }
 def Material "Cloth" {
 def Shader "Color" {
 uniform token info:id = "UsdUVTexture"
 asset inputs:file = @./image.png@
 }
 }
}
"#;
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/range/unity/tour.png"),
        dir.join("image.png"),
    )?;
    for name in SETS {
        fs::write(dir.join(format!("{name}.usda")), source)?;
    }
    let dest = dir.join("out");
    install(dir, &dest, None, [2., 3.], 1.2)?;
    for (name, value) in [("Home", 10), ("Bay", 15)] {
        let out = dest.join(name);
        portable::validate(&out, 1)?;
        let s = usdcat(&out.join("Set.usdc"), None)?;
        assert!(s.contains("</Set/Objects/Room/Cloth>"));
        assert!(s.contains(&format!("float inputs:intensity = {value}")));
        assert!(s.contains("@maps/image.png@"));
    }
    assert!(install(dir, &dest, None, [2., 3.], 1.2).is_err());
    Ok(())
}
#[test]
fn original_blender_and_evaluated_layers() -> Result<()> {
    let Some(root) = std::env::var_os("LEAD_INDOOR_STUDIES").map(PathBuf::from) else {
        return Ok(());
    };
    let src = root.join("shared-golfer-20261218/Indoor.blend");
    let sets = root.join("omni-four-20261218/Scenes");
    let out = tempfile::tempdir()?;
    install(&src, out.path(), Some(&sets), [3.5, 5.], 1.2)?;
    for (name, n) in [("Home", 390), ("Bay", 90)] {
        let folder = out.path().join(name);
        assert_eq!(
            digest(&sets.join(name).join("Set.usdc"))?,
            digest(&folder.join("Set.usdc"))?
        );
        portable::validate(&folder, n)?;
    }
    Ok(())
}
