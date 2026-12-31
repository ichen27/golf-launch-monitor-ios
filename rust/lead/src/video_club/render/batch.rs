//! Supply a local Kit render service with one static pose per request.
//! Preparation is offline. Only --kit-port contacts a renderer on loopback.
use super::*;
use crate::{rtx::kit::Service, venue::media::Frame};
use player::Player;
use std::{collections::BTreeSet, fmt::Write, path::PathBuf, time::Instant};

pub(crate) struct Job {
    venue: String,
    size: [usize; 2],
    spp: usize,
    grip: bool,
    probe: bool,
    keys: Vec<String>,
    port: Option<u16>,
}
impl Job {
    pub(super) fn parse(mut tail: &[String]) -> Result<Self> {
        let mut seen = BTreeSet::new();
        let mut keys = vec![];
        let mut venue = "studio";
        let mut size = 800;
        let mut spp = 12;
        let mut port = None;
        while let Some((key, rest)) = tail.split_first() {
            tail = rest;
            if !seen.insert(key.as_str()) {
                return Err(format!("duplicate {key}"));
            }
            match key.as_str() {
                "--grip" | "--probe" | "--prepare" => {}
                "--keys" => {
                    let count = rest.iter().take_while(|s| !s.starts_with("--")).count();
                    keys.extend_from_slice(&rest[..count]);
                    if count == 0
                        || keys.iter().collect::<BTreeSet<_>>().len() != count
                        || !keys.iter().all(|s| valid_id(s))
                    {
                        return Err("expected unique clip identifiers".into());
                    }
                    tail = &rest[count..];
                }
                _ => {
                    let (v, more) = rest.split_first().ok_or("missing flag value")?;
                    match key.as_str() {
                        "--spp" => spp = v.parse().map_err(error)?,
                        "--size" => size = v.parse().map_err(error)?,
                        "--kit-port" => port = Some(v.parse().map_err(error)?),
                        "--venue" => venue = v,
                        _ => return Err(format!("unknown {key}")),
                    }
                    tail = more;
                }
            }
        }
        let grip = seen.contains("--grip");
        if !(1..=4096).contains(&size)
            || spp < 1
            || !matches!(venue, "studio" | "course" | "phone")
            || grip && venue != "course"
            || port.is_some() == seen.contains("--prepare")
        {
            return Err(
                "select --prepare or --kit-port PORT and valid dimensions, samples and venue"
                    .into(),
            );
        }
        Ok(Self {
            venue: venue.into(),
            size: if venue == "phone" {
                pair::NATIVE
            } else {
                [size; 2]
            },
            spp,
            probe: seen.contains("--probe"),
            grip,
            keys,
            port,
        })
    }
    pub(super) fn request(&self, dir: &Path) -> Result<Value> {
        Self::still(self.size, self.spp, dir)
    }
    pub(crate) fn still(size: [usize; 2], spp: usize, dir: &Path) -> Result<Value> {
        let path = dir.to_str().ok_or("expected UTF-8 render path")?;
        let mut uri = String::new();
        for b in path.bytes() {
            if b.is_ascii_alphanumeric() || b"_/.-~".contains(&b) {
                uri.push(b as char);
            } else {
                write!(uri, "%{b:02X}").unwrap();
            }
        }
        Ok(
            json!({"usd_file":format!("file:{uri}/scene.usda"),"render_settings":{
            "camera":"/World/Camera","range_type":0,"fps":30,"start_frame":0,"end_frame":0,"capture_every_nth_frames":1,
            "res_width":size[0],"res_height":size[1],"spp_per_iteration":spp,"path_trace_spp":spp,
            "ptmb_subframes_per_frame":1,"ptmb_fso":0.,"ptmb_fsc":0.,"output_folder":path,"file_name":"capture","file_name_num_pattern":".####",
            "file_type":".png","save_alpha":false,"hdr_output":false,"overwrite_existing_frames":false},
            "render_start_delay":3,"bad_frame_size_threshold":0,"max_bad_frame_threshold":0}),
        )
    }
    fn capture(
        &self,
        kit: &Service,
        request: &Value,
        file: &Path,
        out: &Path,
        first: bool,
    ) -> Result<f64> {
        for _ in 0..if first { 6 } else { 1 } {
            kit.run(request)?;
            if !file.is_file() {
                return Err("Kit did not produce the requested capture".into());
            }
            let f = Frame::read(file)?;
            let (sum, sum2) = f.pixels.as_flattened().iter().fold((0., 0.), |(s, q), &v| {
                let x = v as f64;
                (s + x, q + x * x)
            });
            let n = f.pixels.len() as f64 * 3.;
            if f.size() == self.size && sum2 / n - (sum / n).powi(2) >= 4. {
                pair::png(out, &f)?;
                return Ok(sum / n);
            }
            fs::remove_file(file).map_err(error)?;
        }
        Err("incomplete Kit color buffer".into())
    }
}
struct Mount {
    file: PathBuf,
    offset: V,
    shot: Option<Value>,
}
impl Mount {
    fn new(folder: &Path, dir: &Path, job: &Job, view: &Value, club: &Club) -> Result<Self> {
        let file = dir.join("venue.usda");
        let mut offset = V::ZERO;
        let mut shot = None;
        match job.venue.as_str() {
            "phone" => {
                let phone = folder.join("phone");
                let config = read(&phone.join("shot.json"))?;
                let hit = index(&config["impact"])?;
                if hit != index(&view["impact"])?
                    || hit == 0
                    || hit + 1 >= club.track.len()
                    || (club.fps - 30.).abs() > 0.1
                {
                    return Err("expected a full 30 fps take with matching strike key".into());
                }
                offset = face_origin(&club.grooves, club.track[hit])?;
                shot = Some(config);
                return Ok(Self {
                    file: phone.join("room.usdc"),
                    offset,
                    shot,
                });
            }
            "course" => {
                let maps = export::relative(&folder.join("maps"), dir)?;
                let src = course::install(view)?.replace("@./maps/", &format!("@{maps}/"));
                export::save(&file, &src)?;
            }
            _ => export::save(&file, &course::studio(view)?)?,
        }
        Ok(Self { file, offset, shot })
    }
    fn layer(
        &self,
        player: &Player,
        job: &Job,
        id: &str,
        view: &Value,
        time: f64,
        dir: &Path,
    ) -> Result<String> {
        let mut data = player.layer(id, dir, time, self.offset)?;
        if let Some(shot) = &self.shot {
            let p = ball_position(
                (time - number(&shot["impact"])?) / player.club.fps,
                vector(&shot["launch_mps"])?,
            )?;
            writeln!(
                data,
                "over \"Ball\" {{\ndouble3 xformOp:translate = {}\n}}",
                export::vec3(p)
            )
            .unwrap();
        } else if job.venue == "course" {
            let ball = match course::position(view, time)? {
                Some(p) => format!("double3 xformOp:translate = {}", export::vec3(p)),
                None => "token visibility = \"invisible\"".into(),
            };
            writeln!(data, "over \"Lie0\" {{\nover \"Ball\" {{\n{ball}\n}}\n}}").unwrap();
            if job.grip {
                let (pos, focal) = frame_grip(view, player.club.at(time).0, 0.48)?;
                writeln!(data,"over \"Camera\" {{\nfloat focalLength = {focal}\nmatrix4d xformOp:transform = {}\n}}",crate::venue::omni_stage::geometry::matrix(course::matrix(pos))).unwrap();
            }
        }
        let venue = export::relative(&self.file, dir)?;
        let fps = player.club.fps;
        Ok(format!("#usda 1.0\n(\n defaultPrim = \"World\"\n metersPerUnit = 1\n upAxis = \"Z\"\n framesPerSecond = {fps}\n timeCodesPerSecond = {fps}\n startTimeCode = 0\n endTimeCode = 0\n)\ndef Xform \"World\" (prepend references = @{venue}@</World>) {{\n{data}\n}}\n"))
    }
}
pub fn run(args: &[String]) -> Result<()> {
    let [folder, out, rest @ ..] = args else {
        return Err("video-club-render FOLDER OUT (--prepare | --kit-port PORT) [--spp N] [--size N] [--keys ID ...] [--probe] [--venue studio|course|phone] [--grip]".into());
    };
    let job = Job::parse(rest)?;
    let folder = Path::new(folder);
    let started = Instant::now();
    let views = read(&folder.join("views.json"))?;
    let views = views.as_object().ok_or("missing camera views")?;
    let ids = if job.keys.is_empty() {
        views.keys().cloned().collect::<Vec<_>>()
    } else {
        job.keys.clone()
    };
    if ids.is_empty()
        || job.venue == "phone" && ids.len() != 1
        || !ids.iter().all(|id| valid_id(id) && views.contains_key(id))
    {
        return Err("select valid views, exactly one for phone".into());
    }
    let kit = job.port.map(Service::connect).transpose()?;
    let out = Path::new(out);
    if out.exists() {
        return Err("choose a new private render directory".into());
    }
    fs::create_dir_all(out).map_err(error)?;
    let root = out.canonicalize().map_err(error)?;
    let mut captures = vec![];
    let render = || -> Result<()> {
        for id in ids {
            let view = &views[&id];
            let player = Player::open(folder, &id)?;
            let keys = samples(view, player.club.track.len(), &job.venue, job.probe)?;
            let clip = root.join(if job.venue == "phone" { "phone" } else { &id });
            fs::create_dir_all(&clip).map_err(error)?;
            let tmp = kit
                .as_ref()
                .map(|_| tempfile::tempdir_in(&clip).map_err(error))
                .transpose()?;
            let work = tmp
                .as_ref()
                .map_or_else(|| clip.join("passes"), |d| d.path().to_owned());
            fs::create_dir_all(&work).map_err(error)?;
            let mount = Mount::new(folder, &work, &job, view, &player.club)?;
            for (i, (k, side, t)) in keys.into_iter().enumerate() {
                let dir = work.join(format!("{i:04}"));
                fs::create_dir(&dir).map_err(error)?;
                let src = mount.layer(&player, &job, &id, view, t, &dir)?;
                let file = dir.join("scene.usda");
                export::save(&file, &src)?;
                let request = job.request(&dir)?;
                let mut row = json!({"key":id,"frame":k,"sample":t});
                if let Some(service) = &kit {
                    let target = clip.join(side);
                    fs::create_dir_all(&target).map_err(error)?;
                    row["mean"] = json!(job.capture(
                        service,
                        &request,
                        &dir.join("capture.0000.png"),
                        &target.join(format!("{k:04}.png")),
                        i == 0
                    )?);
                    fs::remove_dir_all(&dir).map_err(error)?;
                } else {
                    let flat = usdcat(&file, Some("/World/Camera,/World/Ball,/World/Lie0/Ball"))?;
                    if !flat.contains("def Camera \"Camera\"") {
                        return Err("prepared layer has no camera".into());
                    }
                    save_json(&dir.join("request.json"), &request)?;
                    row["pass"] = json!(dir.strip_prefix(&root).map_err(error)?);
                    row["output"] = json!(Path::new(side).join(format!("{k:04}.png")));
                }
                captures.push(row);
            }
        }
        let report = json!({"grip_inspection":job.grip,"renderer":"PathTracing","spp":job.spp,"venue":job.venue,"width":job.size[0],"height":job.size[1],"captures":captures,"seconds":started.elapsed().as_secs_f64()});
        save_json(
            &root.join(if kit.is_some() {
                "complete.json"
            } else {
                "prepared.json"
            }),
            &report,
        )
    };
    render().inspect_err(|e| {
        let _ = fs::write(root.join("error.txt"), e);
    })
}
#[test]
#[cfg(target_os = "macos")]
#[ignore = "private posed models, studio and course maps"]
fn archived_outdoor_and_phone_stages() -> Result<()> {
    use crate::local::geometry::{flatten, numbers};
    let (video, _) = rig::pose::archive()?;
    let folder = video.with_file_name("video-detail-20261218").join("course");
    let views = read(&folder.join("views.json"))?;
    for (id, venue) in [("H064", "phone"), ("H005", "course")] {
        let tmp = tempfile::tempdir().map_err(error)?;
        let player = Player::open(&folder, id)?;
        let view = &views[id];
        let job = Job::parse(&["--prepare".into(), "--venue".into(), venue.into()])?;
        let mount = Mount::new(&folder, tmp.path(), &job, view, &player.club)?;
        let time = number(&view["impact"])? + if venue == "phone" { TAP } else { 0. };
        let src = mount.layer(&player, &job, id, view, time, tmp.path())?;
        let file = tmp.path().join("scene.usda");
        export::save(&file, &src)?;
        let layer = flatten(&file)?;
        let nodes = prims(&layer)?;
        let exists = |path: &str| nodes.iter().any(|p| p.path == path);
        assert!(exists("/World/Camera"));
        assert!(exists(&format!("/World/Player{id}/Golfer/Skin")));
        assert!(exists(&format!(
            "/World/Player{id}/Club/Equipment/Head/Grooves"
        )));
        if venue == "phone" {
            assert!(exists("/World/Ball"))
        } else {
            let turf = nodes
                .iter()
                .find(|p| p.path == "/World/Lie0/Turf0")
                .ok_or("missing turf")?;
            assert!(exists("/World/Lie0/Tee"));
            assert_eq!(
                numbers::<f64>(turf.get("points")?)?.len() / 3,
                numbers::<f64>(turf.get("primvars:st")?)?.len() / 2
            );
            let ball = nodes
                .iter()
                .find(|p| p.path == "/World/Lie0/Ball")
                .ok_or("missing ball")?;
            let radius = ball.get("radius")?.parse::<f64>().map_err(error)?;
            assert!((radius - RADIUS).abs() < 1e-7);
            assert!(course::position(view, time + 7.)?.is_none());
        }
    }
    Ok(())
}
