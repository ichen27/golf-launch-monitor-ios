//! Detached static range. Only the reviewed daylight, carpeting and turf
//! assets are copied. Neither the player nor any recorded camera is here.
use super::*;
use crate::venue::omni_stage::geometry::{grid, Layer};
const NOTICE: &str = "3bb5f0085abd6f61b1bac056c6d21857a7f921d5aa07b60d74db90163d021cb6";
fn level(front: f64) -> String {
    let mut layer = Layer::default();
    let mut points = Vec::new();
    let mut uv = Vec::new();
    for stripe in [-1, 0, 1] {
        points.clear();
        uv.clear();
        let x = if stripe < 0 {
            (-64..=0).collect::<Vec<_>>()
        } else {
            (stripe..144).step_by(2).flat_map(|i| [i, i + 1]).collect()
        };
        for &i in &x {
            for j in 0..201 {
                let x = front + f64::from(i) * (5. * 0.9144);
                let y = f64::from(j) * 3.5 - 350.;
                let warp = if stripe < 0 { 0. } else { 0.08 };
                points.push(V::new(x, y, if x < front { -0.08 } else { 0. }));
                uv.push([
                    x / 1.43 + warp * (y * 0.65).sin(),
                    y / 1.43 + warp * (x * 0.65).sin(),
                ]);
            }
        }
        let mut faces = grid(x.len(), 201);
        if stripe >= 0 {
            faces.retain(|f| (f[0] / 201).is_multiple_of(2));
        }
        let name = if stripe < 0 {
            "Apron".to_owned()
        } else {
            format!("Level{stripe}")
        };
        layer.mesh(
            &name,
            &points,
            &faces,
            &format!("Cut{}", stripe.max(0)),
            false,
            Some(&uv),
        );
    }
    layer
        .world
        .replace("/World/Looks/", "/World/Venue/Set/Field/")
}
pub fn build(release: &Path, folder: &Path, radius: f64) -> Result<V> {
    let source = release.canonicalize()?;
    let output = folder.canonicalize()?;
    if output.starts_with(&source) || fs::read_dir(&output)?.next().is_some() {
        return Err("expected an empty output folder outside the release".into());
    }
    preflight(&source)?;
    let root = source.join("Range");
    let venue = root.join("venue");
    let notice = venue.join("SOURCES.md");
    if notice.is_symlink() || hash(&fs::read(&notice)?) != NOTICE {
        return Err("unexpected range material notice".into());
    }
    let maps = output.join("venue");
    fs::create_dir(&maps)?;
    for name in ["park.hdr", "SOURCES.md"] {
        fs::copy(venue.join(name), maps.join(name))?;
    }
    for layer in ["fairway", "carpet"] {
        fs::create_dir(maps.join(layer))?;
        for name in ["Grass001_1K-JPG_Color.jpg", "Grass001_1K-JPG_NormalGL.jpg"] {
            fs::copy(venue.join(layer).join(name), maps.join(layer).join(name))?;
        }
    }
    // Copy and remap the pinned /Range spec as a whole, retaining the
    // material network and relative texture paths of the original set.
    let src = usdcat(&root.join("Set.usdc"), None)?;
    let nodes = prims(&src)?;
    let base = nodes
        .iter()
        .find(|p| p.path == "/Range")
        .ok_or("missing range")?;
    let offset = V::from_array(vector::<3>(base.get("xformOp:translate")?)?);
    let mat = nodes
        .iter()
        .find(|p| p.path == "/Range/Station/Panel1")
        .ok_or("missing hitting mat")?;
    let front = numbers::<f32>(mat.get("points")?)?
        .into_iter()
        .step_by(3)
        .map(f64::from)
        .reduce(f64::max)
        .ok_or("empty hitting mat")?;
    let (_, body) = src
        .split_once("def Xform \"Range\"")
        .ok_or("missing range root")?;
    let mut set = body.replace("</Range/", "</World/Venue/Set/");
    for (indent, name) in [
        (4, "Canopy"),
        (8, "Turf0"),
        (8, "Turf1"),
        (8, "Fringe"),
        (8, "Practice"),
    ] {
        let start = set
            .find(&format!("{}def Mesh \"{name}\"", " ".repeat(indent)))
            .ok_or_else(|| format!("missing {name}"))?;
        let end = start
            + set[start..]
                .find(&format!("\n{}}}", " ".repeat(indent)))
                .ok_or("unterminated mesh")?
            + indent
            + 2;
        set.replace_range(start..end, "");
    }
    let field = set
        .find("    def \"Field\"")
        .ok_or("missing range terrain")?;
    let at = field + set[field..].find("\n    }").ok_or("missing range field")?;
    set.insert_str(at, &format!("\n{}", level(front)));
    let scene=format!("#usda 1.0\n(\n    defaultPrim = \"World\"\n    metersPerUnit = 1\n    upAxis = \"Z\"\n)\ndef Xform \"World\" {{\n    def Xform \"Venue\" {{\n        def Xform \"Set\"{set}\n    }}\n}}\n");
    save(&output.join("Venue.usdc"), &scene)?;
    Ok(offset + V::Z * radius)
}
