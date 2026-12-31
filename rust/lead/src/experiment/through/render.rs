//! One native crop per exposure. A trail ends at its last observation.
//! Short gaps get dashes only after another detection has arrived.
use ab_glyph::{point, Font, FontRef, ScaleFont};
use glam::Vec2;
use lead::{
    camera_main::{HEIGHT, WIDTH},
    field::Window,
    venue::media::{blend, Frame, Rgb, BG, GREY, MINT, WHITE},
};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const W: usize = 1024;
const H: usize = 576;
const TOP: usize = 64;
const END: usize = 516;
const BLUE: Rgb = [39, 159, 255];
const BEFORE: usize = 6;
const AFTER: usize = 9;
type Track = [Option<[f64; 2]>];

#[derive(Clone, Copy)]
struct Crop {
    left: usize,
    top: usize,
}

impl Crop {
    fn new([x, y, _]: [f64; 3]) -> Self {
        let offset = |center: f64, size: usize, limit: usize| {
            (center.round() as usize)
                .saturating_sub(size / 2)
                .min(limit - size)
        };
        Self {
            left: offset(x, W, WIDTH),
            top: offset(y, END - TOP, HEIGHT),
        }
    }

    fn map(self, [x, y]: [f64; 2]) -> Vec2 {
        Vec2::new(
            x as f32 - self.left as f32,
            y as f32 - self.top as f32 + TOP as f32,
        )
    }

    fn frame(self, source: &[u8]) -> Frame {
        let mut f = Frame::blank([W, H], BG);
        for y in TOP..END {
            let i = (self.top + y - TOP) * WIDTH + self.left;
            for (p, &luma) in f.pixels[y * W..(y + 1) * W]
                .iter_mut()
                .zip(&source[i..i + W])
            {
                *p = [luma; 3];
            }
        }
        f
    }
}

fn label(
    f: &mut Frame,
    font: &FontRef<'_>,
    x: usize,
    baseline: usize,
    s: &str,
    size: f32,
    col: Rgb,
) {
    let scale = font.as_scaled(size);
    let mut p = point(x as f32, baseline as f32);
    for ch in s.chars() {
        let mut g = scale.scaled_glyph(ch);
        g.position = p;
        p.x += scale.h_advance(g.id);
        if let Some(g) = font.outline_glyph(g) {
            let b = g.px_bounds();
            g.draw(|x, y, a| {
                let (i, j) = (b.min.x as i32 + x as i32, b.min.y as i32 + y as i32);
                if (0..W as i32).contains(&i) && (0..H as i32).contains(&j) {
                    blend(&mut f.pixels[j as usize * W + i as usize], col, a as f64)
                }
            })
        }
    }
}

// Ink with a dark keyline so light and dark clubs remain readable on turf.
fn ink(pixel: &mut Rgb, col: Rgb, error: f32) {
    if error < 2. {
        blend(pixel, BG, 0.88 * (2. - error).clamp(0., 1.) as f64);
        blend(pixel, col, (0.5 - error).clamp(0., 1.) as f64)
    }
}

fn stroke(f: &mut Frame, a: Vec2, b: Vec2, col: Rgb, r: f32, dashed: bool) {
    let delta = b - a;
    let len = delta.length();
    let dir = delta.normalize_or_zero();
    let min = a.min(b) - Vec2::splat(r + 3.);
    let max = a.max(b) + Vec2::splat(r + 3.);
    for y in (min.y as usize).max(TOP)..(max.y as usize).min(END) {
        for x in min.x as usize..(max.x as usize).min(W) {
            let v = Vec2::new(x as f32, y as f32) - a;
            let d = v.dot(dir).clamp(0., len);
            if dashed && d % 16. >= 9. {
                continue;
            }
            ink(&mut f.pixels[y * W + x], col, (v - dir * d).length() - r);
        }
    }
}

fn ring(f: &mut Frame, c: Vec2, r: f32, col: Rgb) {
    let pad = Vec2::splat(r + 4.);
    let (min, max) = (c - pad, c + pad);
    for y in (min.y as usize).max(TOP)..(max.y as usize).min(END) {
        for x in min.x as usize..(max.x as usize).min(W) {
            let d = c.distance(Vec2::new(x as f32, y as f32));
            ink(&mut f.pixels[y * W + x], col, (d - r).abs() - 1.25);
        }
    }
}

fn trail(f: &mut Frame, crop: Crop, track: &Track, col: Rgb, start: Option<(usize, Vec2)>) {
    // The resting position is only a visual reference. Even the first
    // departing detection at time zero joins it with a dashed segment.
    let mut last = None;
    for (i, xy) in track.iter().enumerate() {
        let Some(xy) = xy else { continue };
        let p = crop.map(*xy);
        if let Some((j, q)) = last {
            if i - j <= 3 {
                stroke(f, q, p, col, 2.5, i - j > 1)
            }
        } else if let Some((zero, origin)) = start {
            if (zero..=zero + 2).contains(&i) {
                stroke(f, origin, p, col, 2., true);
            }
        }
        last = Some((i, p));
    }
    for xy in track.iter().flatten() {
        let p = crop.map(*xy);
        stroke(f, p, p, col, 4., false);
    }
    if let Some(Some(p)) = track.last() {
        ring(f, crop.map(*p), 10., col);
    }
}

fn panel(f: &mut Frame, font: &FontRef<'_>, id: &str, time: f64) {
    label(f, font, 24, 42, "Impact replay", 33., WHITE);
    label(f, font, 259, 40, &format!("SHOT  {id}"), 22., MINT);
    label(f, font, 611, 40, "From ball departure", 21., GREY);
    label(
        f,
        font,
        855,
        42,
        &format!("{:+.2} ms", 1000. * time),
        27.,
        WHITE,
    );
    for (x, c, s) in [
        (24, BLUE, "Clubhead"),
        (210, WHITE, "Ball"),
        (333, MINT, "Start"),
    ] {
        f.rect(x, 544, 24, 5, c);
        label(f, font, x + 35, 553, s, 24., WHITE);
    }
    for x in [474, 488, 502] {
        f.rect(x, 545, 9, 3, GREY);
    }
    label(f, font, 522, 553, "Gap", 24., WHITE);
    label(f, font, 763, 553, "1× LEAD   /   240 FPS", 22., GREY);
}

pub(super) fn video(
    out: &Path,
    font: &[u8],
    id: &str,
    w: &Window,
    club: &Track,
    ball: &Track,
) -> Result<(), String> {
    let font = FontRef::try_from_slice(font).map_err(|_| "invalid replay font")?;
    let n = w.times.len();
    let zero = w
        .times
        .iter()
        .position(|t| *t == 0.)
        .ok_or("missing departure time")?;
    let valid =
        |[x, y]: [f64; 2]| (0.0..WIDTH as f64).contains(&x) && (0.0..HEIGHT as f64).contains(&y);
    let [x, y, d] = w.address;
    if zero < BEFORE
        || zero + AFTER >= n
        || n.checked_mul(WIDTH * HEIGHT) != Some(w.frames.len())
        || !w.times.iter().all(|t| t.is_finite())
        || w.times.windows(2).any(|t| t[1] <= t[0])
        || !valid([x, y])
        || !(1.0..=HEIGHT as f64).contains(&d)
        || [club, ball]
            .iter()
            .any(|t| t.len() != n || !t.iter().flatten().copied().all(valid))
    {
        return Err("invalid Main replay window or track".into());
    }
    let crop = Crop::new(w.address);
    let origin = crop.map([x, y]);
    let start = zero - BEFORE;
    let temp = tempfile::NamedTempFile::new_in(out.parent().ok_or("missing output directory")?)
        .map_err(|e| e.to_string())?;
    let mut enc = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-video_size",
            &format!("{W}x{H}"),
            "-framerate",
            "4",
            "-i",
            "pipe:0",
            "-an",
            "-threads",
            "2",
            "-filter_threads",
            "1",
            "-vf",
            "fps=24,tpad=stop_mode=clone:stop_duration=1",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "14",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
        ])
        .arg(temp.path())
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("start FFmpeg: {e}"))?;
    let mut pipe = enc.stdin.take().ok_or("missing video pipe")?;
    let written = (start..=zero + AFTER).try_for_each(|i| {
        let offset = i * WIDTH * HEIGHT;
        let mut f = crop.frame(&w.frames[offset..offset + WIDTH * HEIGHT]);
        ring(&mut f, origin, d as f32 / 2. + 3., MINT);
        trail(&mut f, crop, &club[start..=i], BLUE, None);
        trail(
            &mut f,
            crop,
            &ball[start..=i],
            WHITE,
            Some((BEFORE, origin)),
        );
        panel(&mut f, &font, id, w.times[i]);
        pipe.write_all(f.pixels.as_flattened())
    });
    drop(pipe);
    let status = enc.wait().map_err(|e| e.to_string())?;
    written.map_err(|e| format!("write replay: {e}"))?;
    if !status.success() {
        return Err(format!("FFmpeg failed for shot {id}: {status}"));
    }
    temp.persist_noclobber(out).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crop_preserves_native_coordinates_at_the_sensor_edges() {
        let a = Crop::new([478.56, 502.66, 47.35]);
        assert_eq!(a.left, 0);
        assert_eq!(
            a.map([479., 503.]),
            Vec2::new(479., (TOP + END) as f32 / 2.)
        );
        let b = Crop::new([1912., 1070., 40.]);
        let mut raw = vec![0u8; WIDTH * HEIGHT];
        raw[WIDTH * HEIGHT - 1] = 97;
        let f = b.frame(&raw);
        assert_eq!(
            b.map([1919., 1079.]),
            Vec2::new((W - 1) as f32, (END - 1) as f32)
        );
        assert_eq!(f.pixels[END * W - 1], [97; 3]);
        assert_eq!(f.pixels[END * W], BG);
    }
    #[test]
    fn only_short_bracketed_gaps_receive_dashes() {
        let a = Some([100., 50.]);
        let b = Some([180., 50.]);
        let draw = |t: &Track| {
            let mut f = Frame::blank([W, H], BG);
            trail(&mut f, Crop { left: 0, top: 0 }, t, BLUE, None);
            let i = (TOP + 50) * W + 100;
            [f.pixels[i + 20], f.pixels[i + 28]]
        };
        assert_eq!(draw(&[a, b]), [BLUE, BLUE]);
        assert_eq!(draw(&[a, None, b]), [BLUE, BG]);
        assert_eq!(draw(&[a, None, None, b]), [BLUE, BG]);
        assert_eq!(draw(&[a, None, None, None, b]), [BG, BG]);
        assert_eq!(draw(&[a, None]), [BG, BG]);
        assert_eq!(draw(&[None, b]), [BG, BG]);
    }
}
