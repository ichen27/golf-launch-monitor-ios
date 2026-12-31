//! Detect moving white discs without using the club path or the old ball track.
//! Rightward Lead view, starting at the reviewed departure neighborhood.
use glam::DVec2 as P;
use lead::{
    camera_main::{HEIGHT, WIDTH},
    field::Window,
};
const AREA: usize = WIDTH * HEIGHT;
// A departure mark can lag the first visible motion by one exposure.
const FIRST: usize = 11;
const LAST: usize = 21;
const N: usize = LAST - FIRST + 1;
const STEP: usize = 3;
const COLS: usize = WIDTH / STEP;
const ROWS: usize = HEIGHT / STEP;

#[derive(Clone, Copy, Debug)]
struct Spot {
    p: P,
    quality: f64,
}

fn candidates(w: &Window, i: usize) -> Vec<Spot> {
    let [ax, ay, d] = w.address;
    let frame = |k: usize| &w.frames[k * AREA..(k + 1) * AREA];
    let image = frame(i);
    let a = frame(27);
    let b = frame(36);
    let mut light = vec![0f32; ROWS * COLS];
    let mut seeds = Vec::new();
    let left = ((ax - d * 0.75) / STEP as f64).max(1.) as usize;
    let right = (((ax + 440. * (i - FIRST + 1) as f64) / STEP as f64) as usize).min(COLS - 1);
    // Compare against the empty mat. A bright stationary shoe scores poorly.
    for x in left..right {
        let dx = (x * STEP) as f64 - ax;
        let dy = dx.max(0.) * 1.35 + 2. * d;
        let y0 = ((ay - dy) / STEP as f64).max(1.) as usize;
        let y1 = (((ay + dy) / STEP as f64) as usize).min(ROWS - 1);
        for y in y0..y1 {
            let k = (y * STEP + 1) * WIDTH + x * STEP + 1;
            if image[k] < 180 {
                continue;
            }
            let avg = |f: &[u8]| {
                (i32::from(f[k])
                    + i32::from(f[k - 1])
                    + i32::from(f[k + 1])
                    + i32::from(f[k - WIDTH])
                    + i32::from(f[k + WIDTH])) as f32
                    / 5.
            };
            let v = avg(image);
            let delta = v - (avg(a) + avg(b)) * 0.5;
            let lum = ((v - 190.) / 29.).clamp(0., 1.) * ((delta - 4.) / 22.).clamp(0., 1.);
            if lum > 0.08 {
                let j = y * COLS + x;
                light[j] = lum;
                seeds.push(j);
            }
        }
    }
    // Measure each connected component in sensor pixels. Second
    // moments estimate ellipse diameters, including a motion streak.
    let unit = (d / STEP as f64).powi(2);
    let mut seen = vec![false; ROWS * COLS];
    let mut stack = Vec::new();
    let mut found = vec![];
    for seed in seeds {
        if seen[seed] {
            continue;
        }
        stack.push(seed);
        seen[seed] = true;
        let mut mass = 0.;
        let mut sum = P::ZERO;
        let mut xx = 0.;
        let mut yy = 0.;
        let mut xy = 0.;
        while let Some(j) = stack.pop() {
            let p = P::new(
                ((j % COLS) * STEP + 1) as f64,
                ((j / COLS) * STEP + 1) as f64,
            );
            let s = light[j] as f64;
            mass += s;
            sum += p * s;
            xx += s * p.x * p.x;
            yy += s * p.y * p.y;
            xy += s * p.x * p.y;
            for next in [j - 1, j + 1, j - COLS, j + COLS] {
                if !seen[next] && light[next] > 0.08 {
                    seen[next] = true;
                    stack.push(next)
                }
            }
        }
        if mass < 0.17 * unit || mass > 4. * unit {
            continue;
        }
        let c = sum / mass;
        let center = P::new(ax, ay);
        let offset = c - center;
        if offset.x < d * 0.12 || offset.length() < 0.24 * d {
            continue;
        }
        let vx = xx / mass - c.x * c.x;
        let vy = yy / mass - c.y * c.y;
        let gap = (vx - vy).hypot(2. * (xy / mass - c.x * c.y));
        let major = ((vx + vy + gap) * 0.5).max(0.).sqrt() * 4.;
        let minor = ((vx + vy - gap) * 0.5).max(0.).sqrt() * 4.;
        if minor < d * 0.43 || minor > d * 1.85 || major > d * 3.75 {
            continue;
        }
        let fill = mass * (STEP * STEP) as f64 / (major * minor);
        let quality = (fill * 1.5).min(1.)
            * (mass / (0.47 * unit)).min(1.)
            * (minor / (0.88 * d)).min(1.)
            * (2.35 * minor / major).min(1.);
        if quality > 0.14 {
            found.push(Spot { p: c, quality })
        }
    }
    found.sort_unstable_by(|a, b| b.quality.total_cmp(&a.quality));
    found.truncate(10);
    found
}

// A contiguous bright patch can include a blade and the ball. Recheck
// its center against the visible round boundary, using two later samples
// only to constrain the search. Never create a sample across a gap.
fn separate(w: &Window, i: usize, current: P, next: P, later: P) -> P {
    let d = w.address[2];
    let ratio = (w.times[i + 1] - w.times[i]) / (w.times[i + 2] - w.times[i + 1]);
    let back = next - (later - next) * ratio;
    if current.distance(P::new(w.address[0], w.address[1])) > 3. * d
        || current.distance(back) < 0.19 * d
        || current.distance(back) > 1.25 * d
    {
        return current;
    }
    let frame = &w.frames[i * AREA..(i + 1) * AREA];
    let rays: [P; 16] =
        std::array::from_fn(|j| P::from_angle(std::f64::consts::TAU * j as f64 / 16.));
    let mut best = (current, 0.);
    let limit = P::new(WIDTH as f64, HEIGHT as f64) - P::splat(d);
    for a in -7..=7 {
        for b in -7..=7 {
            let p = current + P::new(a as f64, b as f64) * (0.09 * d);
            if p.min_element() < d || !p.cmplt(limit).all() || p.distance(current) > 0.69 * d {
                continue;
            }
            let sample = |q: P| frame[q.y.round() as usize * WIDTH + q.x.round() as usize] as f64;
            let mut score = 0.;
            for u in rays {
                let inner = sample(p + u * (0.34 * d));
                let outer = sample(p + u * (0.64 * d));
                score +=
                    ((inner - 189.) / 26.).clamp(0., 1.) * ((inner - outer) / 32.).clamp(0., 1.);
            }
            score -= 3. * p.distance_squared(back) / (d * d);
            if score > best.1 {
                best = (p, score)
            }
        }
    }
    if best.1 >= 7. && best.0.x > w.address[0] + d * 0.12 && best.0.x < next.x - d * 0.17 {
        best.0
    } else {
        current
    }
}

#[derive(Clone)]
struct Path {
    score: f64,
    last: Option<(usize, P)>,
    velocity: Option<P>,
    points: [Option<[f64; 2]>; N],
}
pub(super) fn follow(w: &Window) -> Vec<Option<[f64; 2]>> {
    let [x, y, d] = w.address;
    let rest = P::new(x, y);
    let mut out = vec![None; w.times.len()];
    if w.frames.len() != 37 * AREA
        || w.times.len() != 37
        || w.times[12] != 0.
        || !(12.0..=80.).contains(&d)
        || !rest.is_finite()
        || w.times
            .windows(2)
            .any(|t| !((1. / 270.)..=(1. / 210.)).contains(&(t[1] - t[0])))
    {
        return out;
    }
    // Keep competing sequences during overlap. A branch can skip an
    // exposure without adding a point or earning evidence for it.
    let mut paths = vec![Path {
        score: 0.,
        last: None,
        velocity: None,
        points: [None; N],
    }];
    for i in FIRST..=LAST {
        let spots = candidates(w, i);
        let mut next = paths.clone();
        for a in &paths {
            for b in &spots {
                let mut gain = b.quality - 0.14;
                let mut velocity = None;
                if let Some((j, p)) = a.last {
                    let dt = (w.times[i] - w.times[j]) * 240.;
                    if i - j > 2 || dt <= 0. {
                        continue;
                    }
                    let u = (b.p - p) / dt;
                    let speed = u.length();
                    if u.x < d * 0.17 || speed > d * 10. {
                        continue;
                    }
                    if let Some(v) = a.velocity {
                        let diff = u - v * 1.035;
                        let unit = 0.32 * d + 0.115 * v.length();
                        if diff.length() > unit * 3. {
                            continue;
                        }
                        gain -= 0.14 * diff.length_squared() / unit.powi(2);
                    } else {
                        let dir = u / speed;
                        // The first observed segment should lead back near the resting ball.
                        let from = p - rest;
                        let off = from.perp_dot(dir).abs();
                        let elapsed = from.dot(dir) / speed;
                        let phase = j as f64 - 12. - elapsed;
                        if off > 1.45 * d || !(-2.6..=1.1).contains(&phase) {
                            continue;
                        }
                        gain -= 0.23 * (off / (0.65 * d)).powi(2) + 0.15 * (phase + 0.85).powi(2);
                    }
                    velocity = Some(u);
                } else if i > 14 {
                    continue;
                }
                let mut q = a.clone();
                q.score += gain;
                q.points[i - FIRST] = Some(b.p.to_array());
                q.last = Some((i, b.p));
                q.velocity = velocity;
                next.push(q);
            }
        }
        next.sort_unstable_by(|a, b| b.score.total_cmp(&a.score));
        next.truncate(48);
        paths = next;
    }
    if let Some(path) = paths.iter().find(|p| p.velocity.is_some() && p.score > 0.6) {
        out[FIRST..=LAST].copy_from_slice(&path.points);
        for i in (FIRST..=LAST - 2).rev() {
            if let [Some(a), Some(b), Some(c)] = [out[i], out[i + 1], out[i + 2]] {
                out[i] = Some(separate(w, i, a.into(), b.into(), c.into()).to_array());
            }
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    fn scene() -> Window {
        Window {
            mode: "marked".into(),
            frames: vec![130; 37 * AREA],
            times: (0..37).map(|i| (i as f64 - 12.) / 240.).collect(),
            address: [500., 560., 44.],
            camera: serde_json::Value::Null,
            trigger_s: 0.,
            trigger_confidence: 1.,
        }
    }
    fn disc(w: &mut Window, i: usize, x: usize, y: usize) {
        for u in x - 22..=x + 22 {
            for v in y - 22..=y + 22 {
                if x.abs_diff(u).pow(2) + y.abs_diff(v).pow(2) <= 22 * 22 {
                    w.frames[i * AREA + v * WIDTH + u] = 235;
                }
            }
        }
    }
    #[test]
    fn rejects_stationary_objects_single_flashes_and_bad_timing() {
        let mut w = scene();
        for i in 0..37 {
            disc(&mut w, i, 870, 390);
        }
        for i in FIRST..15 {
            disc(&mut w, i, 500, 560);
        }
        disc(&mut w, 12, 610, 530);
        assert!(follow(&w).iter().all(Option::is_none));
        disc(&mut w, 13, 720, 500);
        assert!(follow(&w)[12].is_some());
        w.times[13] = w.times[12];
        assert!(follow(&w).iter().all(Option::is_none));
        w.frames.clear();
        assert!(follow(&w).iter().all(Option::is_none));
    }
    #[test]
    fn finds_the_visible_disc_when_the_blob_also_includes_the_blade() {
        let mut w = scene();
        disc(&mut w, 12, 572, 530);
        for y in 523..546 {
            let j = 12 * AREA + y * WIDTH;
            w.frames[j + 514..j + 559].fill(228);
        }
        let disk = P::new(572., 530.);
        let merged = P::new(553., 534.);
        let next = P::new(644., 500.);
        let later = P::new(716., 470.);
        assert!(separate(&w, 12, merged, next, later).distance(disk) < 7.);
        // Extrapolation alone cannot displace a sample with no visible edge.
        assert_eq!(separate(&w, 13, merged, next, later), merged);
    }
    #[test]
    fn ball_leaves_bright_blade_and_missing_frame_stays_empty() {
        let mut w = scene();
        for i in 11..=16 {
            let t = i - 10;
            let x = 470 + 54 * t;
            for y in 568..580 {
                let j = i * AREA + WIDTH * y + x;
                w.frames[j - 45..j + 45].fill(246);
            }
            if i != 13 {
                disc(&mut w, i, 500 + 95 * t, 560 - 38 * t);
            }
        }
        let points = follow(&w);
        for i in [11, 12, 14, 15, 16] {
            let t = (i - 10) as f64;
            let center = P::new(500. + 95. * t, 560. - 38. * t);
            assert!(center.distance(points[i].unwrap().into()) < 3.);
        }
        assert_eq!(points[13], None);
        assert!(points[17..].iter().all(Option::is_none));
    }
}
