//! Offline image-space club tracking around a reviewed ball departure.
//! Local maxima require current native pixel evidence. A path may skip a
//! sample. No filled points, face coordinates, timing or launch targets.
use glam::DVec2 as P;
use lead::{
    camera_main::{HEIGHT, WIDTH},
    field::Window,
};

const AREA: usize = WIDTH * HEIGHT;
// The pinned main_load reader returns twelve earlier exposures and 24 later ones.
// The anchor is ball departure, not the instant of physical contact.
const ZERO: usize = 12;
const FIRST: usize = ZERO - 7;
const LAST: usize = ZERO + 7;
const COUNT: usize = LAST - FIRST + 1;
type Samples = [Option<[f64; 2]>];

#[derive(Clone, Copy, Debug)]
struct Peak {
    p: P,
    strength: f64,
}

// Summed native patch cues. Only candidate centers are spaced apart.
// The replay retains the camera's full timing and image coordinates.
struct Map {
    origin: P,
    columns: usize,
    rows: usize,
    sums: Vec<[f64; 5]>,
}
impl Map {
    fn sum(&self, c: P, r: P) -> [f64; 5] {
        let coord = |v: P| {
            let q = (v - self.origin) / 3.;
            (
                q.x.round().clamp(0., self.columns as f64 - 1.) as usize,
                q.y.round().clamp(0., self.rows as f64 - 1.) as usize,
            )
        };
        let (x0, y0) = coord(c - r);
        let (x1, y1) = coord(c + r);
        let at = |x, y| self.sums[y * self.columns + x];
        let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
        std::array::from_fn(|k| a[k] + d[k] - b[k] - c[k])
    }
    fn new(w: &Window, i: usize, lo: P, hi: P, ball: Option<P>) -> Self {
        let [ax, ay, d] = w.address;
        let origin = lo.max(P::splat(5.)).floor();
        // The first sample is two pixels inside the grid. The last is one
        // pixel inside it. Keep the seven-row glint stencil in the sensor.
        let size = (hi.min(P::new((WIDTH - 5) as f64, (HEIGHT - 7) as f64)) - origin) / 3.;
        let (columns, rows) = (size.x as usize + 1, size.y as usize + 1);
        let mut sums = vec![[0.; 5]; columns * rows];
        // Estimate stationary turf from three distant exposures.
        let frame = |i: usize| &w.frames[i * AREA..(i + 1) * AREA];
        let cur = frame(i);
        let refs = [frame(0), frame(27), frame(36)];
        for y in 1..rows {
            let mut line = [0.; 5];
            for x in 1..columns {
                let p = origin + P::new((3 * x - 1) as f64, (3 * y - 1) as f64);
                let j = p.y as usize * WIDTH + p.x as usize;
                let average = |f: &[u8]| {
                    (i32::from(f[j]) * 2
                        + i32::from(f[j - 1])
                        + i32::from(f[j + 1])
                        + i32::from(f[j - WIDTH])
                        + i32::from(f[j + WIDTH])) as f64
                        / 6.
                };
                let v = average(cur);
                let [a, b, c] = refs.map(average);
                let diff = (v - a.min(b).max(c.min(a.max(b)))).abs();
                let change = ((diff - 10.) / 32.).clamp(0., 1.);
                let texture = (cur[j - 2].abs_diff(cur[j + 2]) as f64
                    + cur[j - 2 * WIDTH].abs_diff(cur[j + 2 * WIDTH]) as f64)
                    * 0.5;
                let flat = (1. - texture / 14.).clamp(0., 1.);
                let address = p.distance(P::new(ax, ay)) < 0.57 * d;
                let masked = ball.is_some_and(|q| q.distance(p) < 0.62 * d);
                let weight = if masked || address && i < ZERO && ball.is_none() {
                    0.04
                } else {
                    1.
                };
                line[0] += weight * change * (0.14 + flat * 0.86);
                line[1] += weight * change * ((v - 219.) / 25.).clamp(0., 1.);
                line[2] += change;
                // Short specular streaks on moving metal help reject the cast shadow.
                let shine = |step: usize| {
                    ((v - f64::from(cur[j - step].max(cur[j + step])) - 18.) / 42.).clamp(0., 1.)
                };
                let glint =
                    ((v - 196.) / 35.).clamp(0., 1.) * shine(4 * WIDTH).max(shine(7 * WIDTH));
                line[3] += weight * glint * change;
                line[4] += weight * change * ((168. - v) / 86.).clamp(0., 1.);
                for k in 0..5 {
                    sums[y * columns + x][k] = sums[(y - 1) * columns + x][k] + line[k];
                }
            }
        }
        Self {
            origin,
            columns,
            rows,
            sums,
        }
    }

    fn score(&self, p: P, d: f64) -> f64 {
        let area = (d / 3.).powi(2);
        let [body, spark, _, _, _] = self.sum(p, P::new(0.72, 0.48) * d);
        let [core, _, _, _, _] = self.sum(p, P::new(0.45, 0.30) * d);
        let [_, _, shaft, _, _] = self.sum(p + P::new(0.34, -0.98) * d, P::new(0.32, 0.55) * d);
        let [_, _, side, _, _] = self.sum(p + P::new(-0.56, -0.98) * d, P::new(0.32, 0.55) * d);
        // Soft reflection windows for this viewpoint. Neither point is reported as a landmark.
        let toe = self.sum(p + P::new(-0.46, -0.095) * d, P::new(0.28, 0.21) * d)[3];
        let heel = self.sum(p + P::new(0.34, -0.49) * d, P::new(0.27, 0.20) * d)[3];
        let high = self.sum(p, P::new(0.92, 0.62) * d)[3];
        let a = (body
            + core * 0.60
            + 2.5 * spark.min(0.13 * area)
            + 0.55 * (shaft - 0.6 * side).clamp(0., area * 0.32))
            / area;
        let b = ((toe + heel) * 8. + high * 2.) / area;
        let left = self.sum(p + P::new(-0.51, -0.1) * d, P::new(0.18, 0.12) * d)[3];
        let right = self.sum(p + P::new(0.36, -0.47) * d, P::new(0.17, 0.14) * d)[3];
        let b = b + ((left + right) * 7.) / area;
        let compact = a.min(0.85) * 0.55 + b.max(0.).sqrt() * 0.85;
        // A broad, dark head may carry its brightest reflections near its
        // middle. Require a wider moving area for this alternative.
        let [wide, _, _, _, dark] = self.sum(p, P::new(1.05, 0.69) * d);
        let center = self.sum(p + P::new(-0.08, 0.12) * d, P::new(0.40, 0.28) * d)[3];
        let broad = ((wide / area - 0.7).clamp(0., 0.8) * 0.9
            + ((center * 18. + high * 4.) / area).max(0.).sqrt())
            * ((dark / area - 0.55) * 2.5).clamp(0., 1.);
        compact.max(broad)
    }
}
fn peaks(w: &Window, i: usize, ball: Option<P>, hint: Option<P>, speed: f64) -> Vec<Peak> {
    let [x, y, d] = w.address;
    let t = i as f64 - ZERO as f64;
    let cx = hint.map_or(
        x + speed * if t < 0. { t + 0.2 } else { t * 0.76 + 0.25 },
        |q| q.x,
    );
    let rx = if hint.is_some() {
        2.7 * d
    } else {
        3.4 * d + speed * t.abs() * 0.43
    };
    let left = (cx - rx).max(0.35 * d);
    let right = (cx + rx).min(WIDTH as f64 - 0.35 * d);
    let top = (y - (2.3 + 0.12 * t * t) * d).max(d);
    let bottom = (y + 2.4 * d).min(HEIGHT as f64 - d);
    if left >= right || top >= bottom {
        return vec![];
    }
    let map = Map::new(
        w,
        i,
        P::new(left - d, top - 1.7 * d),
        P::new(right + d, bottom + d),
        ball,
    );
    let mut list = Vec::new();
    for v in (top as usize..bottom as usize).step_by(6) {
        for u in (left as usize..right as usize).step_by(6) {
            let p = P::new(u as f64, v as f64);
            let strength = map.score(p, d);
            if strength > 0.155 {
                list.push(Peak { p, strength });
            }
        }
    }
    list.sort_unstable_by(|a, b| b.strength.total_cmp(&a.strength));
    let mut kept: Vec<Peak> = Vec::new();
    for peak in list {
        if kept.iter().all(|q| peak.p.distance(q.p) > d * 0.36) {
            // Centroid of nearby high-scoring positions reduces grid quantization.
            let mut sum = P::ZERO;
            let mut weight = 0.;
            for iy in -4..=4 {
                for ix in -4..=4 {
                    let offset = P::new(ix as f64, iy as f64);
                    let v = peak.p + offset * (d * 0.094);
                    let w = (map.score(v, d) * 6. - offset.length_squared() * 0.065).exp();
                    sum += v * w;
                    weight += w;
                }
            }
            kept.push(Peak {
                p: sum / weight,
                ..peak
            });
            if kept.len() >= 32 {
                break;
            }
        }
    }
    kept
}
#[derive(Clone)]
struct Path {
    score: f64,
    selected: [Option<P>; COUNT],
    last: Option<(usize, P)>,
    velocity: Option<P>,
}
// Keep competing tracks across brief occlusions. A skip contributes no
// observation and no score. All distances use image pixels, normalized by
// the approximate ball diameter or the incoming speed in px per interval.
fn solve(w: &Window, prev: &Samples, ball: &Samples, speed: f64) -> Vec<Option<[f64; 2]>> {
    let [x, y, d] = w.address;
    let mut paths = vec![Path {
        score: 0.,
        selected: [None; COUNT],
        last: None,
        velocity: None,
    }];
    for i in FIRST..=LAST {
        let hint = prev[i].map(P::from_array).filter(|_| i <= ZERO - 2);
        let choices = peaks(w, i, ball[i].map(P::from_array), hint, speed);
        let mut next = vec![];
        for a in &paths {
            next.push(a.clone());
            for b in &choices {
                if hint.is_none() && i < ZERO - 2 && a.last.is_none() {
                    continue;
                }
                let mut gain = b.strength.min(2.) + 0.09;
                let mut vel = None;
                if let Some((j, p)) = a.last {
                    let dt = (w.times[i] - w.times[j]) * 240.;
                    let u = (b.p - p) / dt;
                    if u.x < speed * 0.17
                        || u.x > speed * 1.9
                        || u.y.abs() > speed * 0.95 + 0.15 * d
                    {
                        continue;
                    }
                    let reference = if i < ZERO { speed } else { speed * 0.76 };
                    gain -= 0.065 * ((u.x - reference) / (0.22 * speed + 0.24 * d)).powi(2);
                    if let Some(v) = a.velocity {
                        let expected =
                            P::new(v.x * if i == ZERO { 0.86 } else { 1. }, v.y - 0.06 * speed);
                        gain -= 0.145
                            * ((u - expected) / (0.12 * speed + 0.16 * d)).length_squared()
                            / dt;
                    }
                    vel = Some(u);
                }
                if let Some(q) = hint {
                    gain -= 0.045 * ((b.p - q) / d).length_squared().min(4.);
                }
                if (ZERO - 2..=ZERO + 1).contains(&i) {
                    let t = i as f64 - ZERO as f64;
                    let center = P::new(x + speed * (t * if t > 0. { 0.8 } else { 1. } + 0.25), y);
                    let z = (b.p - center) / P::new(d + 0.67 * speed, d);
                    gain -= 0.03 * z.length_squared();
                }
                let mut q = a.clone();
                q.last = Some((i, b.p));
                q.score += gain;
                q.velocity = vel;
                q.selected[i - FIRST] = Some(b.p);
                next.push(q);
            }
        }
        next.sort_unstable_by(|a, b| b.score.total_cmp(&a.score));
        next.truncate(80);
        if i <= ZERO - 2 {
            next.push(Path {
                score: 0.,
                selected: [None; COUNT],
                last: None,
                velocity: None,
            });
        }
        paths = next;
    }
    let mut out = vec![None; w.times.len()];
    for (i, v) in paths[0].selected.iter().enumerate() {
        // Drop isolated peaks, never bridge a hole with an invented location.
        if paths[0].selected[i.saturating_sub(2)..(i + 3).min(COUNT)]
            .iter()
            .flatten()
            .count()
            >= 2
        {
            out[i + FIRST] = v.map(|p| p.to_array());
        }
    }
    out
}
pub(super) fn follow(w: &Window, prev: &Samples, ball: &Samples) -> Vec<Option<[f64; 2]>> {
    // Only use pre-departure proposals as coarse hints. Re-detect positions
    // in the original images, including the entire three-frame scoring window.
    if w.times.len() != 37
        || w.frames.len() != 37 * AREA
        || w.times[ZERO] != 0.
        || prev.len() != 37
        || ball.len() != 37
        || !(12.0..=80.).contains(&w.address[2])
        || w.times
            .windows(2)
            .any(|t| !((1. / 270.)..=(1. / 210.)).contains(&(t[1] - t[0])))
    {
        return vec![None; w.times.len()];
    }
    let mut dx = prev[..ZERO - 1]
        .windows(2)
        .enumerate()
        .filter_map(|(i, a)| Some((a[1]?[0] - a[0]?[0]) / ((w.times[i + 1] - w.times[i]) * 240.)))
        .filter(|v| *v > 10.)
        .collect::<Vec<_>>();
    dx.sort_by(f64::total_cmp);
    if dx.len() < 2 {
        return vec![None; w.times.len()];
    }
    solve(w, prev, ball, dx[dx.len() / 2])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_pixels_on_both_sides_of_an_occlusion_and_keeps_the_gap() {
        let mut w = Window {
            mode: "marked".into(),
            frames: vec![120; 37 * AREA],
            times: (0..37).map(|i| (i as f64 - 12.) / 240.).collect(),
            address: [710., 500., 44.],
            camera: serde_json::Value::Null,
            trigger_s: 0.,
            trigger_confidence: 1.,
        };
        let mut prev = vec![None; 37];
        let empty = vec![None; 37];
        for (i, s) in prev.iter_mut().enumerate().take(11).skip(5) {
            *s = Some([110. + i as f64 * 50., 500.]);
        }
        // Even a convincing previous path cannot create motion on blank turf.
        assert!(follow(&w, &prev, &empty).iter().all(Option::is_none));
        for t in FIRST..=LAST {
            if t == ZERO {
                continue;
            }
            let x = 110 + t * 50;
            for y in 480..520 {
                let j = t * AREA + y * WIDTH + x;
                w.frames[j - 32..j + 32].fill(217);
                if (494..=497).contains(&y) {
                    w.frames[j - 29..j - 16].fill(255);
                }
            }
        }
        let xy = follow(&w, &prev, &empty);
        assert!(xy[ZERO].is_none());
        for t in [10, 11, 13, 14] {
            let [x, y] = xy[t].unwrap();
            assert!((x - (110 + t * 50) as f64).hypot(y - 500.) < 23.);
        }
        prev[11..].fill(Some([15., 15.]));
        assert_eq!(follow(&w, &prev, &empty), xy);
        w.times[8] = w.times[7];
        assert!(follow(&w, &prev, &empty).iter().all(Option::is_none));
        // The full stencil also works against a clipped sensor boundary.
        let m = Map::new(&w, ZERO, P::new(1880., 1030.), P::new(1980., 1140.), None);
        assert!(m.score(P::new(1900., 1060.), 44.) < 1e-6);
    }
}
