use super::*;
use crate::spin_evidence::dual::{
    engine::{verify, visible_fraction},
    scene::{Frame, Renderer},
};

fn settings(camera: &Camera, swing: &WholeSwing, cfg: &Settings, t: f64, seed: u32) -> Frame {
    Frame {
        seed,
        indoor: cfg.indoor,
        exposure: cfg.exposure,
        samples: if t.abs() < 0.05 {
            5
        } else if t.abs() < 0.23 {
            3
        } else {
            1
        },
        marking: if cfg.marked { 3 } else { 4 },
        venue: if cfg.indoor { 2 } else { 0 },
        clutter: 1,
        sideways: camera.height > camera.width,
        shaft_length: swing.grip_length,
        ..Frame::default()
    }
}
pub fn render(
    path: &Path,
    camera: &Camera,
    swing: &WholeSwing,
    samples: &[Body],
    cfg: &Settings,
    seed: u32,
) -> Result<Vec<Value>> {
    if samples.len() != 960 || cfg.style >= COLORS.len() {
        return Err("expected 960 body samples and known style".into());
    }
    let renderer = Renderer::whole(camera)?;
    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-n",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            &format!("{}x{}", camera.width, camera.height),
            "-r",
            "240",
            "-i",
            "-",
            "-an",
            "-pix_fmt",
            "yuv420p",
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
            "-video_track_timescale",
            "60000",
            "-movflags",
            "+faststart",
        ])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()?;
    let result = (|| -> Result<Vec<Value>> {
        let mut pipe = child.stdin.take().ok_or("missing video input")?;
        let mut frames = Vec::new();
        let mut cached = None;
        for (i, body) in samples.iter().enumerate() {
            let t = i as f64 / FPS - IMPACT;
            let mut label = projected_rig(camera, &body.joints)?;
            let ball = projected_ball(camera, t, |x| swing.engine.ball(x));
            let stationary = t < -1.405 / swing.tempo;
            let live;
            let (rgb, visible) = if let Some(entry) = cached.as_ref().filter(|_| stationary) {
                entry
            } else {
                let mesh = player::player(body, swing.scale, COLORS[cfg.style]);
                let rgba = renderer.whole_frame(
                    camera,
                    swing,
                    t,
                    settings(camera, swing, cfg, t, seed),
                    &mesh,
                )?;
                let visible = visible_fraction(rgba.iter().map(|p| p[3]), ball[2]);
                let rgb = rgba
                    .into_iter()
                    .flat_map(|[r, g, b, _]| [r, g, b])
                    .collect::<Vec<_>>();
                let entry = (rgb, visible);
                if stationary {
                    cached.insert(entry)
                } else {
                    live = entry;
                    &live
                }
            };
            label["ball"] = json!(ball.map(|v| rounded(v, 1e5)));
            label["visible"] = json!(rounded(*visible, 1e6));
            frames.push(label);
            pipe.write_all(rgb)?;
        }
        Ok(frames)
    })();
    let status = child.wait()?;
    let frames = result?;
    if !status.success() {
        return Err("cannot encode full swing".into());
    }
    verify(
        path,
        &(0..960).map(|i| 250 * i).collect::<Vec<i64>>(),
        camera.width,
        camera.height,
    )?;
    Ok(frames)
}
