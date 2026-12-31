//! Primitive antialiasing in screen coordinates. Only covered source pixels
//! are blended, leaving every other texel of each RTX frame untouched.
use super::*;
use crate::venue::media::blend;
fn paint(f: &mut Frame, a: P, b: P, r: f64, c: Rgb, alpha: f64) {
    let lo = (a.min(b) - P::splat(r + 1.)).max(P::ZERO);
    let hi = (a.max(b) + P::splat(r + 1.)).min(P::new(f.width as f64, f.height as f64));
    let d = b - a;
    let norm = d.length_squared().max(1e-12);
    for y in lo.y as usize..hi.y.ceil() as usize {
        for x in lo.x as usize..hi.x.ceil() as usize {
            let q = P::new(x as f64, y as f64) - a;
            let distance = (q - d * (q.dot(d) / norm).clamp(0., 1.)).length();
            if distance < r + 0.5 {
                blend(
                    &mut f.pixels[y * f.width + x],
                    c,
                    alpha * (r + 0.5 - distance).min(1.),
                )
            }
        }
    }
}
pub(super) fn dot(f: &mut Frame, center: P, r: f64, c: Rgb) {
    paint(f, center, center, r, c, 1.)
}
pub(crate) fn line(f: &mut Frame, path: &[P], width: f64, c: Rgb, alpha: f64) {
    for v in path.windows(2) {
        paint(f, v[0], v[1], width / 2., c, alpha)
    }
}
pub(super) fn segment(f: &mut Frame, path: &[P], width: f64, c: Rgb, alpha: f64) {
    line(f, path, width + 1.7, [6, 24, 39], 0.565);
    line(f, path, width, c, alpha);
}
pub(super) fn dashed(f: &mut Frame, [a, b]: [P; 2], width: f64, c: Rgb, dash: f64, gap: f64) {
    let span = a.distance(b);
    if span < 1e-5 {
        return;
    }
    let direction = (b - a) / span;
    let mut t = 0.;
    while t < span && t < 16_000. {
        line(
            f,
            &[a + t * direction, a + (t + dash).min(span) * direction],
            width,
            c,
            1.,
        );
        t += dash + gap;
    }
}
pub(super) fn plane_fill(f: &mut Frame, bounds: [P; 4]) {
    let crosses: Vec<_> = bounds.iter().zip(bounds.iter().cycle().skip(1)).collect();
    for y in 0..f.height {
        let mut x = [f64::INFINITY, f64::NEG_INFINITY];
        let row = y as f64;
        for &(a, b) in &crosses {
            if (a.y > row) != (b.y > row) {
                let u = a.x + (row - a.y) * (b.x - a.x) / (b.y - a.y);
                x = [x[0].min(u), x[1].max(u)];
            }
        }
        for i in x[0].ceil() as usize..(x[1].ceil() as usize).min(f.width) {
            blend(&mut f.pixels[y * f.width + i], GOLD, 24. / 255.);
        }
    }
}
// Small self-contained fallback for headless hosts lacking the system
// Avenir, DejaVu or Arial faces. The repertoire covers every review label.
fn glyph(c: char) -> [u8; 5] {
    match c.to_ascii_uppercase() {
        'A' => [14, 17, 17, 31, 17],
        'B' => [30, 17, 30, 17, 30],
        'C' => [15, 16, 16, 16, 15],
        'D' => [30, 17, 17, 17, 30],
        'E' => [31, 16, 30, 16, 31],
        'F' => [31, 16, 30, 16, 16],
        'G' => [15, 16, 19, 17, 15],
        'H' => [17, 17, 31, 17, 17],
        'I' => [14, 4, 4, 4, 14],
        'J' => [7, 2, 2, 18, 12],
        'K' => [17, 18, 28, 18, 17],
        'L' => [16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 17, 17],
        'N' => [17, 25, 21, 19, 17],
        'O' => [14, 17, 17, 17, 14],
        'P' => [30, 17, 30, 16, 16],
        'Q' => [14, 17, 17, 19, 15],
        'R' => [30, 17, 30, 18, 17],
        'S' => [15, 16, 14, 1, 30],
        'T' => [31, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 10, 4],
        'W' => [17, 17, 21, 21, 10],
        'X' => [17, 10, 4, 10, 17],
        'Y' => [17, 10, 4, 4, 4],
        'Z' => [31, 2, 4, 8, 31],
        '0' => [14, 17, 17, 17, 14],
        '1' => [4, 12, 4, 4, 14],
        '2' => [30, 1, 14, 16, 31],
        '3' => [30, 1, 14, 1, 30],
        '4' => [17, 17, 31, 1, 1],
        '5' => [31, 16, 30, 1, 30],
        '6' => [14, 16, 30, 17, 14],
        '7' => [31, 1, 2, 4, 4],
        '8' => [14, 17, 14, 17, 14],
        '9' => [14, 17, 15, 1, 14],
        '.' => [0, 0, 0, 0, 4],
        '-' | '−' => [0, 0, 31, 0, 0],
        '+' => [0, 4, 31, 4, 0],
        '°' => [14, 10, 14, 0, 0],
        '/' => [1, 2, 4, 8, 16],
        _ => [0; 5],
    }
}
#[derive(Clone, Copy)]
pub(super) enum Align {
    Left,
    Center,
    Right,
}
pub(super) struct Labels(pub Option<Fonts>);
impl Labels {
    pub fn write(
        &self,
        f: &mut Frame,
        (x, y): (usize, usize),
        text: &str,
        (size, bold, color): (u32, bool, Rgb),
        align: Align,
    ) {
        if let Some(font) = &self.0 {
            let style = (size, usize::from(bold), color);
            if !matches!(align, Align::Center) {
                font.write(f, (x, y), text, style, matches!(align, Align::Right));
                return;
            }
            let mut mask = Frame::blank(
                [
                    size as usize * (text.chars().count() + 2),
                    size as usize * 2,
                ],
                [0; 3],
            );
            font.write(
                &mut mask,
                (1, size as usize),
                text,
                (style.0, style.1, [255; 3]),
                false,
            );
            let width = mask
                .pixels
                .iter()
                .enumerate()
                .filter(|(_, p)| p[0] != 0)
                .map(|(i, _)| i % mask.width + 1)
                .max()
                .unwrap_or(0);
            for j in 0..mask.height {
                let row = y + j;
                if row < size as usize || row >= f.height + size as usize {
                    continue;
                }
                for i in 0..width {
                    let u = x + i;
                    if u < width / 2 || u >= f.width + width / 2 {
                        continue;
                    }
                    let a = mask.pixels[j * mask.width + i][0];
                    if a != 0 {
                        blend(
                            &mut f.pixels[(row - size as usize) * f.width + u - width / 2],
                            color,
                            a as f64 / 255.,
                        )
                    }
                }
            }
        } else {
            let step = (size as usize / 9).max(1);
            let width = text.chars().count() * step * 6;
            let left = x.saturating_sub(match align {
                Align::Left => 0,
                Align::Center => width / 2,
                Align::Right => width,
            });
            let top = y.saturating_sub(5 * step / 2);
            for (i, c) in text.chars().enumerate() {
                for (j, bits) in glyph(c).into_iter().enumerate() {
                    for k in 0..5 {
                        if bits & (16 >> k) != 0 {
                            f.rect(left + (6 * i + k) * step, top + j * step, step, step, color)
                        }
                    }
                }
            }
        }
    }
}
