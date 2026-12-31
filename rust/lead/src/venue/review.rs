//! Build the checked seven-iron gallery and optional full-shot replay.
use super::{
    check::{self, flight_keys, frame_name, ticks},
    fs,
    media::{self, Fonts, Frame, BG, GREY, MINT, WHITE},
    read,
    replay::{comparison, movie, original},
    view_size, Path, PilotRooms, Result, Stage, Value, IMPACT, VENUES, VIEWS,
};
use serde_json::json;
pub(super) const HTML: &str = include_str!("../../../../vision/omni_swing_gallery.html");
const PASSES: [&str; 4] = ["flight", "divot", "mats", "master"];

fn write(out: &Path, name: &str, value: &Value) -> Result<()> {
    fs::write(
        out.join(name),
        serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
fn special(source: &Path, view: &str, t: f64) -> Result<Frame> {
    let group = if view == "Detail" { "divot" } else { "flight" };
    Frame::read(
        &source
            .join(group)
            .join(format!("Fairway-{view}"))
            .join(frame_name(t)),
    )
}

fn sequence(source: &Path, out: &Path, view: &str, keys: &[f64], poster: f64) -> Result<()> {
    let name = if view == "Detail" { "Divot" } else { "Flight" };
    media::video(
        &out.join(format!("{name}.mp4")),
        [960, 540],
        keys.iter().map(|&t| special(source, view, t)),
    )?;
    media::poster(
        &out.join(format!("{name}.jpg")),
        &special(source, view, poster)?,
    )
}

fn individual(source: &Path, out: &Path, venue: &str, view: &str) -> Result<()> {
    individual_frames(out, venue, view, |t| original(source, venue, view, t))
}

pub(super) fn individual_frames(
    out: &Path,
    venue: &str,
    view: &str,
    mut read: impl FnMut(f64) -> Result<Frame>,
) -> Result<()> {
    let mut previous: Option<Frame> = None;
    let mut moves = false;
    let frames = ticks(false).into_iter().map(|t| {
        let frame = read(t)?;
        if let Some(prev) = previous.as_ref() {
            let mut n = 0;
            let mut delta = 0;
            for y in (0..frame.height.min(prev.height)).step_by(4) {
                for x in (0..frame.width.min(prev.width)).step_by(4) {
                    let p = frame.pixels[y * frame.width + x];
                    let q = prev.pixels[y * prev.width + x];
                    delta += p
                        .into_iter()
                        .zip(q)
                        .map(|(a, b)| a.abs_diff(b) as usize)
                        .sum::<usize>();
                    n += 3;
                }
            }
            moves |= 4 * delta >= n;
        }
        previous = Some(frame.clone());
        Ok(frame)
    });
    media::video(
        &out.join(format!("{venue}-{view}.mp4")),
        view_size(view)?,
        frames,
    )?;
    if !moves {
        return Err(format!("frozen camera {venue}-{view}"));
    }
    Ok(())
}

fn swing(source: &Path, fonts: &Fonts, arc: &Value, t: f64) -> Result<Frame> {
    let mut frame = Frame::blank([960, 540], BG);
    for (view, x, y, w, h) in [
        ("Behind", 0, 0, 304, 540),
        ("Trail", 312, 0, 472, 266),
        ("Lead", 312, 274, 472, 266),
    ] {
        let panel = original(source, "Fairway", view, t)?.resize([w, h]);
        frame.paste(&panel, x, y);
    }
    fonts.write(&mut frame, (803, 35), "AT IMPACT", (17, 2, MINT), false);
    for (row, (label, key, unit)) in [
        ("Club speed", "club_speed_mps", " m/s"),
        ("Attack angle", "attack_deg", "°"),
        ("Club path", "path_deg", "°"),
        ("Face angle", "face_deg", "°"),
        ("Dynamic loft", "dynamic_loft_deg", "°"),
    ]
    .into_iter()
    .enumerate()
    {
        let value = arc["delivery"][key].as_f64().ok_or("invalid delivery")?;
        let y = 91 + row * 92;
        fonts.write(&mut frame, (803, y), label, (16, 0, GREY), false);
        fonts.write(
            &mut frame,
            (803, y + 31),
            &format!("{value:.2}{unit}"),
            (22, 1, WHITE),
            false,
        );
    }
    Ok(frame)
}

fn detail_keys() -> Vec<f64> {
    ticks(true)
        .into_iter()
        .filter(|t| (322.0..=452.).contains(t))
        .collect()
}

fn master(source: &Path, out: &Path, arc: &Value, fonts: &Fonts) -> Result<()> {
    let keys = flight_keys(arc)?;
    let end = *keys.last().ok_or("missing rest key")?;
    let hang = arc["summary"]["hang_s"]
        .as_f64()
        .ok_or("missing hang time")?;
    let bounce = arc["ground"]["contacts"]
        .as_array()
        .and_then(|a| a.last())
        .and_then(|r| r["t"].as_f64())
        .ok_or("missing bounce")?;
    let distance = arc["summary"]["total_yd"].as_f64().ok_or("missing total")?;
    let stages = ticks(false)
        .into_iter()
        .map(|t| (0, t))
        .chain(detail_keys().into_iter().map(|t| (1, t)))
        .chain(keys.into_iter().map(|t| (2, t)))
        .chain(std::iter::repeat_n((3, end), 24));
    let frames = stages.map(|(stage, t)| {
        let clock = (t - IMPACT as f64) / 240.;
        let (img, label, detail) = match stage {
            0 => (
                swing(source, fonts, arc, t)?,
                "01    SEVEN-IRON",
                "Behind   /   Trail   /   Lead".into(),
            ),
            1 => {
                let speed = if t < 329. {
                    "1/64"
                } else if t < 356. {
                    "1/8"
                } else {
                    "1"
                };
                (
                    special(source, "Detail", t)?,
                    "02    CONTACT",
                    format!("Club and turf   /   {speed}×"),
                )
            }
            2 => {
                let z = arc["positions_m"][t as usize][2]
                    .as_f64()
                    .ok_or("invalid height")?;
                (
                    special(source, "Follow", t)?,
                    if clock < hang {
                        "03    FLIGHT"
                    } else if clock < bounce {
                        "04    BOUNCE"
                    } else {
                        "05    RUNOUT"
                    },
                    format!("{z:.2} m above launch"),
                )
            }
            _ => (
                special(source, "Follow", t)?,
                "06    REST",
                format!("{distance:.1} yd total"),
            ),
        };
        let dt = if stage == 1 {
            format!("{:+.2} ms", clock * 1000.)
        } else {
            format!("{clock:+.2} s")
        };
        let mut frame = Frame::blank([960, 604], BG);
        frame.paste(&img, 0, 0);
        fonts.write(&mut frame, (22, 571), label, (18, 2, MINT), false);
        fonts.write(&mut frame, (243, 571), &detail, (19, 0, WHITE), false);
        fonts.write(&mut frame, (936, 571), &dt, (20, 1, WHITE), true);
        Ok(frame)
    });
    media::video(&out.join("Review.mp4"), [960, 604], frames)?;
    media::poster(&out.join("Review.jpg"), &special(source, "Detail", 325.)?)
}

fn extend(root: &Path, source: &Path, out: &Path, fonts: &Fonts) -> Result<()> {
    let rooms = PilotRooms::from_release(root)?;
    let mut audit = json!({});
    for venue in VENUES {
        let stage = Stage::open(root, venue)?;
        let motion = stage.series(root, &rooms)?;
        write(out, &format!("{venue}.json"), &motion)?;
        for view in VIEWS {
            let stem = format!("{venue}-{view}");
            let path = out.join(format!("{stem}.mp4"));
            fs::rename(&path, out.join(format!("Original-{stem}.mp4")))
                .map_err(|e| e.to_string())?;
            audit[&stem] = movie(&stage, source, view, &motion, &path, true)?;
        }
    }
    for view in VIEWS {
        let file = format!("All-{view}.mp4");
        fs::rename(out.join(&file), out.join(format!("Original-{file}")))
            .map_err(|e| e.to_string())?;
        comparison(source, out, view, true, fonts)?;
    }
    write(out, "visibility.json", &audit)
}

pub fn run(args: &[String]) -> Result<()> {
    let [root, frames, out, opts @ ..] = args else {
        return Err("expected physics-review RELEASE FRAMES NEW_OUTPUT [--gallery | --full-shot | --passes GROUP ...]".into());
    };
    let mut gallery = false;
    let mut full = false;
    let passes = match opts {
        [] => PASSES.to_vec(),
        [flag] if flag == "--gallery" || flag == "--full-shot" => {
            gallery = true;
            full = flag == "--full-shot";
            PASSES[..3].to_vec()
        }
        [flag, groups @ ..]
            if flag == "--passes"
                && !groups.is_empty()
                && groups.iter().all(|g| PASSES.contains(&g.as_str())) =>
        {
            groups.iter().map(String::as_str).collect()
        }
        _ => {
            return Err("choose --gallery, --full-shot or --passes flight divot mats master".into())
        }
    };
    let root = Path::new(root);
    let source = &Path::new(frames)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let out = Path::new(out);
    if out.try_exists().map_err(|e| e.to_string())? {
        return Err("choose a fresh review output".into());
    }
    let receipt = if gallery {
        check::preflight(root)?
    } else {
        Value::Null
    };
    let arc = read(&root.join("physics.json"))?;
    let venues = read(&root.join("venues.json"))?;
    let rig = venues["rig_id"].as_str().ok_or("missing rig id")?;
    if gallery {
        check::verify_flight(&arc, &read(&root.join("level.json"))?)?;
    }
    for group in &PASSES[..3] {
        if gallery {
            check::capture(source, group, &arc)?;
        } else if passes.contains(group) || (passes.contains(&"master") && *group != "mats") {
            check::clock(source, group, &arc, rig)?;
        }
    }
    let fonts = Fonts::load()?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::create_dir(out).map_err(|e| e.to_string())?;
    if passes.contains(&"flight") {
        let keys = flight_keys(&arc)?;
        sequence(source, out, "Follow", &keys, keys[keys.len() / 4])?;
    }
    if passes.contains(&"divot") {
        sequence(source, out, "Detail", &detail_keys(), 325.)?;
    }
    for venue in VENUES {
        let group = if venue == "Fairway" { "divot" } else { "mats" };
        if passes.contains(&group) {
            for view in VIEWS {
                individual(source, out, venue, view)?;
            }
        }
    }
    if passes.contains(&"master") {
        master(source, out, &arc, &fonts)?;
    }
    if gallery {
        for view in VIEWS {
            comparison(source, out, view, false, &fonts)?;
        }
        write(out, "scene.json", &check::study_receipt(receipt, &arc))?;
        if full {
            extend(root, source, out, &fonts)?;
        }
        if HTML.matches("<body>").count() != 1 || !HTML.contains("dataset.roomReplay") {
            return Err("unexpected replay template".into());
        }
        let body = if full {
            r#"<body data-room-replay="true" data-flight="Flight.mp4">"#
        } else {
            r#"<body data-flight="Flight.mp4" data-compare="true">"#
        };
        fs::write(out.join("index.html"), HTML.replace("<body>", body))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::PathBuf, process::Command};

    #[test]
    fn reject_unknown_and_mixed_review_modes() {
        for flags in [
            "--full-shot --gallery",
            "--gallery --passes mats",
            "--passes unknown",
            "--passes",
        ] {
            let args = format!("root frames output {flags}")
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>();
            assert!(run(&args).unwrap_err().contains("--gallery"));
        }
        assert!(HTML.contains("dataset.roomReplay"));
    }

    #[test]
    #[ignore = "requires LEAD_PACKAGE, LEAD_ROOM_FRAMES, system fonts and FFmpeg"]
    fn original_review_panels_and_practice_wall() -> Result<()> {
        let root = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap()).join("Release");
        let frames = PathBuf::from(std::env::var_os("LEAD_ROOM_FRAMES").unwrap());
        let arc = read(&root.join("physics.json"))?;
        let fonts = Fonts::load()?;
        let first = swing(&frames, &fonts, &arc, 324.)?;
        let second = swing(&frames, &fonts, &arc, 332.)?;
        assert_ne!(first.pixels.last(), None);
        assert!(first.pixels != second.pixels);
        let home = Stage::open(&root, "Home")?;
        let mut panel = original(&frames, "Home", "Behind", 324.)?;
        let wall = super::super::draw::Wall::new(&home, home.camera("Behind")?, panel.size())
            .ok_or("missing Home wall")?;
        let old = panel.pixels.clone();
        wall.apply(&mut panel, &home, 324)?;
        assert!(old != panel.pixels);
        let out = std::env::temp_dir().join(format!("dimple-replay-{}", std::process::id()));
        fs::create_dir(&out).map_err(|e| e.to_string())?;
        let path = out.join("Review.mp4");
        media::video(&path, [960, 540], [Ok(first), Ok(second)])?;
        let check = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=codec_name,nb_frames,width,height",
                "-of",
                "json",
            ])
            .arg(&path)
            .output()
            .map_err(|e| e.to_string())?;
        let probe: Value = serde_json::from_slice(&check.stdout).map_err(|e| e.to_string())?;
        let poster = fs::read(path.with_extension("jpg")).map_err(|e| e.to_string())?;
        fs::remove_dir_all(&out).map_err(|e| e.to_string())?;
        assert_eq!(
            probe["streams"][0],
            json!({"codec_name":"h264","nb_frames":"2","width":960,"height":540})
        );
        assert!(poster.starts_with(&[0xff, 0xd8]) && poster.ends_with(&[0xff, 0xd9]));
        Ok(())
    }
}
