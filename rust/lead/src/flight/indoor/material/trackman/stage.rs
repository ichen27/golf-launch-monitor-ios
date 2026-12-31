//! Physical-scale per-shot layers with separate, visibly scaled comparison
//! markers. Comparisons reference the original track without rewriting it.
use super::*;
use crate::venue::omni_stage::geometry::{matrix, vertices};
use glam::DMat4;
use std::fmt::Write;
pub type Track = Vec<(f64, V)>;
pub fn motion(shot: &Value, origin: V, target: Option<&Value>) -> Result<Track> {
    let Some(target) = target else {
        return Ok(keys(shot, origin)?
            .into_iter()
            .map(|(t, p)| (t - IMPACT as f64, p))
            .collect());
    };
    let first = event(shot, "ground")?;
    let end = number(&first["time"])?;
    let mut p = positions(shot)?;
    let mut t = (0..p.len())
        .map(|k| k as f64 / FPS)
        .take_while(|&s| s < end - 1e-10)
        .collect::<Vec<_>>();
    p.truncate(t.len());
    p.push(point(&first["position"])?);
    t.push(end);
    Ok(
        landmarks::reconstruct(&t, &p, point(&shot["velocity"])?, target)?
            .into_iter()
            .map(|(s, p)| (s * FPS, origin + p * SIGN))
            .collect(),
    )
}
fn header(mode: &str, end: f64) -> String {
    let scale = if mode == "Compare" {
        "        bool scaledMarkers = true\n"
    } else {
        ""
    };
    format!(
        r#"#usda 1.0
(
    customLayerData = {{
        bool reviewOnly = true
        string replayMode = "{mode}"
{scale}    }}
    defaultPrim = "World"
    endTimeCode = {end}
    framesPerSecond = 240
    metersPerUnit = 1
    startTimeCode = 0
    subLayers = [@../Venue.usdc@]
    timeCodesPerSecond = 240
    upAxis = "Z"
)
def Xform "World" {{
"#
    )
}
fn paint(name: &str, parent: &str, rgb: V, physical: bool) -> String {
    let data = if physical {
        "float inputs:roughness = 0.38".into()
    } else {
        format!("color3f inputs:emissiveColor = {}", vec3(rgb))
    };
    format!(
        r#"def Material "{name}" {{
    token outputs:surface.connect = <{parent}/{name}/Surface.outputs:surface>
    def Shader "Surface" {{
        uniform token info:id = "UsdPreviewSurface"
        color3f inputs:diffuseColor = {}
        {data}
        token outputs:surface
    }}
}}
"#,
        vec3(rgb)
    )
}

pub fn write_stage(dest: &Path, mode: &str, track: &[(f64, V)], radius: f64) -> Result<()> {
    if !matches!(mode, "Matched" | "Launch" | "Club")
        || track.len() < 2
        || track[0].0 != 0.
        || !radius.is_finite()
        || radius <= 0.
        || dest.exists()
    {
        return Err("invalid replay mode, keys or destination".into());
    }
    let mut s = header(mode, track.last().unwrap().0);
    s.push_str(&paint("Cover", "/World", V::new(0.92, 0.92, 0.90), true));
    let eyes = track
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 4 == 0 || i + 1 == track.len())
        .map(|(_, &(t, p))| {
            let d = 1.45 + 1.25 * (p.z / 6.).tanh();
            (t, p + V::new(-d, 0.14 * (p.x / 43.).cos(), 0.30 * d))
        })
        .collect::<Vec<_>>();
    let axes = matrix(DMat4::look_at_rh(V::ZERO, V::new(1., 0., -0.236), V::Z).inverse());
    writeln!(
        s,
        r#"    def Sphere "ShotBall" (prepend apiSchemas = ["MaterialBindingAPI"]) {{
        double radius = {radius}
        float3[] extent = [{}, {}]
        rel material:binding = </World/Cover>
        double3 xformOp:translate.timeSamples = {{
{}        }}
        uniform token[] xformOpOrder = ["xformOp:translate"]
    }}
    def Camera "Follow" {{
        float horizontalAperture = 36
        float verticalAperture = 20.25
        float focalLength = 32
        float2 clippingRange = (0.03, 1500)
        double3 xformOp:translate.timeSamples = {{
{}        }}
        matrix4d xformOp:transform = {axes}
        uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:transform"]
    }}
}}"#,
        vec3(V::splat(-radius)),
        vec3(V::splat(radius)),
        scene::samples(track)?,
        scene::samples(&eyes)?
    )?;
    save(dest, &s)?;
    Ok(())
}

pub fn verify_stage(path: &Path, track: &[(f64, V)], radius: f64) -> Result<usize> {
    scene::verify(path, track, radius)?;
    let src = usdcat(path, Some("/World/Follow,/World/Venue/Set/Structure/Slab"))?;
    let nodes = prims(&src)?;
    if !nodes
        .iter()
        .any(|p| p.path == "/World/Follow" && p.kind == "Camera")
        || !nodes.iter().any(|p| p.path == "/World/Venue/Set")
        || !src.contains("metersPerUnit = 1")
        || !src.contains("upAxis = \"Z\"")
        || !src.contains("startTimeCode = 0")
        || !src.lines().any(|l| {
            l.trim()
                .strip_prefix("endTimeCode = ")
                .and_then(|s| s.parse::<f64>().ok())
                == track.last().map(|v| v.0)
        })
    {
        return Err("unexpected replay layer or clock".into());
    }
    Ok(track.len())
}
pub(super) fn read_track(src: &str, name: &str) -> Result<Track> {
    let nodes = prims(src)?;
    let marker = nodes
        .iter()
        .find(|p| p.path == format!("/World/{name}") && p.kind == "Sphere")
        .ok_or("missing replay marker")?;
    let rows = marker
        .samples
        .get("xformOp:translate.timeSamples")
        .ok_or("missing marker track")?;
    let mut track = Vec::new();
    for line in rows.lines().map(str::trim).filter(|v| !v.is_empty()) {
        let (t, value) = line.split_once(':').ok_or("malformed ball key")?;
        track.push((t.parse::<f64>()?, V::from_array(vector::<3>(value)?)))
    }
    if track.len() < 2 || track[0].0 != 0. || track.windows(2).any(|w| w[0].0 >= w[1].0) {
        return Err("invalid marker clock".into());
    }
    Ok(track)
}

fn curve(out: &mut String, name: &str, points: &[V], width: f64, mat: &str) -> Result<()> {
    writeln!(
        out,
        r#"    def BasisCurves "{name}" (prepend apiSchemas = ["MaterialBindingAPI"]) {{
        rel material:binding = </World/Colors/{mat}>
        uniform token type = "linear"
        int[] curveVertexCounts = [{}]
        point3f[] points = [{}]
        float[] widths = [{width}] (interpolation = "constant")
    }}"#,
        points.len(),
        vertices(points)
    )?;
    Ok(())
}

pub fn compare(path: &Path, club: bool, origin: V, total: &Value) -> Result<()> {
    let modes = &["Matched", "Launch", "Club"][..if club { 3 } else { 2 }];
    let file = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.contains(['@', '\n', '\r']))
        .ok_or("invalid replay file name")?;
    let root = path
        .parent()
        .and_then(Path::parent)
        .ok_or("invalid comparison folder")?;
    let mut tracks = Vec::new();
    for &mode in modes {
        let source = usdcat(&root.join(mode).join(file), Some("/World/ShotBall"))?;
        let keys = read_track(&source, "ShotBall")?;
        if keys[0].1.distance(origin) > 1e-10 {
            return Err("unexpected replay origin".into());
        }
        tracks.push((mode, keys));
    }
    let end = tracks
        .iter()
        .map(|(_, a)| a.last().unwrap().0)
        .fold(0., f64::max);
    let mut s = header("Compare", end);
    let mut rings = vec![("Landing", tracks[0].1.last().unwrap().1, "Matched", 0.013)];
    if !total.is_null() {
        rings.push((
            "Total",
            origin + V::new(number(&total["forward"])?, -number(&total["right"])?, 0.),
            "Total",
            0.017,
        ));
    }
    let (sin, cos) = 35_f64.to_radians().sin_cos();
    let forward = V::new(0., cos, -sin);
    let up = V::new(0., sin, cos);
    let (mut low, mut high) = (V::splat(f64::INFINITY), V::splat(f64::NEG_INFINITY));
    for p in tracks
        .iter()
        .flat_map(|(_, keys)| keys.iter().map(|(_, p)| *p))
        .chain(rings.iter().map(|v| v.1))
    {
        let q = V::new(p.x, p.dot(up), p.dot(forward));
        low = low.min(q);
        high = high.max(q);
    }
    let mid = (low + high) * 0.5;
    let target = V::X * mid.x + up * mid.y + forward * mid.z;
    let whd = high - low;
    let span = whd.x.max(whd.y * 16. / 9.).max(1.);
    let eye = target - forward * (span * 1.16 * 85. / 36. + whd.z * 0.5);
    writeln!(
        s,
        r#"    def Camera "Overview" {{
        float horizontalAperture = 36
        float verticalAperture = 20.25
        float focalLength = 85
        float2 clippingRange = (0.1, 5000)
        matrix4d xformOp:transform = {}
        uniform token[] xformOpOrder = ["xformOp:transform"]
    }}
    def Scope "Colors" {{"#,
        matrix(DMat4::look_at_rh(eye, target, up).inverse())
    )?;
    for (name, color) in [
        ("Matched", V::ONE),
        ("Launch", V::new(0., 0.68, 1.)),
        ("Club", V::new(1., 0.14, 0.01)),
        ("Total", V::new(1., 0.8, 0.02)),
    ] {
        if modes.contains(&name) || (name == "Total" && !total.is_null()) {
            s.push_str(&paint(name, "/World/Colors", color, false))
        }
    }
    s.push_str("    }\n");
    let radius = span * 0.0038;
    for (name, keys) in tracks {
        writeln!(
            s,
            r#"    over "{name}" (
        prepend apiSchemas = ["MaterialBindingAPI"]
        prepend references = @../{name}/{file}@</World/ShotBall>
    ) {{
        double radius = {radius}
        float3[] extent = [{}, {}]
        rel material:binding = </World/Colors/{name}>
    }}"#,
            vec3(V::splat(-radius)),
            vec3(V::splat(radius))
        )?;
        let guide = keys
            .iter()
            .enumerate()
            .filter(|(i, (t, _))| t % 8. == 0. || t.fract() != 0. || i + 1 == keys.len())
            .map(|(_, (_, p))| *p)
            .collect::<Vec<_>>();
        curve(&mut s, &format!("{name}Trace"), &guide, span * 0.0013, name)?;
    }
    for (name, center, mat, size) in rings {
        let points = (0..=64)
            .map(|i| {
                let (sin, cos) = (f64::from(i) * std::f64::consts::TAU / 64.).sin_cos();
                center + V::new(cos, sin, 0.) * (span * size)
            })
            .collect::<Vec<_>>();
        curve(&mut s, name, &points, span * 0.0019, mat)?;
    }
    s.push_str("}\n");
    save(path, &s)?;
    Ok(())
}
