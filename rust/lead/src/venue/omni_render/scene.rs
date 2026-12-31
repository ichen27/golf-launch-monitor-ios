//! Compose the archived procedural or licensed scan stage. All shape
//! channels share a single exposure clock with the ball and equipment.
use super::*;
use crate::venue::{
    omni_stage::{
        self,
        geometry::{matrix, vertices, Layer},
    },
    variants::grip::{
        legacy::{self, Band, Placed},
        Surface,
    },
};
use glam::DMat4;
use std::fmt::Write;

#[derive(Default)]
struct Mesh {
    points: Vec<V>,
    normals: Vec<V>,
    faces: Vec<Vec<usize>>,
    materials: Vec<&'static str>,
    uv: Vec<[f64; 2]>,
}
#[derive(Default)]
struct Track {
    source: String,
    points: String,
    normals: String,
    extent: String,
    count: usize,
    faces: usize,
}
impl Track {
    fn push(&mut self, name: &str, mesh: &Mesh, prefix: &str, t: Option<f64>) -> Result<()> {
        if mesh.points.is_empty()
            || mesh.faces.is_empty()
            || mesh.faces.len() != mesh.materials.len()
            || mesh
                .points
                .iter()
                .chain(&mesh.normals)
                .any(|v| !v.is_finite())
            || (!mesh.normals.is_empty() && mesh.normals.len() != mesh.points.len())
            || mesh.faces.iter().flatten().any(|&k| k >= mesh.points.len())
        {
            return Err(format!("invalid {name} mesh").into());
        }
        if self.count == 0 {
            self.count = mesh.points.len();
            self.faces = mesh.faces.len();
            let counts = mesh.faces.iter().map(Vec::len).collect::<Vec<_>>();
            let ids = mesh.faces.iter().flatten().collect::<Vec<_>>();
            writeln!(self.source,"def Mesh \"{name}\" (prepend apiSchemas = [\"MaterialBindingAPI\"]) {{\nuniform token subdivisionScheme = \"none\"\nbool doubleSided = true\nint[] faceVertexCounts = {counts:?}\nint[] faceVertexIndices = {ids:?}")?;
            if !mesh.uv.is_empty() {
                let ty = if mesh.uv.len() == self.count {
                    "vertex"
                } else if mesh.uv.len() == ids.len() {
                    "faceVarying"
                } else {
                    return Err("unexpected clothing UV coordinates".into());
                };
                let uv = mesh
                    .uv
                    .iter()
                    .map(|[x, y]| format!("({x}, {y})"))
                    .collect::<Vec<_>>()
                    .join(",");
                writeln!(
                    self.source,
                    "texCoord2f[] primvars:st = [{uv}] (interpolation = \"{ty}\")"
                )?;
            }
            let mut groups = BTreeMap::<&str, Vec<usize>>::new();
            for (i, &label) in mesh.materials.iter().enumerate() {
                groups.entry(label).or_default().push(i);
            }
            if groups.len() == 1 {
                writeln!(
                    self.source,
                    "rel material:binding = </World/Looks/{prefix}{}>",
                    mesh.materials[0]
                )?;
            } else {
                self.source.push_str(
                    "uniform token subsetFamily:materialBind:familyType = \"partition\"\n",
                );
                for (paint, idx) in groups {
                    writeln!(self.source,"def GeomSubset \"{paint}\" (prepend apiSchemas = [\"MaterialBindingAPI\"]) {{\nuniform token elementType = \"face\"\nuniform token familyName = \"materialBind\"\nint[] indices = {idx:?}\nrel material:binding = </World/Looks/{prefix}{paint}>\n}}")?;
                }
            }
        } else if mesh.points.len() != self.count || mesh.faces.len() != self.faces {
            return Err(format!("changed {name} mesh topology").into());
        }
        let extent = [
            mesh.points
                .iter()
                .copied()
                .fold(V::splat(f64::INFINITY), V::min),
            mesh.points
                .iter()
                .copied()
                .fold(V::splat(f64::NEG_INFINITY), V::max),
        ];
        for (out, data) in [
            (&mut self.points, &mesh.points[..]),
            (&mut self.normals, &mesh.normals[..]),
            (&mut self.extent, &extent[..]),
        ] {
            if data.is_empty() {
                continue;
            }
            if let Some(t) = t {
                writeln!(out, "{t}: [{}],", vertices(data))?;
            } else {
                write!(out, "[{}]", vertices(data))?;
            }
        }
        Ok(())
    }
    fn emit(self, out: &mut String, animated: bool) -> Result<()> {
        if self.count == 0 {
            return Ok(());
        }
        out.push_str(&self.source);
        for (field, data) in [
            ("point3f[] points", self.points),
            ("normal3f[] normals", self.normals),
            ("float3[] extent", self.extent),
        ] {
            if data.is_empty() {
                continue;
            }
            let normals = field.contains("normals");
            if animated {
                if normals {
                    writeln!(out, "{field} (interpolation = \"vertex\")")?;
                }
                writeln!(out, "{field}.timeSamples = {{\n{data}}}")?;
            } else {
                writeln!(
                    out,
                    "{field} = {data}{}",
                    if normals {
                        " (interpolation = \"vertex\")"
                    } else {
                        ""
                    }
                )?;
            }
        }
        out.push_str("}\n");
        Ok(())
    }
}

fn bands(parts: &Band) -> Result<Mesh> {
    let mut mesh = Mesh::default();
    for &(material, ref rows) in parts.values() {
        let start = mesh.points.len();
        let width = rows[0].len();
        for (j, row) in rows.iter().enumerate() {
            for (i, &point) in row.iter().enumerate() {
                let next = (i + 1) % width;
                let prev = (i + width - 1) % width;
                let along = rows[(j + 1).min(rows.len() - 1)][i] - rows[j.saturating_sub(1)][i];
                let normal = (row[next] - row[prev])
                    .cross(along)
                    .try_normalize()
                    .ok_or("degenerate hand section")?;
                mesh.points.push(point * 0.001);
                mesh.normals.push(normal);
                if j + 1 != rows.len() {
                    let a = start + j * width + i;
                    let b = start + j * width + next;
                    mesh.faces.push(vec![a, b, b + width, a + width]);
                    mesh.materials.push(material);
                }
            }
        }
        let end = mesh.points.len();
        mesh.faces.extend([
            (start..start + width).rev().collect(),
            (end - width..end).collect(),
        ]);
        mesh.materials.extend([material, material]);
    }
    Ok(mesh)
}

fn paint(layer: &mut Layer, style: &Value) -> Result<()> {
    let shirt = golfer::color(style, "shirt")?;
    let skin = golfer::color(style, "skin")?;
    for (name, rgb, rough) in [
        ("Shirt", shirt.to_array(), 0.87),
        ("Collar", (shirt * 0.55).to_array(), 0.81),
        (
            "Trousers",
            golfer::color(style, "trousers")?.to_array(),
            0.85,
        ),
        ("Skin", skin.to_array(), 0.56),
        ("Hair", [0.033, 0.019, 0.011], 0.87),
        ("Eyes", [0.018, 0.012, 0.009], 0.29),
        ("Belt", [0.028, 0.023, 0.022], 0.47),
        ("Cap", [0.83, 0.82, 0.78], 0.76),
        ("Trim", [0.015, 0.04, 0.071], 0.69),
        ("Sole", [0.049, 0.063, 0.077], 0.78),
        ("Shoe", [0.83, 0.86, 0.87], 0.48),
        ("ShoeTrim", [0.54, 0.61, 0.65], 0.66),
        ("Laces", [0.045, 0.092, 0.123], 0.91),
        ("Glove", [0.87, 0.84, 0.75], 0.58),
        ("Lip", (skin * V::new(0.73, 0.38, 0.37)).to_array(), 0.5),
    ] {
        layer.paint(&format!("Golfer{name}"), rgb, rough, 0.);
    }
    Ok(())
}
fn hand_asset(layer: &mut Layer, plan: &Value, assets: &Path) -> Result<String> {
    let skin = if plan["scene"]["golfer"]["skin"].is_null() {
        V::new(0.46, 0.22, 0.13)
    } else {
        golfer::color(&plan["scene"]["golfer"], "skin")?
    };
    for (name, rgb) in [
        ("Skin", skin.to_array()),
        ("Glove", [0.82, 0.8, 0.74]),
        ("Nail", (skin * 0.8 + V::new(0.18, 0.12, 0.115)).to_array()),
        ("Thread", [0.21, 0.23, 0.25]),
        ("Band", [0.022, 0.029, 0.037]),
    ] {
        layer.paint(
            &format!("Hands{name}"),
            rgb,
            if name == "Skin" { 0.56 } else { 0.73 },
            0.,
        );
    }
    let mut result = String::new();
    let mut hold = legacy::hold()?;
    if plan["smooth_grip"] == true {
        let surfaces = legacy::audit::load(&assets.join("grasp.npz"))?;
        legacy::fit_nails(&mut hold, &surfaces[1])?;
        hold.retain(|key, _| ["Nail", "Patch", "Tab"].iter().any(|s| key.ends_with(s)));
        for (
            Surface {
                points,
                faces,
                normals,
            },
            (name, material),
        ) in surfaces
            .into_iter()
            .zip([("Lead", "Glove"), ("Trail", "Skin")])
        {
            let materials = vec![material; faces.len()];
            let mesh = Mesh {
                points,
                normals,
                materials,
                faces: faces.into_iter().map(Vec::from).collect(),
                uv: vec![],
            };
            let mut track = Track::default();
            track.push(name, &mesh, "Hands", None)?;
            track.emit(&mut result, false)?;
        }
    }
    let sections = hold
        .into_iter()
        .map(|(key, (mat, rows))| (key, (mat, rows.into_iter().map(Vec::from).collect())))
        .collect();
    let mut track = Track::default();
    track.push("Hold", &bands(&sections)?, "Hands", None)?;
    track.emit(&mut result, false)?;
    Ok(result)
}

fn pose_geometry(
    plan: &Value,
    pose: &Value,
    ends: &[usize],
    hands: Option<&Placed>,
) -> Result<(Mesh, Option<Mesh>)> {
    let mut strips = golfer::surface(&pose["golfer"], ends)?;
    if plan["tailored"] == true {
        tailor::reshape(&mut strips)?;
    }
    let extra = if plan["venue"].as_str().is_some_and(|s| !s.is_empty())
        || plan["venue"].is_object()
        || plan["venue"] == true
    {
        let scale = apparel::tailor(&mut strips)?;
        let apparel::Panels {
            points,
            faces,
            uv,
            materials,
        } = apparel::details(&strips, scale, hands.is_some())?;
        Some(Mesh {
            points,
            faces,
            uv,
            materials,
            normals: vec![],
        })
    } else {
        None
    };
    let (mut points, mut normals) = golfer::points_normals(&strips);
    if let Some(hands) = hands {
        hands.refit_forearms(ends, &mut points, &mut normals)?;
    }
    let (faces, materials) = golfer::topology(&strips, hands.is_some());
    Ok((
        Mesh {
            points,
            faces,
            materials,
            normals,
            uv: vec![],
        },
        extra,
    ))
}

fn scan_material(layer: &mut Layer, assets: &Path) -> Result<()> {
    if !assets.join("albedo.jpg").is_file() {
        return Err("missing licensed scan texture".into());
    }
    for (name, tint) in [
        ("Player", None),
        ("Slate", Some(([0.17, 0.205, 0.24], [0.; 3]))),
    ] {
        layer.paint(name, [1.; 3], 0.8, 0.);
        layer.texture(name, "./albedo.jpg", false, false, tint);
    }
    Ok(())
}

pub fn build_scene(plan: &Value, assets: &Path, samples: &[(f64, Value)]) -> Result<String> {
    if plan["scan"] == true && plan["review_only"] != true {
        return Err("only visual comparisons may load a licensed rig".into());
    }
    let mut layer = omni_stage::build_layer(plan, samples)?;
    let end = samples.last().map_or(0., |v| v.0);
    let begin = samples.first().map_or(0., |v| v.0);
    let scan = if plan["scan"] == true {
        let actor = scan::Rig::load(&assets.join("rig.npz"), plan)?;
        scan_material(&mut layer, assets)?;
        Some(actor)
    } else {
        None
    };
    let procedural = scan.is_none() && plan["scene"]["golfer"].is_object();
    if !procedural && scan.is_none() {
        return Ok(layer.finish(begin, end));
    }
    let use_hands = scan.is_some() || plan["smooth_grip"] == true;
    if samples.is_empty() {
        return Err("expected a posed golfer exposure".into());
    }
    let ends: Vec<usize> = if procedural {
        paint(&mut layer, &plan["scene"]["golfer"])?;
        serde_json::from_value(samples[0].1["golfer"]["ends"].clone())?
    } else {
        vec![]
    };
    let mut body = Track::default();
    let mut clothes = Track::default();
    let mut cuffs = Track::default();
    let mut transforms = String::new();
    let static_hold = if use_hands {
        hand_asset(&mut layer, plan, assets)?
    } else {
        String::new()
    };
    let trouser = if let Some(rig) = &scan {
        scan::trouser_faces(&rig.rest, &rig.triangles, &rig.uv)?
    } else {
        vec![]
    };
    for (t, pose) in samples {
        let hands = if use_hands {
            let hands =
                legacy::placed(pose, number(&plan["length"])?, plan["smooth_grip"] == true)?;
            let m =
                DMat4::from_translation(hands.center) * DMat4::from_mat3(hands.axes.transpose());
            writeln!(transforms, "{t}: {},", matrix(m))?;
            cuffs.push("Cuffs", &bands(&hands.cuffs)?, "Hands", Some(*t))?;
            Some(hands)
        } else {
            None
        };
        if let Some(rig) = &scan {
            let points = rig.deform(pose, number(&plan["length"])?)?;
            let normals = scan::normals(&points, &rig.triangles)?;
            let mut materials = vec!["Player"; rig.triangles.len()];
            for &i in &trouser {
                materials[i] = "Slate";
            }
            let mesh = Mesh {
                points,
                normals,
                faces: rig.triangles.iter().copied().map(Vec::from).collect(),
                materials,
                uv: rig.uv.clone(),
            };
            body.push("Player", &mesh, "", Some(*t))?;
        } else {
            let (mesh, extra) = pose_geometry(plan, pose, &ends, hands.as_ref())?;
            body.push("Golfer", &mesh, "Golfer", Some(*t))?;
            if let Some(extra) = extra {
                clothes.push("Apparel", &extra, "Golfer", Some(*t))?;
            }
        }
    }
    body.emit(&mut layer.world, true)?;
    clothes.emit(&mut layer.world, true)?;
    if use_hands {
        let motion = if plan["rigid_playback"] == true {
            omni_stage::rigid::hand_motion(samples, number(&plan["length"])?)?
        } else {
            format!("matrix4d xformOp:transform.timeSamples = {{\n{transforms}}}\nuniform token[] xformOpOrder = [\"xformOp:transform\"]\n")
        };
        writeln!(layer.world, "def Xform \"Hands\" {{\n{motion}{static_hold}")?;
        cuffs.emit(&mut layer.world, true)?;
        layer.world.push_str("}\n");
    }
    Ok(layer.finish(begin, end))
}
