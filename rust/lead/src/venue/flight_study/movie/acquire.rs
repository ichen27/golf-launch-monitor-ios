//! App-clock capture of the coupled seven-iron. The host renders one sharp
//! image per shutter bin. Rust integrates photons by native sensor row and
//! writes a receipt in the original unrotated movie coordinates.
use super::super::continuous::sensor_pose;
use super::{
    capture_clock, check, fs, json, list, number, projected, read, string, write, Frame, Path,
    Result, Value, VIEWS,
};
use crate::{
    flight::{PilotRooms, HOME_WALL_CENTER, HOME_WALL_SIZE},
    local,
    pilot::tool,
    rtx::kit,
    venue::{keyed_centers, Stage, VENUES},
};
use glam::DVec3 as V;
use std::{collections::BTreeSet, fmt::Write as _, path::PathBuf};
pub mod expansion;
mod layer;
mod passes;
pub mod review;
pub(crate) use passes::camera_request;
pub mod sweep;
#[cfg(test)]
mod tests;

const SIZE: [usize; 2] = [1920, 1080];
const USAGE:&str="usage: lead app-rtx RELEASE PROFILES OUTPUT --venue VENUE --views VIEW... [--before N] [--after N] [--spp N] [--samples-scale N] [--probe] (--check-only | --prepare | --kit-port PORT | --from BATCH)";
#[derive(PartialEq)]
enum Mode {
    Check,
    Prepare,
    Port(u16),
    From(PathBuf),
}
struct Config<'a> {
    release: &'a Path,
    profiles: &'a Path,
    out: &'a Path,
    views: Vec<&'a str>,
    venue: &'a str,
    before: usize,
    after: usize,
    scale: usize,
    spp: usize,
    probe: bool,
    mode: Mode,
}
impl<'a> Config<'a> {
    fn parse(args: &'a [String]) -> Result<Self> {
        let [release, profiles, out, rest @ ..] = args else {
            return Err(USAGE.into());
        };
        let mut config = Self {
            release: release.as_ref(),
            profiles: profiles.as_ref(),
            out: out.as_ref(),
            views: Vec::new(),
            venue: "Bay",
            before: 128,
            after: 48,
            spp: 4,
            scale: 1,
            probe: false,
            mode: Mode::Check,
        };
        let mut mode = None;
        let mut args = rest.iter().map(String::as_str).peekable();
        while let Some(key) = args.next() {
            match key {
                "--before" => config.before = args.next().ok_or(USAGE)?.parse()?,
                "--after" => config.after = args.next().ok_or(USAGE)?.parse()?,
                "--spp" => config.spp = args.next().ok_or(USAGE)?.parse()?,
                "--samples-scale" => config.scale = args.next().ok_or(USAGE)?.parse()?,
                "--venue" => config.venue = args.next().ok_or(USAGE)?,
                "--views" => {
                    while args.peek().is_some_and(|s| !s.starts_with("--")) {
                        config.views.push(args.next().unwrap());
                    }
                }
                "--probe" => config.probe = true,
                _ if mode.is_none() => {
                    mode = Some(match key {
                        "--check-only" => Mode::Check,
                        "--prepare" => Mode::Prepare,
                        "--kit-port" => Mode::Port(args.next().ok_or(USAGE)?.parse()?),
                        "--from" => Mode::From(args.next().ok_or(USAGE)?.into()),
                        _ => return Err(USAGE.into()),
                    })
                }
                _ => return Err(USAGE.into()),
            }
        }
        config.mode = mode.ok_or(USAGE)?;
        if !VENUES.contains(&config.venue)
            || config.views.is_empty()
            || config.views.iter().any(|v| !VIEWS.contains(v))
            || config.views.iter().collect::<BTreeSet<_>>().len() != config.views.len()
            || !(1..=128).contains(&config.spp)
        {
            return Err(USAGE.into());
        }
        Ok(config)
    }
}
struct Capture<'a> {
    config: Config<'a>,
    profiles: Value,
    scene: Value,
    clock: Vec<Value>,
}

impl<'a> Capture<'a> {
    fn checked(config: Config<'a>) -> Result<Self> {
        let scene = check::preflight(config.release)?;
        let profiles = read(config.profiles)?;
        let clock = capture_clock(
            &profiles,
            &config.views,
            config.before,
            config.after,
            config.scale,
            config.probe,
        )?;
        Ok(Self {
            config,
            profiles,
            scene,
            clock,
        })
    }
    fn indices(&self) -> Vec<usize> {
        let c = &self.config;
        if !c.probe {
            return (0..self.clock.len()).collect();
        }
        BTreeSet::from([
            0,
            c.before - 8,
            c.before - 2,
            c.before - 1,
            c.before,
            c.before + 1,
            c.before + 5,
        ])
        .into_iter()
        .collect()
    }
    fn batch(&self, root: &Path, make: bool) -> Result<passes::Batch> {
        let stage = Stage::open(self.config.release, self.config.venue)?;
        let motion = if matches!(self.config.venue, "Home" | "Bay") {
            Some(PilotRooms::from_release(self.config.release)?.rebound(
                self.config.venue,
                None,
                0.,
            )?)
        } else {
            None
        };
        let keys = motion
            .as_ref()
            .map(keyed_centers)
            .transpose()?
            .unwrap_or_default();
        let layer = layer::scene(&self.config, &self.profiles, stage.origin, &keys)?;
        let mut records = Vec::new();
        for i in self.indices() {
            let mut row = self.clock[i].clone();
            let t = number(&row["mid"])?;
            let p = if keys.is_empty() {
                stage.ball(t)?
            } else {
                interpolate(&keys, t)
            };
            row["index"] = json!(i);
            row["ball_m"] = json!(p.to_array());
            row["ball_enabled"] = json!(true);
            for &view in &self.config.views {
                let pixel = projected(&self.profiles[view]["camera"], p, stage.origin, true)?;
                row["uv"][view] = json!(pixel.map(|v| v.to_array()));
            }
            records.push(row);
        }
        let receipt = json!({"scene":self.scene,"venue":self.config.venue,"rig":self.scene["rig"],
            "indoor_contact":motion.as_ref().map(|m|&m["contacts"][0]),"renderer":"PathTracing","samples_per_pixel":self.config.spp,
            "sensor_wh":SIZE,"contact_tick":324,"views":self.config.views,"records":records});
        passes::Batch::open(root, make, &layer, receipt)
    }
    fn capture(&self, batch: passes::Batch) -> Result<()> {
        let config = &self.config;
        let parent = config
            .out
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        if config.out.try_exists()? {
            return Err("output already exists".into());
        }
        fs::create_dir_all(parent)?;
        let tmp = tempfile::tempdir_in(parent)?;
        for &view in &config.views {
            let dir = tmp.path().join(view);
            fs::create_dir(&dir)?;
            let p = &self.profiles[view];
            let readout = if p["readout_s"].is_null() {
                0.
            } else {
                number(&p["readout_s"])?
            };
            for (j, &i) in self.indices().iter().enumerate() {
                let n = list(&self.clock[i]["ticks"])?.len();
                let bins = local::schedule(SIZE[1], number(&p["exposure_s"])?, readout, n)?;
                let mut total = vec![[0f32; 3]; SIZE[0] * SIZE[1]];
                for (k, bin) in bins.iter().enumerate() {
                    let image = batch.frame(view, j, k)?;
                    local::accumulate(&mut total, &image.pixels, &bin.weights)?;
                    if k == n / 2 && (config.probe || i.abs_diff(config.before) <= 6) {
                        save(&dir.join(format!("instant-{i:04}.png")), &image.pixels)?;
                    }
                }
                let rgb = total.into_iter().map(local::integrated).collect::<Vec<_>>();
                save(&dir.join(format!("{i:04}.png")), &rgb)?;
            }
        }
        write(&tmp.path().join("complete.json"), &batch.receipt)?;
        fs::rename(tmp.path(), config.out)?;
        Ok(())
    }
}
fn interpolate(keys: &[(f64, [f64; 3])], t: f64) -> V {
    let i = keys.partition_point(|p| p.0 < t);
    let (a, x) = keys[i.saturating_sub(1)];
    let (b, y) = keys[i.min(keys.len() - 1)];
    if a == b {
        return V::from_array(x);
    }
    V::from_array(x).lerp(V::from_array(y), (t - a) / (b - a))
}
fn save(path: &Path, rgb: &[[u8; 3]]) -> Result<()> {
    save_rgb(path, SIZE, rgb)
}
fn save_rgb(path: &Path, [width, height]: [usize; 2], rgb: &[[u8; 3]]) -> Result<()> {
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(fs::File::create_new(path)?),
        width as u32,
        height as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgb.as_flattened())?;
    writer.finish()?;
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let session = Capture::checked(Config::parse(args)?)?;
    let c = &session.config;
    match &c.mode {
        Mode::Check => println!(
            "{}",
            json!({"scene":session.scene,"venue":c.venue,"views":c.views,"frames":session.clock.len()})
        ),
        Mode::Prepare => {
            session.batch(c.out, true)?;
            println!("{}", c.out.join("batch.json").display());
        }
        Mode::From(root) => session.capture(session.batch(root, false)?)?,
        Mode::Port(port) => {
            if c.out.try_exists()? {
                return Err("output already exists".into());
            }
            let service = kit::Service::connect(*port)?;
            let name = c
                .out
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("expected named output directory")?;
            let root = c.out.with_file_name(format!("{name}.kit"));
            let batch = session.batch(&root, true)?;
            for request in &batch.requests {
                service.run(request)?;
            }
            let prior = session.batch(&root, false)?;
            if check::preflight(c.release)? != session.scene
                || read(c.profiles)? != session.profiles
            {
                return Err("changed release or camera plan during rendering".into());
            }
            session.capture(prior)?;
        }
    }
    Ok(())
}
