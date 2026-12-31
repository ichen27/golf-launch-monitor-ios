//! Confirm sustained address loss with a path of measured centers. A skipped
//! observation may be crossed, but the output never invents an intermediate point.
use super::*;
use glam::DVec2 as P;
use std::collections::VecDeque;
const WINDOW: usize = 12;
const BEFORE: usize = 4;
#[derive(Clone)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub bytes: Vec<u8>,
}
impl Frame {
    pub fn validate(&self, channels: usize) -> Result<()> {
        if self.width == 0
            || self.height == 0
            || self
                .width
                .checked_mul(self.height)
                .and_then(|n| n.checked_mul(channels))
                != Some(self.bytes.len())
        {
            return Err("malformed image shape".into());
        }
        Ok(())
    }
    pub fn rgb(&self, x: usize, y: usize) -> [u8; 3] {
        let k = 3 * (y * self.width + x);
        self.bytes[k..k + 3].try_into().unwrap()
    }
    fn signal(&self, x: usize, y: usize, rgb: bool, red: bool) -> i16 {
        if !rgb {
            return self.bytes[y * self.width + x] as i16;
        }
        let [r, g, b] = self.rgb(x, y).map(i16::from);
        if red {
            r - g.max(b)
        } else {
            (19 * r + 38 * g + 7 * b + 32) >> 6
        }
    }
    fn cap(&self, x: usize, y: usize, rgb: bool, red: bool) -> f64 {
        let r = if rgb { 3 } else { 2 };
        let mut samples = [0_i16; 49];
        let mut n = 0;
        for j in y - r..=y + r {
            for i in x - r..=x + r {
                samples[n] = self.signal(i, j, rgb, red);
                n += 1
            }
        }
        samples[..n].select_nth_unstable(n - 9);
        samples[n - 9..n].iter().sum::<i16>() as f64 / 9.
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Blob {
    pub n: usize,
    pub center: P,
    pub start: [usize; 2],
    pub size: [usize; 2],
    pub minor: f64,
    pub major: f64,
}
pub fn components(mut mask: Vec<bool>, w: usize, limit: usize, diagonal: bool) -> Vec<Blob> {
    let h = mask.len() / w;
    let mut out = vec![];
    let mut pending = Vec::new();
    for k in 0..mask.len() {
        if !mask[k] {
            continue;
        }
        if out.len() >= limit {
            return vec![];
        }
        pending.push(k);
        mask[k] = false;
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (w, 0, h, 0);
        let (mut n, mut sx, mut sy, mut sxx, mut sxy, mut syy) = (0, 0., 0., 0., 0., 0.);
        while let Some(k) = pending.pop() {
            let (x, y) = (k % w, k / w);
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            let (a, b) = (x as f64, y as f64);
            n += 1;
            sx += a;
            sy += b;
            sxx += a * a;
            syy += b * b;
            sxy += a * b;
            for j in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for i in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let v = j * w + i;
                    if mask[v] && (diagonal || i == x || j == y) {
                        mask[v] = false;
                        pending.push(v)
                    }
                }
            }
        }
        let l = n as f64;
        let mean = P::new(sx / l, sy / l);
        let denom = (l - 1.).max(1.);
        let (xx, yy, xy) = (
            (sxx - sx * mean.x) / denom,
            (syy - sy * mean.y) / denom,
            (sxy - sx * mean.y) / denom,
        );
        let delta = (xx - yy).hypot(2. * xy);
        out.push(Blob {
            n,
            center: mean,
            start: [min_x, min_y],
            size: [max_x - min_x + 1, max_y - min_y + 1],
            minor: (xx + yy - delta) * 0.5,
            major: (xx + yy + delta) * 0.5,
        })
    }
    out
}
type Mark = (usize, f64, f64);
type Track = Vec<(i64, P)>;
type Pixel = (usize, usize);
fn order(a: &Mark, b: &Mark) -> std::cmp::Ordering {
    a.partial_cmp(b).unwrap()
}
fn forward(view: &str, d: P) -> bool {
    if view == "lead" {
        d.x > 0. && d.y.abs() <= d.x + 4.
    } else {
        d.y < 0. && d.x.abs() <= -1.35 * d.y + 4.
    }
}
fn follow(marks: &[Vec<Mark>], origin: P, view: &str) -> Track {
    let mut best = vec![];
    let mut best_key = (0, 0, 0.);
    for t in 0..4 {
        for &(a, x, y) in &marks[t] {
            let start = P::new(x, y);
            let r = start - origin;
            if r.length() < 7. || !forward(view, r) {
                continue;
            }
            for &(b, u, v) in &marks[t + 1] {
                let mut delta = P::new(u, v) - start;
                let speed = delta.length();
                if !(7.0..=115.).contains(&speed)
                    || !forward(view, delta)
                    || !(0.35..=3.).contains(&(b as f64 / a as f64))
                {
                    continue;
                }
                let offset = r.perp_dot(delta).abs() / speed;
                let when = t as f64 - 1. - r.dot(delta) / speed.powi(2);
                if offset > (0.2 * speed).max(6.) || !(-2.3..=0.7).contains(&when) {
                    continue;
                }
                let mut path = vec![(t as i64 - 1, start), (t as i64, P::new(u, v))];
                let mut mass = a + b;
                let mut last_size = b;
                for (next, items) in marks.iter().enumerate().skip(t + 2) {
                    let &(last, pos) = path.last().unwrap();
                    let gap = next as i64 - 1 - last;
                    if gap > 2 {
                        break;
                    }
                    let mut choice = None;
                    for &(size, cx, cy) in items {
                        let d = (P::new(cx, cy) - pos) / gap as f64;
                        let change = (d - delta).length();
                        if change <= (0.32 * delta.length()).max(3.8)
                            && (0.35..=2.5).contains(&(size as f64 / last_size as f64))
                            && forward(view, d)
                        {
                            let key = (change, size, cx, cy);
                            if choice.is_none_or(|prev| key < prev) {
                                choice = Some(key)
                            }
                        }
                    }
                    if let Some((_, size, cx, cy)) = choice {
                        let p = P::new(cx, cy);
                        delta = (p - pos) / gap as f64;
                        mass += size;
                        last_size = size;
                        path.push((next as i64 - 1, p))
                    }
                }
                let key = (path.len(), mass, -offset);
                if path.len() >= 3
                    && path.last().unwrap().1.distance(origin) >= 24.
                    && key > best_key
                {
                    best_key = key;
                    best = path
                }
            }
        }
    }
    best
}
fn outgoing(
    frames: &VecDeque<Frame>,
    (x, y): Pixel,
    view: &str,
    base: f64,
    rgb: bool,
    orange: bool,
) -> Track {
    let [left, right, up, down] = match view {
        "behind" => [165, 165, 240, 24],
        "trail" if rgb => [220, 260, 275, 24],
        "trail" => [190, 240, 275, 24],
        _ => [24, 430, 230, 230],
    };
    let (x0, y0) = (x.saturating_sub(left), y.saturating_sub(up));
    let (x1, y1) = (
        (x + right).min(frames[0].width),
        (y + down).min(frames[0].height),
    );
    let (floor, diff) = if orange {
        ((0.12 * base).max(16.), 9)
    } else {
        ((base * if rgb { 0.54 } else { 0.64 }).max(70.), 18)
    };
    let mut marks = vec![];
    for k in BEFORE - 1..=BEFORE + 6 {
        let mut mask = Vec::with_capacity((x1 - x0) * (y1 - y0));
        for j in y0..y1 {
            for i in x0..x1 {
                let v = |t: usize| frames[t].signal(i, j, rgb, orange);
                let cur = v(k);
                mask.push(cur as f64 >= floor && cur - v(k - 1).max(v(k + 1)) >= diff)
            }
        }
        let mut candidates = vec![];
        for b in components(mask, x1 - x0, 900, true) {
            let [w, h] = b.size;
            let n = b.n;
            let good = if rgb {
                w.max(h) <= 78
                    && (14..=if orange { 1500 } else { 900 }).contains(&n)
                    && n as f64 >= 0.14 * (w * h) as f64
                    && b.minor >= 1.1_f64.powi(2)
                    && b.major <= 36. * b.minor
            } else {
                w.max(h) <= 52
                    && (16..=760).contains(&n)
                    && n as f64 >= 0.24 * (w * h) as f64
                    && b.minor >= 1.4_f64.powi(2)
                    && b.major <= 3.2_f64.powi(2) * b.minor
            };
            if good && w.min(h) >= 4 {
                candidates.push((n, b.center.x + x0 as f64, b.center.y + y0 as f64))
            }
        }
        candidates.sort_by(|a, b| order(b, a));
        candidates.truncate(12);
        marks.push(candidates)
    }
    follow(&marks, P::new(x as f64, y as f64), view)
}
fn slow(frames: &VecDeque<Frame>, (x, y): Pixel) -> Track {
    let (left, top) = (x.saturating_sub(65), y.saturating_sub(92));
    let (right, bottom) = (
        (x + 66).min(frames[0].width),
        (y + 18).min(frames[0].height),
    );
    let origin = P::new(x as f64, y as f64);
    let mut path = vec![];
    for (tick, img) in frames.iter().skip(BEFORE - 1).enumerate() {
        let mask = (top..bottom)
            .flat_map(|j| (left..right).map(move |i| img.signal(i, j, true, true) >= 55))
            .collect();
        let blobs = components(mask, right - left, 101, false);
        if blobs.len() > 100 {
            return vec![];
        }
        let best = blobs
            .iter()
            .filter_map(|b| {
                let [w, h] = b.size;
                let center = b.center + P::new(left as f64, top as f64);
                let d = origin - center;
                (w.min(h) >= 4
                    && w.max(h) <= 30
                    && w.max(h) <= 2 * w.min(h)
                    && b.n as f64 >= 0.42 * (w * h) as f64
                    && d.y >= 3.
                    && d.x.abs() <= 1.4 * d.y + 3.)
                    .then_some((b.n, center.x, center.y))
            })
            .max_by(order);
        if let Some((_, u, v)) = best {
            path.push((tick as i64 - 1, P::new(u, v)))
        }
    }
    if path.len() < 4 {
        return vec![];
    }
    let n = path.len() as f64;
    let time = path.iter().map(|(t, _)| *t as f64).sum::<f64>() / n;
    let avg = path.iter().map(|(_, p)| *p - origin).sum::<P>() / n;
    let slope = path
        .iter()
        .map(|(t, p)| (*t as f64 - time) * (*p - origin))
        .sum::<P>()
        / path
            .iter()
            .map(|(t, _)| (*t as f64 - time).powi(2))
            .sum::<f64>();
    let bias = avg - time * slope;
    let when = -bias.dot(slope) / slope.length_squared();
    if !(2.1..=13.).contains(&slope.length())
        || slope.y >= 0.
        || path.last().unwrap().1.distance(origin) < 15.
        || when.abs() > 3.
        || (bias + when * slope).length() > 4.
        || path
            .iter()
            .any(|(t, p)| (*p - origin - (*t as f64 * slope + bias)).length() > 3.5)
    {
        return vec![];
    }
    path
}
fn second(v: &VecDeque<f64>) -> f64 {
    let mut a = [v[0], v[1], v[2], v[3]];
    a.sort_by(f64::total_cmp);
    a[1]
}
fn loss(v: &VecDeque<f64>) -> Option<f64> {
    let base = second(v);
    let threshold = base - (0.13 * base).max(18.);
    (base >= 80.
        && v[3] >= threshold
        && v[4] < threshold
        && v.iter().skip(BEFORE).filter(|x| **x < threshold).count() >= 7)
        .then_some(base)
}
fn result(reason: &str, tick: Option<i64>, path: &Track) -> Value {
    let samples = path
        .iter()
        .map(|(t, p)| json!([tick.unwrap() + t, p.x, p.y]))
        .collect::<Vec<_>>();
    json!({"reason":reason,"frame":tick,"path":samples})
}
fn empty(reason: &str) -> Value {
    result(reason, None, &vec![])
}
pub fn track(
    frames: impl IntoIterator<Item = Result<Frame>>,
    view: &str,
    points: &Value,
    color: bool,
    slow_path: bool,
) -> Result<Value> {
    if !VIEWS.contains(&view) || color && view != "trail" {
        return Err("unknown camera view".into());
    }
    let mut active = BTreeMap::new();
    let mut centers = BTreeMap::new();
    let mut status = BTreeMap::new();
    for (k, p) in object(points)? {
        if p.is_null() {
            centers.insert(k, None);
            continue;
        }
        let [x, y]: [f64; 2] = serde_json::from_value(p.clone())?;
        let xy = (x.round_ties_even() as usize, y.round_ties_even() as usize);
        centers.insert(k, Some(xy));
        status.insert(xy, empty("insufficient_frames"));
        active.insert(xy, (VecDeque::new(), VecDeque::new()));
    }
    let mut shape = None;
    let mut window = VecDeque::new();
    for (tick, frame) in frames.into_iter().enumerate() {
        let f = frame?;
        f.validate(if color { 3 } else { 1 })?;
        let size = (f.width, f.height);
        if shape.replace(size).is_some_and(|s| s != size) {
            return Err("expected uniform frame sizes".into());
        }
        if active.is_empty() {
            continue;
        }
        if window.len() == WINDOW {
            window.pop_front();
        }
        window.push_back(f);
        let current = window.back().unwrap();
        active.retain(|&(x, y), (bright, red)| {
            let r = if color { 3 } else { 2 };
            if x < r || y < r || x >= size.0.saturating_sub(r) || y >= size.1.saturating_sub(r) {
                status.insert((x, y), empty("invalid_address"));
                return false;
            }
            for (t, is_red) in [(&mut *bright, false), (&mut *red, true)] {
                if is_red && !color {
                    continue;
                }
                if t.len() == WINDOW {
                    t.pop_front();
                }
                t.push_back(current.cap(x, y, color, is_red));
            }
            if window.len() < WINDOW {
                return true;
            }
            let slot = status.get_mut(&(x, y)).unwrap();
            if slot["reason"] == "insufficient_frames" {
                *slot = empty("no_sustained_loss")
            }
            let orange = color && second(red) >= 80.;
            let at = tick as i64 - 7;
            if slow_path && orange && red[WINDOW - 1] < 50. {
                let path = slow(&window, (x, y));
                if !path.is_empty() {
                    *slot = result("compact_orange_path", Some(at), &path);
                    slot["frame"] = json!(at + path[0].0);
                    return false;
                }
            }
            if let Some(base) = loss(if orange { red } else { bright }) {
                let path = outgoing(&window, (x, y), view, base, color, orange);
                if !path.is_empty() {
                    *slot = result("outgoing_path", Some(at), &path);
                    return false;
                }
                *slot = empty("no_outgoing_path")
            }
            true
        });
    }
    let mut results = json!({});
    for (k, v) in centers {
        results[k] = v.map_or_else(|| empty("no_address"), |q| status[&q].clone())
    }
    Ok(results)
}
