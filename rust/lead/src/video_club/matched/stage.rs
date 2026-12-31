//! Rebuild the archived editable studies and the three-camera overlay.
//! Only study-local relative references survive relocation.
use super::*;
use crate::{
    local::geometry::{prims, vector as attr},
    pilot::tool::channel,
    venue::omni_stage::geometry::tuple,
};
use render::player::Player;
use std::{fmt::Write, io::Write as _};
pub(super) const HEADER:&str="#usda 1.0\n(\n defaultPrim = \"World\"\n upAxis = \"Z\"\n metersPerUnit = 1\n timeCodesPerSecond = 240\n framesPerSecond = 240\n startTimeCode = 0\n endTimeCode = 592\n";
const ACTOR: &str = r#"def Xform "PlayerIron" {
 float xformOp:rotateX = 90
 uniform token[] xformOpOrder = ["xformOp:rotateX"]
 def "Golfer" (prepend references = @./animated/Iron.usdc@</Golfer>) {}
 def "Equipment" (prepend references = @./animated/Iron.usdc@</Equipment>) {}
}
"#;

pub(super) fn scene_root(study: &Path) -> PathBuf {
    if study.join("animated/Iron.usdc").is_file() {
        study.to_path_buf()
    } else {
        study.join("Scene")
    }
}
pub(super) fn overview() -> Result<(DMat4, f64)> {
    render::stage::lens(&json!({"eye":[-4.35,1.47,1.67],"aim":[0.12,1.06,0.38],"span":5.96}))
}
pub(super) fn ball(shot: &Value, style: Option<&str>, key: Option<f64>) -> Result<String> {
    let (name, color, roughness, duration) = if let Some(id) = style {
        (
            "BallPaint",
            venue::BALL_COLORS[venue::index(id)?],
            0.48,
            None,
        )
    } else {
        ("Orange", [0.93, 0.134, 0.012], 0.58, Some(0.12))
    };
    let color = tuple(color);
    let at = |t| {
        render::stage::ball_at(shot, t, duration)
            .map(|p| p.map(|v| tuple((TO_STAGE * v).to_array())))
    };
    let mut position = String::new();
    let mut visibility = String::new();
    if let Some(t) = key {
        if let Some(p) = at(t)? {
            writeln!(position, "double3 xformOp:translate = {p}").unwrap()
        } else {
            return Ok(String::new());
        }
    } else {
        let hit = index(&shot["impact"])?;
        if hit > 592 {
            return Err("invalid strike key".into());
        }
        writeln!(position, "double3 xformOp:translate.timeSamples = {{").unwrap();
        for i in hit..=592 {
            let Some(p) = at(i as f64)? else {
                writeln!(
                    visibility,
                    "token visibility.timeSamples = {{ {hit}: \"inherited\", {i}: \"invisible\" }}"
                )
                .unwrap();
                break;
            };
            writeln!(position, " {i}: {p},").unwrap();
        }
        position.push_str("}\n");
    }
    Ok(format!(
        r#"def Material "{name}" {{
 token outputs:surface.connect = </World/{name}/Surface.outputs:surface>
 def Shader "Surface" {{
  uniform token info:id = "UsdPreviewSurface"
  color3f inputs:diffuseColor = {color}
  float inputs:roughness = {roughness}
  token outputs:surface
 }}
}}
def Sphere "ShotBall" (prepend apiSchemas = ["MaterialBindingAPI"]) {{
 double radius = {RADIUS}
 rel material:binding = </World/{name}>
 {position}
 {visibility}
 uniform token[] xformOpOrder = ["xformOp:translate"]
}}
"#
    ))
}

pub(super) fn setup(
    root: &Path,
    camera: &Value,
    shot: &Value,
    style: Option<&str>,
    params: Option<[f64; 5]>,
    wide: bool,
) -> Result<String> {
    let lens = super::camera::Camera::read(camera)?;
    if lens.size != [960, 540] && !(style.is_some() && matches!(lens.size, [540 | 720, 960])) {
        return Err("unsupported range camera".into());
    }
    let pose = camera_pose(camera, shot)?;
    let eye = TO_STAGE.transpose() * pose.0.w_axis.truncate();
    let home = vector(&shot["ball_m"])?;
    let mut world = if style.is_none() && params.is_none() {
        venue::geometry(root, home, eye, None, "")?
    } else {
        venue::install(root, home, eye, style, params)?
    };
    world.push_str(&define_camera(
        "Camera",
        camera,
        if wide { overview()? } else { pose },
    )?);
    Ok(world)
}
fn write_new(path: &Path, data: &Value) -> Result<()> {
    writeln!(fs::File::create_new(path).map_err(error)?, "{data:#}").map_err(error)
}
fn copy_file(root: &Path, file: &Path, target: &Path) -> Result<()> {
    let path = root.join(file).canonicalize().map_err(error)?;
    if !path.starts_with(root) || !path.is_file() {
        return Err("external or missing study file".into());
    }
    let out = target.join(file);
    fs::create_dir_all(out.parent().ok_or("missing asset parent")?).map_err(error)?;
    fs::copy(&path, &out).map_err(error)?;
    Ok(())
}
fn copy_folder(root: &Path, dir: &Path, target: &Path) -> Result<()> {
    for entry in fs::read_dir(root.join(dir)).map_err(error)? {
        let entry = entry.map_err(error)?;
        let rel = dir.join(entry.file_name());
        let kind = entry.file_type().map_err(error)?;
        if kind.is_dir() {
            copy_folder(root, &rel, target)?
        } else if kind.is_file() {
            copy_file(root, &rel, target)?
        } else {
            return Err("expected ordinary portable scene assets".into());
        }
    }
    Ok(())
}
fn create_dir(out: &Path) -> Result<()> {
    if let Some(p) = out.parent() {
        fs::create_dir_all(p).map_err(error)?
    }
    fs::create_dir(out).map_err(error)
}
fn verify_clock(folder: &Path, shot: &Value) -> Result<()> {
    let player = Player::open(folder, "Iron")?;
    if player.club.fps != 240. || shot["fps"] != 240 || player.club.track.len() != 593 {
        return Err("expected a neutral 593-key iron swing".into());
    }
    Ok(())
}
fn variants(body: &str, lights: &Value) -> Result<String> {
    let params = lights.as_object().ok_or("missing daylight presets")?;
    if !params.contains_key("sun") {
        return Err("expected daylight and sun preset".into());
    }
    let mut source=format!("def Xform \"World\" (\n variants = {{ string daylight = \"sun\" }}\n prepend variantSets = \"daylight\"\n) {{\n{body}\n variantSet \"daylight\" = {{\n");
    for (name, values) in params {
        if !render::valid_id(name) {
            return Err("invalid daylight preset".into());
        }
        let lamps = venue::light(None, parse(values)?)?;
        writeln!(
            source,
            "\"{name}\" {{\n over \"Range\" {{\n{lamps}\n }}\n}}"
        )
        .unwrap();
    }
    source.push_str("}\n}\n");
    Ok(source)
}
/// Keep the control swing editable by referencing both animation roots.
/// A single geometry layer underlies all five landscape lighting variants.
pub fn export(study: &Path, output: &Path, matched: bool) -> Result<()> {
    let root = scene_root(study).canonicalize().map_err(error)?;
    let shot = read(&study.join("shot.json"))?;
    let input = read(&study.join(if matched { "cameras.json" } else { "plan.json" }))?;
    let output_abs = std::path::absolute(output).map_err(error)?;
    if ["animated", "assets", "venue"]
        .iter()
        .any(|v| output_abs.starts_with(root.join(v)))
    {
        return Err("output cannot be under its source assets".into());
    }
    create_dir(output)?;
    for folder in ["assets", "animated", "venue"] {
        copy_folder(&root, Path::new(folder), output)?
    }
    verify_clock(output, &shot)?;
    for style in STYLES
        .map(Some)
        .into_iter()
        .take(if matched { 4 } else { 1 })
    {
        let style = style.filter(|_| matched);
        let c = &input[style.unwrap_or("camera")];
        let mut world = setup(output, c, &shot, style, None, false)?;
        world.push_str(ACTOR);
        world.push_str(&ball(&shot, style, None)?);
        let body = if matched {
            format!("def Xform \"World\" {{\n{world}\n}}\n")
        } else {
            world.push_str(&define_camera("Overview", c, overview()?)?);
            variants(&world, &input["lights"])?
        };
        let path = output.join(format!("{}.usdc", style.unwrap_or("Range")));
        export::save(&path, &format!("{HEADER})\n{body}"))?;
        dependencies(&path, output)?;
        let src = usdcat(
            &path,
            Some("/World/PlayerIron/Golfer/Skeleton,/World/PlayerIron/Golfer/ClubAnimation"),
        )?;
        if !src.contains("def Skeleton \"Skeleton\"") || !src.contains("rotations.timeSamples") {
            return Err("missing playable skeleton".into());
        }
    }
    Ok(())
}

fn verify_ball(path: &Path, shot: &Value, rows: &[Value]) -> Result<()> {
    let src = usdcat(path, Some("/World/ShotBall"))?;
    let nodes = prims(&src)?;
    let ball = nodes
        .iter()
        .find(|p| p.path == "/World/ShotBall" && p.kind == "Sphere")
        .ok_or("missing study ball")?;
    if (attr::<1>(ball.get("radius")?)?[0] - RADIUS).abs() > 2.2e-7 {
        return Err("expected a 42.67 mm ball".into());
    }
    let track = channel::<3>(&src, "translate")?;
    if track.is_empty() {
        return Err("no animated ball".into());
    }
    for row in rows {
        let key = number(&row["key"])?;
        let i = track.partition_point(|v| v.0 < key);
        let (t, a) = track[i.saturating_sub(1)];
        let (u, b) = track[i.min(track.len() - 1)];
        let p = V::from_array(a).lerp(
            V::from_array(b),
            if t == u { 0. } else { (key - t) / (u - t) },
        );
        let actual =
            TO_STAGE * render::stage::ball_at(shot, key, None)?.ok_or("missing shot ball")?;
        if !p.abs_diff_eq(actual, 1e-6) {
            return Err(format!("shot disagrees with scene at key {key}"));
        }
    }
    Ok(())
}
pub fn views(study: &Path, output: &Path) -> Result<()> {
    let src = study.join("Scene").canonicalize().map_err(error)?;
    let shot = read(&study.join("shot.json"))?;
    let cameras = cameras();
    let rows = schedule(&shot, "daylight", false)?;
    let mut files = dependencies(&src.join("daylight.usdc"), &src)?;
    let root = output.join("Scene");
    create_dir(&root)?;
    for file in files
        .iter()
        .map(PathBuf::as_path)
        .chain([Path::new("venue/SOURCES.md")])
    {
        copy_file(&src, file, &root)?
    }
    let path = root.join("Views.usda");
    let mut source = format!("{HEADER} subLayers = [@./daylight.usdc@]\n)\nover \"World\" {{\n");
    let mut labels = json!({});
    for (name, title) in STATIONS.into_iter().zip(["Trail", "Lead", "Behind"]) {
        let c = &cameras[name];
        source.push_str(&define_camera(title, c, camera_pose(c, &shot)?)?);
        let mut table = rows.clone();
        for row in &mut table {
            let label = ball_label(c, &shot, number(&row["key"])?)?;
            row.as_object_mut()
                .unwrap()
                .extend(label.as_object().unwrap().clone());
        }
        labels[name] = json!(table);
    }
    source.push_str("}\n");
    export::save(&path, &source)?;
    files.insert(PathBuf::from("Views.usda"));
    if dependencies(&path, &root)? != files {
        return Err("camera layer changed scene dependencies".into());
    }
    verify_ball(&path, &shot, &rows)?;
    for (stem, data) in [("shot", shot), ("cameras", cameras), ("labels", labels)] {
        write_new(&output.join(format!("{stem}.json")), &data)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
