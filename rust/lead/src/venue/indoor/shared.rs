//! Two animated indoor stages share one portable golfer, club animation,
//! ball mesh and lens model. The static sets never contribute actor motion.
use super::*;
use crate::{
    local::geometry::{prims, quat, vector},
    pilot::tool::usdcat,
    venue::{omni_stage::geometry::tuple, variants::rig},
    video_club::{export, render::RADIUS as R},
};
use glam::{DMat4, DVec3 as V};
use std::fmt::Write as _;
mod bounds;
pub mod optics;
pub mod review;
const ROOMS: [&str; 2] = ["Home", "Bay"];
pub fn flight(shot: &Value, tick: usize) -> Result<Option<V>> {
    let impact: usize = serde_json::from_value(shot["impact"].clone())?;
    let dt = tick.saturating_sub(impact);
    let fps = num(&shot["fps"])?;
    if fps <= 0. {
        return Err("invalid shot clock".into());
    }
    let [vx, vy, vz]: [f64; 3] = serde_json::from_value(shot["velocity_mps"].clone())?;
    let t = dt as f64 / fps;
    Ok((dt <= 12).then(|| V::new(vz * t, vx * t, R + vy * t - 4.905 * t * t)))
}
fn equipment(path: &Path) -> Result<Vec<DMat4>> {
    let stage = usdcat(path, Some("/PlayerIron"))?;
    if stage.matches("def Mesh \"").count() != 27 {
        return Err("expected all 27 original meshes".into());
    }
    let nodes = prims(&stage)?;
    for path in [
        "Equipment/Hands",
        "Equipment/Hands/Lead",
        "Equipment/Hands/Trail",
        "Equipment/Shaft/Grip",
        "Equipment/Shaft/Tube",
        "Equipment/Head/Blade",
        "Golfer/Skeleton",
        "Golfer/ClubAnimation",
    ] {
        if !nodes
            .iter()
            .any(|n| n.path == format!("/PlayerIron/{path}"))
        {
            return Err(format!("missing actor attachment {path}").into());
        }
    }
    let gear = nodes
        .iter()
        .find(|n| n.path == "/PlayerIron/Equipment")
        .ok_or("missing equipment")?;
    let samples = |k: &str| -> Result<Vec<&str>> {
        let rows = gear
            .samples
            .get(k)
            .ok_or("missing equipment animation")?
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .enumerate()
            .map(|(index, line)| {
                let (tick, value) = line.split_once(':').ok_or("bad equipment sample")?;
                if tick.parse::<usize>()? != index {
                    return Err("missing equipment tick".into());
                }
                Ok(value)
            })
            .collect::<Result<Vec<_>>>()?;
        if rows.len() != 593 {
            return Err("incomplete equipment clock".into());
        }
        Ok(rows)
    };
    let mut z = f64::INFINITY;
    let mut top = f64::NEG_INFINITY;
    let mut matrices = vec![];
    for (rotation, position) in samples("xformOp:orient.timeSamples")?
        .into_iter()
        .zip(samples("xformOp:translate.timeSamples")?)
    {
        let t = V::from(vector(position)?);
        z = z.min(t.z);
        top = top.max(t.z);
        matrices.push(DMat4::from_rotation_translation(quat(rotation)?, t));
    }
    if top - z < 0.2 {
        return Err("missing equipment motion".into());
    }
    Ok(matrices)
}
fn write_gear(path: &Path, matrices: &[DMat4]) -> Result<()> {
    let mut out = std::io::BufWriter::new(fs::File::create_new(path)?);
    let mut header = format!(
        "{{'descr': '<f4', 'fortran_order': False, 'shape': ({}, 4, 4), }}",
        matrices.len()
    );
    header.push_str(&" ".repeat(64 - (header.len() + 11) % 64));
    header.push('\n');
    out.write_all(b"\x93NUMPY\x01\x00")?;
    out.write_all(&(header.len() as u16).to_le_bytes())?;
    out.write_all(header.as_bytes())?;
    for m in matrices {
        for x in m.transpose().to_cols_array() {
            out.write_all(&(x as f32).to_le_bytes())?
        }
    }
    Ok(out.flush()?)
}
fn validate_gear(path: &Path, values: &[DMat4]) -> Result<f64> {
    let data = fs::read(path)?;
    let np = npyz::NpyFile::new(&data[..])?;
    if np.shape() != [values.len() as u64, 4, 4] || np.order() != npyz::Order::C {
        return Err("invalid equipment reference".into());
    }
    let mut peak = 0_f64;
    for (a, b) in np
        .into_vec::<f32>()?
        .into_iter()
        .zip(values.iter().flat_map(|m| m.transpose().to_cols_array()))
    {
        let error = (a as f64 - b).abs();
        if !(0.0..=1e-5).contains(&error) {
            return Err(format!("equipment differs by {error}").into());
        }
        peak = peak.max(error);
    }
    Ok(peak)
}
/// A generic golf cover with 332 evenly distributed shallow recesses.
fn ball() -> String {
    use std::f64::consts::{PI, TAU};
    let centers = (0..332)
        .map(|i| {
            let z = 1. - (2 * i + 1) as f64 / 332.;
            let (s, c) = (PI * (3. - 5_f64.sqrt()) * i as f64).sin_cos();
            let h = (1. - z * z).sqrt();
            V::new(h * c, h * s, z)
        })
        .collect::<Vec<_>>();
    let (w, h) = (256, 128);
    let mut points = vec![];
    let mut counts = vec![];
    let mut ids = vec![];
    for j in 0..=h {
        let (r, z) = (PI * j as f64 / h as f64).sin_cos();
        let candidates = centers
            .iter()
            .filter(|c| (c.z - z).abs() < 0.00174 / R)
            .collect::<Vec<_>>();
        for i in 0..w {
            let (s, c) = (TAU * i as f64 / w as f64).sin_cos();
            let p = V::new(c * r, s * r, z);
            let distance = candidates
                .iter()
                .map(|q| p.distance_squared(**q))
                .fold(f64::INFINITY, f64::min);
            let depth = 0.00018 * (1. - distance * (R / 0.00174).powi(2)).max(0.).powi(2);
            points.push(tuple((p * (R - depth)).to_array()));
            if j < h {
                let a = j * w + i;
                let b = j * w + (i + 1) % w;
                let bottom = if j == h - 1 { h * w } else { a + w };
                let top = if j == 0 { 0 } else { a };
                ids.extend([top, bottom]);
                if j < h - 1 {
                    ids.push(b + w)
                }
                if j > 0 {
                    ids.push(b)
                }
                counts.push(if j == 0 || j == h - 1 { 3 } else { 4 });
            }
        }
    }
    format!(
        r#"#usda 1.0
(
 defaultPrim = "Ball"
 upAxis = "Z"
 metersPerUnit = 1
)
def Mesh "Ball" (prepend apiSchemas = ["MaterialBindingAPI"]) {{
 point3f[] points = [{}]
 int[] faceVertexCounts = {counts:?}
 int[] faceVertexIndices = {ids:?}
 uniform token subdivisionScheme = "none"
 color3f[] primvars:displayColor = [(1,0.08022,0.000911)]
 rel material:binding = </Ball/Urethane>
 def Material "Urethane" {{
  token outputs:surface.connect = </Ball/Urethane/Surface.outputs:surface>
  def Shader "Surface" {{
   uniform token info:id = "UsdPreviewSurface"
   color3f inputs:diffuseColor = (1,0.08022,0.000911)
   float inputs:roughness = 0.245
   token outputs:surface
  }}
 }}
}}
"#,
        points.join(",")
    )
}
fn stage(name: &str, info: &Value, shot: &Value) -> Result<String> {
    if !ROOMS.contains(&name)
        || info["frames"] != 593
        || info["fps"] != 240
        || info["impact"] != 324
        || shot["fps"] != 240
        || shot["impact"] != 324
        || shot["top"] != 251
    {
        return Err("invalid shared study clock".into());
    }
    let cover = if name == "Bay" {
        "(1,0.715694,0.009134)"
    } else {
        "(1,0.08022,0.000911)"
    };
    let mut s = format!(
        r#"#usda 1.0
(
    defaultPrim = "Room"
    metersPerUnit = 1
    upAxis = "Z"
    framesPerSecond = 240
    timeCodesPerSecond = 240
    startTimeCode = 0
    endTimeCode = 592
)
def Xform "Room" (prepend references = @./{name}/Set.usdc@</Set>) {{
 custom string rigId = "{}"
 custom int[] markers = [4,251,324,592]
}}
def "PlayerIron" (prepend references = @./Rig/Actor.usda@</PlayerIron>) {{}}
def "Ball" (prepend references = @./Ball.usdc@</Ball>) {{
 color3f[] primvars:displayColor = [{cover}]
 over "Urethane" {{
  over "Surface" {{
   color3f inputs:diffuseColor = {cover}
  }}
 }}
 token visibility.timeSamples = {{
  0: "inherited",
  337: "invisible",
 }}
 double3 xformOp:translate.timeSamples = {{
"#,
        text(&info["id"])?
    );
    for tick in 324..=336 {
        writeln!(
            s,
            "  {tick}: {},",
            tuple(flight(shot, tick)?.ok_or("missing flight key")?.to_array())
        )?;
    }
    s.push_str(" }\n uniform token[] xformOpOrder = [\"xformOp:translate\"]\n}\n");
    for (name, pose) in optics::stations(false) {
        let size = if name == "Behind" {
            [540, 960]
        } else {
            [960, 540]
        };
        s.push_str(&pose.stage(name, size)?);
    }
    Ok(s)
}
fn input(root: &Path) -> Result<(Value, Value)> {
    let rig = root.join("Rig");
    let info = rig::verify(&rig)?;
    rig::audit(&rig.join("Actor.usda"))?;
    Ok((info, load(&rig.join("shot.json"))?))
}
fn model(path: &Path) -> Result<()> {
    let s = usdcat(&path.join("Set.usdc"), None)?;
    interiors::portable::validate(path, s.matches("def Mesh \"").count())
}
pub fn build(root: &Path, sets: &Path) -> Result<()> {
    let (info, shot) = input(root)?;
    let matrices = equipment(&root.join("Rig/Actor.usda"))?;
    let names = [
        "Home",
        "Bay",
        "Ball.usdc",
        "Home.usda",
        "Bay.usda",
        "equipment.npy",
        "check.json",
    ];
    if names
        .iter()
        .any(|k| root.join(k).symlink_metadata().is_ok())
    {
        return Err("expected fresh room output".into());
    }
    let staging = tempfile::tempdir_in(root)?;
    let out = staging.path();
    for name in ROOMS {
        let set = safe(sets, name)?;
        model(&set)?;
        let folder = out.join(name);
        fs::create_dir(&folder)?;
        fs::copy(set.join("Set.usdc"), folder.join("Set.usdc"))?;
        rig::copy_tree(&set.join("maps"), &folder.join("maps"))?;
        fs::File::create_new(out.join(format!("{name}.usda")))?
            .write_all(stage(name, &info, &shot)?.as_bytes())?;
    }
    export::save(&out.join("Ball.usdc"), &ball())?;
    write_gear(&out.join("equipment.npy"), &matrices)?;
    for key in &names[..6] {
        fs::rename(out.join(key), root.join(key))?
    }
    save(&root.join("check.json"), &check(root)?)
}
pub fn check(root: &Path) -> Result<Value> {
    let (info, shot) = input(root)?;
    let mut errors = json!({});
    let mut geometry = json!({});
    let mut poses = None;
    let mut limits = None;
    for name in ROOMS {
        let file = safe(root, &format!("{name}.usda"))?;
        if fs::read_to_string(&file)? != stage(name, &info, &shot)? {
            return Err("changed shared actor, ball, camera, or clock".into());
        }
        model(&safe(root, name)?)?;
        let matrices = equipment(&file)?;
        errors[name] = json!(validate_gear(&safe(root, "equipment.npy")?, &matrices)?);
        if poses.as_ref().is_some_and(|x| *x != matrices) {
            return Err("different club motion across rooms".into());
        }
        let bounds = bounds::sample(&file, &matrices)?;
        if limits.as_ref().is_some_and(|v| *v != bounds) {
            return Err("different deformed mesh bounds across sets".into());
        }
        limits = Some(bounds);
        poses = Some(matrices);
        let flat = usdcat(&file, Some("/Ball"))?;
        if !flat.contains("def Mesh \"Ball\"")
            || !flat.contains("337: \"invisible\"")
            || !flat.contains("double3 xformOp:translate.timeSamples")
        {
            return Err("ball visibility or geometry missing".into());
        }
        geometry[name] = json!(digest(&root.join(name).join("Set.usdc"))?);
    }
    let report = json!({"rig_id":info["id"],"frames_per_set":593,"bounds":limits,"max_equipment_matrix_error":errors,"static_sets":geometry,"ball":digest(&root.join("Ball.usdc"))?});
    if root.join("check.json").is_file() && report != load(&root.join("check.json"))? {
        return Err("changed room or equipment since build".into());
    }
    Ok(report)
}
pub fn run(args: &[String]) -> Result<()> {
    match args {
        [op, root, sets] if op == "build" => build(Path::new(root), Path::new(sets)),
        [op, root] if op == "check" => {
            println!(
                "{}",
                serde_json::to_string_pretty(&check(Path::new(root))?)?
            );
            Ok(())
        }
        _ => Err("shared-scenes build ROOT SETS | check ROOT".into()),
    }
}
#[cfg(test)]
mod tests;
