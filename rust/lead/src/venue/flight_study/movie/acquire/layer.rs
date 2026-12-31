//! Compose stronger overrides without editing the coupled release. The
//! verified Views.usda already references its own venue-specific Swing.usdc.
use super::*;

fn xyz([x, y, z]: [f64; 3]) -> String {
    format!("({x}, {y}, {z})")
}

fn bay(out: &mut String) -> Result<()> {
    out.push_str("over \"BallPaint\" {\nover \"Surface\" {\ncolor3f inputs:diffuseColor = (0.96, 0.96, 0.96)\n}\n}\n");
    out.push_str("over \"Actor\" {\nover \"PlayerIron\" {\nover \"Golfer\" {\nover \"Looks\" {\n");
    for (name, color) in [
        ("Trousers", [0.29, 0.244, 0.185]),
        ("Canvas", [0.82, 0.78, 0.69]),
        ("Rubber", [0.37, 0.32, 0.27]),
        ("Cord", [0.86, 0.84, 0.8]),
        ("Jersey", [0.026, 0.028, 0.032]),
        ("Cap", [0.22, 0.15, 0.09]),
    ] {
        writeln!(
            out,
            "over \"{name}\" {{\nover \"Surface\" {{\ncolor3f inputs:diffuseColor = {}\n}}\n}}",
            xyz(color)
        )?;
    }
    out.push_str("}\n}\n}\n}\nover \"Venue\" {\nover \"Set\" {\nover \"Looks\" {\n");
    for (name, [x, y, z]) in [
        ("Olive_hitting_carpet", [0.108, 0.135, 0.055]),
        ("Run_out_turf", [0.074, 0.094, 0.044]),
    ] {
        writeln!(
            out,
            r#"over "{name}" {{
over "Color" {{
float4 inputs:scale = (0.12, 0.14, 0.13, 1)
float4 inputs:bias = ({x}, {y}, {z}, 0)
}}
over "Surface" {{
normal3f inputs:normal.connect = None
}}
}}"#
        )?;
    }
    out.push_str(
        r#"over "Woven_impact_screen" {
over "Color" {
float4 inputs:scale = (1.15, 1.52, 2.32, 1)
}
}
}
over "Lights" {
"#,
    );
    for (name, intensity) in [
        ("Hitting_spot", 1360000),
        ("Camera_fill", 640),
        ("Rim_001", 1700),
        ("Screen_bounce", 1100),
    ] {
        writeln!(
            out,
            "over \"{name}\" {{\nfloat inputs:intensity = {intensity}"
        )?;
        if name == "Hitting_spot" {
            out.push_str("float inputs:width = 0.21\nfloat inputs:height = 0.21\n");
        }
        out.push_str("}\n");
    }
    out.push_str("}\n}\n}\n");
    Ok(())
}
pub(super) fn camera_name(view: &str) -> Result<&'static str> {
    match view {
        "behind" => Ok("Behind"),
        "trail" => Ok("Trail"),
        "lead" => Ok("Lead"),
        "detail" => Ok("Detail"),
        "follow" => Ok("Follow"),
        _ => Err("unknown camera".into()),
    }
}
pub(super) fn start(release: &Path, venue: &str) -> Result<String> {
    let src = release.join(venue).join("Views.usda").canonicalize()?;
    let path = passes::text(&src)?;
    Ok(format!(
        r#"#usda 1.0
(
    defaultPrim = "World"
    startTimeCode = 0
    endTimeCode = 592
    framesPerSecond = 240
    timeCodesPerSecond = 240
    metersPerUnit = 1
    upAxis = "Z"
    subLayers = [@{path}@]
)
over "World" {{
"#
    ))
}
pub(super) fn camera(out: &mut String, view: &str, params: &Value, anchor: V) -> Result<()> {
    let name = camera_name(view)?;
    let (sensor, focal) = sensor_pose(params, anchor)?;
    let matrix = sensor
        .to_cols_array_2d()
        .map(|[a, b, c, d]| format!("({a}, {b}, {c}, {d})"))
        .join(", ");
    writeln!(
        out,
        r#"over "{name}" {{
float focalLength = {focal}
float horizontalAperture = 36
float verticalAperture = 20.25
float fStop = 0
double shutter:open = 0
double shutter:close = 0
matrix4d xformOp:transform = ({matrix})
}}"#
    )?;
    Ok(())
}
pub(super) fn path(out: &mut String, keys: &[(f64, [f64; 3])]) -> Result<()> {
    if !keys.is_empty() {
        out.push_str("over \"ShotBall\" {\ntoken visibility = \"inherited\"\ndouble3 xformOp:translate.timeSamples = {\n");
        for &(t, p) in keys {
            writeln!(out, "{t}: {},", xyz(p))?;
        }
        out.push_str("}\n}\n");
    }
    Ok(())
}
pub(super) fn scene(
    config: &Config,
    profiles: &Value,
    anchor: V,
    keys: &[(f64, [f64; 3])],
) -> Result<String> {
    let mut out = start(config.release, config.venue)?;
    for &view in &config.views {
        camera(&mut out, view, &profiles[view]["camera"], anchor)?;
    }
    path(&mut out, keys)?;
    match config.venue {
        "Bay" => bay(&mut out)?,
        "Home" => writeln!(
            out,
            r#"over "Venue" {{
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
            xyz(HOME_WALL_SIZE),
            xyz(HOME_WALL_CENTER)
        )?,
        _ => {}
    }
    out.push_str("}\n");
    Ok(out)
}
