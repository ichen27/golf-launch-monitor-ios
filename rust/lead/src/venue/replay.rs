//! Optional viewing aids on top of the checked original 30 Hz RTX frames.
use super::{
    check::{frame_name, ticks},
    draw,
    media::{self, Fonts, Frame, BG, GREY, MINT, WHITE},
    point, positions, view_size, Path, Result, Stage, Value, FINISH, IMPACT, RADIUS, VENUES,
};
use serde_json::json;
use std::{
    io::Read,
    process::{Child, Command, Stdio},
};

pub(super) fn original(source: &Path, venue: &str, view: &str, t: f64) -> Result<Frame> {
    let group = if venue == "Fairway" { "divot" } else { "mats" };
    Frame::read(
        &source
            .join(group)
            .join(format!("{venue}-{view}"))
            .join(frame_name(t)),
    )
}

/// Frame sequence through the last visible ball sample and a short tail.
/// After the original camera's last frame the player and set stay still.
pub fn movie(
    stage: &Stage,
    source: &Path,
    view: &str,
    motion: &Value,
    out: &Path,
    guides: bool,
) -> Result<Value> {
    let venue = &stage.venue;
    let camera = stage.camera(view)?;
    let size = view_size(view)?;
    let indoor = matches!(venue.as_str(), "Home" | "Bay");
    let points = positions(motion)?;
    let end = points.len() - 1;
    let mut path = points
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let mut xy = camera.project(p);
            if i > FINISH && xy.inside {
                xy.inside = stage.blockers.unobstructed(&camera, p);
            }
            xy
        })
        .collect::<Vec<_>>();
    let last = path
        .iter()
        .rposition(|p| p.inside)
        .ok_or("no ball in frame")?;
    let stop = FINISH.max(end.min(last + 96));
    let floor = if indoor {
        if guides {
            for event in motion["contacts"].as_array().ok_or("missing contacts")? {
                let i = event["tick"]
                    .as_f64()
                    .ok_or("missing contact time")?
                    .round_ties_even() as usize;
                path.get_mut(i).ok_or("contact outside replay")?.pixel =
                    camera.project(point(&event["position_m"])?).pixel;
            }
        }
        motion["floor_z_m"].as_f64().ok_or("missing room floor")?
    } else {
        0.
    };
    let wall = if venue == "Home" {
        draw::Wall::new(stage, camera, size)
    } else {
        None
    };
    let mut plate = Frame::blank(size, BG);
    let frames = (4..stop + 8).step_by(8).map(|t| {
        if t <= FINISH {
            plate = original(source, venue, view, t as f64)?;
            if plate.size() != size {
                return Err("unexpected frame dimensions".into());
            }
            if let Some(wall) = &wall {
                wall.apply(&mut plate, stage, t)?;
            }
        }
        let mut frame = plate.clone();
        let i = t.min(end);
        let p = path[i];
        if t > IMPACT {
            if indoor && t > 336 && p.inside {
                let shadow = camera.project(points[i].with_z(floor));
                draw::shadow(
                    &mut frame,
                    shadow.pixel,
                    p.radius,
                    points[i].z - floor - RADIUS,
                );
            }
            if guides {
                draw::trace(&mut frame, &path, i, indoor);
            }
            if p.inside {
                if t > if indoor { 336 } else { FINISH } {
                    draw::sphere(&mut frame, p.pixel, p.radius, venue);
                }
                if guides && (p.radius < 2.7 || (indoor && t + 3 < end)) {
                    draw::ring(&mut frame, p);
                }
            }
        }
        Ok(frame)
    });
    media::video(out, size, frames)?;
    Ok(json!({"last_visible_tick":last,"rest_tick":motion["rest_tick"],"stop_tick":stop}))
}

struct Clip {
    child: Child,
    panel: Frame,
    count: usize,
}
impl Clip {
    fn open(file: &Path, size: [usize; 2]) -> Result<Self> {
        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=nb_frames,width,height",
                "-of",
                "json",
            ])
            .arg(file)
            .output()
            .map_err(|e| e.to_string())?;
        let report: Value = serde_json::from_slice(&probe.stdout).map_err(|e| e.to_string())?;
        let stream = &report["streams"][0];
        let n = stream["nb_frames"]
            .as_str()
            .and_then(|v| v.parse::<usize>().ok())
            .ok_or("missing movie frame count")?;
        if !probe.status.success()
            || n < 74
            || stream["width"] != size[0]
            || stream["height"] != size[1]
        {
            return Err("incomplete fixed-camera movie".into());
        }
        let child = Command::new("ffmpeg")
            .args(["-v", "error", "-nostdin", "-threads", "1", "-i"])
            .arg(file)
            .args([
                "-threads",
                "1",
                "-filter_threads",
                "1",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            child,
            count: n,
            panel: Frame::blank(size, BG),
        })
    }
    fn panel(&mut self, i: usize) -> Result<&Frame> {
        if i < self.count {
            self.child
                .stdout
                .as_mut()
                .ok_or("missing decoder")?
                .read_exact(self.panel.pixels.as_flattened_mut())
                .map_err(|e| format!("truncated review movie: {e}"))?;
        }
        Ok(&self.panel)
    }
}
impl Drop for Clip {
    fn drop(&mut self) {
        drop(self.child.stdout.take());
        let _ = self.child.wait();
    }
}

/// Use the native render passes for the original gallery, then the extended
/// movies for a synchronized comparison holding each shorter movie's end.
pub(super) fn comparison(
    source: &Path,
    out: &Path,
    view: &str,
    extended: bool,
    fonts: &Fonts,
) -> Result<()> {
    comparison_frames(out, view, extended, fonts, |venue, t| {
        original(source, venue, view, t)
    })
}

pub(super) fn comparison_frames(
    out: &Path,
    view: &str,
    extended: bool,
    fonts: &Fonts,
    mut read: impl FnMut(&str, f64) -> Result<Frame>,
) -> Result<()> {
    let native = view_size(view)?;
    let (size, [w, h], cols) = if view == "Behind" {
        ([1808, 848], [432, 768], 4)
    } else {
        ([1648, 1036], [800, 450], 2)
    };
    let mut bg = Frame::blank(size, BG);
    let mut tiles = Vec::new();
    let mut count = ticks(false).len();
    for (i, (venue, title)) in VENUES
        .into_iter()
        .zip(["Fairway", "Driving range", "Practice room", "Simulator bay"])
        .enumerate()
    {
        let x = 16 + i % cols * (w + 16);
        let y = 54 + i / cols * (h + 54);
        fonts.write(&mut bg, (x, y - 26), title, (24, 1, WHITE), false);
        let clip = if extended {
            let c = Clip::open(&out.join(format!("{venue}-{view}.mp4")), native)?;
            count = count.max(c.count);
            Some(c)
        } else {
            None
        };
        tiles.push((venue, x, y, clip));
    }
    let frames = (0..count).map(|i| {
        let mut frame = bg.clone();
        for (venue, x, y, clip) in &mut tiles {
            let image = match clip {
                Some(c) => c.panel(i)?.resize([w, h]),
                None => read(venue, (4 + 8 * i) as f64)?.resize([w, h]),
            };
            frame.paste(&image, *x, *y);
        }
        let y = size[1] - 13;
        let progress = |k: usize| {
            ((size[0] - 32) as f64 * k as f64 / (count - 1) as f64).round_ties_even() as usize
        };
        frame.rect(16, y - 2, size[0] - 31, 5, GREY);
        frame.rect(16, y - 2, progress(i) + 1, 5, MINT);
        frame.rect(14 + progress(40), y - 6, 5, 13, WHITE);
        Ok(frame)
    });
    media::video(&out.join(format!("All-{view}.mp4")), size, frames)
}
