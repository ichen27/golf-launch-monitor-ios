//! Offline path-traced controls. Each native Kit request composes a static
//! posed layer over the immutable venue, preventing a lagging club transform.
//! The standalone training and capture commands stay retired.
use super::camera::Camera;
use super::*;
use crate::{
    rtx::kit::Service,
    venue::{media::Frame, omni_stage::phone::h264_roundtrip},
};
use render::{batch::Job, player::Player};
use std::time::Instant;

pub struct Options {
    pub scale: usize,
    pub spp: usize,
    pub steps: usize,
    pub probe: bool,
}
impl Options {
    fn open(&self, study: &Path, out: &Path, names: &[&str]) -> Result<(Player, Value)> {
        if !matches!(self.scale, 1 | 2)
            || !(1..=128).contains(&self.spp)
            || !(1..=3).contains(&self.steps)
            || names.is_empty()
            || names.iter().collect::<BTreeSet<_>>().len() != names.len()
            || names.iter().any(|v| !render::valid_id(v))
        {
            return Err("use unique study names, scale 1–2, 1–128 samples and 1–3 steps".into());
        }
        let player = Player::open(&stage::scene_root(study), "Iron")?;
        let shot = read(&study.join("shot.json"))?;
        if player.club.track.len() != 593 || player.club.fps != 240. || shot["fps"] != 240 {
            return Err("expected a 593-key neutral swing".into());
        }
        fs::create_dir_all(out).map_err(error)?;
        if fs::read_dir(out).map_err(error)?.next().is_some() {
            return Err("use a fresh capture directory".into());
        }
        Ok((player, shot))
    }
}
struct Renderer<'a> {
    dir: &'a Path,
    opts: &'a Options,
    player: &'a Player,
    shot: &'a Value,
    style: Option<&'a str>,
    size: [usize; 2],
    service: &'a Service,
}
fn moments(image: &Frame) -> (f64, f64) {
    let mut n = 0.;
    let mut total = 0.;
    let mut squares = 0.;
    for row in image.pixels.chunks(image.width).step_by(8) {
        for px in row.iter().step_by(8) {
            for &v in px {
                let x = v as f64;
                n += 1.;
                total += x;
                squares += x * x;
            }
        }
    }
    let mean = total / n;
    (mean, (squares / n - mean * mean).max(0.).sqrt())
}
fn backdrop(root: &Path, dir: &Path, world: &str) -> Result<()> {
    let venue = export::relative(&root.join("venue"), dir)?;
    let body = world.replace("@./venue/", &format!("@{venue}/"));
    export::save(
        &dir.join("background.usda"),
        &format!("{})\ndef Xform \"World\" {{\n{body}\n}}\n", stage::HEADER),
    )
}
fn frozen(
    player: &Player,
    dir: &Path,
    shot: &Value,
    style: Option<&str>,
    key: f64,
    hidden: bool,
) -> Result<String> {
    let mut actor = player.layer("Iron", dir, key, V::ZERO)?;
    if hidden {
        actor = actor.replacen(
            "def Xform \"PlayerIron\" {",
            "def Xform \"PlayerIron\" {\n token visibility = \"invisible\"",
            1,
        );
    }
    let ball = stage::ball(shot, style, Some(key))?;
    Ok(format!(
        "{} subLayers = [@./background.usda@]\n)\nover \"World\" {{\n{actor}\n{ball}\n}}\n",
        stage::HEADER
    ))
}
impl Renderer<'_> {
    fn sample(&self, key: f64, first: bool, wide: bool) -> Result<Frame> {
        let size = self.size.map(|n| n * self.opts.scale);
        let path = self.dir.join("scene.usda");
        let image = self.dir.join("capture.0000.png");
        let mut request = Job::still(size, self.opts.spp, self.dir)?;
        request["render_settings"]["fps"] = json!(240);
        // A newly composed still has no temporal history. Settle the first
        // frame and cold retries longer before reading the local Kit buffer.
        let layer = |hidden| frozen(self.player, self.dir, self.shot, self.style, key, hidden);
        if first {
            export::save(&path, &layer(true)?)?;
            self.service.run(&request)?;
            if image.exists() {
                fs::remove_file(&image).map_err(error)?;
            }
        }
        export::save(&path, &layer(false)?)?;
        let attempts = if self.style.is_some() {
            6
        } else if first {
            18
        } else {
            2
        };
        for n in 0..attempts {
            request["render_start_delay"] =
                json!(if first || n > 0 { 10 } else { self.opts.steps });
            self.service.run(&request)?;
            let data = Frame::read(&image).map_err(error)?;
            fs::remove_file(&image).map_err(error)?;
            if data.size() == size && moments(&data).1 > 2. {
                if self.opts.scale == 2 && (self.style.is_some() || !(self.opts.probe || wide)) {
                    return range::half_size(&data);
                }
                return Ok(data);
            }
        }
        Err(format!("invalid or blank Kit output at key {key}"))
    }
}
fn integrate(
    size: [usize; 2],
    times: &[Value],
    mut get: impl FnMut(usize, f64) -> Result<Frame>,
) -> Result<Frame> {
    if times.is_empty() {
        return Err("missing exposure samples".into());
    }
    let mut mean = vec![0_f32; size[0] * size[1] * 3];
    let count = times.len() as f32;
    let lut: [f32; 256] = std::array::from_fn(|i| (i as f32 / 255.).powf(2.2));
    for (i, key) in times.iter().enumerate() {
        let frame = get(i, number(key)?)?;
        if frame.size() != size {
            return Err("mismatched sharp images".into());
        }
        for (y, &x) in mean.iter_mut().zip(frame.pixels.as_flattened()) {
            *y += lut[x as usize]
        }
    }
    let mut out = Frame::blank(size, [0; 3]);
    for (x, y) in out.pixels.as_flattened_mut().iter_mut().zip(mean) {
        *x = (255. * (y / count).powf(1. / 2.2)).round_ties_even() as u8
    }
    Ok(out)
}
pub fn matched(
    study: &Path,
    out: &Path,
    opts: &Options,
    names: &[&str],
    fixed_views: bool,
    port: u16,
) -> Result<Value> {
    let (player, shot) = opts.open(study, out, names)?;
    let cameras = read(&study.join("cameras.json"))?;
    let service = Service::connect(port)?;
    let root = stage::scene_root(study);
    let mut scenes = json!({});
    for &name in names {
        let start = Instant::now();
        let style = if fixed_views {
            if !STATIONS.contains(&name) {
                return Err("unknown fixed camera".into());
            }
            "daylight"
        } else {
            name
        };
        let frames = schedule(&shot, style, opts.probe)?;
        let c = &cameras[name];
        let dir = out.join(name);
        fs::create_dir(&dir).map_err(error)?;
        let temp = tempfile::tempdir_in(&dir).map_err(error)?;
        let path = temp.path().canonicalize().map_err(error)?;
        backdrop(
            &root,
            &path,
            &stage::setup(&root, c, &shot, Some(style), None, false)?,
        )?;
        let size = Camera::read(c)?.size;
        let renderer = Renderer {
            dir: &path,
            opts,
            player: &player,
            shot: &shot,
            style: Some(style),
            size,
            service: &service,
        };
        for (j, r) in frames.iter().enumerate() {
            let image = integrate(size, list(&r["times"])?, |k, t| {
                renderer.sample(t, k == 0 && j == 0, false)
            })?;
            let filename = format!("{}-{:02}.png", index(&r["fps"])?, index(&r["index"])?);
            render::pair::png(&dir.join(filename), &image)?;
        }
        scenes[name] = json!({"camera":c,"style":style,"shot":shot,"frames":frames,"flight_end_key":592,"seconds":start.elapsed().as_secs_f64()});
        save_json(&dir.join("frames.json"), &scenes[name])?;
    }
    let report = json!({"scenes":scenes,"probe":opts.probe,"scale":opts.scale,"spp":opts.spp,"steps":opts.steps,"renderer":"PathTracing","capture_path":"native Kit stills"});
    save_json(&out.join("complete.json"), &report)?;
    Ok(report)
}
pub fn landscape(
    study: &Path,
    out: &Path,
    opts: &Options,
    lights: &[&str],
    wide: bool,
    port: u16,
) -> Result<Value> {
    if wide && opts.probe {
        return Err("separate overview and probe captures".into());
    }
    let (player, shot) = opts.open(study, out, lights)?;
    let plan = read(&study.join("plan.json"))?;
    let c = &plan["camera"];
    let service = Service::connect(port)?;
    let root = stage::scene_root(study);
    let mut records = Vec::new();
    let mut samples = range::requests(&plan, &shot, opts.probe)?;
    if wide {
        samples = (0..593)
            .step_by(4)
            .enumerate()
            .map(|(i, t)| (format!("{i:03}"), t as f64))
            .collect();
    }
    for &name in lights {
        let params = parse(&plan["lights"][name])?;
        let dir = out.join(name);
        fs::create_dir(&dir).map_err(error)?;
        let temp = tempfile::tempdir_in(&dir).map_err(error)?;
        let path = temp.path().canonicalize().map_err(error)?;
        let start = records.len();
        let renderer = Renderer {
            dir: &path,
            opts,
            player: &player,
            shot: &shot,
            style: None,
            size: [960, 540],
            service: &service,
        };
        let mut take = |list: &[(String, f64)], overview: bool| -> Result<()> {
            backdrop(
                &root,
                &path,
                &stage::setup(&root, c, &shot, None, Some(params), overview)?,
            )?;
            for (i, (stem, t)) in list.iter().enumerate() {
                let begin = Instant::now();
                let image = renderer.sample(*t, i == 0, overview)?;
                render::pair::png(&dir.join(format!("{stem}.png")), &image)?;
                records.push(json!({"light":name,"sample":stem,"key":t,"overview":overview,"mean":moments(&image).0,"seconds":begin.elapsed().as_secs_f64()}));
            }
            Ok(())
        };
        take(&samples, wide)?;
        if opts.probe {
            take(
                &[0, index(&shot["top"])?, index(&shot["impact"])?, 592]
                    .map(|k| (format!("wide-{k}"), k as f64)),
                true,
            )?
        }
        save_json(&out.join(format!("{name}.json")), &json!(records[start..]))?;
    }
    let report = json!({"plan":plan,"shot":shot,"renderer":"PathTracing","spp":opts.spp,"width":960*opts.scale,"height":540*opts.scale,"probe":opts.probe,"steps":opts.steps,"capture_path":"native Kit stills","records":records});
    save_json(&out.join("complete.json"), &report)?;
    Ok(report)
}
fn encode(source: &Path, out: &Path, c: Camera, rate: usize) -> Result<()> {
    let [w, h] = c.size;
    let (count, name) = if rate == 30 {
        (61, "Render.mp4")
    } else {
        (25, "Fast.mp4")
    };
    let clip = out.join(name);
    if clip.exists() {
        return Err("use fresh capture outputs".into());
    }
    let mut rgb = Vec::with_capacity(count * w * h * 3);
    for i in 0..count {
        let image = Frame::read(&source.join(format!("{rate}-{i:02}.png"))).map_err(error)?;
        if image.size() != c.size {
            return Err("expected full RGB exposure".into());
        }
        rgb.extend_from_slice(image.pixels.as_flattened());
    }
    let frames = h264_roundtrip(&rgb, w, h, rate as f64, 14, Some(&clip)).map_err(error)?;
    drop(rgb);
    let mut prev = None;
    for row in frames.chunks(w * h * 3) {
        if prev == Some(row) {
            return Err("duplicate adjacent output frames".into());
        }
        prev = Some(row);
    }
    drop(frames);
    measure::decode(&clip, c, rate)?;
    Ok(())
}
pub fn process(
    study: &Path,
    capture: &Path,
    out: &Path,
    styles: &[&str],
    marks: Option<&Value>,
) -> Result<()> {
    let main = read(&capture.join("complete.json"))?;
    let cameras = read(&study.join("cameras.json"))?;
    let shot = read(&study.join("shot.json"))?;
    if main["probe"] != false || main["renderer"] != "PathTracing" {
        return Err("expected a full path-traced sequence".into());
    }
    let scene = labels::Scene::open(study)?;
    for &style in styles {
        let info = &main["scenes"][style];
        let c = &cameras[style];
        measure::validate(info, c, &shot, style)?;
        let camera = Camera::read(c)?;
        let target = out.join(style);
        for rate in [30, 240] {
            encode(&capture.join(style), &target, camera, rate)?
        }
        labels::write(
            &target.join("burst.csv"),
            &scene.burst(c, list(&info["frames"])?)?,
        )?;
        let feet = marks
            .map(|m| list(&m[style]["marks"]).map(|v| json!(v.iter().take(4).collect::<Vec<_>>())))
            .transpose()?;
        let report = measure::measure(out, style, camera, feet.as_ref())?;
        let p = P::new(
            number(&report["render"]["u"])?,
            number(&report["render"]["v"])?,
        );
        if p.distance(camera.project(V::Z * RADIUS)?) > 2.5 {
            return Err("resting ball is misregistered".into());
        }
        save_json(&target.join("metrics.json"), &report)?;
    }
    Ok(())
}

#[test]
fn linear_light_before_display_and_invalid_raster() -> Result<()> {
    let times = [json!(1), json!(2)];
    let image = integrate([2, 2], &times, |i, _| {
        Ok(Frame::blank([2, 2], [if i == 0 { 0 } else { 255 }; 3]))
    })?;
    assert_eq!(image.pixels, vec![[186; 3]; 4]);
    assert!(integrate([2, 2], &times, |_, _| Ok(Frame::blank([2, 1], [255; 3]))).is_err());
    Ok(())
}
