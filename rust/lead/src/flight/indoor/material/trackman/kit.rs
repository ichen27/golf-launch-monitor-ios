//! Read-only TrackMan review stills. Each Kit job composes an independent
//! one-frame layer so a fractional apex or touchdown is sampled exactly.
use super::*;
use crate::{
    rtx::kit::Service,
    venue::{flight_study::movie::acquire::camera_request, media::Frame},
    video_club::export::relative,
};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
const SIZE: [usize; 2] = [1152, 648];

pub fn ticks(track: &[(f64, V)], probe: bool, end: f64) -> Result<Vec<f64>> {
    if track.len() < 2
        || track[0].0 != 0.
        || !end.is_finite()
        || end > 90. * FPS
        || end < track.last().unwrap().0
        || track.iter().any(|(k, p)| !k.is_finite() || !p.is_finite())
        || track.windows(2).any(|w| w[0].0 >= w[1].0)
    {
        return Err("invalid replay time samples".into());
    }
    if probe {
        let peak = (1..track.len()).fold(0, |i, j| if track[j].1.z > track[i].1.z { j } else { i });
        let hit = track[peak..]
            .iter()
            .find(|(_, p)| p.z <= track[0].1.z + 1e-10)
            .unwrap_or_else(|| track.last().unwrap());
        let mut out = vec![0., track[peak].0, hit.0, end];
        out.dedup();
        return Ok(out);
    }
    let mut out = (0..)
        .map(|k| f64::from(k) * 8.)
        .take_while(|&k| k < end)
        .collect::<Vec<_>>();
    out.push(end);
    Ok(out)
}
fn sample(track: &[(f64, V)], t: f64) -> V {
    let i = track.partition_point(|(k, _)| *k <= t);
    if i == track.len() {
        return track[i - 1].1;
    }
    let (a, x) = track[i - 1];
    let (b, y) = track[i];
    x.lerp(y, (t - a) / (b - a))
}
struct Stage {
    path: PathBuf,
    name: String,
    sha: String,
    camera: &'static str,
    track: stage::Track,
    times: Vec<f64>,
}
impl Stage {
    fn open(path: &Path, probe: bool) -> Result<Self> {
        let name = path
            .file_stem()
            .and_then(|v| v.to_str())
            .filter(|v| {
                !v.is_empty()
                    && !matches!(*v, "." | ".." | "complete" | "requests.json")
                    && !v.contains(['\\', '\n', '\r', '@'])
            })
            .ok_or("invalid stage name")?
            .to_owned();
        let path = path.canonicalize()?;
        let source = usdcat(&path, None)?;
        let meta = source.split_once("def ").map(|v| v.0).unwrap_or(&source);
        let has = |text: &str| meta.lines().any(|line| line.trim() == text);
        if !has("timeCodesPerSecond = 240")
            || !(has("bool reviewOnly = true") || has("bool reviewOnly = 1"))
        {
            return Err("expected a complete review replay".into());
        }
        let end = meta
            .lines()
            .find_map(|line| line.trim().strip_prefix("endTimeCode = "))
            .ok_or("missing stage end")?
            .parse::<f64>()?;
        let (camera, actor) = if has("string replayMode = \"Compare\"") {
            ("Overview", "Matched")
        } else {
            ("Follow", "ShotBall")
        };
        let src = usdcat(
            &path,
            Some(&format!(
                "/World/{camera},/World/{actor},/World/Venue/Set/Structure/Slab"
            )),
        )?;
        let nodes = prims(&src)?;
        if !nodes
            .iter()
            .any(|n| n.path == format!("/World/{camera}") && n.kind == "Camera")
            || !nodes.iter().any(|n| n.path == "/World/Venue/Set")
        {
            return Err("missing review camera or venue".into());
        }
        let track = stage::read_track(&src, actor)?;
        let times = ticks(&track, probe, end)?;
        let sha = hash(&fs::read(&path)?);
        Ok(Self {
            path,
            name,
            sha,
            camera,
            track,
            times,
        })
    }
    fn batch(&self, root: &Path, make: bool, service: Option<&Service>) -> Result<Vec<PathBuf>> {
        let dir = root.join(&self.name);
        if make {
            fs::create_dir(&dir)?;
        }
        let mut images = Vec::new();
        for (i, &tick) in self.times.iter().enumerate() {
            let folder = dir.join(format!("{i:04}"));
            if make {
                fs::create_dir(&folder)?;
            }
            if folder.canonicalize()? != folder {
                return Err("indirect Kit batch folder".into());
            }
            let file = relative(&self.path, &folder)?;
            if file.contains(['@', '\n', '\r']) {
                return Err("unsupported stage path".into());
            }
            let offset = 1. - tick;
            let layer=format!("#usda 1.0\n(\n    defaultPrim = \"World\"\n    timeCodesPerSecond = 240\n    framesPerSecond = 240\n    metersPerUnit = 1\n    upAxis = \"Z\"\n    startTimeCode = 1\n    endTimeCode = 1\n    subLayers = [@{file}@ (offset = {offset})]\n)\n");
            let mut request = camera_request(&folder, self.camera, 1, 1, SIZE)?;
            // Movie Capture's real-time renderer is selected in the Kit
            // process. Preserve the exact clock independently of wall time.
            request["render_settings"]["render_preset"] = json!(0);
            let record =
                json!({"source":self.sha,"tick":tick,"center":sample(&self.track,tick).to_array()});
            for (file, bytes) in [
                ("scene.usda", layer.into_bytes()),
                ("request.json", serde_json::to_vec_pretty(&request)?),
                ("sample.json", serde_json::to_vec_pretty(&record)?),
            ] {
                let p = folder.join(file);
                if make {
                    fs::File::create_new(&p)?.write_all(&bytes)?;
                } else if p.canonicalize()? != p || fs::read(&p)? != bytes {
                    return Err("changed or indirect TrackMan capture request".into());
                }
            }
            if let Some(service) = service {
                service.run(&request)?;
            }
            images.push(folder.join("sharp.0001.png"));
        }
        Ok(images)
    }
    fn encode(&self, out: &Path, images: &[PathBuf], probe: bool) -> Result<()> {
        let dir = out.join(&self.name);
        fs::create_dir(&dir)?;
        let mut frames = Vec::new();
        let mut hashes = BTreeSet::new();
        for (i, (path, &t)) in images.iter().zip(&self.times).enumerate() {
            if path.canonicalize()? != *path {
                return Err("indirect Kit capture".into());
            }
            let img = Frame::read(path)?;
            if img.size() != SIZE || !visible(&img) {
                return Err("missing or flat TrackMan render".into());
            }
            let mut jpg = Vec::new();
            let mut encoder = Encoder::new(&mut jpg, 96);
            encoder.set_sampling_factor(SamplingFactor::F_1_1);
            encoder.encode(
                img.pixels.as_flattened(),
                SIZE[0] as u16,
                SIZE[1] as u16,
                ColorType::Rgb,
            )?;
            let digest = hash(&jpg);
            hashes.insert(digest.clone());
            fs::write(dir.join(format!("{i:04}.jpg")), jpg)?;
            frames.push(json!({"tick":t,"sampled_s":t/FPS,"center":sample(&self.track,t).to_array(),"sha256":digest}));
        }
        if hashes.len() < 2 || frames.len() != self.times.len() {
            return Err("incomplete capture or no motion".into());
        }
        write(
            &dir.join("frames.json"),
            &json!({"fps":30,"probe":probe,"source":self.sha,"frames":frames}),
        )
    }
}
fn visible(image: &Frame) -> bool {
    let (mut n, mut sum, mut square) = (0., 0., 0.);
    for row in image.pixels.chunks_exact(image.width).step_by(8) {
        for rgb in row.iter().step_by(8) {
            for &channel in rgb {
                let f = f64::from(channel);
                n += 1.;
                sum += f;
                square += f * f;
            }
        }
    }
    square * n - sum * sum > 4. * n * n
}
pub fn run(args: &[String]) -> Result<()> {
    const USAGE:&str="expected trackman-kit NEW_FOLDER [--probe] (--check-only | --prepare | --from BATCH | --kit-port PORT) STAGE...";
    let [out, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let mut flags = rest.iter();
    let (mut probe, mut prepare, mut check) = (false, false, false);
    let (mut from, mut port) = (None, None);
    let mut sources = Vec::new();
    while let Some(arg) = flags.next() {
        match arg.as_str() {
            "--probe" if !probe => probe = true,
            "--prepare" if !prepare => prepare = true,
            "--check-only" if !check => check = true,
            "--from" if from.is_none() => {
                from = Some(PathBuf::from(flags.next().ok_or(USAGE)?).canonicalize()?)
            }
            "--kit-port" if port.is_none() => {
                port = Some(flags.next().ok_or(USAGE)?.parse::<u16>()?)
            }
            _ if arg.starts_with('-') => return Err(USAGE.into()),
            _ => sources.push(PathBuf::from(arg)),
        }
    }
    if sources.is_empty()
        || [check, prepare, from.is_some(), port.is_some()]
            .iter()
            .filter(|&&x| x)
            .count()
            != 1
    {
        return Err(USAGE.into());
    }
    let stages = sources
        .iter()
        .map(|p| Stage::open(p, probe))
        .collect::<Result<Vec<_>>>()?;
    if stages
        .iter()
        .map(|s| &s.name)
        .collect::<BTreeSet<_>>()
        .len()
        != stages.len()
    {
        return Err("replay files need distinct output names".into());
    }
    if check {
        println!(
            "{}",
            json!({"checked":stages.len(),"frames":stages.iter().map(|s|s.times.len()).sum::<usize>()})
        );
        return Ok(());
    }
    let output = std::path::absolute(out)?;
    if fs::symlink_metadata(&output).is_ok() {
        return Err("expected a new capture destination".into());
    }
    if prepare {
        fs::create_dir(&output)?;
        let dir = output.canonicalize()?;
        for stage in stages {
            stage.batch(&dir, true, None)?;
        }
        return Ok(());
    }
    let service = port.map(Service::connect).transpose()?;
    publish(&output, |tmp| {
        let temp = tempfile::tempdir()?;
        let dir = from.clone().unwrap_or(temp.path().canonicalize()?);
        for stage in stages {
            let files = stage.batch(&dir, service.is_some(), service.as_ref())?;
            stage.encode(tmp, &files, probe)?;
        }
        fs::File::create_new(tmp.join("complete"))?;
        Ok(())
    })
}
#[test]
fn fractional_probe_first_touchdown_and_held_end() -> Result<()> {
    let track = [
        (0., V::ZERO),
        (8., V::Z),
        (9., V::Z),
        (11.25, V::X),
        (15., V::Z),
    ];
    assert_eq!(ticks(&track, true, 21.75)?, [0., 8., 11.25, 21.75]);
    assert_eq!(ticks(&track, false, 21.75)?, [0., 8., 16., 21.75]);
    assert_eq!(ticks(&track, false, 16.)?, [0., 8., 16.]);
    assert_eq!(sample(&track, 19.), V::Z);
    assert!(!visible(&Frame::blank(SIZE, [12; 3])));
    Ok(())
}
