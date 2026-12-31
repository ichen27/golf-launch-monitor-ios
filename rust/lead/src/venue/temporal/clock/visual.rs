use super::*;
use crate::zones::locate;
use std::f64::consts::PI;
const AREA: usize = SIDE * SIDE;
pub(super) struct Reference<'a> {
    pub point: P,
    pub radius: f64,
    image: &'a [u8; SIZE],
}
#[derive(Clone)]
pub(super) struct Observation {
    pub present: bool,
    pub paths: Vec<P>,
    pub edge: f64,
}
#[derive(Default)]
struct Part {
    n: usize,
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
    sx: usize,
    sy: usize,
}
impl Part {
    fn center(&self) -> P {
        P::new(self.sx as f64, self.sy as f64) / self.n as f64
    }
    fn compact(&self, r: f64) -> bool {
        let (w, h) = (
            (1 + self.right - self.left) as f64,
            (1 + self.bottom - self.top) as f64,
        );
        w.min(h) >= r
            && w.max(h) <= 4. * r
            && (0.52..=1.9).contains(&(w / h))
            && self.n as f64 >= 0.42 * w * h
            && (0.35..=3.5).contains(&(self.n as f64 / (PI * r * r)))
    }
}
// Four-connected flood fill, preserving row-major object order.
fn component(mask: &mut [bool], width: usize, start: usize) -> Part {
    let mut stack = vec![start];
    mask[start] = false;
    let mut part = Part {
        left: width,
        top: mask.len() / width,
        ..Default::default()
    };
    while let Some(i) = stack.pop() {
        let (x, y) = (i % width, i / width);
        part.left = part.left.min(x);
        part.right = part.right.max(x);
        part.top = part.top.min(y);
        part.bottom = part.bottom.max(y);
        part.sx += x;
        part.sy += y;
        part.n += 1;
        for j in [
            i.saturating_sub(width),
            i + width,
            if x == 0 { i } else { i - 1 },
            if x + 1 == width { i } else { i + 1 },
        ] {
            if j < mask.len() && mask[j] {
                mask[j] = false;
                stack.push(j)
            }
        }
    }
    part
}
pub(super) fn reference<'a>(
    rgb: &'a [[u8; SIZE]],
    trigger: usize,
    address: Option<P>,
) -> Result<Option<Reference<'a>>> {
    let mut points = vec![];
    let steps = trigger.min(8) - 1;
    for k in 0..=steps {
        let i = k * (trigger - 1) / steps;
        let (quality, x, y, r) = locate(&rgb[i])?;
        let p = P::new(x as f64, y as f64);
        if quality >= 0.13 && address.is_none_or(|a| p.distance(a) <= 2. * r as f64) {
            points.push((p, quality, r, i))
        }
    }
    let votes = |p: P| points.iter().filter(|q| p.distance(q.0) <= 3.).count();
    let support = points.iter().map(|q| votes(q.0)).max().unwrap_or(0);
    if support < 2 {
        return Ok(None);
    }
    let mut matched = points.iter().filter(|q| votes(q.0) == support);
    let contrast = matched.clone().map(|p| p.1).fold(0., f64::max);
    let &(p, _, radius, index) = matched.find(|q| q.1 >= 0.85 * contrast).unwrap();
    let image = &rgb[index];
    let mut red = [0u8; 625];
    let mut sum = 0.;
    for (i, v) in red.iter_mut().enumerate() {
        let x = i % 25;
        let y = i / 25;
        *v = image[3 * ((p.y as usize + y - 12) * SIDE + p.x as usize + x - 12)];
        if (10..15).contains(&x) && (10..15).contains(&y) {
            sum += f64::from(*v)
        }
    }
    let mut values = red;
    let floor = f64::from(*values.select_nth_unstable(312).1);
    let diff = sum / 25. - floor;
    let mut mask = red.map(|v| f64::from(v) > floor + 0.42 * diff);
    if diff < 35. || !mask[312] {
        return Ok(None);
    }
    let body = component(&mut mask, 25, 312);
    let ratio = body.n as f64 / (PI * (radius * radius) as f64);
    if !(0.3 < ratio && ratio < 6.) {
        return Ok(None);
    }
    let center = p + body.center() - P::splat(12.);
    Ok(Some(Reference {
        point: P::new(center.x.round_ties_even(), center.y.round_ties_even()),
        radius: (body.n as f64 / PI).sqrt().round_ties_even(),
        image,
    }))
}
fn reflected(i: isize) -> usize {
    if i < 0 {
        (-i - 1) as usize
    } else if i >= SIDE as isize {
        2 * SIDE - 1 - i as usize
    } else {
        i as usize
    }
}
// The original width-five box filter stores its vertical pass as f32.
fn edge(mask: &[u8], radial: &[f64], r: f64) -> f64 {
    let mut near = vec![];
    let mut lines = [0u8; SIDE];
    let mut row = [0f32; SIDE + 4];
    for y in 0..SIDE {
        if y == 0 {
            for d in -2..=2 {
                for (v, m) in lines.iter_mut().zip(&mask[reflected(d) * SIDE..]) {
                    *v += m
                }
            }
        } else {
            let upper = reflected(y as isize - 3) * SIDE;
            let lower = reflected(y as isize + 2) * SIDE;
            for (x, v) in lines.iter_mut().enumerate() {
                *v = *v - mask[upper + x] + mask[lower + x]
            }
        }
        if lines.iter().all(|&v| v < 4) {
            continue;
        }
        for (x, v) in row.iter_mut().enumerate() {
            *v = f32::from(lines[reflected(x as isize - 2)]) / 5.
        }
        for (x, values) in row.windows(5).enumerate() {
            if (values.iter().map(|&v| f64::from(v)).sum::<f64>() / 5.) as f32 > 0.68 {
                near.push(radial[y * SIDE + x])
            }
        }
    }
    let k = (0.40 * r * r).round_ties_even() as usize;
    if near.len() > 2 * k {
        near.select_nth_unstable_by(k, f64::total_cmp).1.sqrt()
    } else {
        f64::INFINITY
    }
}
pub(super) fn observe(
    frames: &[[u8; SIZE]],
    reference: &Reference<'_>,
) -> Option<Vec<Observation>> {
    let bg = reference.image.as_chunks::<3>().0;
    let r = reference.radius;
    let radial = (0..AREA)
        .map(|i| P::new((i % SIDE) as f64, (i / SIDE) as f64).distance_squared(reference.point))
        .collect::<Vec<_>>();
    let core = (0.8 * r).powi(2);
    let outer = (1.2 * r).powi(2);
    let mut n = 0.;
    let mut color = [0.; 3];
    for (&d, p) in radial.iter().zip(bg) {
        if d <= core {
            n += 1.;
            for (v, &q) in color.iter_mut().zip(p) {
                *v += f64::from(q)
            }
        }
    }
    let [cr, cg, cb] = color.map(|v| v / n);
    let mut mask = vec![false; AREA];
    let mut moving = vec![0; AREA];
    let mut out: Vec<Observation> = vec![];
    for (i, frame) in frames.iter().enumerate() {
        if i > 0 && frame == &frames[i - 1] {
            out.push(out[i - 1].clone());
            continue;
        }
        let (mut total, mut same, mut altered) = (0, 0., 0.);
        for (j, pixel) in frame.as_chunks::<3>().0.iter().enumerate() {
            let changed = (0..3).any(|k| pixel[k].abs_diff(bg[j][k]) > 38);
            total += usize::from(changed);
            let [red, green, blue] = pixel.map(f64::from);
            let ball = red > 80f64.max(0.58 * cr)
                && green - red < 35.
                && (red - blue - (cr - cb)).abs() < 85.
                && (red - green - (cr - cg)).abs() < 85.;
            if radial[j] <= core {
                same += u8::from(ball) as f64;
                altered += u8::from(changed) as f64
            }
            let away = changed && radial[j] > outer;
            mask[j] = away && ball;
            moving[j] = u8::from(away && green - red < 22.);
        }
        if total > AREA / 4 {
            return None;
        }
        let mut paths = vec![];
        for k in 0..AREA {
            if mask[k] {
                let body = component(&mut mask, SIDE, k);
                if body.compact(r) {
                    paths.push(body.center())
                }
            }
        }
        out.push(Observation {
            present: same / n > 0.62 && altered / n < 0.78,
            paths,
            edge: edge(&moving, &radial, r),
        });
    }
    Some(out)
}
