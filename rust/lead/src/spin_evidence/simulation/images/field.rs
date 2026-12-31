//! Offline full-frame and cropped field camera. The locked benchmark
//! samples its own shot, keeps its prescribed camera and forbids plates.
use super::*;
use crate::spin_evidence::contrast::benchmark::Trial;
use curriculum::{verify_row, video_split, Revision, COLORS, LIGHTS, MIN_VIDEO, VIDEO};
pub mod benchmark;
pub mod camera;
pub mod demo;

pub fn profile(seed: u32, inside: bool) -> f64 {
    let mut r = Rng::new(seed as u64);
    let exposure = uniform(&mut r, 0.15, if inside { 4.15 } else { 1.1 });
    if inside && seed % 6 == 1 {
        0.004038
    } else {
        exposure / 1000.
    }
}
pub struct Request<'a> {
    pub seed: u32,
    pub full: bool,
    pub plate: Option<&'a Path>,
    pub exposure: Option<f64>,
    pub post_frames: usize,
    pub trial: Option<&'a Trial>,
    pub pose: Option<[usize; 2]>,
}
impl Request<'_> {
    pub fn new(seed: u32, full: bool) -> Self {
        Self {
            seed,
            full,
            plate: None,
            exposure: None,
            post_frames: 14,
            trial: None,
            pose: None,
        }
    }
    fn size(&self) -> [usize; 2] {
        if self.full {
            [960, 540]
        } else {
            [224, 144]
        }
    }
    fn check(&self) -> Result<()> {
        if !(1..=26).contains(&self.post_frames) {
            return Err("stay inside the 27 simulated frame intervals".into());
        }
        if self.exposure.is_some_and(|x| !(x > 0. && x <= 1. / 240.)) {
            return Err("exposure exceeds frame interval".into());
        }
        if let Some(t) = self.trial {
            if !self.full
                || self.plate.is_some()
                || self.exposure.is_some()
                || self.seed as u64 != t.seed
                || !(7..=32).contains(&t.lead)
            {
                return Err("benchmark requires the specified synthetic full frame".into());
            }
        } else if self.plate.is_some() && video_split(self.seed)? != "field-train" {
            return Err("private plates require field-train".into());
        }
        Ok(())
    }
    pub fn prepare(&self) -> Result<Sequence> {
        self.prepare_revision(Revision::BagV3)
    }
    pub fn prepare_revision(&self, revision: Revision) -> Result<Sequence> {
        self.check()?;
        let seed = self.seed;
        let mut rng = Rng::new(seed as u64 + 300);
        let (mut row, mut frame, mat, indoor, exposure, color, light) = if let Some(t) = self.trial
        {
            let row = matrix::sample(
                &t.club,
                t.kind,
                t.seed,
                t.group == "foam",
                t.foam_grams.map(|g| g as f64),
                None,
            )?;
            rng.index(COLORS.len());
            let light = LIGHTS[rng.index(LIGHTS.len())];
            let (appearance, mat) = appearance(t.color, light, &mut rng)?;
            let mut frame = Frame {
                appearance,
                ..Default::default()
            };
            equipment(&mut frame, &row)?;
            (
                row,
                frame,
                mat,
                t.inside,
                t.exposure,
                t.color.to_owned(),
                light.to_owned(),
            )
        } else {
            let row = revision.scenario(video_split(seed)?, seed)?;
            let indoor = row["inside"].as_bool().ok_or("missing venue")?;
            let (frame, mat) = configure(&row, &mut rng)?;
            let color = text(&row, "color")?.to_owned();
            let light = text(&row, "light")?.to_owned();
            (row, frame, mat, indoor, profile(seed, indoor), color, light)
        };
        let exposure = self.exposure.unwrap_or(exposure);
        let swing = Swing::matrix(&row)?;
        let drawn = [18 + rng.index(88), rng.index(65)];
        let [cm, angle] = self
            .trial
            .map(|t| [t.cm, t.angle])
            .or(self.pose)
            .unwrap_or(drawn);
        let mut lens = Lens::placement(cm as f64, angle as f64, &mut rng)?;
        lens.camera.readout = uniform(&mut rng, 0.0003, 0.00415);
        let [w, h] = self.size();
        let [x, y, _] = lens.project(swing.origin);
        let left = (x - 63.).clamp(0., (960 - w) as f64) as usize;
        let top = (y - 101.).clamp(0., (540 - h) as f64) as usize;
        let offset = rng.uniform();
        let sigma = uniform(&mut rng, 0.38, 1.1);
        let quality = 64 + rng.index(33) as u8;
        let noise = uniform(&mut rng, 2., if indoor { 9. } else { 4. });
        let (start, stop) = if let Some(t) = self.trial {
            (-(t.lead as i32), 33 - t.lead as i32)
        } else if self.full {
            (-7, self.post_frames as i32)
        } else {
            (-4, 8)
        };
        let marking = if rng.uniform() < 0.15 {
            3
        } else if row["foam"] == true {
            5
        } else {
            0
        };
        frame = Frame {
            indoor,
            seed,
            exposure,
            samples: 5.max((exposure * 3200.).ceil() as u8),
            crop: Some([left, top]),
            marking,
            distortion: lens.k1,
            ..frame
        };
        if self.plate.is_some() {
            row["private_plate"] = json!(true);
        }
        if row["miss"] == true {
            row["shot"] = Value::Null;
        }
        let mut attrs = json!({"exposure":exposure,"inside":indoor,"cm":cm,"angle":angle,"mat":mat,"color":color,"light":light,"marking":marking,
            "offset":offset,"start":start,"empirical":false,"format":"bgr","crop":[left,top,w,h],"camera":lens.metadata()});
        row.as_object_mut()
            .unwrap()
            .append(attrs.as_object_mut().unwrap());
        Ok(Sequence {
            lens,
            swing,
            frame,
            size: [w, h],
            start,
            stop,
            offset,
            sigma,
            quality,
            noise,
            info: row,
        })
    }
    pub fn render(&self, renderer: &Renderer) -> Result<Clip> {
        let sequence = self.prepare()?;
        let plate = self
            .plate
            .map(|path| -> Result<Vec<u8>> {
                let (pixels, w, h) = decode(&fs::read(path).map_err(err)?)?;
                if w * 9 != h * 16 {
                    return Err("use a 16:9 empty scene".into());
                }
                resize(&pixels, w, h, 960, 540)
            })
            .transpose()?;
        renderer.plate(plate.as_deref())?;
        let clip = sequence.render(renderer);
        if plate.is_some() {
            renderer.plate(None)?;
        }
        clip
    }
    pub fn verify_existing(&self, path: &Path) -> Result<()> {
        self.check()?;
        if self.trial.is_none() {
            let info: Value =
                serde_json::from_str(&Reader::open(path)?.string("info")?).map_err(err)?;
            verify_row(&info, video_split(self.seed)?, self.seed)?;
            let [w, h] = self.size();
            if info["crop"][2] != w || info["crop"][3] != h {
                return Err("mismatched crop size, use a fresh directory".into());
            }
        }
        Ok(())
    }
    pub fn write(&self, renderer: &Renderer, path: &Path) -> Result<()> {
        if path.exists() {
            return self.verify_existing(path);
        }
        require_storage(path.parent().ok_or("missing directory")?)?;
        self.render(renderer)?.write(path)
    }
}
fn require_storage(folder: &Path) -> Result<()> {
    let status = std::process::Command::new("df")
        .arg("-Pk")
        .arg(folder.canonicalize().map_err(err)?)
        .output()
        .map_err(err)?;
    let free = std::str::from_utf8(&status.stdout)
        .map_err(err)?
        .lines()
        .nth(1)
        .and_then(|s| s.split_whitespace().nth(3))
        .and_then(|s| s.parse::<u64>().ok());
    reserve(free.filter(|_| status.status.success()))
}
fn reserve(free_kib: Option<u64>) -> Result<()> {
    if free_kib.is_none_or(|n| n < 25 * 1024 * 1024) {
        return Err("field batch requires 25 GiB of free storage".into());
    }
    Ok(())
}
#[test]
fn storage_reserve_rejects_unknown_and_short_volumes() {
    const MINIMUM: u64 = 25 * 1024 * 1024;
    assert!(reserve(None).is_err());
    assert!(reserve(Some(MINIMUM - 1)).is_err());
    assert!(reserve(Some(MINIMUM)).is_ok());
}
/// The locked launch benchmark uses its own shuffled trials, rather than
/// ordinary bag-v3 job IDs. Keep dev and test folders distinct and fresh.
pub fn render_benchmark_archived(root: &Path, split: &str, workers: usize) -> Result<()> {
    use crate::spin_evidence::contrast::benchmark::plan;
    if workers == 0 {
        return Err("expected workers".into());
    }
    let key = match split {
        "dev" => "example".to_owned(),
        "test" => fs::read_to_string(root.join("key")).map_err(err)?,
        _ => return Err("expected dev or test split".into()),
    };
    if key.trim().is_empty() {
        return Err("empty benchmark key".into());
    }
    let trials = plan(split, key.trim())?;
    fs::create_dir_all(root.join("raw")).map_err(err)?;
    let folder = root.join("raw").join(split);
    fs::create_dir(&folder).map_err(err)?;
    super::library::generate(&trials, workers, true, |renderer, t| {
        let mut request = Request::new(t.seed.try_into().map_err(err)?, true);
        request.trial = Some(t);
        request.write(renderer, &folder.join(format!("{}.npz", t.seed)))
    })
}
pub fn reproduce_archived(
    root: &Path,
    split: &str,
    count: usize,
    full: bool,
    plates: Option<&Path>,
    workers: usize,
) -> Result<()> {
    if !matches!(split, "train" | "test") || !(MIN_VIDEO..=100000).contains(&count) || workers == 0
    {
        return Err("check field split, size and workers".into());
    }
    let dir = root.join(split);
    fs::create_dir_all(&dir).map_err(err)?;
    let files = |p: &Path, ext: &str| -> Result<Vec<std::path::PathBuf>> {
        let mut paths = vec![];
        for item in fs::read_dir(p).map_err(err)? {
            let path = item.map_err(err)?.path();
            if path.extension().is_some_and(|s| s == ext) {
                paths.push(path);
            }
        }
        paths.sort();
        Ok(paths)
    };
    let backgrounds = if let Some(folder) = plates {
        let jpg = files(folder, "jpg")?;
        if split != "train" || jpg.is_empty() || !files(&dir, "npz")?.is_empty() {
            return Err("private JPGs require a new training directory".into());
        }
        jpg
    } else {
        vec![]
    };
    let first = VIDEO
        .iter()
        .find(|t| t.0 == format!("field-{split}"))
        .ok_or("unknown field split")?
        .1;
    let full = full || split == "test";
    let [w, h] = Request::new(first, full).size();
    let threads = workers
        .min(count)
        .min(std::thread::available_parallelism().map_err(err)?.get());
    std::thread::scope(|scope| {
        let mut handles = vec![];
        for worker in 0..threads {
            let (dir, backgrounds) = (&dir, &backgrounds);
            handles.push(scope.spawn(move || -> Result<()> {
                let mut renderer = None;
                for i in (worker..count).step_by(threads) {
                    let mut q = Request::new(first + i as u32, full);
                    if !backgrounds.is_empty() {
                        q.plate = Some(&backgrounds[i % backgrounds.len()]);
                    }
                    let path = dir.join(format!("{}.npz", q.seed));
                    if path.exists() {
                        q.verify_existing(&path)?;
                        continue;
                    }
                    if renderer.is_none() {
                        require_storage(dir)?;
                        renderer = Some(Renderer::new(w, h, true)?);
                    }
                    q.write(renderer.as_ref().unwrap(), &path)?;
                }
                Ok(())
            }));
        }
        for task in handles {
            task.join().map_err(|_| "field renderer stopped")??;
        }
        Ok(())
    })
}
