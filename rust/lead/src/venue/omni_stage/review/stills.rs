//! Historical Cycles inspection schedules, rendered by an explicitly selected
//! local Kit service. Layer offsets preserve fractional exposure times even
//! though the service accepts integer frame numbers. The two renderers have
//! different light transport, denoisers and display transforms.
use super::*;
use crate::{
    local::geometry::{flatten, prims, Prim},
    rtx::kit::Service,
    venue::{indoor::shared::review::CameraFrame, omni_stage::geometry::Layer},
};
use std::collections::{BTreeMap, BTreeSet};
const DAY: &str = "limpopo_golf_course_2k.hdr";
const LATE: &str = "sunset_fairway_2k.hdr";
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Mode {
    Sharp,
    Look,
    Motion,
}
impl Mode {
    fn input(self) -> &'static str {
        if self == Self::Motion {
            "motion.usdc"
        } else {
            "impact.usdc"
        }
    }
    fn times(self, plan: &Value, frames: &[usize]) -> Result<Vec<(String, f64)>> {
        let mut out = Vec::new();
        let motion = self == Self::Motion;
        let frames = if frames.is_empty() {
            if motion {
                vec![0, 240, 350, 432, 560]
            } else {
                (0..N).collect()
            }
        } else {
            frames.to_vec()
        };
        let mut seen = BTreeSet::new();
        for f in frames {
            if f > if motion { 720 } else { N - 1 } || !seen.insert(f) {
                return Err("duplicate or out-of-bounds inspection frame".into());
            }
            if self == Self::Sharp {
                let samples = plan["frames"][f]
                    .as_array()
                    .filter(|x| !x.is_empty())
                    .ok_or("missing shutter samples")?;
                for (j, p) in samples.iter().enumerate() {
                    let tick = 6. + 240. * p["seconds"].as_f64().ok_or("missing sample time")?;
                    if !tick.is_finite() || (tick - f as f64).abs() > 2. {
                        return Err("inconsistent shutter time".into());
                    }
                    out.push((format!("sharp-{f:03}-{j:02}.png"), tick));
                }
            } else {
                let prefix = if motion { "motion" } else { "look" };
                out.push((format!("{prefix}-{f:03}.png"), f as f64));
            }
        }
        Ok(out)
    }
}
#[derive(Default)]
struct Edits<'a> {
    fields: String,
    children: BTreeMap<&'a str, Self>,
}
impl<'a> Edits<'a> {
    fn set(&mut self, path: &'a str, fields: &str) -> Result<()> {
        let mut node = self;
        for part in path
            .strip_prefix("/World/")
            .ok_or("expected a World prim")?
            .split('/')
        {
            node = node.children.entry(part).or_default();
        }
        node.fields.push_str(fields);
        Ok(())
    }
    fn render(self) -> String {
        let mut out = self.fields;
        for (part, child) in self.children {
            out.push_str(&format!("over \"{part}\" {{\n{}}}\n", child.render()));
        }
        out
    }
}
fn changes(info: &Value, materials: &Value, nodes: &[Prim<'_>]) -> Result<(String, &'static str)> {
    if !nodes
        .iter()
        .any(|p| p.path == "/World/Camera" && p.kind == "Camera")
    {
        return Err("inspection camera missing".into());
    }
    let indoor = info["environment"].as_str().ok_or("missing environment")? == "simulator";
    let (hdr, rot, gain) = match info["lighting"].as_str().ok_or("missing lighting")? {
        _ if indoor => (DAY, 0, 220.),
        "sun" => (DAY, 33, 1.12),
        "low-sun" => (LATE, -72, 1.08),
        _ => (DAY, 63, 0.85),
    };
    let exposure = if indoor { -7.1_f64 } else { 0.6 };
    let mut edits = Edits::default();
    let mut looks = Layer::default();
    let mut names = BTreeSet::new();
    let m = materials.as_object().ok_or("invalid material dictionary")?;
    for p in nodes {
        if p.kind.ends_with("Light") {
            if p.kind == "DomeLight" {
                edits.set(&p.path, "float inputs:intensity = 0\n")?;
            } else {
                let stops = p
                    .fields
                    .get("inputs:exposure")
                    .map(|x| x.parse::<f64>())
                    .transpose()?
                    .unwrap_or(0.);
                edits.set(
                    &p.path,
                    &format!("float inputs:exposure = {}\n", stops + exposure),
                )?;
            }
            continue;
        }
        if p.fields.contains_key("material:binding")
            || !matches!(
                p.kind,
                "Mesh" | "Sphere" | "Cube" | "Capsule" | "Cylinder" | "Cone"
            )
        {
            continue;
        }
        let Some(data) = m.get(p.path.rsplit('/').next().unwrap()) else {
            continue;
        };
        let (name, rgb, metal, rough): (String, [f64; 3], f64, f64) =
            serde_json::from_value(data.clone())?;
        if name.is_empty()
            || name.starts_with(|c: char| c.is_ascii_digit())
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Err("invalid inspection material".into());
        }
        if names.insert(name.clone()) {
            looks.paint(&name, rgb, rough, metal);
        }
        edits.set(
            &p.path,
            &format!("rel material:binding = </World/Looks/{name}>\n"),
        )?;
    }
    if indoor {
        if !names.contains("ScreenLight") {
            if !nodes
                .iter()
                .any(|p| p.kind == "Material" && p.path == "/World/Looks/ScreenLight")
            {
                return Err("expected a simulator screen material".into());
            }
            looks.paint("ScreenLight", [0.038; 3], 0.98, 0.);
        }
        looks.texture(
            "ScreenLight",
            DAY,
            false,
            true,
            Some(([175. * exposure.exp2(); 3], [0.; 3])),
        );
    }
    let mats = looks.materials("/World");
    let texture = if indoor {
        String::new()
    } else {
        format!("asset inputs:texture:file = @./maps/{hdr}@\ntoken inputs:texture:format = \"latlong\"\nfloat xformOp:rotateZ = {rot}\nuniform token[] xformOpOrder = [\"xformOp:rotateZ\"]\n")
    };
    Ok((format!("def Scope \"Looks\" {{\n{mats}}}\ndef DomeLight \"InspectionSky\" {{\nfloat inputs:intensity = {gain}\nfloat inputs:exposure = {exposure}\n{texture}}}\n{}",edits.render()),hdr))
}
fn shifted(mode: Mode, tick: f64, edits: &str) -> String {
    format!("#usda 1.0\n(\n defaultPrim = \"World\"\n metersPerUnit = 1\n upAxis = \"Z\"\n framesPerSecond = 240\n timeCodesPerSecond = 240\n startTimeCode = 1\n endTimeCode = 1\n)\ndef Xform \"World\" (prepend references = @./{}@</World> (offset = {})) {{\n{edits}}}\n",mode.input(),1.-tick)
}
pub fn render_archived(folder: &Path, mode: Mode, frames: &[usize], port: u16) -> Result<()> {
    let plan = read(&folder.join("plan.json"))?;
    let times = mode.times(&plan, frames)?;
    let source = flatten(&folder.join(mode.input()))?;
    let (edits, hdr) = changes(
        &plan["scene"],
        &read(&folder.join("materials.json"))?,
        &prims(&source)?,
    )?;
    if !folder.join("maps").join(hdr).is_file()
        || times
            .iter()
            .any(|(name, _)| folder.join(name).symlink_metadata().is_ok())
    {
        return Err("missing HDR map or pre-existing inspection image".into());
    }
    let kit = Service::connect(port)?;
    for (name, tick) in times {
        let mut stage = tempfile::Builder::new()
            .suffix(".usda")
            .tempfile_in(folder)?;
        stage.write_all(shifted(mode, tick, &edits).as_bytes())?;
        stage.flush()?;
        CameraFrame {
            view: "World/Camera",
            tick: 1,
            size: [W, H],
            samples: if mode == Mode::Sharp { 2 } else { 4 },
        }
        .capture(&kit, stage.path(), &folder.join(name))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_exposures_and_full_swing_bounds() -> Result<()> {
        let plan = json!({"frames":[[{"seconds":-6.5/240.},{"seconds":-5.25/240.}]]});
        assert_eq!(Mode::Look.times(&plan, &[])?.len(), 16);
        assert_eq!(
            Mode::Motion
                .times(&plan, &[])?
                .iter()
                .map(|v| v.1)
                .collect::<Vec<_>>(),
            [0., 240., 350., 432., 560.]
        );
        let sharp = Mode::Sharp.times(&plan, &[0])?;
        assert_eq!(sharp[0].0, "sharp-000-00.png");
        assert!((sharp[0].1 + 0.5).abs() < 1e-10 && (sharp[1].1 - 0.75).abs() < 1e-10);
        assert!(Mode::Sharp.times(&plan, &[1]).is_err());
        assert!(Mode::Look.times(&plan, &[16]).is_err());
        assert!(Mode::Motion.times(&plan, &[720]).is_ok());
        assert!(Mode::Motion.times(&plan, &[720, 720]).is_err());
        assert!(Mode::Motion.times(&plan, &[721]).is_err());
        Ok(())
    }
    #[test]
    fn native_overrides_reopen_with_shifted_keys() -> Result<()> {
        if !crate::venue::omni_stage::tests::has_usd() {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path();
        let usd = folder.join("impact.usdc");
        let mut base = Layer::default();
        base.paint("Original", [1.; 3], 0.5, 0.);
        base.cuboid("Bound", [0.; 3], [1.; 3], "Original");
        base.world.push_str(
            r#"def Sphere "Screen" {
double radius = 0.1
}
def Camera "Camera" {
float focalLength.timeSamples = {
0.25: 1,
1.25: 2,
}
}
def DomeLight "Sky" {
float inputs:intensity = 485
}
"#,
        );
        export::save(&usd, &base.finish(0., 15.))?;
        let original = flatten(&usd)?;
        let before = prims(&original)?;
        let colors =
            json!({"Screen":["ScreenLight",[1.,1.,1.],0.,1.],"Bound":["Ignored",[0.,0.,0.],0.,1.]});
        for (environment, lighting, expected) in [
            ("simulator", "led", DAY),
            ("course", "low-sun", LATE),
            ("range", "sun", DAY),
        ] {
            let info = json!({"environment":environment,"lighting":lighting});
            let (changes, hdr) = changes(&info, &colors, &before)?;
            assert_eq!(hdr, expected);
            assert!(!changes.contains("Ignored"));
            assert_eq!(
                changes.contains("emissiveColor"),
                environment == "simulator"
            );
            let path = folder.join("composed.usda");
            fs::write(&path, shifted(Mode::Sharp, 0.25, &changes))?;
            let output = flatten(&path)?;
            let after = prims(&output)?;
            let element = |name: &str| after.iter().find(|p| p.path == name).unwrap();
            assert_eq!(element("/World/Sky").get("inputs:intensity")?, "0");
            assert_eq!(
                element("/World/Screen").get("material:binding")?,
                "</World/Looks/ScreenLight>"
            );
            assert_eq!(
                element("/World/Bound").get("material:binding")?,
                "</World/Looks/Original>"
            );
            let camera = element("/World/Camera").samples["focalLength.timeSamples"];
            assert!(
                camera.contains("1: 1") && camera.contains("2: 2"),
                "{camera}"
            );
        }
        Ok(())
    }
}
