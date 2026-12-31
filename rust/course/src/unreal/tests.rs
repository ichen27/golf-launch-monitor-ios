use super::*;
use crate::cove::Mesh;
use glam::{Mat4, Vec3};
use serde_json::json;
use std::io::Read;
use zip::ZipArchive;

#[test]
fn adjacent_terrain_patches_have_identical_normals_and_no_missing_faces() -> Result<()> {
    let mut mesh = Mesh::default();
    for j in 0..181 {
        for i in 0..101 {
            let x = (2 * i) as f32 - 100.;
            let z = (2 * j) as f32 - 20.;
            mesh.points.push(Vec3::new(x, 0.001 * (x * x + z * z), z));
            mesh.colors.push(Vec3::splat(0.5));
            if i > 0 && j > 0 {
                let n = j * 101 + i;
                mesh.faces
                    .extend([[n - 102, n - 1, n - 101], [n - 101, n - 1, n]]);
            }
        }
    }
    let groups = parts::patches(&mesh)?;
    assert_eq!(groups.len(), 19);
    assert!(groups.iter().any(|g| g.name == "Green_05"));
    assert!(groups.iter().any(|g| g.name == "Sand_11"));
    let mut out=String::from("#usda 1.0\n(\n defaultPrim = \"Parts\"\n metersPerUnit = 0.01\n upAxis = \"Z\"\n)\ndef Xform \"Parts\" {\n");
    parts::component(&mut out, "ground", "ground", &mesh)?;
    out.push_str("}\n");
    if !has_usd() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("parts.usda");
    fs::write(&path, out)?;
    let src = layer::usdcat(&path)?;
    let stage = layer::Layer::open(&src)?;
    let mut seen = BTreeMap::new();
    let mut restored = Vec::new();
    let mut duplicates = 0;
    for g in groups {
        let m = stage.find(&format!("/Parts/ground/{}/Geometry", g.name))?;
        let points = m.tuples::<3>("points")?;
        let normals = m.tuples::<3>("normals")?;
        let uv = m.tuples::<2>("primvars:st")?;
        for (k, &id) in g.source.iter().enumerate() {
            let p = mesh.points[id];
            assert_eq!(points[k], [p.x, p.z, p.y].map(|x| x * CM as f32));
            assert_eq!(uv[k], [(p.x + 100.) / 200., (p.z + 20.) / 360.]);
            assert!((Vec3::from_array(normals[k]).length() - 1.).abs() < 1e-6);
            if let Some(n) = seen.insert(id, normals[k]) {
                assert_eq!(n, normals[k]);
                duplicates += 1;
            }
        }
        for &[a, c, b] in layer::numbers::<usize>(m.get("faceVertexIndices")?)?
            .as_chunks::<3>()
            .0
        {
            restored.push([a, b, c].map(|k| g.source[k] as u32));
        }
    }
    assert!(duplicates > 0);
    restored.sort_unstable();
    mesh.faces.sort_unstable();
    assert_eq!(restored, mesh.faces);
    Ok(())
}
fn has_usd() -> bool {
    std::process::Command::new("usdcat")
        .arg("--help")
        .output()
        .is_ok()
}
#[test]
fn relocated_drive_binds_physical_units_and_editable_components() -> Result<()> {
    if !has_usd() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mesh = Mesh {
        points: vec![Vec3::ZERO, Vec3::Z, Vec3::X],
        faces: vec![[0, 1, 2]],
        colors: vec![Vec3::splat(0.6); 3],
    };
    let parts: Meshes = ["ground", "water", "ocean", "ball", "thorn-2"]
        .into_iter()
        .map(|name| (name.into(), mesh.clone()))
        .collect();
    let mut rows: Instances = parts
        .keys()
        .map(|k| (k.clone(), Mat4::from_translation(Vec3::new(1., 2., 3.))))
        .collect();
    rows.push(("thorn-2".into(), Mat4::IDENTITY));
    let frames=(0..41).map(|i|json!({"eye":[0.,1.,-1.],"aim":[0.,1.,0.],"ball":[0.,2.,(i as f64-35.).max(0.)],"fov":60.-i as f64/4.})).collect::<Vec<_>>();
    let views = ["tee", "water", "bunker", "green"]
        .into_iter()
        .zip(&frames)
        .map(|(k, v)| (k.into(), v.clone()))
        .collect();
    for k in ["Ground.jpg", "Sky.jpg"] {
        let file = fs::File::create_new(root.join(k))?;
        jpeg_encoder::Encoder::new(file, 90).encode(
            &[255; 96],
            8,
            4,
            jpeg_encoder::ColorType::Rgb,
        )?;
    }
    export(&root.join("new"), &parts, &rows, &frames, &views, root)?;
    for k in ["Ground.jpg", "Sky.jpg"] {
        fs::remove_file(root.join(k))?;
    }
    let moved = root.join("moved");
    fs::rename(root.join("new"), &moved)?;
    let path = moved.join("Cove.usda");
    verify(&path, &frames, &views)?;
    let src = layer::usdcat(&path)?;
    let layer = layer::Layer::open(&src)?;
    let ground = layer.find("/Cove/Course/ground_0001")?;
    assert_eq!(ground.get("instanceable")?, "true");
    let m = layer::fixed::<16>(ground.get("xformOp:transform")?)?;
    assert!(V::from_slice(&m[12..15]).abs_diff_eq(V::new(91.44, 274.32, 182.88), 1e-8));
    let geometry = layer.find(&ground.geometry()?)?;
    let points = geometry.tuples::<3>("points")?;
    let face = layer::fixed::<3>(geometry.get("faceVertexIndices")?)?;
    let [a, b, c] = face.map(|id| Vec3::from_array(points[id as usize]));
    assert!((b - a).cross(c - a).z > 0.);
    assert_eq!(geometry.tuples::<2>("primvars:st")?[1], [0.5, 21. / 360.]);
    let material = geometry.get("material:binding")?.trim_matches(['<', '>']);
    assert!(layer
        .find(&format!("{material}/Turf"))?
        .get("inputs:file")?
        .contains("Ground.jpg"));
    assert!(src.contains("36: \"inherited\""));
    assert!(src.contains("inputs:roughness = 0.27"));
    assert!(src.contains("inputs:ior = 1.333"));
    Ok(())
}
fn unzip(root: &Path, s: &str) -> Result<()> {
    let mut archive = ZipArchive::new(fs::File::open(repo().join("studies/cove/media/Cove.zip"))?)?;
    let mut src = archive.by_name(&format!("Cove/{s}"))?;
    let mut dst = fs::File::create_new(root.join(s))?;
    std::io::copy(&mut src, &mut dst)?;
    Ok(())
}
#[test]
fn published_cameras_actor_placements_and_native_arrays() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    for s in [
        "Ground.jpg",
        "Sky.jpg",
        "Ryegrass.png",
        "Cove.usda",
        "Components.usdc",
        "CoveMeshes.zip",
        "frames.json",
        "Details.json",
    ] {
        unzip(root, s)?;
    }
    let output = prepare(root)?;
    assert!(prepare(root).is_err());
    let recipe: Value = serde_json::from_slice(&fs::read(output.join("scene.json"))?)?;
    assert_eq!(recipe["frames"].as_array().unwrap().len(), 264);
    assert_eq!(recipe["details"].as_object().unwrap().len(), 4);
    if !has_usd() {
        return Ok(());
    }
    let media = repo().join("studies/cove/media");
    let frames: Vec<Value> = serde_json::from_slice(&fs::read(media.join("frames.json"))?)?;
    let stills: Vec<Value> = serde_json::from_slice(&fs::read(media.join("stills.json"))?)?;
    let views: Views = ["tee", "bunker", "green", "water"]
        .into_iter()
        .zip(stills)
        .map(|(k, v)| (k.into(), v))
        .collect();
    let path = root.join("Cove.usda");
    verify(&path, &frames, &views)?;
    let regenerated = pack(&path, &root.join("new"))?;
    let mut first = ZipArchive::new(fs::File::open(root.join("CoveMeshes.zip"))?)?;
    let mut second = ZipArchive::new(fs::File::open(regenerated)?)?;
    assert_eq!(first.len(), 67);
    assert_eq!(second.len(), first.len());
    let mut vertices = 0;
    let mut max = 0_f32;
    for i in 0..first.len() {
        let mut a = first.by_index(i)?;
        let mut b = second.by_name(a.name())?;
        let (mut x, mut y) = (vec![], vec![]);
        a.read_to_end(&mut x)?;
        b.read_to_end(&mut y)?;
        if a.name() == "manifest.json" {
            let mut old: Vec<Value> = serde_json::from_slice(&x)?;
            let mut new: Vec<Value> = serde_json::from_slice(&y)?;
            old.sort_by_key(|p| p["name"].to_string());
            new.sort_by_key(|p| p["name"].to_string());
            assert_eq!(old.len(), new.len());
            let mut count = 0;
            for (old, new) in old.iter().zip(&new) {
                assert_eq!(old["name"], new["name"]);
                assert_eq!(old["surface"], new["surface"]);
                let a: Vec<([f64; 3], f64, [f64; 3])> =
                    serde_json::from_value(old["poses"].clone())?;
                let b: Vec<([f64; 3], f64, [f64; 3])> =
                    serde_json::from_value(new["poses"].clone())?;
                assert_eq!(a.len(), b.len());
                count += a.len();
                for ((p, angle, s), (q, yaw, t)) in a.into_iter().zip(b) {
                    assert!(
                        (angle - yaw).abs() < 1e-9
                            && V::from_array(p).abs_diff_eq(V::from_array(q), 1e-9)
                            && V::from_array(s).abs_diff_eq(V::from_array(t), 1e-9)
                    );
                }
            }
            eprintln!("Cove placements checked: {count}");
        } else if a.name().ends_with(".indices") {
            assert!(x == y, "triangle order mismatch for {}", a.name());
        } else {
            assert_eq!(x.len(), y.len());
            vertices += x.len() / 44;
            for (p, q) in x.as_chunks::<4>().0.iter().zip(y.as_chunks::<4>().0) {
                max = max.max((f32::from_le_bytes(*p) - f32::from_le_bytes(*q)).abs())
            }
        }
    }
    eprintln!("Cove vertices checked: {vertices}, maximum channel error: {max:e}");
    assert!(max < 2e-6);
    Ok(())
}
