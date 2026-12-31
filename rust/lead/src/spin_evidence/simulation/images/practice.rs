//! Historical iPhone examples. Only calibration and optional practice ball
//! properties are written to Replay.json. Do not package launch labels.
use super::*;
use crate::spin_evidence::dual::scene::impact::Delivery;
use std::{
    io::Write,
    process::{Command, Stdio},
};

pub fn camera([angle, height, distance]: [f64; 3], scale: usize, rate: usize) -> Result<Lens> {
    if !(1..=4).contains(&scale) || rate == 0 || height <= 0. || distance <= 0. {
        return Err("invalid camera".into());
    }
    let (s, c) = angle.to_radians().sin_cos();
    let mut lens = Lens::new(
        V::new(-distance * c, distance * s, height),
        V::Z * 0.25,
        880. * scale as f64,
        -0.035,
        0.52 / rate as f64,
    )?;
    lens.camera.width *= scale;
    lens.camera.height *= scale;
    Ok(lens)
}
fn setup(lens: &Lens, origin: V, radius: f64, foam: bool) -> Value {
    let project = |p| {
        let [x, y, _] = lens.project(p);
        json!({"x":x,"y":y})
    };
    let c = &lens.camera;
    let mut v = json!({"up":c.matrix.z_axis.to_array(),"focal":c.focal,"height":c.eye.z,"tee":origin.z-radius,"k1":lens.k1,"readout":c.readout,"ball":project(origin),"target":project(V::X*1.55)});
    if foam {
        v["foam"] = json!({"material":"EVA","grams":9,"diameterMM":42.6});
    }
    v
}
fn movie(folder: &Path, frames: &[Vec<u8>], double: bool, metadata: Value) -> Result<()> {
    let first = frames.first().ok_or("need replay frames")?;
    let (w, h, crf, hold, quality) = if double {
        (1920, 1080, "12", 0, 95)
    } else {
        (960, 540, "13", 12, 97)
    };
    if frames.iter().any(|f| f.len() != w * h * 3) {
        return Err("replay dimensions changed".into());
    }
    fs::create_dir_all(folder).map_err(err)?;
    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-n",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            &format!("{w}x{h}"),
            "-r",
            "240",
            "-i",
            "-",
            "-filter_threads",
            "1",
            "-threads",
            "2",
            "-c:v",
            "libx264",
            "-crf",
            crf,
            "-pix_fmt",
            "yuv420p",
            "-video_track_timescale",
            "60000",
        ])
        .arg(folder.join("Replay.mov"))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let mut input = child.stdin.take().ok_or("missing encoder stream")?;
    let write = std::iter::repeat_n(first, hold)
        .chain(frames)
        .try_for_each(|image| input.write_all(image));
    drop(input);
    let status = child.wait().map_err(err)?;
    write.map_err(err)?;
    if !status.success() {
        return Err("replay encoder failed".into());
    }
    let preview = resize(first, w, h, 960, 540)?;
    fs::write(
        folder.join("Preview.jpg"),
        pixels::encode(&preview, 960, 540, quality)?,
    )
    .map_err(err)?;
    fs::write(
        folder.join("Replay.json"),
        format!(
            "{}\n",
            serde_json::to_string_pretty(&metadata).map_err(err)?
        ),
    )
    .map_err(err)
}
pub fn fixture(clip: &Clip, folder: &Path) -> Result<()> {
    if clip.info["empirical"] != false {
        return Err("expected a synthetic launch".into());
    }
    let camera = Lens::parse(&clip.info["camera"])?;
    let tee = clip.info["tee"]
        .as_f64()
        .unwrap_or(if clip.info["club"] == "Driver" {
            0.035
        } else {
            0.002
        });
    let mut metadata = setup(&camera, V::Z * (RADIUS + tee), RADIUS, false);
    metadata["tee"] = json!(tee);
    let mut frames = vec![];
    for packet in &clip.frames {
        let (mut image, w, h) = decode(packet)?;
        if (w, h) != (960, 540) {
            return Err("expected a full sensor".into());
        }
        if clip.info["format"] != "bgr" {
            for p in image.as_chunks_mut::<3>().0 {
                p.swap(0, 2);
            }
        }
        frames.push(image);
    }
    movie(folder, &frames, false, metadata)
}
const DEMOS: [(&str, u32, &str, &str); 2] = [
    ("HalfIron", 4300000, "6i", "50%"),
    ("Chip", 4320001, "PW", "chip"),
];
pub fn demos(root: &Path, fixtures: &Path) -> Result<()> {
    let renderer = Renderer::new(960, 540, true)?;
    fs::create_dir_all(root).map_err(err)?;
    for (name, seed, club, kind) in DEMOS {
        let seq = library::shot(&(seed, club.into(), kind.into(), false), true)?;
        let clip = library::detailed(&seq, &renderer)?;
        clip.write(&root.join(format!("{seed}.npz")))?;
        fixture(&clip, &fixtures.join(name))?;
    }
    Ok(())
}

const POSE: [f64; 3] = [45., 0.90, 2.5];
const EXAMPLES: [(&str, u32, i32); 5] = [
    ("Marked", 860001, 3),
    ("Foam", 860003, 1),
    ("FoamDots", 860003, 3),
    ("OrangeFoam", 860003, 5),
    ("YellowFoam", 860003, 5),
];
pub fn examples(root: &Path) -> Result<()> {
    let full = camera(POSE, 2, 240)?;
    let reduced = camera(POSE, 1, 240)?;
    let renderer = Renderer::new(1920, 1080, true)?;
    for (name, seed, marking) in EXAMPLES {
        let foam = name != "Marked";
        let delivery = Delivery::new(seed, foam)?;
        let swing = delivery.swing;
        let mut frame = Frame {
            indoor: true,
            seed,
            exposure: 0.0002,
            samples: 5,
            marking,
            distortion: full.k1,
            ..Frame::default()
        };
        let color = match name {
            "OrangeFoam" => Some(([1., 0.46, 0.04], [1.06, 0.85, 0.65])),
            "YellowFoam" => Some(([0.99, 0.94, 0.08], [0.72, 0.81, 0.95])),
            _ => None,
        };
        if let Some((paint, gain)) = color {
            frame.appearance.paint = paint;
            frame.appearance.illuminant = gain;
        }
        let phase = Rng::new(seed.into()).uniform();
        let mut frames = vec![];
        for i in 0..21 {
            let t = (i as f64 - 8. - phase) / 240.;
            if swing.ball(t + 0.0012).x > 2.47 {
                break;
            }
            let mut data = renderer.frame(&full.camera, &swing, t, frame)?;
            pixels::blur(&mut data, 1920, 0.78);
            frames.push(Grain::new(seed + i).rgb(&data, 4.));
        }
        movie(
            &root.join(name),
            &frames,
            true,
            setup(&reduced, swing.origin, swing.radius, foam),
        )?;
        let v = (swing.ball(1. / 960.) - swing.origin) * 960.;
        let [speed, _, _, rpm, tilt] =
            crate::spin_evidence::simulation::launch_values(v, swing.axis * swing.omega);
        eprintln!("{name} speed {speed} mph spin {rpm} rpm axis {tilt} deg");
    }
    Ok(())
}
#[cfg(test)]
mod tests;
