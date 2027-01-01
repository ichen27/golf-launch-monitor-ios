//! The grid is on the reference plane. All marker positions stay in pixels.
//! Fitted world angles belong in the panel, never drawn as pixel slopes.
use super::{paint::Brush, Input, Result, Segment};
use crate::experiment::through::render::{encode, label};
use ab_glyph::{Font, FontRef, ScaleFont};
use glam::Vec2 as V;
use lead::{
    camera::Camera,
    camera_main::{HEIGHT, WIDTH},
    field::Window,
    venue::media::{Frame, Rgb, BG, GREY, MINT, WHITE},
};
use serde::Deserialize;
use serde_json::Value;
use std::path::Path;
const W: usize = 1600;
const H: usize = 900;
const LEFT: usize = 1152;
const TOP: usize = 88;
const VIEW: usize = 724;
const PANEL: Rgb = [19, 33, 42];
const MUTED: Rgb = [151, 174, 185];
const RULE: Rgb = [53, 73, 84];
const BLUE: Rgb = [73, 179, 255];
const GOLD: Rgb = [255, 199, 96];
const PEACH: Rgb = [255, 153, 128];

#[derive(Deserialize)]
struct Values {
    time_ms: Option<f64>,
    club_mph: Option<f64>,
    ball_mph: Option<f64>,
    club_series_mph: Vec<Option<f64>>,
    ball_series_mph: Vec<Option<f64>>,
    attack_deg: Option<f64>,
    path_deg: Option<f64>,
    face_deg: Option<f64>,
    launch_deg: Option<f64>,
    shaft_frame: Option<usize>,
    shaft_series_deg: Vec<Option<f64>>,
    shaft_px: Vec<Option<Segment>>,
    estimate_mm: Option<[f64; 2]>,
}

#[derive(Clone, Copy)]
struct Crop {
    x: usize,
    y: usize,
}
impl Crop {
    fn new([x, y, _]: [f64; 3]) -> Self {
        Self {
            x: (x.round() as usize).saturating_sub(460).min(WIDTH - LEFT),
            y: (y.round() as usize).saturating_sub(435).min(HEIGHT - VIEW),
        }
    }
    fn map(self, [x, y]: [f64; 2]) -> V {
        V::new(x as f32 - self.x as f32, y as f32 - self.y as f32)
    }
    fn copy(self, src: &[u8]) -> Frame {
        let mut f = Frame::blank([LEFT, VIEW], BG);
        for (y, row) in f.pixels.chunks_exact_mut(LEFT).enumerate() {
            let first = (self.y + y) * WIDTH + self.x;
            for (p, &l) in row.iter_mut().zip(&src[first..first + LEFT]) {
                *p = [l; 3];
            }
        }
        f
    }
}

fn ground(f: &mut Frame, cam: &Camera, crop: Crop, font: &FontRef<'_>) {
    let project = |x, y| {
        let [u, v, _] = cam.project([x, y, -0.021335]);
        crop.map([u, v])
    };
    let mut b = Brush(f);
    for i in -8..=10 {
        let x = i as f64 / 10.;
        b.line(project(x, -0.4), project(x, 0.3), 1.5, MINT, 0.19);
    }
    for i in -4..=3 {
        let y = i as f64 / 10.;
        if i != 0 {
            b.line(project(-0.8, y), project(1., y), 1.5, MINT, 0.19);
        }
    }
    // Projected X direction, parallel to the calibrated mat axis. A positive
    // face or path reading points to the golfer's right of this reference.
    let center = project(0., 0.);
    let dir = (project(0.1, 0.) - center).normalize_or_zero();
    let start = center - dir * (center.x - 23.);
    let tip = center + dir * (LEFT as f32 - center.x - 26.);
    b.dash(start, tip, 2.5, 31., MINT);
    for s in [-1., 1.] {
        b.mark(tip, tip - 17. * dir + s * dir.perp() * 9., 3.5, MINT);
    }
    let y = (tip.y as usize + 19).min(VIEW - 44);
    f.rect(LEFT - 194, y, 174, 38, BG);
    label(f, font, LEFT - 181, y + 27, "STRAIGHT  0°", 24., MINT);
}

fn trail(
    b: &mut Brush<'_>,
    crop: Crop,
    track: &[Option<[f64; 2]>],
    color: Rgb,
    origin: Option<V>,
    current: usize,
) {
    let mut prev = None;
    for (i, p) in track.iter().enumerate() {
        let Some(p) = p else {
            continue;
        };
        let p = crop.map(*p);
        if let Some((j, last)) = prev {
            if i == j + 1 {
                b.mark(last, p, 3.8, color);
            } else if i <= j + 3 {
                b.dash(last, p, 3., 17., color);
            }
        } else if let Some(q) = origin {
            if q.distance(p) > 12. {
                b.dash(q, p, 3., 17., color);
            }
        }
        prev = Some((i, p));
    }
    for p in track.iter().flatten() {
        b.dot(crop.map(*p), 4.6, color);
    }
    if let Some(Some(p)) = track.get(current) {
        b.ring(crop.map(*p), 13., color);
    }
}

fn right(f: &mut Frame, font: &FontRef<'_>, x: usize, y: usize, s: &str, sz: f32, col: Rgb) {
    let scale = font.as_scaled(sz);
    let width: f32 = s.chars().map(|c| scale.h_advance(scale.glyph_id(c))).sum();
    label(
        f,
        font,
        x.saturating_sub(width.ceil() as usize),
        y,
        s,
        sz,
        col,
    );
}

fn strike(f: &mut Frame, font: &FontRef<'_>, mm: Option<[f64; 2]>, show: bool) {
    label(f, font, 1186, 626, "STRIKE ESTIMATE", 23., MINT);
    right(f, font, 1566, 626, "mm", 22., MUTED);
    let center = V::new(1376., 742.);
    // The crosshair has no assumed face boundary. Expand symmetrically
    // for large misses rather than clipping a strike to a club template.
    let scale = mm.map_or(2., |[x, y]| {
        2_f32.min(112. / x.abs() as f32).min(65. / y.abs() as f32)
    });
    let mut b = Brush(f);
    for r in [10., 20., 30.] {
        for s in [-1., 1.] {
            let p = center + V::X * s * r * scale;
            b.line(p - V::Y * 6., p + V::Y * 6., 2., MUTED, 0.6);
            let q = center + V::Y * s * r * scale;
            b.line(q - V::X * 6., q + V::X * 6., 2., MUTED, 0.6);
        }
    }
    for d in [V::X * 117., V::Y * 68.] {
        b.line(center - d, center + d, 1.5, MUTED, 0.85);
    }
    b.ring(center, 5., MUTED);
    if let Some([toe, high]) = mm.filter(|_| show) {
        b.dot(center + V::new(toe as f32, -high as f32) * scale, 9., MINT);
    }
    for (x, y, s) in [
        (1188, 749, "HEEL"),
        (1510, 749, "TOE"),
        (1350, 663, "HIGH"),
        (1353, 837, "LOW"),
    ] {
        label(f, font, x, y, s, 19., MUTED);
    }
    let offset = |v: f64, neg: &str, pos: &str| {
        if v.abs() < 0.5 {
            "Center".into()
        } else {
            format!("{:.0} {}", v.abs(), if v < 0. { neg } else { pos })
        }
    };
    let caption = match (show, mm) {
        (true, Some([x, y])) => format!(
            "{}    /    {}",
            offset(x, "heel", "toe"),
            offset(y, "low", "high")
        ),
        (true, None) => "No supported estimate".to_owned(),
        (false, _) => "Waiting for contact".to_owned(),
    };
    label(f, font, 1186, 875, &caption, 27., WHITE);
}

#[derive(Debug, PartialEq)]
enum Phase {
    Approach,
    Impact,
    Flight,
    Review,
}
fn stage(ms: f64, i: usize) -> Phase {
    if i == 21 {
        Phase::Review
    } else if ms < 0. {
        Phase::Approach
    } else if ms < 4.17 {
        Phase::Impact
    } else {
        Phase::Flight
    }
}
fn speed(v: Option<f64>) -> String {
    v.map_or_else(|| "—".to_owned(), |x| format!("{x:.1}"))
}
fn angle(v: Option<f64>, signed: bool, coarse: bool) -> String {
    let Some(v) = v else { return "—".to_owned() };
    if coarse {
        if v == 0. {
            "0°".into()
        } else {
            format!("{v:+.0}°")
        }
    } else if signed && v.abs() >= 0.05 {
        format!("{v:+.1}°")
    } else {
        format!("{:.1}°", v.abs())
    }
}

fn panel(f: &mut Frame, font: &FontRef<'_>, m: &Values, i: usize, phase: &Phase) {
    let reveal = *phase != Phase::Approach;
    let summary = *phase == Phase::Review;
    let launched = reveal && (summary || m.ball_series_mph[..=i].iter().any(Option::is_some));
    let end = summary || (launched && m.ball_series_mph[i..].iter().all(Option::is_none));
    let club = if reveal {
        m.club_mph
    } else {
        m.club_series_mph[i]
    };
    let ball = if end {
        m.ball_mph
    } else if reveal {
        m.ball_series_mph[i]
    } else {
        None
    };
    let shaft = m.shaft_series_deg[i];
    let limited = m.face_deg.is_some_and(|v| v.abs() == 16.);
    let short = |v: &[Option<f64>]| v.iter().flatten().count() == 3;
    f.rect(LEFT, 0, W - LEFT, H, PANEL);
    f.rect(LEFT, 0, 1, H, RULE);
    label(f, font, 1186, 54, "SPEED", 24., MINT);
    right(f, font, 1566, 54, "mph", 23., MUTED);
    if reveal && (short(&m.club_series_mph) || (launched && short(&m.ball_series_mph))) {
        label(f, font, 1300, 54, "Short fit", 22., PEACH);
    }
    for (x, c, val, name) in [
        (
            1186,
            BLUE,
            club,
            if reveal { "Club at impact" } else { "Club" },
        ),
        (
            1394,
            WHITE,
            ball,
            if end { "Ball at launch" } else { "Ball" },
        ),
    ] {
        label(f, font, x, 127, &speed(val), 65., c);
        label(f, font, x, 163, name, 23., GREY);
    }
    f.rect(1186, 192, 380, 2, RULE);
    label(f, font, 1186, 236, "ANGLES", 23., MINT);
    right(f, font, 1566, 236, "+ right / up", 21., MUTED);
    let rows = [
        (
            if summary {
                "Shaft near impact"
            } else {
                "Shaft"
            },
            "2D",
            shaft,
            GOLD,
        ),
        ("Angle of attack", "", m.attack_deg.filter(|_| reveal), BLUE),
        ("Swing path", "", m.path_deg.filter(|_| reveal), BLUE),
        (
            "Face angle",
            if reveal && limited {
                "fit limit"
            } else {
                "8° steps"
            },
            m.face_deg.filter(|_| reveal),
            PEACH,
        ),
        ("Launch angle", "", m.launch_deg.filter(|_| launched), WHITE),
    ];
    for (n, (name, tag, v, c)) in rows.iter().enumerate() {
        let y = 292 + n * 56;
        label(f, font, 1186, y, name, 27., GREY);
        if !tag.is_empty() {
            label(
                f,
                font,
                if n == 0 && summary {
                    1410
                } else if n == 0 {
                    1262
                } else {
                    1328
                },
                y,
                tag,
                20.,
                if n == 3 && reveal && limited {
                    PEACH
                } else {
                    MUTED
                },
            );
        }
        right(f, font, 1566, y, &angle(*v, n != 0, n == 3), 32., *c);
    }
    if summary && m.ball_mph.is_none() {
        label(f, font, 1186, 557, "Launch fit unavailable", 21., PEACH);
    }
    f.rect(1186, 579, 380, 2, RULE);
    strike(f, font, m.estimate_mm, reveal);
}

pub(super) fn video(
    out: &Path,
    font: &FontRef<'_>,
    id: &str,
    w: &Window,
    tracks: &Input,
    cam: &Camera,
    metrics: &Value,
) -> Result<()> {
    let m: Values = serde_json::from_value(metrics.clone())?;
    let crop = Crop::new(w.address);
    let [x, y, d] = w.address;
    let center = crop.map([x, y]);
    let head = &tracks.club_px;
    let ball = &tracks.ball_px;
    encode(out, id, w, &[head, ball], [W, H], |src, start, i| {
        let offset = |j: usize| w.times[j] * 1000. - m.time_ms.unwrap_or_default();
        let phase = stage(offset(i), i);
        // Use an actual sensor exposure in the final hold. The rings and
        // shaft return to that frame while the full trajectories stay visible.
        let frame = if phase == Phase::Review {
            m.shaft_frame.unwrap_or_else(|| {
                (start..i)
                    .min_by(|&a, &b| offset(a).abs().total_cmp(&offset(b).abs()))
                    .unwrap_or(12)
            })
        } else {
            i
        };
        let ms = offset(frame);
        let src = if frame == i {
            src
        } else {
            &w.frames[frame * WIDTH * HEIGHT..(frame + 1) * WIDTH * HEIGHT]
        };
        let mut view = crop.copy(src);
        ground(&mut view, cam, crop, font);
        let mut b = Brush(&mut view);
        b.ring(center, d as f32 * 0.5 + 3., MINT);
        if let Some([bottom, top]) = m.shaft_px[frame] {
            let (a, z) = (crop.map(bottom), crop.map(top));
            b.mark(a, z, 3.4, GOLD);
            b.dot(a, 4.5, GOLD);
            b.dot(z, 4.5, GOLD);
        }
        trail(&mut b, crop, &head[start..=i], BLUE, None, frame - start);
        trail(
            &mut b,
            crop,
            &ball[start..=i],
            WHITE,
            Some(center),
            frame - start,
        );
        let mut f = Frame::blank([W, H], BG);
        f.paste(&view, 0, TOP);
        label(&mut f, font, 32, 56, "DIMPLE", 32., MINT);
        f.rect(176, 26, 2, 36, RULE);
        label(&mut f, font, 209, 56, &format!("Swing {id}"), 35., WHITE);
        label(&mut f, font, 404, 55, "1× LEAD   /   240 FPS", 22., MUTED);
        let name = match phase {
            Phase::Approach => "APPROACH",
            Phase::Impact => "IMPACT",
            Phase::Flight => "DEPARTURE",
            Phase::Review => "IMPACT REVIEW",
        };
        right(&mut f, font, 915, 54, name, 23., MINT);
        right(&mut f, font, 1119, 56, &format!("{ms:+.1} ms"), 31., WHITE);
        f.rect(0, TOP + VIEW, LEFT, 4, RULE);
        f.rect(0, TOP + VIEW, LEFT * (i - start + 1) / 16, 4, MINT);
        for (x, c, name) in [
            (34, BLUE, "Clubhead"),
            (221, WHITE, "Ball"),
            (342, GOLD, "Shaft"),
            (475, MINT, "Address"),
        ] {
            f.rect(x, 855, 26, 5, c);
            label(&mut f, font, x + 38, 866, name, 24., GREY);
        }
        right(
            &mut f,
            font,
            1120,
            850,
            "Replay estimates   /   Ground guide",
            21.,
            GREY,
        );
        let timing = if m.time_ms.is_some() {
            "0 ms = estimated contact"
        } else {
            "0 ms = marked departure"
        };
        right(&mut f, font, 1120, 879, timing, 21., MUTED);
        panel(&mut f, font, &m, frame, &phase);
        f
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_and_signs() {
        assert_eq!(stage(-0.1, 10), Phase::Approach);
        assert_eq!(stage(0., 11), Phase::Impact);
        assert_eq!(stage(4.2, 12), Phase::Flight);
        assert_eq!(stage(25., 19), Phase::Flight);
        assert_eq!(stage(37., 21), Phase::Review);
        assert_eq!(angle(Some(-0.01), true, false), "0.0°");
        assert_eq!(angle(Some(-8.), true, true), "-8°");
        assert_eq!(speed(None), "—");
    }
    #[test]
    fn crop_keeps_native_scale() {
        let c = Crop::new([714., 545., 40.]);
        assert_eq!(c.map([714., 545.]), V::new(460., 435.));
        assert_eq!(c.map([714. + 610., 545. - 201.]), V::new(1070., 234.));
    }
}
