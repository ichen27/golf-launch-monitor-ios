//! Partition the full range by surveyed regions without recomputing normals
//! at patch edges. Every source face belongs to exactly one editable mesh.
use super::*;
use crate::cove::{terrain::Ground, Mesh};
use glam::Vec3;
use std::collections::BTreeSet;
pub(super) struct Part {
    pub name: String,
    pub source: Vec<usize>,
    pub faces: Vec<[u32; 3]>,
}
fn closest(centers: &[[f64; 2]], x: f64, z: f64) -> Result<usize> {
    let d = |c: &[f64; 2]| (x - c[0]).powi(2) + (z - c[1]).powi(2);
    Ok(centers
        .iter()
        .enumerate()
        .min_by(|a, b| d(a.1).total_cmp(&d(b.1)))
        .ok_or("missing terrain anchors")?
        .0)
}
pub(super) fn patches(mesh: &Mesh) -> Result<Vec<Part>> {
    let field = Ground::load()?;
    let greens = field.greens();
    let sand = field.sand();
    let mut names = vec![
        "Rough".to_string(),
        "Fairway".to_string(),
        "Tee".to_string(),
    ];
    for (prefix, count) in [("Green", greens.len()), ("Sand", sand.len())] {
        names.extend((1..=count).map(|i| format!("{prefix}_{i:02}")));
    }
    let mut pieces = vec![vec![]; names.len()];
    for &face in &mesh.faces {
        let [a, b, c] = face.map(|i| mesh.points[i as usize]);
        let p = ((a + b + c) / 3.).as_dvec3();
        let (x, z) = (p.x, p.z);
        let [green, bunker, fairway, _] = field.cuts(x, z);
        let label = if bunker < 0. {
            3 + greens.len() + closest(&sand, x, z)?
        } else if green < 0.63 {
            3 + closest(&greens, x, z)?
        } else if x.abs() <= 2.4 && (z + 0.65).abs() <= 2.93 {
            2
        } else {
            usize::from(fairway < 0.)
        };
        pieces[label].push(face);
    }
    let mut index = vec![0; mesh.points.len()];
    names
        .into_iter()
        .zip(pieces)
        .map(|(name, mut faces)| {
            if faces.is_empty() {
                return Err(format!("empty terrain patch {name}").into());
            }
            let source = faces
                .iter()
                .flatten()
                .map(|&i| i as usize)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            for (i, &k) in source.iter().enumerate() {
                index[k] = i as u32
            }
            for f in &mut faces {
                *f = f.map(|i| index[i as usize]);
            }
            Ok(Part {
                name,
                source,
                faces,
            })
        })
        .collect()
}
fn linear(x: f32) -> f32 {
    let a = x.clamp(0., 1.);
    if a <= 0.04045 {
        a / 12.92
    } else {
        ((a + 0.055) / 1.055).powf(2.4)
    }
}
pub(super) fn material(path: &str, name: &str, slug: &str) -> String {
    let liquid = matches!(slug, "water" | "ocean");
    let rough = if liquid { 0.27 } else { 0.82 };
    let mut attrs = String::new();
    if liquid {
        attrs.push_str("float inputs:ior = 1.333\nint inputs:useSpecularWorkflow = 1\ncolor3f inputs:specularColor = (0.0204, 0.0204, 0.0204)\n")
    }
    let extra = match slug {
        "ground" => {
            writeln!(
                attrs,
                "color3f inputs:diffuseColor.connect = <{path}/{name}/Turf.outputs:rgb>"
            )
            .unwrap();
            format!(
                r#"def Shader "UV" {{
uniform token info:id = "UsdPrimvarReader_float2"
string inputs:varname = "st"
float2 outputs:result
}}
def Shader "Turf" {{
uniform token info:id = "UsdUVTexture"
asset inputs:file = @./Ground.jpg@
token inputs:sourceColorSpace = "sRGB"
token inputs:wrapS = "clamp"
token inputs:wrapT = "clamp"
float2 inputs:st.connect = <{path}/{name}/UV.outputs:result>
float3 outputs:rgb
}}"#
            )
        }
        "tracer" => {
            writeln!(attrs,"color3f inputs:diffuseColor = (0, 0, 0)\ncolor3f inputs:emissiveColor = (1, {}, {})",linear(81./255.),linear(46./255.)).unwrap();
            String::new()
        }
        _ => {
            writeln!(
                attrs,
                "color3f inputs:diffuseColor.connect = <{path}/{name}/Color.outputs:result>"
            )
            .unwrap();
            "def Shader \"Color\" {\nuniform token info:id = \"UsdPrimvarReader_float3\"\nstring inputs:varname = \"displayColor\"\nfloat3 outputs:result\n}".into()
        }
    };
    format!(
        r#"def Material "{name}" {{
token outputs:surface.connect = <{path}/{name}/Surface.outputs:surface>
def Shader "Surface" {{
uniform token info:id = "UsdPreviewSurface"
float inputs:roughness = {rough}
{attrs}token outputs:surface
}}
{extra}
}}
"#
    )
}
pub(super) fn points(out: &mut String, points: &[Vec3]) {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    out.push_str("point3f[] points = [");
    for &p in points {
        lo = lo.min(p);
        hi = hi.max(p);
        write!(out, "({}, {}, {}),", p.x, p.y, p.z).unwrap();
    }
    writeln!(
        out,
        "]\nfloat3[] extent = [({}, {}, {}), ({}, {}, {})]",
        lo.x, lo.y, lo.z, hi.x, hi.y, hi.z
    )
    .unwrap();
}
fn geometry(
    out: &mut String,
    path: &str,
    slug: &str,
    mesh: &Mesh,
    part: &Part,
    normals: Option<&[Vec3]>,
) {
    out.push_str("def Mesh \"Geometry\" (prepend apiSchemas = [\"MaterialBindingAPI\"]) {\n");
    if let Some(ns) = normals {
        out.push_str("normal3f[] normals = [");
        for &i in &part.source {
            let n = ns[i];
            write!(out, "({}, {}, {}),", n.x, n.z, n.y).unwrap();
        }
        out.push_str("] (interpolation = \"vertex\")\n");
    }
    points(
        out,
        &part
            .source
            .iter()
            .map(|&i| {
                let p = mesh.points[i];
                Vec3::new(p.x, p.z, p.y) * CM as f32
            })
            .collect::<Vec<_>>(),
    );
    out.push_str("int[] faceVertexIndices = [");
    for [a, b, c] in &part.faces {
        write!(out, "{a},{c},{b},").unwrap()
    }
    out.push_str("]\nint[] faceVertexCounts = [");
    out.push_str(&"3,".repeat(part.faces.len()));
    out.push_str(
        "]\nuniform token subdivisionScheme = \"none\"\nuniform bool doubleSided = true\n",
    );
    if slug == "ground" {
        out.push_str("texCoord2f[] primvars:st = [");
        for &i in &part.source {
            let p = mesh.points[i];
            write!(out, "({}, {}),", (p.x + 100.) / 200., (p.z + 20.) / 360.).unwrap();
        }
    } else {
        out.push_str("color3f[] primvars:displayColor = [");
        for &i in &part.source {
            let [r, g, b] = mesh.colors[i].to_array().map(linear);
            write!(out, "({r}, {g}, {b}),").unwrap();
        }
    }
    writeln!(
        out,
        "] (interpolation = \"vertex\")\nrel material:binding = <{path}/Finish>\n}}"
    )
    .unwrap();
    out.push_str(&material(path, "Finish", slug));
}
pub(super) fn component(
    out: &mut String,
    name: &str,
    slug: &str,
    mesh: &Mesh,
) -> Result<Vec<String>> {
    if mesh.colors.len() != mesh.points.len()
        || mesh.faces.is_empty()
        || mesh
            .points
            .iter()
            .chain(&mesh.colors)
            .any(|v| !v.is_finite())
        || mesh
            .faces
            .iter()
            .flatten()
            .any(|&i| i as usize >= mesh.points.len())
    {
        return Err(format!("invalid mesh {name}").into());
    }
    let mut names = vec![];
    writeln!(out, "def Xform \"{name}\" {{").unwrap();
    let path = format!("/Parts/{name}");
    let span = |f: fn(Vec3, Vec3) -> Vec3| mesh.points.iter().copied().reduce(f).unwrap();
    let (lo, hi) = (span(Vec3::min), span(Vec3::max));
    if slug == "ground"
        && (lo.x + 100.).abs() < 0.001
        && (lo.z + 20.).abs() < 0.0002
        && (hi.x - 100.).abs() < 0.001
        && (hi.z - 340.).abs() < 0.0034
    {
        let normals = native::normals(&mesh.points, &mesh.faces)?;
        for part in patches(mesh)? {
            writeln!(out, "def Xform \"{}\" {{", part.name).unwrap();
            geometry(
                out,
                &format!("{path}/{}", part.name),
                slug,
                mesh,
                &part,
                Some(&normals),
            );
            out.push_str("}\n");
            names.push(part.name);
        }
    } else {
        let part = Part {
            name: name.into(),
            source: (0..mesh.points.len()).collect(),
            faces: mesh.faces.clone(),
        };
        geometry(out, &path, slug, mesh, &part, None);
    }
    out.push_str("}\n");
    Ok(names)
}
