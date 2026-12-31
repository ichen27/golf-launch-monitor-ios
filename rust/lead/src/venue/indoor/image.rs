//! Deterministic address candidates and radial RGB measurements.
use super::*;
use motion::Frame;
use std::array::from_fn;
pub type Spot = [f64; 3];
pub const BASIC: usize = 61;
pub const FULL: usize = 116;
fn mirror(v: i64, n: usize, repeat: bool) -> usize {
    let t = n as i64;
    let period = 2 * (t - i64::from(!repeat));
    let k = v.rem_euclid(period);
    if k < t {
        k as usize
    } else {
        (period - k - i64::from(repeat)) as usize
    }
}
// OpenCV-compatible linear interpolation on the 1/32-pixel table, with
// reflected edge pixels and integer accumulation before the byte rounding.
pub(super) fn sample(f: &Frame, [x, y, r]: Spot, radius: f64, angle: f64) -> [f64; 3] {
    let (s, c) = angle.sin_cos();
    let [u, v] = [x + c * r * radius, y + s * r * radius]
        .map(|v| ((v as f32 * 32.).round_ties_even()) as i64);
    let (a, b) = (u.rem_euclid(32), v.rem_euclid(32));
    let mut values = [0_i64; 3];
    for (dy, wy) in [(0, 32 - b), (1, b)] {
        for (dx, wx) in [(0, 32 - a), (1, a)] {
            let pixel = f.rgb(
                mirror(u.div_euclid(32) + dx, f.width, true),
                mirror(v.div_euclid(32) + dy, f.height, true),
            );
            for (v, p) in values.iter_mut().zip(pixel) {
                *v += wx * wy * i64::from(p)
            }
        }
    }
    values.map(|n| ((n + 512) >> 10) as f64)
}
pub(super) fn smooth(input: &[f32], w: usize, sigma: f64, size: Option<usize>) -> Vec<f32> {
    let h = input.len() / w;
    let half = size.unwrap_or_else(|| ((8. * sigma + 1.).round_ties_even() as usize) | 1) / 2;
    let mut k = (0..=half)
        .map(|i| (-0.5 * (i as f64 / sigma).powi(2)).exp())
        .collect::<Vec<_>>();
    let norm = 2. * k.iter().sum::<f64>() - 1.;
    for a in &mut k {
        *a /= norm
    }
    if half == 1 {
        k[1] = (256. * k[1]).round_ties_even() / 256.;
        k[0] = 1. - 2. * k[1];
    }
    let mut tmp = vec![0_f32; w * h];
    let mut out = vec![0_f32; w * h];
    for (src, dst) in input.chunks_exact(w).zip(tmp.chunks_exact_mut(w)) {
        for (v, &x) in dst.iter_mut().zip(src) {
            *v = x * k[0] as f32
        }
        for (i, &a) in k.iter().enumerate().skip(1) {
            for (x, v) in dst.iter_mut().take(i.min(w)).enumerate() {
                *v += (src[mirror(x as i64 - i as i64, w, false)]
                    + src[mirror((x + i) as i64, w, false)])
                    * a as f32
            }
            if i * 2 < w {
                for ((v, &l), &r) in dst[i..w - i].iter_mut().zip(src).zip(&src[2 * i..]) {
                    *v += (l + r) * a as f32
                }
            }
            for (x, v) in dst.iter_mut().enumerate().skip(w.saturating_sub(i).max(i)) {
                *v += (src[x - i] + src[mirror((x + i) as i64, w, false)]) * a as f32
            }
        }
    }
    for (y, dst) in out.chunks_exact_mut(w).enumerate() {
        for (v, &x) in dst.iter_mut().zip(&tmp[y * w..]) {
            *v = x * k[0] as f32
        }
        for (i, &a) in k.iter().enumerate().skip(1) {
            let b = w * mirror(y as i64 - i as i64, h, false);
            let c = w * mirror((y + i) as i64, h, false);
            for ((v, &l), &r) in dst.iter_mut().zip(&tmp[b..]).zip(&tmp[c..]) {
                *v += (l + r) * a as f32
            }
        }
    }
    out
}
fn brightness(p: [f64; 3], weight: [f32; 3]) -> f64 {
    (p[0] as f32 * weight[0] + p[1] as f32 * weight[1] + p[2] as f32 * weight[2]) as f64
}
pub fn proposals(f: &Frame) -> Result<Vec<Spot>> {
    f.validate(3)?;
    let (w, h) = (f.width, f.height);
    if w.min(h) < 40 {
        return Err("expected RGB image with room for a ball".into());
    }
    let field = f
        .bytes
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| brightness(p.map(f64::from), [0.54, 0.35, 0.11]) as f32)
        .collect::<Vec<_>>();
    let mut best = vec![(f32::NEG_INFINITY, 0.); w * h];
    for scale in [3.5, 5.5, 8.5, 12.] {
        let local = smooth(&field, w, scale * 0.42, None);
        let broad = smooth(&field, w, scale * 1.1, None);
        for (v, (a, b)) in best.iter_mut().zip(local.into_iter().zip(broad)) {
            if a - b > v.0 {
                *v = (a - b, scale)
            }
        }
    }
    let mut hits = vec![];
    for y in 12..h - 12 {
        for x in 12..w - 12 {
            let (s, r) = best[y * w + x];
            if s >= 6.
                && (y - 5..=y + 5)
                    .all(|j| best[j * w + x - 5..=j * w + x + 5].iter().all(|v| v.0 <= s))
            {
                hits.push((s, [x as f64, y as f64, r]))
            }
        }
    }
    hits.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(hits.into_iter().take(72).map(|p| p.1).collect())
}
pub fn caps(f: &Frame, view: &str, orange: bool) -> Result<Vec<Spot>> {
    f.validate(3)?;
    let (w, h) = (f.width, f.height);
    let (lo, hi) = match view {
        "behind" => (5, 25),
        "trail" => (6, 40),
        "lead" => (7, 90),
        _ => return Err("unknown view".into()),
    };
    if w.min(h) < 2 {
        return Err("image too small".into());
    }
    let field = f
        .bytes
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&p| {
            let [r, g, b] = p.map(f32::from);
            if orange {
                (r - (0.7 * g + 0.3 * b).round_ties_even()).max(0.)
            } else {
                (0.55 * r + 0.45 * g).round_ties_even()
            }
        })
        .collect::<Vec<_>>();
    let field = smooth(&field, w, if orange { 0.6 } else { 0.65 }, Some(3));
    let mut spots = vec![];
    for &cut in if orange {
        &[54., 84., 114.][..]
    } else {
        &[232., 211., 185., 153., 120.][..]
    } {
        let mask = field.iter().map(|&v| v.round() > cut).collect();
        for b in motion::components(mask, w, usize::MAX, true) {
            let [x, y] = b.start;
            let [a, d] = b.size;
            let (l, t) = (a as f64, d as f64);
            let u = x as f64 + (l - 1.) / 2.;
            if orange {
                if (6..=36).contains(&a)
                    && (0.23 * l..=1.55 * l).contains(&t)
                    && b.n as f64 > 0.39 * l * t
                {
                    spots.push([u, y as f64 + (l - 1.) / 2., l / 2.])
                }
            } else if (lo..=hi).contains(&a)
                && (0.24 * l..=1.6 * l).contains(&t)
                && b.n as f64 >= 0.38 * l * t
                && x.min(y)
                    .min(w.saturating_sub(1 + x + a))
                    .min(h.saturating_sub(1 + y + d))
                    >= 4
            {
                let r = (0.48 * l).max((0.53 * l).min(t * 0.49));
                spots.push([u, y as f64 + r - 0.5, r].map(|v| v as f32 as f64))
            }
        }
    }
    Ok(spots)
}
fn avg(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}
fn stddev(x: &[f64]) -> f64 {
    let m = avg(x);
    (x.iter().map(|v| (v - m).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}
fn spread(v: &[f64]) -> f64 {
    v.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        - v.iter().copied().fold(f64::INFINITY, f64::min)
}
fn polar(f: &Frame, p: Spot, r: f64) -> [[f64; 3]; 24] {
    from_fn(|i| sample(f, p, r, i as f64 * std::f64::consts::PI / 12.))
}
pub fn features(f: &Frame, p: Spot) -> [f64; BASIC] {
    let c = [0., 0.35, 0.60, 0.80, 1., 1.20, 1.45, 1.85, 2.2].map(|r| polar(f, p, r));
    let levels = c.map(|v| v.map(|a| brightness(a, [0.54, 0.35, 0.11])));
    let average = |rows: &[[[f64; 3]; 24]]| -> [f64; 3] {
        from_fn(|j| rows.iter().flatten().map(|p| p[j]).sum::<f64>() / (24 * rows.len()) as f64)
    };
    let inside = average(&c[..3]);
    let outside = average(&c[7..]);
    let mean = levels.each_ref().map(|v| avg(v));
    let mut delta: [f64; 24] = from_fn(|i| {
        (levels[0][i] + levels[1][i] + levels[2][i]) / 3. - (levels[7][i] + levels[8][i]) / 2.
    });
    let slope: [[f64; 24]; 6] = from_fn(|i| from_fn(|j| levels[i + 2][j] - levels[i + 3][j]));
    let mut x = vec![];
    x.extend(inside);
    x.extend(outside);
    x.extend((0..3).map(|i| inside[i] - outside[i]));
    x.push(spread(&inside));
    x.extend(mean);
    x.extend(mean.map(|v| v - mean[0]));
    x.extend(levels.each_ref().map(|a| stddev(a)));
    delta.sort_by(f64::total_cmp);
    x.extend([0, 2, 5, 12, 18, 22, 23].map(|i| delta[i]));
    x.push(stddev(&delta));
    for cut in [12., 30.] {
        x.push(delta.iter().filter(|v| **v > cut).count() as f64 / 24.)
    }
    x.extend(slope.each_ref().map(|v| avg(v)));
    x.extend(slope.each_ref().map(|v| stddev(v)));
    let which: [usize; 24] =
        from_fn(|j| (1..6).fold(0, |b, i| if slope[i][j] > slope[b][j] { i } else { b }));
    x.push(avg(&(0..24)
        .map(|j| slope[which[j]][j])
        .collect::<Vec<_>>()));
    x.push(stddev(&which.map(|i| i as f64)));
    x.try_into().unwrap()
}
fn geometry(f: &Frame, p: Spot) -> Vec<f64> {
    let field = [0.4_f32, 0.7, 1.18, 1.55, 2.2, 3.2, 4.]
        .map(|r| polar(f, p, r as f64).map(|v| brightness(v, [0.47, 0.42, 0.11])));
    let mut x = vec![];
    for stats in [avg, stddev] {
        for range in [13..24, 1..12] {
            for ring in &field {
                x.push(stats(&ring[range.clone()]))
            }
        }
    }
    let inner = field[..2]
        .iter()
        .flat_map(|v| v[13..].iter().copied())
        .collect::<Vec<_>>();
    x.push(stddev(&inner));
    let mut edge = (13..24)
        .map(|i| field[1][i] - field[2][i])
        .collect::<Vec<_>>();
    edge.sort_by(f64::total_cmp);
    x.extend([
        edge[1],
        edge[5],
        edge[9],
        edge.iter().filter(|v| **v > 8.).count() as f64 / 11.,
    ]);
    let contact = field[2..4]
        .iter()
        .flat_map(|v| v[3..10].iter().copied())
        .collect::<Vec<_>>();
    let inner = avg(&inner);
    x.extend([inner - avg(&contact), stddev(&contact)]);
    let dark = field[2..]
        .iter()
        .map(|v| v.map(|p| inner - p))
        .collect::<Vec<_>>();
    x.extend(
        dark.iter()
            .map(|v| v.iter().filter(|p| **p > 80.).count() as f64 / 24.),
    );
    x.extend(
        dark.iter()
            .map(|v| v.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
    );
    x.extend(
        dark.iter()
            .map(|v| v.iter().copied().fold(f64::INFINITY, f64::min)),
    );
    x.extend(dark.iter().map(|v| spread(v)));
    x
}
pub struct Candidates<const N: usize> {
    pub spots: Vec<Spot>,
    pub rows: Vec<[f64; N]>,
}
impl<const N: usize> Candidates<N> {
    pub fn examples(&self, pack: &mut detector::Pack<N>, center: Option<[f64; 2]>) {
        for (&[x, y, _], &features) in self.spots.iter().zip(&self.rows) {
            let d = center.map_or(f64::INFINITY, |[a, b]| (a - x).hypot(b - y));
            if d <= 3. || d >= 14. {
                pack.x.push(features);
                pack.labels.push(d <= 3.)
            }
        }
    }
}
pub fn extract(f: &Frame, view: &str, trail: bool) -> Result<Candidates<FULL>> {
    f.validate(3)?;
    if !VIEWS.contains(&view) || f.width.min(f.height) < 80 {
        return Err("expected upright RGB image and known view".into());
    }
    let start = if view == "behind" { f.height / 2 } else { 0 };
    let roi = Frame {
        height: f.height - start,
        width: f.width,
        bytes: f.bytes[start * f.width * 3..].to_vec(),
    };
    let mut spots = caps(&roi, view, false)?;
    spots.extend(if trail {
        caps(&roi, view, true)?
    } else {
        proposals(&roi)?
    });
    let mut keys = BTreeSet::new();
    spots.retain(|&p| keys.insert(p.map(|v| v.round_ties_even() as i32)));
    let mut rows = vec![];
    for p in &mut spots {
        let frame = if trail {
            p[1] += start as f64;
            f
        } else {
            &roi
        };
        let mut row = features(frame, *p).to_vec();
        row.extend(geometry(frame, *p));
        rows.push(row.try_into().unwrap());
        if !trail {
            p[1] += start as f64
        }
    }
    Ok(Candidates { spots, rows })
}
pub fn basic(f: &Frame) -> Result<Candidates<BASIC>> {
    let spots = proposals(f)?;
    let rows = spots.iter().map(|&p| features(f, p)).collect();
    Ok(Candidates { spots, rows })
}
