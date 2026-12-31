//! Offline visual review of screened historical plans. A sharp shutter
//! sample is an independent path-traced frame. No launch labels are loaded.
use super::*;
use crate::{
    rtx::kit,
    venue::{flight_study::movie::acquire::camera_request, media::Frame},
};
use serde_json::json;
use std::{fmt::Write, path::PathBuf, time::Instant};
#[cfg(test)]
mod tests;

const USAGE:&str="expected omni-pathtrace PLAN OUTPUT probe|look|motion|burst [--motion FILE] [--assets DIR] [--spp 1..128] [--scale 1|2] [--sky LEVEL...] [--projector LEVEL...] [--panels LEVEL] (--check-only | --prepare | --from BATCH | --kit-port PORT)";

struct Sequence {
    view: Value,
    samples: Vec<(usize, Value)>,
}
fn frames(plan: &Value, mode: &str, motion: Option<&Value>) -> Result<Sequence> {
    if plan["interaction"]["training_ok"] != true {
        return Err("review requires a screened impact plan".into());
    }
    let mut view = plan.clone();
    let mut samples = vec![];
    if mode == "motion" {
        let motion = motion.ok_or("missing inspection timeline")?;
        let ticks = array(&motion["ticks"])?;
        let poses = array(&motion["poses"])?;
        if ticks.is_empty() || ticks.len() != poses.len() || !motion["camera"].is_object() {
            return Err("missing timed camera poses".into());
        }
        let mut previous = None;
        for (tick, pose) in ticks.iter().zip(poses) {
            let tick = size(tick)?;
            if previous.is_some_and(|v| v >= tick)
                || ((tick as f64 - 432.) / 240. - number(&pose["seconds"])?).abs() > 1e-7
            {
                return Err("pose times differ from the inspection timeline".into());
            }
            samples.push((tick, pose.clone()));
            previous = Some(tick);
        }
        view["camera"] = motion["camera"].clone();
    } else {
        if motion.is_some() {
            return Err("only motion accepts a timeline".into());
        }
        let count = size(&plan["samples"])?;
        let groups = array(&plan["frames"])?;
        if groups.len() != 16
            || !(1..=128).contains(&count)
            || groups
                .iter()
                .any(|g| g.as_array().is_none_or(|p| p.len() != count))
        {
            return Err("malformed impact burst".into());
        }
        match mode {
            "burst" => {
                for (i, g) in groups.iter().enumerate() {
                    for pose in array(g)? {
                        samples.push((i, pose.clone()));
                    }
                }
            }
            "look" => {
                for i in [4, 6, 7, 12, 15] {
                    samples.push((i, groups[i][count / 2].clone()));
                }
            }
            "probe" => samples.push((6, groups[6][count / 2].clone())),
            _ => return Err("unknown capture mode".into()),
        }
    }
    for (_, pose) in &samples {
        number(&pose["seconds"])?;
    }
    Ok(Sequence { view, samples })
}
enum Mode {
    Check,
    Prepare,
    From(PathBuf),
    Port(u16),
}
struct Options {
    plan: PathBuf,
    output: PathBuf,
    camera: String,
    timeline: Option<PathBuf>,
    assets: PathBuf,
    scale: usize,
    spp: u64,
    sky: Vec<f64>,
    projector: Option<Vec<f64>>,
    panels: f64,
    mode: Mode,
}
impl Options {
    fn parse(args: &[String]) -> Result<Self> {
        let [input, out, camera, options @ ..] = args else {
            return Err(USAGE.into());
        };
        let mut q = Self {
            plan: input.into(),
            output: out.into(),
            camera: camera.clone(),
            timeline: None,
            assets: Path::new(input)
                .parent()
                .unwrap_or(Path::new("."))
                .to_owned(),
            scale: 1,
            spp: 8,
            sky: vec![1.],
            projector: None,
            panels: 1.,
            mode: Mode::Check,
        };
        let mut it = options.iter().peekable();
        let mut modes = 0;
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--motion" => q.timeline = Some(it.next().ok_or(USAGE)?.into()),
                "--assets" => q.assets = it.next().ok_or(USAGE)?.into(),
                "--scale" => q.scale = it.next().ok_or(USAGE)?.parse()?,
                "--spp" => q.spp = it.next().ok_or(USAGE)?.parse()?,
                "--panels" => q.panels = it.next().ok_or(USAGE)?.parse()?,
                "--sky" | "--projector" => {
                    let mut v = vec![];
                    while let Some(x) = it.next_if(|x| !x.starts_with("--")) {
                        let level = x.parse::<f64>()?;
                        if !(level > 0. && level <= 4096.) {
                            return Err("invalid light level".into());
                        }
                        v.push(level);
                    }
                    if v.is_empty() {
                        return Err(USAGE.into());
                    }
                    if arg == "--sky" {
                        q.sky = v;
                    } else {
                        q.projector = Some(v);
                    }
                }
                flag => {
                    modes += 1;
                    q.mode = match flag {
                        "--check-only" => Mode::Check,
                        "--prepare" => Mode::Prepare,
                        "--kit-port" => Mode::Port(it.next().ok_or(USAGE)?.parse()?),
                        "--from" => Mode::From(it.next().ok_or(USAGE)?.into()),
                        _ => return Err(USAGE.into()),
                    }
                }
            }
        }
        if modes != 1
            || !(q.panels > 0. && q.panels <= 32.)
            || !(1..=128).contains(&q.spp)
            || !(1..=2).contains(&q.scale)
            || q.scale > 1 && camera == "burst"
            || q.sky.len() > 1 && (q.projector.is_some() || camera != "probe")
            || q.projector
                .as_ref()
                .is_some_and(|v| v.len() > 1 && camera != "probe")
            || (camera == "motion") != q.timeline.is_some()
        {
            return Err(USAGE.into());
        }
        Ok(q)
    }
    fn levels(&self) -> Vec<(f64, Option<f64>)> {
        match &self.projector {
            Some(p) => p.iter().map(|&level| (self.sky[0], Some(level))).collect(),
            None => self.sky.iter().map(|&gain| (gain, None)).collect(),
        }
    }
}
fn lighting(layer: &str, gain: f64, projector: Option<f64>, panels: f64) -> Result<String> {
    // Author stronger opinions over the original exposure stage. The light
    // powers are taken from that stage to preserve each room's preset.
    let mut result=String::from("#usda 1.0\n(\n subLayers = [@../source.usda@]\n timeCodesPerSecond = 240\n framesPerSecond = 240\n)\nover \"World\" {\n");
    for (lamp, factor) in [("Sky", gain), ("Panel0", panels), ("Panel1", panels)] {
        if lamp != "Sky" && panels == 1. {
            continue;
        }
        let (_, rest) = layer
            .split_once(&format!("Light \"{lamp}\" {{"))
            .ok_or("missing scene light")?;
        let power = rest
            .split('}')
            .next()
            .unwrap_or_default()
            .lines()
            .find_map(|line| line.trim().strip_prefix("float inputs:intensity = "))
            .ok_or("expected light intensity")?
            .parse::<f64>()?;
        writeln!(
            result,
            "over \"{lamp}\" {{\nfloat inputs:intensity = {}\n}}",
            power * factor
        )?;
    }
    if let Some(level) = projector {
        if !layer.contains("def Material \"ScreenLight\"") {
            return Err("projector requires an indoor bay".into());
        }
        writeln!(result,"over \"Looks\" {{\nover \"ScreenLight\" {{\nover \"Color\" {{\nfloat4 inputs:scale = ({level}, {level}, {level}, 1)\n}}\n}}\n}}")?;
    }
    result.push_str("}\n");
    Ok(result)
}
fn staged(path: &Path, bytes: &[u8], make: bool) -> Result<()> {
    if make {
        std::io::Write::write_all(&mut fs::File::create_new(path)?, bytes)?;
    } else if path.canonicalize()? != path || fs::read(path)? != bytes {
        return Err(format!("changed or indirect batch file {}", path.display()).into());
    }
    Ok(())
}
fn maps(layer: &str, assets: &Path, root: &Path, make: bool) -> Result<()> {
    let folder = root.join("maps");
    if make {
        fs::create_dir(&folder)?;
    }
    let mut names = std::collections::BTreeSet::new();
    for suffix in layer.split("@./maps/").skip(1) {
        let name = suffix
            .split_once('@')
            .ok_or("missing texture path")?
            .0
            .trim_start_matches("./");
        if Path::new(name).file_name().and_then(|s| s.to_str()) != Some(name) {
            return Err("invalid texture path".into());
        }
        if names.insert(name) {
            let src = if name == "albedo.jpg" {
                assets.join(name)
            } else {
                assets.join("maps").join(name)
            };
            staged(
                &folder.join(name),
                &fs::read(&src).map_err(|e| format!("missing texture {}: {e}", src.display()))?,
                make,
            )?;
        }
    }
    Ok(())
}
fn load(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
pub fn run(args: &[String]) -> Result<()> {
    let q = Options::parse(args)?;
    let plan = load(&q.plan)?;
    let motion = q.timeline.as_deref().map(load).transpose()?;
    let seq = frames(&plan, &q.camera, motion.as_ref())?;
    let [w, h] = ["width", "height"].map(|key| size(&plan["camera"][key]).unwrap_or_default());
    if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
        return Err("bad review size".into());
    }
    let [w, h] = [w * q.scale, h * q.scale];
    let poses: Vec<_> = seq
        .samples
        .iter()
        .enumerate()
        .map(|(i, (_, p))| ((i + 1) as f64, p.clone()))
        .collect();
    let layer = build_scene(&seq.view, &q.assets, &poses)?;
    let mut summary = json!({"planHash":plan_hash(&plan)?,"motionHash":motion.as_ref().map(plan_hash).transpose()?,
        "renderer":"PathTracing","spp":q.spp,"width":w,"height":h,"mode":q.camera,"panelGain":q.panels});
    let levels = q.levels();
    let layers = levels
        .iter()
        .map(|&(sky, proj)| lighting(&layer, sky, proj, q.panels))
        .collect::<Result<Vec<_>>>()?;
    if matches!(q.mode, Mode::Check) {
        println!(
            "{} exposures, {} illumination settings, {w} x {h}",
            poses.len(),
            levels.len()
        );
        return Ok(());
    }
    let start = Instant::now();
    let (make, dir, service) = match &q.mode {
        Mode::Check => unreachable!(),
        Mode::Prepare => (true, q.output.clone(), None),
        Mode::From(batch) => (false, batch.clone(), None),
        Mode::Port(port) => (
            true,
            q.output.with_extension("kit"),
            Some(kit::Service::connect(*port)?),
        ),
    };
    if make {
        fs::create_dir(&dir)?;
    }
    let dir = dir.canonicalize()?;
    staged(&dir.join("source.usda"), layer.as_bytes(), make)?;
    staged(
        &dir.join("plan.json"),
        &serde_json::to_vec_pretty(&summary)?,
        make,
    )?;
    maps(&layer, &q.assets, &dir, make)?;
    let mut folders = vec![];
    for (level, layer) in layers.iter().enumerate() {
        let folder = dir.join(format!("level-{level:03}"));
        if make {
            fs::create_dir(&folder)?;
        }
        staged(&folder.join("scene.usda"), layer.as_bytes(), make)?;
        let request = camera_request(&folder, "Camera", q.spp, poses.len(), [w, h])?;
        staged(
            &folder.join("request.json"),
            &serde_json::to_vec_pretty(&request)?,
            make,
        )?;
        if let Some(service) = &service {
            service.run(&request)?;
        }
        folders.push(folder);
    }
    if matches!(q.mode, Mode::Prepare) {
        return Ok(());
    }
    fs::create_dir(&q.output)?;
    let mut captures = vec![];
    for (j, (tick, pose)) in seq.samples.iter().enumerate() {
        for (level, (&(gain, projector), folder)) in levels.iter().zip(&folders).enumerate() {
            let path = folder.join(format!("sharp.{:04}.png", j + 1));
            if path.canonicalize()? != path {
                return Err("indirect review image".into());
            }
            let frame = Frame::read(&path)?;
            if frame.size() != [w, h] {
                return Err("unexpected sharp frame size".into());
            }
            let slot = match q.camera.as_str() {
                "burst" => j % size(&plan["samples"])?,
                "probe" => level,
                _ => 0,
            };
            save_sharp(&q.output, *tick, slot, w, h, &frame.pixels)?;
            let rgb = frame.pixels.as_flattened();
            let mean = rgb.iter().map(|&x| f64::from(x)).sum::<f64>() / rgb.len() as f64;
            let std = (rgb
                .iter()
                .map(|&x| (f64::from(x) - mean).powi(2))
                .sum::<f64>()
                / rgb.len() as f64)
                .sqrt();
            captures.push(json!({"frame":tick,"slot":slot,"seconds":pose["seconds"],"gain":gain,"projector":projector,"mean":mean,"std":std}));
        }
    }
    summary["captures"] = json!(captures);
    summary["wallSeconds"] = json!(start.elapsed().as_secs_f64());
    fs::write(
        q.output.join("complete.json"),
        serde_json::to_vec_pretty(&summary)?,
    )?;
    Ok(())
}
