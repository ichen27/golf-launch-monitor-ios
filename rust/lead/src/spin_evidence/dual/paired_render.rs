//! Historical matched Behind, Trail and Lead camera experiment. These
//! downsampled views reproduce an archive and cannot supply Main training data.
use super::{
    capture, identifiers,
    scene::{self, Frame, Renderer, Swing},
    Camera, Path, Result, Value,
};
use crate::{impact::contact::random::Rng, npz::Writer};
use glam::{DMat3, DVec3};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use serde_json::json;
use std::{collections::HashSet, fs, io::Write, process::Command};

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn save(path: &Path, data: &Value) -> Result<()> {
    let mut out = fs::File::create_new(path).map_err(err)?;
    serde_json::to_writer(&mut out, data).map_err(err)?;
    out.flush().map_err(err)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Split {
    Dev,
    Train,
    Test,
}
impl Split {
    fn label(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Train => "train",
            Self::Test => "test",
        }
    }
    fn version(self) -> &'static str {
        match self {
            Self::Dev => "spin-pilot-v1",
            _ => "camera-accuracy-v1",
        }
    }
}

struct Trial {
    event: Value,
    seed: u32,
    miss: bool,
    indoor: bool,
    exposure: f64,
    key: String,
    club: String,
    phase: f64,
    scan: f64,
    jitter: [f64; 2],
}
impl Trial {
    fn new(event: &Value, ordinal: usize, split: Split, miss: bool) -> Result<Self> {
        if event["index"] != ordinal
            || event["split"] != split.label()
            || event["version"] != split.version()
        {
            return Err("Mismatched paired rendering schedule".into());
        }
        let key = identifiers(event, miss)?;
        let mut rng = Rng::new(u64::from_str_radix(&key[..15], 16).map_err(err)?);
        let scan = 0.00415 * rng.uniform();
        Camera::draw("portrait", &mut rng, scan, None)?;
        let indoor = rng.index(2) != 0;
        let exposure = 0.00028 + ((if indoor { 0.0026 } else { 0.0012 }) - 0.00028) * rng.uniform();
        let phase = -1. + 2. * rng.uniform();
        // The seed draw still advances the stream for both calibration sets.
        let draw = 10000 + rng.index(890000) as u32;
        let offset = 2 * ordinal as u32 + u32::from(miss);
        let seed = match split {
            Split::Dev => draw,
            Split::Train => 11_500_000 + offset,
            Split::Test => 11_600_000 + offset,
        };
        let club = capture::club_name(event["club"].as_str().ok_or("Missing club")?)?;
        Ok(Self {
            event: event.clone(),
            seed,
            miss,
            indoor,
            exposure,
            key,
            club,
            phase,
            scan,
            jitter: [0.85 * rng.normal(), 0.85 * rng.normal()],
        })
    }
    fn light(&self) -> &'static str {
        if self.indoor {
            "indoor"
        } else {
            "outdoor"
        }
    }
    fn group(&self) -> &'static str {
        if self.miss {
            "control"
        } else {
            "core"
        }
    }
    fn tee(&self) -> f64 {
        if self.club == "Driver" {
            0.035
        } else {
            0.
        }
    }
    fn roster(&self) -> Result<Value> {
        let e = &self.event;
        let mut row = json!({"id":self.key,"seed":self.seed,"club":self.club,"color":"white","environment":self.light(),
             "exposure_ms":self.exposure*1000.,"grams":45.93,"group":self.group(),"kind":e["shape"],"light":self.light(),
             "reference":if self.miss{Value::Null}else{json!(scene::shot(e)?[..3])},"stratum":e["club"],"family":e["family"],
             "ordinal":e["index"],"body":e["config"]["settings"]["body"]});
        if e["split"] != "dev" {
            row["split"] = e["split"].clone();
            row["version"] = e["version"].clone();
        }
        Ok(row)
    }
    fn station(&self, view: &str, swing: &Swing) -> Result<Camera> {
        let mut rng = Rng::new(u64::from_str_radix(&self.key[..15], 16).map_err(err)?);
        let scan = 0.00415 * rng.uniform();
        if scan != self.scan {
            return Err("Changed scan in paired capture".into());
        }
        match view {
            "Behind" => Camera::draw("portrait", &mut rng, scan, None),
            "Trail" => Camera::draw("horizontal", &mut rng, scan, None),
            "Lead" => {
                let (s, c) = 58_f64.to_radians().sin_cos();
                let front = DVec3::new(0., -c, -s);
                let right = DVec3::X;
                Ok(Camera {
                    eye: DVec3::new(0.4, 1.9 * c, 1.9 * s) + swing.origin,
                    matrix: DMat3::from_cols(right, front.cross(right), front).transpose(),
                    focal: 750.,
                    width: 960,
                    height: 540,
                    readout: scan,
                })
            }
            _ => Err("Unknown paired camera".into()),
        }
    }
    fn truth(&self, index: usize, exposure: f64) -> Result<Value> {
        let e = &self.event;
        let d = &e["delivery"];
        let spec = json!({"seed":self.seed,"club":self.club,"kind":e["shape"],"tee":self.tee(),"shot":scene::shot(e)?,
            "speed":d["clubSpeed"],"loss":1.,"path":d["path"],"face":d["face"],"attack":d["attack"],"height":d["height"],
            "side":d["side"],"loft":d["dynamicLoft"],"miss":self.miss});
        let trial = json!({"seed":self.seed,"group":self.group(),"stratum":e["club"],"club":self.club,"kind":e["shape"],
            "inside":self.indoor,"color":"white","exposure":exposure,"key":self.key,"ordinal":e["index"],"phase":self.phase,
            "scan":self.scan,"addressNoise":self.jitter,"family":e["family"]});
        let settings = json!({"scan":self.scan,"phase":self.phase,"quality":88,"marking":4,"light":self.light(),"key":self.key});
        Ok(json!({"index":index,"trial":trial,"settings":settings,"spec":spec,"end":22,"views":{}}))
    }
    fn camera(&self, view: &str, swing: &Swing, exposure: f64) -> Result<View> {
        let cam = self.station(view, swing)?;
        let [x, y, _] = cam.project(swing.origin);
        let tap = [x + self.jitter[0], y + self.jitter[1]];
        let offset = cam.crop_at(tap).map(|x| x as usize);
        let portrait = view == "Behind";
        let (start, stop) = match view {
            "Behind" => (-6, 10),
            "Trail" => (-35, 22),
            _ => (-24, 22),
        };
        let [tx, ty, _] = cam.project(DVec3::new(1.7, 0., 0.));
        let meta = json!({"up":cam.matrix.z_axis.to_array(),"focal":cam.focal,"height":cam.eye.z,"tee":self.tee(),"k1":0.,
            "readout":self.scan,"ball":{"x":x,"y":y},"target":{"x":tx,"y":ty},"club":self.club,"exposure":exposure,
            "mode":if portrait{"portrait"}else{"horizontal"},"eye":cam.eye.to_array(),"matrix":cam.matrix.transpose().to_cols_array_2d(),
            "offset":offset,"address":[tap[0]-offset[0] as f64,tap[1]-offset[1] as f64],"scan":self.scan,"start":start,"stop":stop,"tap":tap});
        let frame = Frame {
            indoor: self.indoor,
            seed: self.seed,
            exposure,
            crop: portrait.then_some(offset),
            marking: 4,
            venue: if self.indoor { 2 } else { 0 },
            clutter: 1,
            sideways: portrait,
            ..Frame::default()
        };
        Ok(View {
            cam,
            frame,
            meta,
            start,
            stop,
        })
    }
}
struct View {
    cam: Camera,
    frame: Frame,
    meta: Value,
    start: i32,
    stop: i32,
}
fn schedule(root: &Path, split: Split) -> Result<Vec<Trial>> {
    let mut trials = Vec::with_capacity(550);
    let mut keys = HashSet::new();
    for i in 0..500 {
        let event = crate::impact::evidence::parse(
            &fs::read(root.join(format!("events/{i}.json"))).map_err(err)?,
        )?;
        for miss in [false, true]
            .into_iter()
            .take(if i % 10 == 0 { 2 } else { 1 })
        {
            let trial = Trial::new(&event, i, split, miss)?;
            if !keys.insert(trial.key.clone()) {
                return Err("Duplicate paired trial".into());
            }
            trials.push(trial);
        }
    }
    Ok(trials)
}
struct Cameras {
    portrait: Renderer,
    horizontal: Renderer,
}
impl Cameras {
    fn new() -> Result<Self> {
        Ok(Self {
            portrait: Renderer::paired(true)?,
            horizontal: Renderer::paired(false)?,
        })
    }
    fn render(&mut self, folder: &Path, t: &Trial, index: usize, short: bool) -> Result<()> {
        fs::create_dir(folder).map_err(err)?;
        let exposure = if short { 1. / 6000. } else { t.exposure };
        let swing = Swing::engine(&t.event, t.seed, t.tee(), t.miss)?;
        let mut truth = t.truth(index, exposure)?;
        for view in ["Behind", "Trail", "Lead"] {
            if short && view != "Lead" {
                continue;
            }
            let v = t.camera(view, &swing, exposure)?;
            let (renderer, width, height) = if view == "Behind" {
                (&mut self.portrait, 464, 192)
            } else {
                (&mut self.horizontal, 960, 540)
            };
            renderer.cache(&v.cam, &swing, v.frame)?;
            let mut jpeg = vec![];
            let mut ends = vec![];
            let mut labels = vec![];
            for i in v.start..v.stop {
                let sec = (i as f64 + t.phase) / 240.;
                let pixels = renderer.frame(&v.cam, &swing, sec, v.frame)?;
                let [x, y, d] = swing.projected_ball(&v.cam, sec);
                let area = pixels.iter().map(|p| p[3] as u64).sum::<u64>() as f64 / 255.;
                let vis = (area / (std::f64::consts::PI * (d * 0.5).powi(2))).min(1.);
                labels.push(json!([i, x, y, d, vis]));
                let rgb: Vec<_> = pixels
                    .into_iter()
                    .flat_map(|[r, g, b, _]| [r, g, b])
                    .collect();
                let mut encoder = Encoder::new(&mut jpeg, 88);
                encoder.set_sampling_factor(SamplingFactor::F_2_2);
                encoder
                    .encode(&rgb, width, height, ColorType::Rgb)
                    .map_err(err)?;
                ends.push(jpeg.len() as i64);
            }
            truth["views"][view] = Value::Array(labels);
            save(&folder.join(format!("{view}.json")), &v.meta)?;
            let mut archive = Writer::create(&folder.join(format!("{view}.npz")))?;
            archive.bytes("jpeg", &[jpeg.len()], &jpeg)?;
            archive.integers("ends", &ends)?;
            archive.finish()?;
        }
        save(&folder.join("truth.json"), &truth)
    }
}
/// Generate the two historical calibration schedules with the original
/// JavaScript engine and its duplicate-strike checks.
fn events(root: &Path, split: Split) -> Result<()> {
    let dir = root.join("events");
    fs::create_dir(root).map_err(err)?;
    fs::create_dir(&dir).map_err(err)?;
    let status = Command::new("node")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args([
            "--input-type=module",
            "-e",
            r#"import {cameraEvent,uniqueEvents} from './course/engine/spin-pilot.js';
        import {writeFileSync} from 'node:fs';
        const check=uniqueEvents();
        for(let i=0;i<500;i++){
            const event=cameraEvent(process.argv[1],i);
            check(event);
            writeFileSync(process.argv[2]+'/'+i+'.json',JSON.stringify(event),{flag:'wx'});
        }"#,
            split.label(),
        ])
        .arg(dir.canonicalize().map_err(err)?)
        .status()
        .map_err(err)?;
    if !status.success() {
        return Err("Camera event generation failed".into());
    }
    Ok(())
}
/// The standalone trainer and render command remain disabled. This library
/// entry point is for archival reproduction in an isolated directory.
pub fn reproduce(root: &Path, split: Split, short: bool, workers: usize) -> Result<()> {
    if !(1..=2).contains(&workers) {
        return Err("Expected one or two workers".into());
    }
    if split != Split::Dev {
        if short || root.exists() {
            return Err("Use a fresh calibration directory and standard exposures".into());
        }
        events(root, split)?;
    }
    let trials = schedule(root, split)?;
    if !short {
        let rows = trials
            .iter()
            .map(Trial::roster)
            .collect::<Result<Vec<_>>>()?;
        save(&root.join("roster.json"), &Value::Array(rows))?;
    }
    let path = root.join(if short { "short" } else { "data" });
    fs::create_dir(&path).map_err(err)?;
    std::thread::scope(|scope| {
        let mut tasks = vec![];
        let path = &path;
        let trials = &trials;
        for worker in 0..workers {
            tasks.push(scope.spawn(move || -> Result<()> {
                let mut cameras = Cameras::new()?;
                for index in (worker..trials.len()).step_by(workers) {
                    cameras.render(
                        &path.join(format!("{index:03}")),
                        &trials[index],
                        index,
                        short,
                    )?;
                    println!("{index}");
                }
                Ok(())
            }));
        }
        for task in tasks {
            task.join().map_err(|_| "Camera worker failed")??;
        }
        Ok(())
    })
}
#[cfg(test)]
mod tests;
