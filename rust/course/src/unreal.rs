//! Portable Cove USD exchange, native Unreal mesh cache and editor staging.
//! Author in yards east/up/north, convert to USD centimetres east/north/up,
//! then swap east and north once for the editor's left-handed world.
use crate::{
    cove::{Instances, Meshes},
    repo, Result,
};
use glam::{DMat4, DQuat, DVec3 as V, DVec4};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};
mod layer;
mod native;
mod parts;
mod project;
pub use native::pack;
pub use project::{install, package, prepare, prepare_import};
const CM: f64 = 91.44;
const STRIKE: usize = 36;
type Views = BTreeMap<String, Value>;

fn point(v: &Value) -> Result<V> {
    let [x, y, z]: [f64; 3] = serde_json::from_value(v.clone())?;
    let p = V::new(x, z, y) * CM;
    if !p.is_finite() {
        return Err("non-finite position".into());
    }
    Ok(p)
}
fn identifier(slug: &str) -> String {
    if slug.is_empty() {
        return "_".into();
    }
    slug.char_indices()
        .map(|(i, c)| {
            if c.is_ascii_alphabetic() || i != 0 && c.is_ascii_digit() {
                c
            } else {
                '_'
            }
        })
        .collect()
}
fn matrix(m: DMat4) -> String {
    let mut a = String::from("(");
    for (i, [x, y, z, w]) in m.to_cols_array_2d().into_iter().enumerate() {
        if i != 0 {
            a.push_str(", ")
        }
        write!(a, "({x}, {y}, {z}, {w})").unwrap()
    }
    a.push(')');
    a
}
fn placement(m: glam::Mat4) -> Result<String> {
    let swap = DMat4::from_cols(DVec4::X, DVec4::Z, DVec4::Y, DVec4::W);
    let mut m = swap * m.as_dmat4() * swap;
    if !m.is_finite() || !m.row(3).abs_diff_eq(DVec4::W, 1e-8) {
        return Err("invalid affine placement".into());
    }
    m.w_axis = (m.w_axis.truncate() * CM).extend(1.);
    Ok(matrix(m))
}
fn camera(p: &Value) -> Result<(DMat4, f64)> {
    let eye = point(&p["eye"])?;
    let dir = point(&p["aim"])? - eye;
    let angle = p["fov"].as_f64().ok_or("missing field of view")?;
    if !(angle > 0. && angle < 180.) || dir.cross(V::Z).length() < 1e-8 {
        return Err("invalid Cove camera".into());
    }
    Ok((
        DMat4::look_to_rh(eye, dir.normalize(), V::Z).inverse(),
        10.125 / (0.5 * angle.to_radians()).tan(),
    ))
}
fn write_camera(out: &mut String, name: &str, poses: &[Value], animated: bool) -> Result<()> {
    let mut lens = String::new();
    let mut position = String::new();
    for (i, p) in poses.iter().enumerate() {
        let (m, f) = camera(p)?;
        if animated {
            writeln!(lens, "{i}: {f},").unwrap();
            writeln!(position, "{i}: {},", matrix(m)).unwrap();
        } else {
            lens = f.to_string();
            position = matrix(m);
        }
    }
    let data = |s: String| {
        if animated {
            format!(".timeSamples = {{\n{s}}}")
        } else {
            format!(" = {s}")
        }
    };
    writeln!(
        out,
        r#"def Camera "{name}" {{
float horizontalAperture = 36
float verticalAperture = 20.25
float2 clippingRange = (1, 200000)
float focalLength{}
matrix4d xformOp:transform{}
uniform token[] xformOpOrder = ["xformOp:transform"]
}}"#,
        data(lens),
        data(position)
    )
    .unwrap();
    Ok(())
}
fn trace(out: &mut String, ball: &[V]) {
    out.push_str("def Xform \"Trace\" {\n");
    out.push_str(&parts::material("/Cove/Drive/Trace", "Orange", "tracer"));
    for i in STRIKE..ball.len() {
        let [a, b] = [ball[i - 1], ball[i]];
        if (b - a).length() < 0.001 {
            continue;
        }
        let q = DQuat::from_rotation_arc(V::Z, (b - a).normalize());
        let points = [a, b]
            .into_iter()
            .flat_map(|p| {
                (0..8).map(move |j| {
                    let (s, c) = (j as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
                    (p + q * V::new(c, s, 0.) * (0.019 * CM)).as_vec3()
                })
            })
            .collect::<Vec<_>>();
        writeln!(
            out,
            "def Mesh \"Segment_{i:04}\" (prepend apiSchemas = [\"MaterialBindingAPI\"]) {{"
        )
        .unwrap();
        parts::points(out, &points);
        out.push_str("int[] faceVertexCounts = [4,4,4,4,4,4,4,4]\nint[] faceVertexIndices = [");
        for j in 0..8 {
            let k = (j + 1) % 8;
            write!(out, "{j},{k},{},{},", k + 8, j + 8).unwrap();
        }
        writeln!(out,"]\nuniform token subdivisionScheme = \"none\"\nrel material:binding = </Cove/Drive/Trace/Orange>\ntoken visibility = \"invisible\"\ntoken visibility.timeSamples = {{\n0: \"invisible\",\n{i}: \"inherited\",\n}}\n}}").unwrap();
    }
    out.push_str("}\n");
}
fn lighting(out: &mut String) {
    let sun = DMat4::from_quat(DQuat::from_rotation_arc(
        V::Z,
        V::new(-0.58, -0.34, 0.74).normalize(),
    ));
    writeln!(
        out,
        r#"def DomeLight "Sky" {{
asset inputs:texture:file = @./Sky.jpg@
token inputs:texture:format = "latlong"
matrix4d xformOp:transform = ((-1,0,0,0),(0,0,1,0),(0,1,0,0),(0,0,0,1))
uniform token[] xformOpOrder = ["xformOp:transform"]
}}
def DistantLight "Sun" {{
float inputs:intensity = 50000
float inputs:angle = 1
matrix4d xformOp:transform = {}
uniform token[] xformOpOrder = ["xformOp:transform"]
}}"#,
        matrix(sun)
    )
    .unwrap()
}
fn drive(out: &mut String, frames: &[Value], views: &Views) -> Result<()> {
    out.push_str("def Xform \"Drive\" {\n");
    write_camera(out, "Follow", frames, true)?;
    let ball = frames
        .iter()
        .map(|f| point(&f["ball"]))
        .collect::<Result<Vec<_>>>()?;
    out.push_str("def Xform \"Ball\" (prepend references = @./Components.usdc@</Parts/ball>) {\ndouble3 xformOp:translate.timeSamples = {\n");
    for (i, p) in ball.iter().enumerate() {
        writeln!(out, "{i}: ({}, {}, {}),", p.x, p.y, p.z).unwrap()
    }
    out.push_str("}\nuniform token[] xformOpOrder = [\"xformOp:translate\"]\n}\n");
    trace(out, &ball);
    out.push_str("}\n");
    if !views.is_empty() {
        out.push_str("def Xform \"Inspect\" {\n");
        let mut names = BTreeSet::new();
        for (name, p) in views {
            let key = identifier(name);
            if !names.insert(key.clone()) {
                return Err("duplicate camera name".into());
            }
            write_camera(out, &key, std::slice::from_ref(p), false)?;
        }
        out.push_str("}\n");
    }
    Ok(())
}
fn check_camera(p: &Value, m: [f64; 16], f: f64) -> Result<()> {
    let (expected, focal) = camera(p)?;
    let observed = DMat4::from_cols_array(&m);
    if !expected.abs_diff_eq(observed, 1e-6) || (focal - f).abs() > 1e-6 * focal || !f.is_finite() {
        return Err("camera differs from requested view".into());
    }
    Ok(())
}
fn verify(path: &Path, frames: &[Value], views: &Views) -> Result<()> {
    let src = layer::usdcat(path)?;
    let stage = layer::Layer::open(&src)?;
    for (k, v) in [
        ("timeCodesPerSecond", 24),
        ("startTimeCode", 0),
        ("endTimeCode", frames.len() - 1),
    ] {
        if stage.global.get(k)?.parse::<usize>()? != v {
            return Err("wrong drive timing".into());
        }
    }
    let follow = stage.find("/Cove/Drive/Follow")?;
    let matrices = follow.samples::<16>("xformOp:transform.timeSamples")?;
    let focal = follow.samples::<1>("focalLength.timeSamples")?;
    let ball = stage
        .find("/Cove/Drive/Ball")?
        .samples::<3>("xformOp:translate.timeSamples")?;
    if [ball.len(), matrices.len(), focal.len()]
        .iter()
        .any(|&n| n != frames.len())
    {
        return Err("incomplete drive".into());
    }
    for (i, p) in frames.iter().enumerate() {
        check_camera(p, matrices[i], focal[i][0])?;
        if !V::from_array(ball[i]).abs_diff_eq(point(&p["ball"])?, 1e-6) {
            return Err("drive centre mismatch".into());
        }
    }
    for (name, p) in views {
        let node = stage.find(&format!("/Cove/Inspect/{}", identifier(name)))?;
        check_camera(
            p,
            layer::fixed(node.get("xformOp:transform")?)?,
            node.get("focalLength")?.parse()?,
        )?;
    }
    stage.find("/Cove/Drive/Ball/Geometry")?.get("points")?;
    for p in &stage.prims {
        if let Some(name) = p
            .path
            .strip_prefix("/Cove/Course/")
            .filter(|s| !s.contains('/'))
        {
            if name.starts_with("ground_") && stage.find(&p.geometry()?).is_err() {
                let prefix = format!("{}/", p.path);
                let mut count = 0;
                for child in &stage.prims {
                    if child
                        .path
                        .strip_prefix(&prefix)
                        .is_some_and(|s| !s.contains('/'))
                    {
                        stage.find(&child.geometry()?)?.get("points")?;
                        count += 1;
                    }
                }
                if count != 19 {
                    return Err("unresolved ground patches".into());
                }
            } else {
                stage.find(&p.geometry()?)?.get("points")?;
            }
        }
    }
    Ok(())
}
pub fn export(
    out: &Path,
    meshes: &Meshes,
    instances: &Instances,
    frames: &[Value],
    views: &Views,
    finishes: &Path,
) -> Result<PathBuf> {
    if frames.is_empty() || !meshes.contains_key("ball") || !meshes.contains_key("ground") {
        return Err("a drive, ball mesh and ground are required".into());
    }
    let mut parts=String::from("#usda 1.0\n(\n defaultPrim = \"Parts\"\n metersPerUnit = 0.01\n upAxis = \"Z\"\n)\ndef Xform \"Parts\" {\n");
    let mut names = BTreeSet::new();
    let mut terrain = BTreeSet::new();
    for (slug, mesh) in meshes {
        let key = identifier(slug);
        if !names.insert(key.clone()) {
            return Err("mesh identifier collision".into());
        }
        if !parts::component(&mut parts, &key, slug, mesh)?.is_empty() {
            terrain.insert(slug);
        }
    }
    parts.push_str("}\n");
    let mut scene=format!("#usda 1.0\n(\n defaultPrim = \"Cove\"\n metersPerUnit = 0.01\n upAxis = \"Z\"\n framesPerSecond = 24\n timeCodesPerSecond = 24\n startTimeCode = 0\n endTimeCode = {}\n)\ndef Xform \"Cove\" {{\ndef Xform \"Course\" {{\n",frames.len()-1);
    let mut counts = BTreeMap::new();
    for (slug, transform) in instances {
        if slug == "ball" {
            continue;
        }
        if !meshes.contains_key(slug) {
            return Err(format!("missing design {slug}").into());
        }
        let key = identifier(slug);
        let count = counts.entry(slug).or_insert(0);
        *count += 1;
        writeln!(scene,"def Xform \"{key}_{count:04}\" (\n instanceable = {}\n prepend references = @./Components.usdc@</Parts/{key}>\n) {{\nmatrix4d xformOp:transform = {}\nuniform token[] xformOpOrder = [\"xformOp:transform\"]\n}}",!terrain.contains(slug),placement(*transform)?).unwrap()
    }
    scene.push_str("}\n");
    lighting(&mut scene);
    drive(&mut scene, frames, views)?;
    scene.push_str("}\n");
    if out.symlink_metadata().is_ok() {
        return Err("expected new Cove project directory".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let dir = tempfile::tempdir_in(parent)?;
    let root = dir.path();
    install(root)?;
    for name in ["Ground.jpg", "Sky.jpg"] {
        fs::copy(finishes.join(name), root.join(name))?;
    }
    fs::copy(
        repo().join("Unity/Assets/CoastalKit/Generated/Textures/Ryegrass.png"),
        root.join("Ryegrass.png"),
    )?;
    fs::write(root.join("frames.json"), serde_json::to_vec(frames)?)?;
    fs::write(root.join("Details.json"), serde_json::to_vec_pretty(views)?)?;
    let src = root.join("Components.usda");
    fs::write(&src, parts)?;
    layer::compile(&src, &root.join("Components.usdc"))?;
    fs::remove_file(src)?;
    let path = root.join("Cove.usda");
    fs::write(&path, scene)?;
    verify(&path, frames, views)?;
    fs::rename(root, out)?;
    Ok(out.join("Cove.usda"))
}

#[cfg(test)]
mod tests;
