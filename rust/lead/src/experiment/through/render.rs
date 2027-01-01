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
const SIDE: usize = 860;
const SIDE_APPROACH: usize = 288;
const DIVIDER: usize = 8;
const PAIR_WIDTH: usize = SIDE * 2 + DIVIDER;
type Track = [Option<[f64; 2]>];

#[derive(Clone, Copy)]
struct Crop {
    left: usize,
    top: usize,
}

impl Crop {
    fn new(address: [f64; 3]) -> Self {
        Self::fixed(address, W, 432)
    }

    fn paired(address: [f64; 3]) -> Self {
        Self::fixed(address, SIDE, SIDE_APPROACH)
    }

    // Keep both the approaching club and the first fast ball exposures in
    // view. Neither the crop nor its scale depends on tracker output.
    fn fixed([x, y, _]: [f64; 3], width: usize, approach: usize) -> Self {
        Self {
            left: (x.round() as usize)
                .saturating_sub(approach)
                .min(WIDTH - width),
            top: (y.round() as usize)
                .saturating_sub((END - TOP) / 2)
                .min(HEIGHT - (END - TOP)),
        }
    }

    fn map(self, [x, y]: [f64; 2]) -> Vec2 {
        Vec2::new(
            x as f32 - self.left as f32,
            y as f32 - self.top as f32 + TOP as f32,
        )
    }

    fn frame(self, source: &[u8], width: usize) -> Frame {
        let mut f = Frame::blank([width, H], BG);
        for y in TOP..END {
            let i = (self.top + y - TOP) * WIDTH + self.left;
            for (p, &luma) in f.pixels[y * width..(y + 1) * width]
                .iter_mut()
                .zip(&source[i..i + width])
            {
                *p = [luma; 3];
            }
        }
        f
    }
}

pub(in crate::experiment) fn label(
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
                if (0..f.width as i32).contains(&i) && (0..f.height as i32).contains(&j) {
                    blend(
                        &mut f.pixels[j as usize * f.width + i as usize],
                        col,
                        a as f64,
                    )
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
        for x in min.x as usize..(max.x as usize).min(f.width) {
            let v = Vec2::new(x as f32, y as f32) - a;
            let d = v.dot(dir).clamp(0., len);
            if dashed && d % 16. >= 9. {
                continue;
            }
            ink(
                &mut f.pixels[y * f.width + x],
                col,
                (v - dir * d).length() - r,
            );
        }
    }
}

fn ring(f: &mut Frame, c: Vec2, r: f32, col: Rgb) {
    let pad = Vec2::splat(r + 4.);
    let (min, max) = (c - pad, c + pad);
    for y in (min.y as usize).max(TOP)..(max.y as usize).min(END) {
        for x in min.x as usize..(max.x as usize).min(f.width) {
            let d = c.distance(Vec2::new(x as f32, y as f32));
            ink(&mut f.pixels[y * f.width + x], col, (d - r).abs() - 1.25);
        }
    }
}

fn trail(f: &mut Frame, crop: Crop, track: &Track, col: Rgb, start: Option<Vec2>) {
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
        } else if let Some(origin) = start {
            if (BEFORE - 1..=BEFORE + 2).contains(&i) {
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
    label(f, font, 590, 40, "From marked departure", 21., GREY);
    label(
        f,
        font,
        855,
        42,
        &format!("{:+.2} ms", 1000. * time),
        27.,
        WHITE,
    );
    legend(f, font);
}

fn legend(f: &mut Frame, font: &FontRef<'_>) {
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
    let right = f.width - 261;
    label(f, font, right, 553, "1× LEAD   /   240 FPS", 22., GREY);
}

fn overlay(f: &mut Frame, crop: Crop, address: [f64; 3], club: &Track, ball: &Track) {
    let [x, y, d] = address;
    let origin = crop.map([x, y]);
    ring(f, origin, d as f32 / 2. + 3., MINT);
    trail(f, crop, club, BLUE, None);
    trail(f, crop, ball, WHITE, Some(origin));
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
    let crop = Crop::new(w.address);
    encode(out, id, w, &[club, ball], [W, H], |source, start, i| {
        let mut f = crop.frame(source, W);
        overlay(&mut f, crop, w.address, &club[start..=i], &ball[start..=i]);
        panel(&mut f, &font, id, w.times[i]);
        f
    })
}

// Render independently before joining. A trail leaving the previous crop
// must never spill into the updated view of the same camera exposure.
fn pair(source: &[u8], address: [f64; 3], tracks: [(&Track, &Track); 2]) -> Frame {
    let crop = Crop::paired(address);
    let base = crop.frame(source, SIDE);
    let mut out = Frame::blank([PAIR_WIDTH, H], BG);
    for (x, (club, ball)) in [0, SIDE + DIVIDER].into_iter().zip(tracks) {
        let mut f = base.clone();
        overlay(&mut f, crop, address, club, ball);
        out.paste(&f, x, 0);
    }
    out
}

pub(super) fn comparison(
    out: &Path,
    font: &[u8],
    id: &str,
    w: &Window,
    before: (&Track, &Track),
    after: (&Track, &Track),
) -> Result<(), String> {
    let font = FontRef::try_from_slice(font).map_err(|_| "invalid replay font")?;
    let tracks = [before.0, before.1, after.0, after.1];
    encode(out, id, w, &tracks, [PAIR_WIDTH, H], |source, start, i| {
        let panels = [before, after].map(|(club, ball)| (&club[start..=i], &ball[start..=i]));
        let mut f = pair(source, w.address, panels);
        label(&mut f, &font, 24, 42, "Previous", 36., WHITE);
        label(
            &mut f,
            &font,
            SIDE - 140,
            41,
            &format!("SHOT  {id}"),
            24.,
            GREY,
        );
        label(&mut f, &font, SIDE + DIVIDER + 24, 42, "Updated", 36., MINT);
        label(
            &mut f,
            &font,
            PAIR_WIDTH - 422,
            41,
            "From marked departure",
            23.,
            GREY,
        );
        label(
            &mut f,
            &font,
            PAIR_WIDTH - 158,
            42,
            &format!("{:+.2} ms", w.times[i] * 1000.),
            27.,
            WHITE,
        );
        legend(&mut f, &font);
        f
    })
}

pub(in crate::experiment) fn encode(
    out: &Path,
    id: &str,
    w: &Window,
    tracks: &[&Track],
    [width, height]: [usize; 2],
    frame: impl Fn(&[u8], usize, usize) -> Frame,
) -> Result<(), String> {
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
        || tracks
            .iter()
            .any(|t| t.len() != n || !t.iter().flatten().copied().all(valid))
    {
        return Err("invalid Main replay window or track".into());
    }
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
            &format!("{width}x{height}"),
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
        let f = frame(&w.frames[offset..offset + WIDTH * HEIGHT], start, i);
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
    fn comparison_uses_the_same_native_crop_and_leaves_room_for_departure() {
        let address = [664., 505., 45.];
        let crop = Crop::paired(address);
        assert_eq!(crop.map([664., 505.]).x, SIDE_APPROACH as f32);
        assert_eq!(Crop::paired([0., 0., 40.]).left, 0);
        assert_eq!(Crop::paired([1919., 1079., 40.]).left, WIDTH - SIDE);
        let mut raw = vec![0u8; WIDTH * HEIGHT];
        raw[(crop.top + 71) * WIDTH + crop.left + 15] = 203;
        let f = pair(&raw, address, [(&[], &[]), (&[], &[])]);
        assert_eq!(f.size(), [1728, 576]);
        assert_eq!(f.pixels[(TOP + 71) * PAIR_WIDTH + 15], [203; 3]);
        for row in f.pixels.chunks_exact(PAIR_WIDTH) {
            assert_eq!(&row[..SIDE], &row[SIDE + DIVIDER..]);
        }
    }
    #[test]
    fn both_crops_keep_fast_departure_and_approach_visible() {
        let address = [729., 552., 42.];
        for (crop, width) in [(Crop::new(address), W), (Crop::paired(address), SIDE)] {
            let head = crop.map([address[0] - 262., 578.]);
            let ball = crop.map([address[0] + 530., 432.]);
            for p in [head, ball] {
                assert!((24.0..width as f32 - 24.).contains(&p.x));
                assert!((TOP as f32 + 24.0..END as f32 - 24.).contains(&p.y));
            }
        }
    }
    #[test]
    fn comparison_joins_an_early_ball_with_dashes_on_both_sides() {
        let raw = vec![97; WIDTH * HEIGHT];
        let address = [650., 505., 45.];
        let mut early = [None; BEFORE];
        early[BEFORE - 1] = Some([750., 505.]);
        let f = pair(&raw, address, [(&[], &early), (&[], &early)]);
        for side in [0, SIDE + DIVIDER] {
            let x = side + SIDE_APPROACH;
            let i = ((TOP + END) / 2) * PAIR_WIDTH + x;
            assert_eq!(f.pixels[i + 52], WHITE);
            assert_eq!(f.pixels[i + 60], [97; 3]);
        }
    }
    #[test]
    fn comparison_clips_trails_to_their_own_panel() {
        let raw = vec![97; WIDTH * HEIGHT];
        let address = [650., 505., 45.];
        let crop = Crop::paired(address);
        let pt = |x| Some([(crop.left + x) as f64, (crop.top + 71) as f64]);
        let prior = [pt(SIDE - 16), pt(SIDE + 56)];
        let updated = [pt(120)];
        let f = pair(&raw, address, [(&prior, &[]), (&[], &updated)]);
        let pixel = |x| f.pixels[(TOP + 71) * PAIR_WIDTH + x];
        assert_eq!(pixel(SIDE - 2), BLUE);
        assert_eq!(pixel(SIDE + 1), BG);
        assert_eq!(pixel(SIDE + DIVIDER + 32), [97; 3]);
        assert_eq!(pixel(120), [97; 3]);
        assert_eq!(pixel(SIDE + DIVIDER + 120), WHITE);
    }
    #[test]
    fn crop_preserves_native_coordinates_at_the_sensor_edges() {
        let a = Crop::new([398.56, 502.66, 47.35]);
        assert_eq!(a.left, 0);
        assert_eq!(
            a.map([399., 503.]),
            Vec2::new(399., (TOP + END) as f32 / 2.)
        );
        let b = Crop::new([1912., 1070., 40.]);
        let mut raw = vec![0u8; WIDTH * HEIGHT];
        raw[WIDTH * HEIGHT - 1] = 97;
        let f = b.frame(&raw, W);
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
