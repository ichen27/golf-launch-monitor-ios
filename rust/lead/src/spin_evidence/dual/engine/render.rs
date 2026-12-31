//! Historical blind engine-video export with seeded monochrome sensor grain.
use super::*;
use crate::{
    impact::contact::random::Rng,
    spin_evidence::dual::{
        capture,
        data::read_events,
        scene::{self, Appearance, Frame, Renderer, Swing},
    },
};
use std::{io::Write, process::Stdio};

fn expression(ticks: &[i64], start: usize) -> String {
    if ticks.len() == 1 {
        return ticks[0].to_string();
    }
    let i = ticks.len() / 2;
    format!(
        "if(lt(N,{}),{},{})",
        start + i,
        expression(&ticks[..i], start),
        expression(&ticks[i..], start + i)
    )
}

fn encode(
    movie: &Path,
    ticks: &[i64],
    mut frame: impl FnMut(i64) -> Result<Vec<u8>>,
) -> Result<()> {
    let filter = format!(
        "settb=1/60000,setpts='{}',format=yuv420p",
        expression(ticks, 0)
    );
    let mut proc = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-n",
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "1920x1080",
            "-r",
            "240",
            "-i",
            "-",
            "-filter_threads",
            "1",
            "-vf",
            &filter,
            "-fps_mode",
            "passthrough",
            "-enc_time_base",
            "1:60000",
            "-video_track_timescale",
            "60000",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-preset",
            "veryfast",
            "-crf",
            "19",
            "-bf",
            "0",
            "-profile:v",
            "high",
            "-level:v",
            "5.2",
            "-movflags",
            "+faststart",
        ])
        .arg(movie)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(error)?;
    let streamed: Result<()> = (|| {
        let mut pipe = proc.stdin.take().ok_or("missing FFmpeg input")?;
        for &tick in ticks {
            let rgb = frame(tick)?;
            if rgb.len() != WIDTH * HEIGHT * 3 {
                return Err("expected 1920 by 1080 RGB".into());
            }
            pipe.write_all(&rgb).map_err(error)?;
        }
        Ok(())
    })();
    if streamed.is_err() {
        let _ = proc.kill();
    }
    let status = proc.wait().map_err(error)?;
    streamed?;
    if !status.success() {
        return Err("FFmpeg failed during H.264 export".into());
    }
    verify(movie, ticks, WIDTH, HEIGHT)
}

pub fn appearance(color: &str, light: &str, rng: &mut Rng) -> Result<(Appearance, usize)> {
    let rgb = match color {
        "white" => [1., 1., 0.975],
        "yellow" => [1., 0.95, 0.075],
        "orange" => [1., 0.48, 0.055],
        "pink" => [1., 0.28, 0.59],
        "red" => [0.97, 0.145, 0.13],
        "lime" => [0.65, 1., 0.11],
        _ => return Err("unknown paint color".into()),
    };
    let light_gain = match light {
        "day" | "shade" => [1.; 3],
        "warm" => [1.06, 0.85, 0.65],
        "cool" => [0.78, 0.94, 1.12],
        "dim" => [0.65; 3],
        "bright" => [1.26; 3],
        _ => return Err("unknown lighting".into()),
    };
    let paint = rgb.map(|x| (x + (-0.055 + 0.11 * rng.uniform())).clamp(0.025, 1.));
    let gain = 0.91 + 0.18 * rng.uniform();
    let mat = rng.index(4);
    let mat_gain = [
        [1.; 3],
        [1.54, 0.88, 0.68],
        [0.65, 0.67, 0.82],
        [1.65, 0.95, 1.65],
    ][mat];
    Ok((
        Appearance {
            paint,
            mat_gain,
            illuminant: light_gain.map(|a| a * gain),
            shade_edge: if light == "shade" {
                0.06 + 0.84 * rng.uniform()
            } else {
                0.
            },
            surface_kind: 0,
        },
        mat,
    ))
}

pub(crate) fn blur(rgba: &mut [[u8; 4]]) {
    // Sigma 1.0, five taps, reflected boundaries and fixed-point rounding.
    const K: [u32; 5] = [14, 62, 104, 62, 14];
    let neighbors = |i: usize, n: usize| {
        std::array::from_fn::<_, 5, _>(|j| {
            let k = (i as isize + j as isize - 2).unsigned_abs();
            if k >= n {
                2 * n - 2 - k
            } else {
                k
            }
        })
    };
    let mut horizontal = vec![[0_u16; 3]; WIDTH * HEIGHT];
    let columns = (0..WIDTH).map(|x| neighbors(x, WIDTH)).collect::<Vec<_>>();
    for (i, row) in rgba.as_chunks::<WIDTH>().0.iter().enumerate() {
        for (x, k) in columns.iter().enumerate() {
            horizontal[i * WIDTH + x] = std::array::from_fn(|c| {
                k.iter()
                    .zip(K)
                    .map(|(&j, w)| w * row[j][c] as u32)
                    .sum::<u32>() as u16
            });
        }
    }
    for (i, row) in rgba.as_chunks_mut::<WIDTH>().0.iter_mut().enumerate() {
        let rows = neighbors(i, HEIGHT);
        for (x, p) in row.iter_mut().enumerate() {
            for (c, v) in p[..3].iter_mut().enumerate() {
                let total = rows
                    .iter()
                    .zip(K)
                    .map(|(&j, w)| w * horizontal[j * WIDTH + x][c] as u32)
                    .sum::<u32>();
                *v = ((total + 32768) >> 16) as u8;
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Render<'a> {
    pub seed: u32,
    pub condition: usize,
    pub full: bool,
    pub miss: bool,
    pub scene: Option<&'a Value>,
}

pub fn render(
    renderer: &Renderer,
    folder: &Path,
    event: &Value,
    profile: &Profile,
    request: Render<'_>,
) -> Result<Value> {
    let Render {
        seed,
        condition,
        full,
        miss,
        scene,
    } = request;
    let mut rng = Rng::new(seed as u64);
    let mut cal = profile.calibration.clone();
    let cap = &profile.capture;
    if let Some(tee) = scene::event_tee(event)? {
        if profile.source == "synthetic" {
            cal["tee"] = json!(tee);
        }
    }
    let mut cam = sensor(&cal)?;
    let swing = Swing::engine(event, seed, number(&cal, "tee")?, miss)?;
    let label = event["club"].as_str().ok_or("missing club")?;
    let club = capture::club_name(label)?;
    let (_, shaft_length, _) = scene::equipment(&club)?;
    let wood_scale = if club.ends_with('H') {
        0.67
    } else if club.ends_with('W') && club.as_bytes()[0].is_ascii_digit() {
        0.79
    } else {
        1.
    };
    let mut light = LIGHT[condition % 6];
    let mut color =
        ["white", "white", "yellow", "orange", "white", "lime"][(condition + condition / 6) % 6];
    let mut indoor = (condition + condition / 6) % 2 == 1;
    let mut marking = 0;
    let mut clutter = (condition % 3) as i32;
    let mut venue = ((condition / 2) % 3) as i32;
    let mut surface = if indoor { 0 } else { [0, 2, 3][venue as usize] };
    if let Some(s) = scene {
        cam.readout = number(s, "readoutSeconds")?;
        light = s["light"].as_str().ok_or("missing lighting")?;
        color = s["color"].as_str().ok_or("missing color")?;
        indoor = s["inside"].as_bool().ok_or("missing venue type")?;
        marking = if s["marking"] == "dots" { 3 } else { 4 };
        clutter = number(s, "clutter")? as i32;
        venue = number(s, "venue")? as i32;
        surface = number(s, "surface")? as i32;
    }
    let (mut appearance, mat) = appearance(color, light, &mut rng)?;
    appearance.surface_kind = surface;
    let exposure = number(cap, "exposure")?;
    let frame = Frame {
        indoor,
        seed,
        exposure,
        samples: 5,
        marking,
        venue,
        clutter,
        shaft_length,
        wood_scale,
        appearance,
        ..Frame::default()
    };
    let sigma = 3. * (number(cap, "iso")? / 3200.).sqrt() * if light == "dim" { 1.45 } else { 1. };
    if profile.ticks.len() < 120 {
        return Err("expected 120 or more frame times".into());
    }
    let times = if full {
        &profile.ticks[..]
    } else {
        &profile.ticks[profile.ticks.len() - 120..]
    };
    let ticks = times
        .iter()
        .map(|t| t.checked_sub(times[0]).ok_or("invalid camera clock"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let phase = if scene.is_some() {
        Rng::new(seed as u64 + 1).uniform()
    } else {
        rng.uniform()
    };
    let impact = impact_time(&ticks, phase)?;
    let margin = (exposure
        + if scene.is_some() {
            cam.readout.abs()
        } else {
            0.
        })
        / 2.;
    if !miss && swing.last_time() < ticks[ticks.len() - 1] as f64 / CLOCK - impact + margin {
        return Err("trajectory too short for requested recording".into());
    }
    let id = folder
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("missing capture ID")?;
    let mut truth = vec![];
    let mut visibility = vec![];
    let mut cached = None;
    let mut noise = crate::grain::Grain::new(seed);
    fs::create_dir_all(folder.parent().ok_or("missing captures directory")?).map_err(error)?;
    fs::create_dir(folder).map_err(error)?;
    encode(&folder.join("swing.mp4"), &ticks, |tick| {
        let t = tick as f64 / CLOCK - impact;
        let frozen = t < -swing.preroll_limit() - 0.01;
        if !frozen || cached.is_none() {
            let mut frame = renderer.frame(&cam, &swing, t, frame)?;
            if frame.len() != WIDTH * HEIGHT {
                return Err("engine replay expects native resolution".into());
            }
            blur(&mut frame);
            cached = Some(frame);
        }
        let pixels = cached.as_ref().unwrap();
        let [x, y, diameter] = if scene.is_some() {
            swing.projected_ball(&cam, t)
        } else {
            cam.project(swing.ball(t))
        };
        if scene.is_some() {
            visibility.push(visible_fraction(pixels.iter().map(|v| v[3]), diameter));
        }
        let n = pixels.iter().filter(|v| v[3] != 0).count();
        truth.push(json!([tick, x, y, diameter, n]));
        Ok(noise.rgb(pixels, sigma))
    })?;
    let setup = json!({"calibration":cal,"club":capture::native_club(label)?});
    fs::write(folder.join("setup.json"), setup.to_string()).map_err(error)?;
    let mut answer = json!({"id":id,"event":event["id"],"club":label,"seed":seed,"miss":miss,
        "impactSeconds":(!miss).then_some(impact),"delivery":(!miss).then_some(&event["delivery"]),"launch":(!miss).then_some(&event["launch"]),
        "profile":profile.source,"cameraID":&digest(&json!([cal,cap,profile.ticks]))[..20],"capture":cap,"inside":indoor,"color":color,
        "light":light,"mat":mat,"frames":truth});
    if let Some(s) = scene {
        answer
            .as_object_mut()
            .unwrap()
            .extend(s.as_object().ok_or("missing scene settings")?.clone());
        answer["variant"] = json!("engine-video-v2");
        answer["split"] = event["split"].clone();
        answer["family"] = event.get("family").unwrap_or(&event["id"]).clone();
        answer["sourceVersion"] = event["version"].clone();
        if !miss {
            answer["contact"] = event["contact"].clone();
        }
        answer["visibility"] = json!(visibility);
        answer["exposureSamples"] = json!(5);
    }
    Ok(answer)
}

pub struct Recipe<'a> {
    pub views: usize,
    pub controls: bool,
    pub full: bool,
    pub training: bool,
    pub readout_ms: Option<&'a [f64]>,
    pub marking: &'a str,
}
impl Default for Recipe<'_> {
    fn default() -> Self {
        Self {
            views: 1,
            controls: false,
            full: false,
            training: false,
            readout_ms: None,
            marking: "mixed",
        }
    }
}

pub fn generate(source: &Path, out: &Path, cameras: &[Profile], recipe: Recipe<'_>) -> Result<()> {
    if recipe.views == 0
        || (!recipe.training && (recipe.readout_ms.is_some() || recipe.marking != "mixed"))
    {
        return Err("expected a positive view count and training-only readout experiments".into());
    }
    let events = read_events(source)?;
    let cameras = allocate(cameras, &events)?;
    if recipe.training {
        treatment(
            "preflight",
            cameras.first_key_value().unwrap().1,
            recipe.readout_ms,
            recipe.marking,
        )?;
    }
    let renderer = Renderer::new(WIDTH, HEIGHT, true)?;
    fs::create_dir_all(out.parent().ok_or("missing output directory")?).map_err(error)?;
    fs::create_dir(out).map_err(error)?;
    fs::create_dir(out.join("answers")).map_err(error)?;
    let mut seeds = BTreeSet::new();
    let version = if recipe.training {
        "engine-video-v2"
    } else {
        "engine-video-v1"
    };
    let count = recipe
        .views
        .checked_add(usize::from(recipe.controls))
        .filter(|&n| n <= 4_000_000 / events.len())
        .ok_or("too many views for unique seeds")?;
    for (i, event) in events.iter().enumerate() {
        let split = event["split"].as_str().ok_or("missing split")?;
        let choices = &cameras[split];
        for view in 0..count {
            let miss = view == recipe.views;
            let digest = digest(&json!([version, event["id"], view, miss]));
            let code = &digest[..20];
            let mut seed =
                12_000_000 + (u128::from_str_radix(code, 16).map_err(error)? % 4_000_000) as u32;
            while !seeds.insert(seed) {
                seed = 12_000_000 + (seed + 1) % 4_000_000;
            }
            let folder = out.join("inputs").join(split).join(code);
            let condition = i + view;
            let (profile, scene) = if recipe.training {
                let (p, s) = treatment(code, choices, recipe.readout_ms, recipe.marking)?;
                (p, Some(s))
            } else {
                (choices[condition % choices.len()], None)
            };
            let answer = render(
                &renderer,
                &folder,
                event,
                profile,
                Render {
                    seed,
                    condition,
                    full: recipe.full,
                    miss,
                    scene: scene.as_ref(),
                },
            )?;
            let mut file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(out.join("answers").join(format!("{split}.jsonl")))
                .map_err(error)?;
            writeln!(file, "{answer}").map_err(error)?;
        }
    }
    Ok(())
}
