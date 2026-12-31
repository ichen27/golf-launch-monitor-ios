//! Export static room layers without running a renderer. Fresh scenes can
//! be supplied as static Z-up OpenUSD or as evaluated mesh bundles. The
//! historical .blend is bound only to its matching evaluated USD layers.
use super::*;
use crate::{
    npz,
    pilot::tool::usdcat,
    venue::omni_stage::geometry::{transform, tuple, Layer},
    video_club::export,
};
use glam::{DMat4, DVec3 as V};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
mod maps;
pub(super) mod portable;
const SCREEN: &str = "Woven impact screen";
const SETS: [&str; 2] = ["Home", "Bay"];
const PANELS: [(&str, [f64; 3]); 7] = [
    ("Ceiling softbox", [0.92, 1.45, 4600.]),
    ("Ceiling softbox.001", [1.28, 1.36, 3150.]),
    ("Ceiling softbox.002", [0.90, 1.35, 2380.]),
    ("Hitting spot", [0.58, 0.58, 34500.]),
    ("Screen bounce", [2.1, 1.5, 560.]),
    ("Camera fill", [1.58, 1.58, 635.]),
    ("Rim.001", [0.77, 1.05, 2540.]),
];
pub fn include(name: &str, kind: &str, hidden: bool, groups: &[&str]) -> bool {
    matches!(kind, "MESH" | "LIGHT")
        && !hidden
        && !matches!(name, "Home ball" | "Bay ball")
        && !groups.contains(&"Player and cameras")
}
pub fn surface_uv(
    points: &[V],
    ids: &[usize],
    counts: &[usize],
    name: &str,
) -> Result<Vec<[f64; 2]>> {
    let period = if maps::wood(name) {
        1.8
    } else if maps::carpet(name) {
        1.15
    } else {
        0.53
    };
    let mut uv = Vec::with_capacity(ids.len());
    let mut left = ids;
    for &n in counts {
        if n < 3 || n > left.len() {
            return Err("invalid face width".into());
        }
        let (face, rest) = left.split_at(n);
        left = rest;
        if face.iter().any(|&i| i >= points.len()) {
            return Err("face outside mesh".into());
        }
        let a = points[face[0]];
        let b = points[face[1]];
        let c = points[face[2]];
        let d = (b - a).cross(c - a).abs();
        for &k in face {
            let V { x, y, z } = points[k] / period;
            uv.push(if d.x >= d.y.max(d.z) {
                [y, z]
            } else if d.y >= d.z {
                [x, z]
            } else {
                [x, y]
            });
        }
    }
    if !left.is_empty() {
        return Err("incomplete topology".into());
    }
    Ok(uv)
}
fn identifier(name: &str) -> String {
    name.chars()
        .enumerate()
        .map(|(i, c)| {
            if c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()) {
                c
            } else {
                '_'
            }
        })
        .collect()
}
fn numeric<const N: usize>(v: &Value) -> Result<[f64; N]> {
    let x = list(v)?.iter().map(num).collect::<Result<Vec<_>>>()?;
    x.try_into().map_err(|_| "wrong tuple length".into())
}
fn indices(file: &mut npz::Reader, key: &str) -> Result<Vec<usize>> {
    file.integers(key)?
        .into_iter()
        .map(|x| Ok(x.try_into()?))
        .collect()
}
fn corners(s: &mut String, values: impl Iterator<Item = [f64; 3]>) {
    for (i, p) in values.enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&tuple(p));
    }
}
fn mesh(src: &Path, item: &Value, mats: &Value, s: &mut String) -> Result<()> {
    let mat = text(&item["material"])?;
    let textured = must(mats, mat)?.get("range").is_some();
    let path = safe(src, text(&item["file"])?)?;
    let mut file = npz::Reader::open(&path)?;
    let points = file
        .rows::<3>("points")?
        .into_iter()
        .map(V::from)
        .collect::<Vec<_>>();
    let normals = file.rows::<3>("normals")?;
    let ids = indices(&mut file, "indices")?;
    let counts = indices(&mut file, "counts")?;
    if points.is_empty()
        || ids.is_empty()
        || normals.len() != ids.len()
        || points.iter().any(|p| !p.is_finite())
        || normals.iter().flatten().any(|x| !x.is_finite())
    {
        return Err("invalid corner geometry".into());
    }
    let projected = surface_uv(&points, &ids, &counts, mat)?;
    let uv = if textured {
        projected
    } else {
        file.rows::<2>("uv")?
    };
    if (!uv.is_empty() || mat == SCREEN) && uv.len() != ids.len()
        || uv.iter().flatten().any(|v| !v.is_finite())
    {
        return Err("invalid texture coordinates".into());
    }
    let name = identifier(text(&item["name"])?);
    let lo = points.iter().copied().reduce(V::min).unwrap().to_array();
    let hi = points.iter().copied().reduce(V::max).unwrap().to_array();
    writeln!(
        s,
        "def Mesh \"{name}\" (prepend apiSchemas = [\"MaterialBindingAPI\"]) {{"
    )?;
    writeln!(s,"float3[] extent = [{}, {}]\nint[] faceVertexCounts = {counts:?}\nint[] faceVertexIndices = {ids:?}",tuple(lo),tuple(hi))?;
    s.push_str("point3f[] points = [");
    corners(s, points.iter().map(|v| v.to_array()));
    s.push_str("]\nnormal3f[] normals = [");
    corners(s, normals.into_iter());
    s.push_str("] (interpolation = \"faceVarying\")\n");
    if !uv.is_empty() {
        s.push_str("texCoord2f[] primvars:st = [");
        for (i, [x, y]) in uv.into_iter().enumerate() {
            if i != 0 {
                s.push(',');
            }
            write!(s, "({x}, {y})")?;
        }
        s.push_str("] (interpolation = \"faceVarying\")\n");
    }
    writeln!(s,"uniform token subdivisionScheme = \"none\"\nuniform bool doubleSided = true\nrel material:binding = </Set/Looks/{}>\n}}",identifier(mat))?;
    Ok(())
}
fn lights(rows: &[Value], gain: f64) -> Result<String> {
    let mut out = String::new();
    let mut seen = BTreeSet::new();
    for light in rows {
        let name = text(&light["name"])?;
        if !seen.insert(name) {
            return Err("duplicate light".into());
        }
        let [w, h, level] = PANELS
            .iter()
            .find(|(s, _)| *s == name)
            .ok_or("unexpected light panel")?
            .1;
        let mat: [[f64; 4]; 4] = serde_json::from_value(light["transform"].clone())?;
        let m = DMat4::from_cols_array_2d(&mat).transpose();
        writeln!(
            out,
            r#"def RectLight "{}" {{
{}float inputs:width = {w}
float inputs:height = {h}
color3f inputs:color = {}
float inputs:intensity = {}
}}"#,
            identifier(name),
            transform(m),
            tuple(numeric(&light["color"])?),
            level * gain
        )?;
    }
    Ok(out)
}
// Preserve the order in which the evaluated scene first uses materials.
// Texture seeds follow this sequence, not the alphabetic material names.
fn materials(
    src: &Path,
    folder: &Path,
    mats: &Value,
    items: &[Value],
    projector: f64,
) -> Result<String> {
    let mut layer = Layer::default();
    let mut seen = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for item in items {
        let name = text(&item["material"])?;
        if !seen.insert(name) {
            continue;
        }
        let data = must(mats, name)?;
        let id = identifier(name);
        if id.is_empty() || !ids.insert(id.clone()) {
            return Err("invalid or duplicate material".into());
        }
        layer.paint(
            &id,
            numeric(&data["color"])?,
            num(&data["roughness"])?,
            num(&data["metal"])?,
        );
        if let Some(shades) = data.get("range") {
            maps::make(
                folder,
                name,
                &id,
                742 + seen.len() as u64,
                serde_json::from_value(shades.clone())?,
            )?;
            layer.texture(&id, &format!("{id}.png"), false, false, None);
            layer.texture(&id, &format!("{id}_normal.png"), true, false, None);
        }
        if name == SCREEN {
            fs::copy(safe(src, "screen.png")?, folder.join("screen.png"))?;
            layer.projector(&id, "screen.png", projector);
        }
        if name == "Diffuser" {
            layer.emission(&id, [2.6, 2.4, 2.1]);
        }
    }
    Ok(layer.materials("/Set"))
}
const HEADER: &str = r#"#usda 1.0
(
    defaultPrim = "Set"
    metersPerUnit = 1
    upAxis = "Z"
)
def Xform "Set" {
"#;
fn valid(name: &str, gain: f64, projector: f64) -> Result<()> {
    if !SETS.contains(&name) || ![gain, projector].iter().all(|x| x.is_finite() && *x > 0.) {
        return Err("invalid set or gain".into());
    }
    Ok(())
}
pub fn author(src: &Path, dest: &Path, name: &str, gain: f64, projector: f64) -> Result<()> {
    valid(name, gain, projector)?;
    let scene = load(&safe(src, &format!("{name}.json"))?)?;
    let items = list(&scene["objects"])?;
    if items.is_empty() {
        return Err("empty room".into());
    }
    let out = dest.join(name);
    let maps = out.join("maps");
    fs::create_dir_all(dest)?;
    fs::create_dir(&out)?;
    fs::create_dir(&maps)?;
    let looks = materials(src, &maps, &scene["materials"], items, projector)?;
    let lights = lights(list(&scene["lights"])?, gain)?;
    let mut layer=format!("{HEADER}def Scope \"Looks\" {{\n{looks}}}\ndef Scope \"Lights\" {{\n{lights}}}\ndef Scope \"Objects\" {{\n");
    let mut seen = BTreeSet::new();
    for item in items {
        let raw = text(&item["name"])?;
        let id = identifier(raw);
        if !include(raw, "MESH", false, &[]) || id.is_empty() || !seen.insert(id) {
            return Err("invalid or duplicate static object".into());
        }
        mesh(src, item, &scene["materials"], &mut layer)?;
    }
    layer.push_str("}\n}\n");
    export::save(&out.join("Set.usdc"), &layer)?;
    portable::validate(&out, items.len())
}
pub use portable::install;
pub fn run(args: &[String]) -> Result<()> {
    let [src, dest, args @ ..] = args else {
        return Err("omni-interiors SOURCE OUTPUT [--evaluated SCENES] [--home-gain G] [--bay-gain G] [--projector G]".into());
    };
    let mut gains = [3.5, 5.];
    let mut projector = 1.2;
    let mut evaluated = None;
    let mut opts = args.iter();
    while let Some(k) = opts.next() {
        let v = opts.next().ok_or("missing option value")?;
        match k.as_str() {
            "--home-gain" => gains[0] = v.parse()?,
            "--bay-gain" => gains[1] = v.parse()?,
            "--projector" => projector = v.parse()?,
            "--evaluated" => evaluated = Some(Path::new(v)),
            _ => return Err(format!("unexpected room option {k}").into()),
        }
    }
    install(Path::new(src), Path::new(dest), evaluated, gains, projector)
}
#[cfg(test)]
mod tests;
