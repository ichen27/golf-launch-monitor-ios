//! Matched plates and 24 fps galleries, using the archived driver clock.
use super::{
    camera::{CONTACT, COUNT, LAUNCH, REST},
    finishes::jpeg,
    globe,
    labels::*,
    preview::Scene,
    review::Tracks,
    R,
};
use crate::Result;
use image::{imageops, Rgb, RgbImage};
use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
const STILLS: [(&str, &str); 9] = [
    ("Address", "0000"),
    ("Climb", "0050"),
    ("Flight", "0094"),
    ("Landing", "0180"),
    ("Finish", "0240"),
    ("Tee", "tee"),
    ("Green", "green"),
    ("Bunker", "bunker"),
    ("Pond", "water"),
];
const VIEW: (u32, u32) = (1280, 720);
const PAGE: (u32, u32) = (2560, 852);
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Overlay {
    Unity,
    Both,
}
pub enum Mode {
    Check(Vec<usize>),
    Stills,
    Movie,
}

fn read(path: &Path, expected: Option<(u32, u32)>) -> Result<(RgbImage, (u32, u32))> {
    let reader = image::ImageReader::open(path)?.with_guessed_format()?;
    if path.extension().is_some_and(|e| e == "png")
        && reader.format() != Some(image::ImageFormat::Png)
    {
        return Err(format!("Expected an Unreal PNG at {}", path.display()).into());
    }
    let rgb = reader.decode()?.into_rgb8();
    let size = rgb.dimensions();
    if u64::from(size.0) * 9 != u64::from(size.1) * 16 || expected.is_some_and(|s| s != size) {
        return Err(format!(
            "Unexpected capture dimensions {size:?} in {}",
            path.display()
        )
        .into());
    }
    let resized = if size == VIEW {
        rgb
    } else {
        imageops::resize(&rgb, VIEW.0, VIEW.1, imageops::FilterType::Lanczos3)
    };
    Ok((resized, size))
}
fn phase(i: usize, yards: f64, study: bool) -> String {
    if i < LAUNCH {
        return if study {
            "Driver   /   158 mph ball speed"
        } else {
            "Driver    /    158 mph ball speed"
        }
        .into();
    }
    let stage = if i < CONTACT {
        "Flight"
    } else if i < REST {
        "Bounce and roll"
    } else {
        "At rest"
    };
    format!("{stage}    /    {yards:.1} yd")
}
fn compose(
    fonts: &Fonts,
    left: &RgbImage,
    right: &RgbImage,
    resolution: (u32, u32),
    title: &str,
    n: Option<usize>,
    overlay: Option<Overlay>,
) -> RgbImage {
    let mut page = RgbImage::from_pixel(PAGE.0, PAGE.1, Rgb(INK));
    let study = overlay.is_none();
    for (x, picture, accent) in [(0, left, MINT), (1280, right, WARM)] {
        let (engine, desc) = match (x, study) {
            (0, true) => ("Unity 6", "Dimple  /  WebGL".into()),
            (_, true) => (
                "Course study",
                "OpenGL preview  /  Unreal capture pending".into(),
            ),
            (0, false) => ("Unity 6", "WebGL    /    1280 × 720".into()),
            _ => (
                "Unreal Engine 5.9",
                format!("Mac Editor    /    {} × {}", resolution.0, resolution.1),
            ),
        };
        imageops::replace(&mut page, picture, x.into(), 72);
        for i in -6..=6 {
            for j in -6..=6 {
                if i * i + j * j <= 40 {
                    page.put_pixel((x + 38 + i) as u32, (36 + j) as u32, Rgb(accent));
                }
            }
        }
        fonts.draw(&mut page, engine, [x + 60, 36], -33, 0., PAPER);
        fonts.draw(
            &mut page,
            &desc,
            [x + if study { 1246 } else { 1248 }, 36],
            if study { 26 } else { 25 },
            1.,
            LIGHT,
        );
    }
    let brand = if study {
        "CYPRESS COVE     /     DIMPLE"
    } else {
        "DIMPLE    /    CYPRESS COVE"
    };
    let edge = if study { 30 } else { 32 };
    if study {
        for y in 0..792 {
            for x in [1279, 1280] {
                page.put_pixel(x, y, Rgb(INK));
            }
        }
    }
    fonts.draw(&mut page, brand, [edge, 820], -21, 0., LIGHT);
    fonts.draw(&mut page, title, [1280, 820], -25, 0.5, PAPER);
    let note = if overlay == Some(Overlay::Both) {
        "Shared ball and tracer"
    } else {
        "Unity ball and tracer overlay"
    };
    let stamp = match n {
        None => "Matched cameras".into(),
        Some(i) if study => format!("{:05.2} s     /     11.00 s", i as f64 / 24.),
        Some(i) => format!("{note}     /     {:05.2} s", i as f64 / 24.),
    };
    fonts.draw(&mut page, &stamp, [2560 - edge, 820], 22, 1., LIGHT);
    if let Some(i) = n {
        let len = ((PAGE.0 - 1) as f64 * (i + 1) as f64 / COUNT as f64).round_ties_even() as u32;
        for y in PAGE.1 - 5..PAGE.1 {
            for x in 0..=len {
                page.put_pixel(x, y, Rgb(MINT));
            }
        }
    }
    page
}
fn movie(path: &Path, study: bool, mut frame: impl FnMut(usize) -> Result<RgbImage>) -> Result<()> {
    let mut command = Command::new("ffmpeg");
    command.args([
        "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "2560x852", "-r", "24", "-i",
        "-", "-an",
    ]);
    if !study {
        command.args([
            "-vf",
            "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "tv",
            "-g",
            "24",
        ]);
    }
    let mut child = command
        .args([
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-crf",
            if study { "16" } else { "15" },
            "-preset",
            "veryfast",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()?;
    let result = (|| -> Result<()> {
        let mut pipe = child.stdin.take().ok_or("Missing FFmpeg stdin")?;
        for n in 0..COUNT {
            let img = frame(n)?;
            if img.dimensions() != PAGE {
                return Err("Unexpected frame size".into());
            }
            pipe.write_all(img.as_raw())?;
        }
        Ok(())
    })();
    let status = child.wait()?;
    result?;
    if !status.success() {
        return Err("FFmpeg failed to encode the drive".into());
    }
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,nb_frames,avg_frame_rate",
            "-of",
            "json",
        ])
        .arg(path)
        .output()?;
    let info: Value = serde_json::from_slice(&output.stdout)?;
    let v = &info["streams"][0];
    if !output.status.success()
        || v["width"] != PAGE.0
        || v["height"] != PAGE.1
        || v["nb_frames"]
            .as_str()
            .and_then(|v| v.parse::<usize>().ok())
            != Some(COUNT)
        || v["avg_frame_rate"] != "24/1"
    {
        return Err(format!("Unexpected encoded track {v}").into());
    }
    Ok(())
}
fn publish(
    out: &Path,
    mode: Mode,
    study: bool,
    mut pair: impl FnMut(&str, Option<&str>) -> Result<RgbImage>,
) -> Result<()> {
    let scratch = tempfile::tempdir_in(out)?;
    match mode {
        Mode::Check(ids) => {
            if ids.is_empty() || ids.iter().any(|&i| i >= COUNT) {
                return Err("Preview frame must be in 0..264".into());
            }
            for n in ids {
                pair(&format!("{n:04}"), None)?
                    .save(scratch.path().join(format!("preview-{n:04}.png")))?;
            }
        }
        Mode::Stills | Mode::Movie => {
            for (slug, stem) in STILLS {
                let file = scratch.path().join(format!("{}.jpg", slug.to_lowercase()));
                jpeg(
                    &file,
                    &pair(stem, Some(slug))?,
                    if study { 94 } else { 96 },
                    true,
                )?;
            }
            if matches!(mode, Mode::Movie) {
                movie(&scratch.path().join("Drive.mp4"), study, |n| {
                    pair(&format!("{n:04}"), None)
                })?;
            }
        }
    }
    for entry in fs::read_dir(scratch.path())? {
        let entry = entry?;
        fs::rename(entry.path(), out.join(entry.file_name()))?;
    }
    Ok(())
}
pub fn encode(
    unity: &Path,
    unreal: &Path,
    out: &Path,
    finishes: &Path,
    overlay: Overlay,
    mode: Mode,
) -> Result<()> {
    let tracks = Tracks::load(unity)?;
    fs::create_dir_all(out)?;
    if [unity.canonicalize()?, unreal.canonicalize()?].contains(&out.canonicalize()?) {
        return Err("Choose a separate output directory to preserve the captures".into());
    }
    let mut scene = Scene::new(
        finishes,
        &[("ball".into(), globe(R, "fbfaf6", 144, true, false))].into(),
        1280,
        720,
    )?;
    scene.stage(&vec![], glam::DVec3::Z * 160., 230.)?;
    let fonts = Fonts::load()?;
    let mut size = None;
    publish(out, mode, false, |stem, caption| {
        let (pose, trail, n) = tracks.pose(stem)?;
        let source = n
            .map(|i| format!("frame{i:04}"))
            .unwrap_or_else(|| stem.to_owned());
        let (left, _) = read(&unity.join(format!("{stem}.jpg")), Some(VIEW))?;
        let (right, res) = read(&unreal.join(format!("{source}.png")), size)?;
        if n.is_some() {
            size = Some(res);
        }
        let seconds = n.unwrap_or(0) as f32 / 24.;
        let left = scene.render(pose, trail, seconds, Some(&left))?;
        let right = if overlay == Overlay::Both {
            scene.render(pose, trail, seconds, Some(&right))?
        } else {
            right
        };
        let label = caption
            .map(str::to_owned)
            .unwrap_or_else(|| phase(n.unwrap(), tracks.balls[n.unwrap()].z, false));
        Ok(compose(
            &fonts,
            &left,
            &right,
            res,
            &label,
            n,
            Some(overlay),
        ))
    })
}
pub fn deliver(root: &Path, out: &Path, tracks: &Path) -> Result<()> {
    let poses = Tracks::load(tracks)?;
    fs::create_dir_all(out)?;
    let fonts = Fonts::load()?;
    publish(out, Mode::Movie, true, |stem, caption| {
        let n = stem.parse::<usize>().ok();
        let plate =
            |dir: &str| read(&root.join(dir).join(format!("{stem}.jpg")), Some(VIEW)).map(|v| v.0);
        let label = caption
            .map(str::to_owned)
            .unwrap_or_else(|| phase(n.unwrap(), poses.balls[n.unwrap()].z, true));
        Ok(compose(
            &fonts,
            &plate("reference")?,
            &plate("study")?,
            VIEW,
            &label,
            n.filter(|_| caption.is_none()),
            None,
        ))
    })?;
    for file in [
        "surfaces.jpg",
        "specimens.jpg",
        "bunkers.jpg",
        "review.json",
    ] {
        fs::copy(root.join(file), out.join(file))?;
    }
    for file in ["frames.json", "stills.json"] {
        fs::copy(tracks.join(file), out.join(file))?;
    }
    Ok(())
}
