//! Gravity-only scaffold for historical four-venue visual reviews. These
//! outputs have no coupled-release receipt and cannot be used as model data.
use super::{point, read, rig, write, Result, V};
use crate::{
    local::geometry::prims,
    pilot::tool::usdcat,
    venue::omni_stage::geometry::{transform, tuple},
    video_club::{
        export::save,
        matched::{camera_pose, cameras, define_camera, dependencies},
        render::{stage::ball_at, RADIUS, TO_STAGE},
    },
};
use glam::DMat4;
use serde_json::{json, Value};
use std::{fmt::Write, fs, path::Path};
pub mod fairway;
pub mod movies;
const WHITE: [f64; 3] = [0.89, 0.9, 0.88];
pub const PAINTS: [(&str, [f64; 3]); 4] = [
    ("Range", WHITE),
    ("Home", [1., 0.116, 0.006]),
    ("Bay", [0.94, 0.82, 0.032]),
    ("Fairway", WHITE),
];
const END: usize = 592;

pub fn placement(shot: &Value) -> Result<DMat4> {
    let home = TO_STAGE * point(&shot["ball_m"])?;
    Ok(DMat4::from_cols(
        (-V::Y).extend(0.),
        V::X.extend(0.),
        V::Z.extend(0.),
        home.with_z(0.).extend(1.),
    ))
}
fn world(body: &str, motion: bool) -> String {
    let layers = if motion {
        "    subLayers = [@../Motion.usda@]\n"
    } else {
        ""
    };
    format!("#usda 1.0\n(\n    defaultPrim = \"World\"\n    endTimeCode = {END}\n    framesPerSecond = 240\n    metersPerUnit = 1\n    startTimeCode = 0\n{layers}    timeCodesPerSecond = 240\n    upAxis = \"Z\"\n)\n\ndef Xform \"World\"\n{{\n{body}\n}}\n")
}
fn impact(shot: &Value) -> Result<usize> {
    let k = shot["impact"].as_u64().ok_or("expected integer impact")? as usize;
    if !(1..=END - 13).contains(&k) || shot["fps"].as_f64() != Some(240.) {
        return Err("unexpected motion clock".into());
    }
    Ok(k)
}
pub fn motion(root: &Path, shot: &Value) -> Result<()> {
    let hit = impact(shot)?;
    let mut body = format!(
        r#"    def Xform "Actor"
    {{
        {}
        def "PlayerIron" (prepend references = @./Rig/Actor.usda@)
        {{
        }}
    }}
"#,
        transform(placement(shot)?)
    );
    for (camera, config) in cameras().as_object().ok_or("expected venue cameras")? {
        let mut name = camera.to_owned();
        name[..1].make_ascii_uppercase();
        body.push_str(&define_camera(&name, config, camera_pose(config, shot)?)?);
    }
    let initial = tuple((TO_STAGE * point(&shot["ball_m"])?).to_array());
    writeln!(
        body,
        r#"    def Sphere "ShotBall" (
        prepend apiSchemas = ["MaterialBindingAPI"]
    )
    {{
        rel material:binding = </World/BallPaint>
        double radius = {RADIUS}
        double3 xformOp:translate = {initial}
        double3 xformOp:translate.timeSamples = {{
            0: {initial},"#
    )?;
    for k in hit..=END {
        let p = ball_at(shot, k as f64, None)?.ok_or("missing ball")?;
        writeln!(
            body,
            "            {k}: {},",
            tuple((TO_STAGE * p).to_array())
        )?;
    }
    writeln!(
        body,
        r#"        }}
        uniform token[] xformOpOrder = ["xformOp:translate"]
    }}
    def Material "BallPaint"
    {{
        token outputs:surface.connect = </World/BallPaint/Surface.outputs:surface>
        def Shader "Surface"
        {{
            uniform token info:id = "UsdPreviewSurface"
            color3f inputs:diffuseColor = {}
            float inputs:roughness = 0.48
            token outputs:surface
        }}
    }}"#,
        tuple(WHITE)
    )?;
    save(&root.join("Motion.usda"), &world(&body, false))?;
    Ok(())
}

fn copy_range(from: &Path, into: &Path) -> Result<()> {
    let source = usdcat(&from.join("daylight.usdc"), None)?;
    let mut section = false;
    let mut body = String::new();
    for line in source.lines() {
        if !section {
            if !line.starts_with("    def ") || !line.contains("\"Range\"") {
                continue;
            }
            section = true;
        }
        writeln!(
            body,
            "{}",
            line.strip_prefix("    ")
                .unwrap_or(line)
                .replace("</World/Range", "</Range")
        )?;
        if line == "    }" {
            break;
        }
    }
    if !section || !body.trim_end().ends_with('}') {
        return Err("missing daylight range layer".into());
    }
    fs::create_dir(into)?;
    rig::copy_tree(&from.join("venue"), &into.join("venue"))?;
    save(&into.join("Set.usdc"),&format!("#usda 1.0\n(\n    defaultPrim = \"Range\"\n    upAxis = \"Z\"\n    metersPerUnit = 1\n)\n\n{body}"))?;
    Ok(())
}
fn compose(root: &Path, name: &str, shot: &Value) -> Result<Value> {
    let site = root.join(name);
    let source = usdcat(&site.join("Set.usdc"), Some("/"))?;
    let prims = prims(&source)?;
    let attr = |k: &str| {
        source.lines().take(32).find_map(|line| {
            line.trim()
                .split_once(" = ")
                .filter(|(key, _)| *key == k)
                .map(|(_, v)| v)
        })
    };
    if attr("upAxis") != Some("\"Z\"")
        || attr("metersPerUnit").and_then(|v| v.parse::<f64>().ok()) != Some(1.)
        || !attr("defaultPrim").is_some_and(|id| {
            prims
                .iter()
                .any(|p| p.path == format!("/{}", id.trim_matches('"')))
        })
        || prims.iter().any(|p| {
            p.kind == "Camera" || p.path.ends_with("/ShotBall") || p.path.ends_with("/PlayerIron")
        })
    {
        return Err(format!("expected a static metre-scale set for {name}").into());
    }
    let paint = PAINTS
        .iter()
        .find(|p| p.0 == name)
        .ok_or("unknown venue")?
        .1;
    let transform = if name == "Range" {
        String::new()
    } else {
        transform(placement(shot)?)
    };
    let mut body = format!(
        r#"    def Xform "Venue"
    {{
        {transform}
        def "Set" (prepend references = @./Set.usdc@)
        {{
        }}
    }}
    over "BallPaint"
    {{
        over "Surface"
        {{
            color3f inputs:diffuseColor = {}
        }}
    }}
"#,
        tuple(paint)
    );
    if matches!(name, "Home" | "Bay") {
        writeln!(
            body,
            r#"    over "ShotBall"
    {{
        token visibility.timeSamples = {{
            0: "inherited",
            {}: "invisible",
        }}
    }}"#,
            impact(shot)? + 13
        )?;
    }
    let views = site.join("Views.usda");
    save(&views, &world(&body, true))?;
    usdcat(&views, Some("/World/Actor"))?;
    let items = dependencies(&views, root)?;
    if !items.contains(Path::new("Rig/Actor.usda")) {
        return Err("missing common actor".into());
    }
    Ok(json!(items))
}
pub fn build(shared: &Path, root: &Path) -> Result<Value> {
    let source = shared.join("Rig");
    let target = root.join("Rig");
    let info = rig::verify(&source)?;
    fs::create_dir_all(root)?;
    if !target.exists() {
        rig::copy_tree(&source, &target)?;
    }
    if rig::verify(&target)? != info {
        return Err("rig mismatch".into());
    }
    let shot = read(&target.join("shot.json"))?;
    copy_range(&shared.join("Range"), &root.join("Range"))?;
    motion(root, &shot)?;
    let mut assets = json!({});
    let mut dates = json!({});
    for (name, _) in PAINTS {
        assets[name] = compose(root, name, &shot)?;
        dates[name] = json!(if matches!(name, "Bay" | "Home") {
            impact(&shot)? + 12
        } else {
            END
        });
    }
    let manifest = json!({"rig_id":info["id"],"cameras":cameras(),"shot":shot,"assets":assets,"flight_end":dates});
    write(&root.join("venues.json"), &manifest)?;
    Ok(manifest)
}
pub fn run(args: &[String]) -> Result<()> {
    let [shared, root] = args else {
        return Err("usage: lead omni-venues SHARED SCENES".into());
    };
    println!("Deprecated gravity-only scaffold. Not approved for model use.");
    println!(
        "{}",
        build(Path::new(shared), Path::new(root))?["rig_id"]
            .as_str()
            .ok_or("missing rig id")?
    );
    Ok(())
}
#[cfg(test)]
mod tests;
