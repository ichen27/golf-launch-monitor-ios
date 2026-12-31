//! Author the shared iron flight with a fixed detail camera and a moving
//! camera that follows the physical ball through localised bounces and roll.
use super::*;
use crate::{
    local::geometry::{prims, vector},
    pilot::tool::usdcat,
    venue::omni_stage::geometry::{matrix, tuple},
};
use glam::DMat4;
use std::fmt::Write;

pub(super) struct Trajectory {
    pub origin: V,
    pub path: Vec<V>,
    pub impact: usize,
    hang: f64,
}
impl Trajectory {
    pub fn new(origin: V, arc: &Value) -> Result<Self> {
        let raw = arc["positions_m"].as_array().ok_or("missing flight")?;
        let impact = arc["impact"].as_u64().ok_or("missing impact")? as usize;
        if arc["position_axes"] != json!(["forward", "right", "up"])
            || raw.len() < 593
            || impact >= raw.len()
            || !origin.is_finite()
        {
            return Err("Invalid flight".into());
        }
        let mut path = vec![];
        for (i, row) in raw.iter().enumerate() {
            let p = point(row)?;
            if !p.is_finite() || i <= impact && p != V::ZERO {
                return Err("Invalid flight".into());
            }
            path.push(origin + p * V::new(1., -1., 1.));
        }
        Ok(Self {
            origin,
            path,
            impact,
            hang: arc["summary"]["hang_s"].as_f64().unwrap_or(0.),
        })
    }
    pub fn from_layer(folder: &Path, arc: &Value) -> Result<Self> {
        let layer = fs::read_to_string(
            folder
                .parent()
                .ok_or("missing venue root")?
                .join("Motion.usda"),
        )?;
        let mesh = prims(&layer)?;
        let ball = mesh
            .iter()
            .find(|p| p.path == "/World/ShotBall")
            .ok_or("missing shot ball")?;
        let origin = V::from_array(vector(ball.get("xformOp:translate")?)?);
        Self::new(origin, arc)
    }
    pub fn bake(&self, folder: &Path, course: bool) -> Result<Value> {
        let file = folder.join("Views.usda");
        let mut src = fs::read_to_string(&file)?;
        if src.contains("over \"ShotBall\"") || src.contains("def Camera \"Detail\"") {
            return Err("expected a fresh venue layer".into());
        }
        let last = if course { self.path.len() - 1 } else { 592 };
        let end = src.find("endTimeCode = ").ok_or("missing venue clock")? + "endTimeCode = ".len();
        let stop = end + src[end..].find('\n').ok_or("invalid venue clock")?;
        src.replace_range(end..stop, &last.to_string());
        src.truncate(src.rfind('}').ok_or("invalid venue")?);
        src.push_str("over \"ShotBall\" {\n double3 xformOp:translate.timeSamples = {\n");
        for (i, p) in self.path.iter().enumerate().skip(self.impact) {
            writeln!(src, "{i}: {},", tuple(p.to_array()))?;
        }
        src.push_str("}\n}\n");
        let cameras = if course {
            self.cameras(&mut src)?
        } else {
            Value::Null
        };
        src.push_str("over \"Actor\" {\nover \"PlayerIron\" {\n");
        for part in ["Golfer", "Equipment"] {
            writeln!(
                src,
                "over \"{part}\" (references = @./Swing.usdc@</{part}>) {{}}"
            )?;
        }
        src.push_str("}\n}\n}\n");
        fs::write(file, src)?;
        Ok(cameras)
    }
    fn cameras(&self, out: &mut String) -> Result<Value> {
        if self.hang <= 0. {
            return Err("missing course hang time".into());
        }
        let define = |out: &mut String, name: &str, focal: i32, near: f64, far: i32| {
            writeln!(out,"def Camera \"{name}\" {{\nfloat horizontalAperture = 36\nfloat verticalAperture = 20.25\nfloat focalLength = {focal}\nfloat2 clippingRange = ({near}, {far})\nuniform token[] xformOpOrder = [\"xformOp:transform\"]")
        };
        define(out, "Detail", 41, 0.01, 500)?;
        let eye = self.origin + V::new(-0.070, -0.49, 0.295);
        let target = self.origin + V::new(0.087, 0., 0.024);
        let xf = DMat4::look_at_rh(eye, target, V::Z).inverse();
        writeln!(out, "matrix4d xformOp:transform = {}\n}}", matrix(xf))?;
        define(out, "Follow", 42, 0.015, 600)?;
        out.push_str("matrix4d xformOp:transform.timeSamples = {\n");
        let weights =
            std::array::from_fn::<_, 75, _>(|i| 0.5 - 0.5 * (2. * PI * i as f64 / 74.).cos());
        let total = weights.iter().sum::<f64>();
        for (i, &ball) in self.path.iter().enumerate() {
            let eye_z = weights
                .iter()
                .enumerate()
                .map(|(k, w)| w * self.path[(i + k).saturating_sub(37).min(self.path.len() - 1)].z)
                .sum::<f64>()
                / total;
            let fraction = ((i as f64 - self.impact as f64) / FPS / self.hang).clamp(0., 1.);
            let h = (PI * fraction).sin();
            let eye = V::new(
                ball.x - 2.05 - 0.92 * h,
                ball.y - 0.77 - 0.34 * h,
                eye_z + 0.72 + 0.72 * h,
            );
            let aim = ball + V::new(0.11, 0., 0.079);
            writeln!(
                out,
                "{i}: {},",
                matrix(DMat4::look_at_rh(eye, aim, V::Z).inverse())
            )?;
        }
        out.push_str("}\n}\n");
        Ok(
            json!({"detail":{"width":960,"height":540,"eye":eye.to_array(),"matrix":M::from_mat4(xf).to_cols_array_2d(),"focal":960.*41./36.},"follow":{"width":960,"height":540,"focal":960.*42./36.}}),
        )
    }
}

fn validate(field: &cut::Cut, release: f64) -> Result<()> {
    if field.soil_entry.is_some_and(|t| t < 0.) {
        return Err("Soil contact precedes the supported ball-first strike".into());
    }
    if field.soil_entry.is_some_and(|t| t < release) {
        return Err("Overlapping turf and ball contact needs a simultaneous solve".into());
    }
    Ok(())
}
pub fn reaction(folder: &Path, shot: &Value, arc: &Value, rise: f64, kg: f64) -> Result<Value> {
    let release = arc["impact_result"]["diagnostics"]["contact_ms"]
        .as_f64()
        .unwrap_or(0.)
        / 1000.;
    let source = folder
        .parent()
        .ok_or("missing venue root")?
        .join("Rig/animated/Iron.usdc");
    let mut control = None;
    let (mut work, mut when) = (0., 0.004);
    for step in 1..=8 {
        let candidate = folder.join(format!("Pass{step}.usdc"));
        let model = response::write_swing(&source, &candidate, arc, kg, work, when, None)?;
        let (field, flat) = sole::sweep(&candidate, shot, rise, step == 1)?;
        if let Some(flat) = flat {
            validate(&flat, release)?;
            control = Some(cut::metrics(
                &flat,
                cut::fragments(&flat, cut::Soil::default())?.as_ref(),
            ));
        }
        validate(&field, release)?;
        let debris = cut::fragments(&field, cut::Soil::default())?;
        if let Some(pieces) = &debris {
            let next = field.average_time()?;
            if (pieces.work - work).abs() >= 0.01 || (next - when).abs() >= 0.00005 {
                work = pieces.work;
                when = next;
                fs::remove_file(candidate)?;
                continue;
            }
        }
        let shot_file = folder.join("Swing.usdc");
        if shot_file.exists() {
            return Err("refusing to replace an existing swing".into());
        }
        fs::rename(candidate, shot_file)?;
        let set = folder.join("Set.usdc");
        let mut text = usdcat(&set, None)?;
        if !text.contains("timeCodesPerSecond") {
            let at = text.find("defaultPrim").ok_or("missing Fairway root")?;
            text.insert_str(
                at,
                "timeCodesPerSecond = 240\n    framesPerSecond = 240\n    ",
            );
        }
        let output = surface::apply(text, &field, debris.as_ref(), IMPACT as f64, FPS)?;
        export::save(&set, &output)?;
        return Ok(
            json!({"response":model,"passes":step,"flat":control,"turf":cut::metrics(&field,debris.as_ref())}),
        );
    }
    Err("Soil work did not converge".into())
}
pub fn build(scenes: &Path, arc: &Value, out: &Path, rise: f64, kg: f64) -> Result<Value> {
    let shot = read(&scenes.join("Rig/shot.json"))?;
    for input in [arc, &shot] {
        if number(&input["fps"])? != FPS || input["impact"] != IMPACT {
            return Err("Expected the matching 240 Hz shared iron".into());
        }
    }
    if number(&arc["impact_result"]["prior_work_j"])? != 0.
        || arc["impact_result"]["non_creation"] != true
    {
        return Err("Expected a ball-first, dissipative strike".into());
    }
    if !kg.is_finite() || kg <= 0. {
        return Err("Expected positive body mass in kg".into());
    }
    if !(0.0..=0.020).contains(&rise) {
        return Err("invalid lie rise".into());
    }
    let traj = Trajectory::from_layer(&scenes.join("Fairway"), arc)?;
    let input = read(&scenes.join("venues.json"))?;
    fs::create_dir_all(out.parent().ok_or("missing output parent")?)?;
    fs::create_dir(out)?;
    for name in ["Rig", "Fairway"] {
        rig::copy_tree(&scenes.join(name), &out.join(name))?;
    }
    fs::copy(scenes.join("Motion.usda"), out.join("Motion.usda"))?;
    let views = traj.bake(&out.join("Fairway"), true)?;
    let mut manifest = json!({"rig_id":input["rig_id"],"cameras":input["cameras"],"venues":["Fairway"],"physics":"physics.json"});
    for name in ["detail", "follow"] {
        manifest["cameras"][name] = views[name].clone();
    }
    let report = reaction(&out.join("Fairway"), &shot, arc, rise, kg)?;
    let mut result = arc.clone();
    result
        .as_object_mut()
        .ok_or("missing arc")?
        .extend(report.as_object().unwrap().clone());
    write(&out.join("venues.json"), &manifest)?;
    write(&out.join("physics.json"), &result)?;
    Ok(report)
}
