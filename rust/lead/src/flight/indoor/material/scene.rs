//! Detached override layer. Keep every exact contact, integer sample and
//! partial rest key, and verify the authored values by composing the result.
use super::*;
use std::fmt::Write;

pub fn keys(shot: &Value, origin: V) -> Result<Vec<(f64, V)>> {
    let mut values = positions(shot)?;
    let summary = &shot["summary"];
    let end = number(summary.get("cutoffS").unwrap_or(&summary["restS"]))? * FPS;
    let n = values.len() as f64;
    if end <= n - 2.
        || end > n - 1. + 1e-8
        || end < 0.
        || values.first() != Some(&V::ZERO)
        || !origin.is_finite()
    {
        return Err("invalid Arc Lab trajectory".into());
    }
    let tail = values.pop().ok_or("missing endpoint")?;
    let mut result = values
        .into_iter()
        .enumerate()
        .map(|(i, p)| (IMPACT as f64 + i as f64, origin + p * SIGN))
        .collect::<Vec<_>>();
    result.push((IMPACT as f64 + end, origin + tail * SIGN));
    for e in shot["events"].as_array().ok_or("missing events")? {
        let t = number(&e["time"])? * FPS;
        if t < 0. || t > end {
            return Err("invalid contact key".into());
        }
        let key = (IMPACT as f64 + t, origin + point(&e["position"])? * SIGN);
        match result.binary_search_by(|p| p.0.total_cmp(&key.0)) {
            Ok(i) => result[i] = key,
            Err(i) => result.insert(i, key),
        }
    }
    Ok(result)
}
pub(super) fn samples(keys: &[(f64, V)]) -> Result<String> {
    if keys.is_empty()
        || keys.iter().any(|(t, p)| !t.is_finite() || !p.is_finite())
        || keys.windows(2).any(|v| v[0].0 >= v[1].0)
    {
        return Err("invalid replay keys".into());
    }
    let mut s = String::new();
    for &(t, p) in keys {
        writeln!(s, "            {t}: ({}, {}, {}),", p.x, p.y, p.z)?
    }
    Ok(s)
}
pub(super) fn verify(dest: &Path, expected: &[(f64, V)], radius: f64) -> Result<()> {
    let source = usdcat(dest, Some("/World/ShotBall"))?;
    verify_layer(&source, expected, radius)
}

pub(super) fn verify_layer(source: &str, expected: &[(f64, V)], radius: f64) -> Result<()> {
    let nodes = prims(source)?;
    let sphere = nodes
        .iter()
        .find(|p| p.path == "/World/ShotBall" && p.kind == "Sphere")
        .ok_or("missing shot ball")?;
    let r = radius as f32;
    if sphere.get("radius")?.parse::<f64>()? != radius
        || numbers::<f32>(sphere.get("extent")?)? != [-r, -r, -r, r, r, r]
    {
        return Err("USD ball size does not match the engine".into());
    }
    for name in ["timeCodesPerSecond", "framesPerSecond"] {
        if !source
            .lines()
            .take(30)
            .any(|s| s.trim() == format!("{name} = 240"))
        {
            return Err("USD clock does not match the engine".into());
        }
    }
    let rows = sphere
        .samples
        .get("xformOp:translate.timeSamples")
        .ok_or("missing ball track")?
        .lines()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>();
    if rows.len() != expected.len() {
        return Err("USD ball sample count mismatch".into());
    }
    for (row, (t, p)) in rows.into_iter().zip(expected) {
        let (key, value) = row.trim().split_once(':').ok_or("invalid sample")?;
        let q = V::from_array(vector::<3>(value)?);
        if key.parse::<f64>()? != *t {
            return Err("USD ball timing does not match the engine".into());
        }
        if (q - *p).abs().max_element() > 1e-9 {
            return Err("USD ball positions do not match the engine".into());
        }
    }
    Ok(())
}

pub(super) fn overlay(
    source: &Path,
    dest: &Path,
    origin: V,
    shot: &Value,
    pad: bool,
    provenance: &Value,
) -> Result<usize> {
    let mut track = keys(shot, origin)?;
    track.insert(0, (0., origin));
    let layer = relative(source, dest.parent().ok_or("missing parent")?)?;
    let radius = number(&shot["properties"]["ball"]["radiusM"])?;
    let mut meta = provenance.clone();
    for key in ["engine", "source_sha256", "properties", "summary"] {
        meta[key] = shot[key].clone();
    }
    meta["units"] = json!("kg, m, s, rad. Vectors forward, right, up from impact. USD +Y is left.");
    meta["mode"] =
        json!("Baked review only. Illustrative properties. No live dynamics or model use.");
    meta["geometry"] = json!(if provenance["study_source"]["tee_substitution"] == true {
        "Longitudinal section, level across play. Tee-turf response substituted for the fairway control. Fairway roll retained. No venue-specific rebound measurement."
    } else if shot["properties"]["barrier"].is_object() {
        "Longitudinal section, level across play. Approximate mat edges and floor material."
    } else {
        "Longitudinal section, level across play. Uniform fairway material."
    });
    let encoded = serde_json::to_string(&serde_json::to_string(&meta)?)?;
    let mut src = format!(
        r#"#usda 1.0
(
    defaultPrim = "World"
    endTimeCode = {}
    framesPerSecond = 240
    metersPerUnit = 1
    startTimeCode = 0
    subLayers = [@{layer}@]
    timeCodesPerSecond = 240
    upAxis = "Z"
)

over "World" {{
    over "ShotBall" {{
        custom string dimple:physics = {encoded}
        double radius = {radius}
        float3[] extent = [{}, {}]
        token visibility = "inherited"
        double3 xformOp:translate.timeSamples = {{
{}        }}
    }}
"#,
        track.last().unwrap().0.max(592.),
        vec3(V::splat(-radius)),
        vec3(V::splat(radius)),
        samples(&track)?
    );
    if pad {
        writeln!(
            src,
            r#"    over "Venue" {{
        over "Set" {{
            over "Objects" {{
                def Cube "Padded_practice_wall" {{
                    color3f[] primvars:displayColor = [(0.028, 0.07, 0.052)]
                    double size = 1
                    float3 xformOp:scale = {}
                    double3 xformOp:translate = {}
                    uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:scale"]
                }}
            }}
        }}
    }}"#,
            vec3(V::from_array(HOME_WALL_SIZE)),
            vec3(V::from_array(HOME_WALL_CENTER))
        )?;
    }
    src.push_str("}\n");
    std::io::Write::write_all(&mut fs::File::create_new(dest)?, src.as_bytes())?;
    verify(dest, &track, radius)?;
    Ok(track.len())
}
