//! Lead horizontal spatial and temporal models. All image proposals are
//! computed before labels are read, using the same path at train and replay.
//! Inputs are native 1920 × 1080 Main luma, frame midpoint times in seconds
//! and the calibrated resting ball [x, y, diameter] in pixels. Independent
//! classifiers and landmark regressions share the motion segmentation.
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::camera_main::{HEIGHT, WIDTH};
const N: usize = 27;
type Observation = [f64; 5];
type Track = Vec<Observation>;
type Features = [f64; N];

#[derive(Debug, Serialize, Deserialize)]
pub struct Tracker {
    // Only pre-Main archives omit the native flag.
    #[serde(default)]
    native: bool,
    ball: Model,
    club: Model,
}

/// Main sensor inference for Play. Keep the two-model research archive
/// strict and ship only the fitted ball branch in this separate layout.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MainBallTracker {
    native: bool,
    ball: Model,
}

impl MainBallTracker {
    pub fn predict(
        &self,
        frames: &[u8],
        times: &[f64],
        address: [f64; 3],
    ) -> Result<Track, String> {
        if !self.native || self.ball.positives == 0 || self.ball.negatives == 0 {
            return Err("expected a fitted Main ball tracker".into());
        }
        let features = extract_objects::<WIDTH, HEIGHT, false>(frames, times, address)?;
        Ok(link(&features, times, address, Object::Ball, &self.ball))
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Model {
    weights: Features,
    // The club's leading face can be far from its foreground centroid.
    // Fit a signed x/y correction in units of the address ball diameter.
    offset: [Features; 2],
    positives: usize,
    negatives: usize,
    #[serde(skip)]
    examples: Vec<Example>,
}

#[derive(Debug)]
struct Example {
    f: Features,
    offset: Option<[f64; 2]>,
}

#[derive(Debug, Clone)]
struct Proposal {
    x: f64,
    y: f64,
    diameter: f64,
    f: Features,
    dim: Features,
    blurred: Features,
}

#[derive(Clone, Copy, PartialEq)]
enum Object {
    Ball,
    Club,
}

fn dot(a: &Features, b: &Features) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn sigmoid(x: f64) -> f64 {
    1. / (1. + (-x).exp())
}

impl Model {
    fn supervise(
        &mut self,
        candidates: &[Proposal],
        target: Option<[f64; 2]>,
        d: f64,
        obj: Object,
    ) {
        // Close misses and background proposals stay in the negative class.
        for p in candidates {
            let offset = target.and_then(|[x, y]| {
                let (dx, dy) = ((x - p.x) / d, (y - p.y) / d);
                let hit = match obj {
                    Object::Ball => dx.hypot(dy) < 0.62,
                    Object::Club => (dx - 0.7).hypot(dy) < 1.45,
                };
                hit.then_some([dx, dy])
            });
            // Same supervision on all photometric variants. Report the
            // number of original proposals in the exported model.
            for f in [p.f, p.dim, p.blurred] {
                self.examples.push(Example { f, offset });
            }
        }
    }

    fn counts(&self) -> Result<(usize, usize), String> {
        let pos = self.examples.iter().filter(|s| s.offset.is_some()).count();
        let neg = self.examples.len() - pos;
        if pos == 0 || neg == 0 {
            return Err(format!(
                "need foreground and background proposals ({pos}/{neg})"
            ));
        }
        Ok((pos, neg))
    }

    fn fit(&mut self, (pos, neg): (usize, usize)) {
        self.positives = pos / 3;
        self.negatives = neg / 3;
        self.weights = [0.; N];
        self.offset = [[0.; N]; 2];
        // Deterministic full-batch class-balanced logistic regression and
        // Huber landmark regression. All eligible misses, including those
        // next to the true object, are retained as hard negatives.
        for step in 0..220 {
            let mut g = [0.; N];
            let mut go = [[0.; N]; 2];
            for s in &self.examples {
                let probability = sigmoid(dot(&self.weights, &s.f));
                let error = if let Some(delta) = s.offset {
                    for k in 0..2 {
                        let e = (dot(&self.offset[k], &s.f) - delta[k]).clamp(-0.45, 0.45);
                        for (g, x) in go[k].iter_mut().zip(s.f) {
                            *g += e * x / pos as f64;
                        }
                    }
                    (probability - 1.) / pos as f64
                } else {
                    probability / neg as f64
                };
                for (g, x) in g.iter_mut().zip(s.f) {
                    *g += error * x;
                }
            }
            let rate = 0.3 / (1. + step as f64 * 0.005);
            for (w, g) in self.weights.iter_mut().zip(g) {
                *w -= rate * (g + 0.008 * *w);
            }
            for (axis, gradient) in self.offset.iter_mut().zip(go) {
                for (w, g) in axis.iter_mut().zip(gradient) {
                    *w -= 0.045 * (g + 0.015 * *w);
                }
            }
        }
        self.examples = vec![];
    }

    fn detect(&self, p: &Proposal, t: f64, d: f64, obj: Object) -> Observation {
        let limit = if obj == Object::Club { 1.8 } else { 0.15 };
        let shift = |k: usize| d * dot(&self.offset[k], &p.f).clamp(-limit, limit);
        [
            t,
            p.x + shift(0),
            p.y + shift(1),
            p.diameter,
            sigmoid(dot(&self.weights, &p.f)),
        ]
    }
}

struct Pixels<'a, const W: usize, const H: usize> {
    now: &'a [u8],
    background: &'a [u8],
    previous: &'a [u8],
    next: &'a [u8],
    bias: i16,
}

// Estimate a global exposure step and a robust noise floor from a
// deterministic grid. Fixed thresholds alone turn noisy luma into motion.
fn contrast_gate(now: &[u8], background: &[u8]) -> (i16, i16) {
    let mut hist = [0usize; 511];
    let mut n = 0;
    for i in (0..now.len()).step_by(127) {
        hist[255 + now[i] as usize - background[i] as usize] += 1;
        n += 1;
    }
    let mut mid = 0;
    let mut count = hist[0];
    while count <= n / 2 {
        mid += 1;
        count += hist[mid];
    }
    let mut mad = 0;
    count = hist[mid];
    while count <= n / 2 {
        mad += 1;
        if mid >= mad {
            count += hist[mid - mad];
        }
        if mid + mad < hist.len() {
            count += hist[mid + mad];
        }
    }
    (mid as i16 - 255, (2 * mad as i16 + 1).max(11))
}

fn axes(sx: f64, sy: f64, xy: f64) -> (f64, f64) {
    // A uniform disk of diameter D has directional variance D² / 16.
    // Blur along the flight axis changes mostly the major eigenvalue.
    let gap = (sx - sy).hypot(2. * xy);
    (
        (8. * (sx + sy - gap).max(0.)).sqrt(),
        (8. * (sx + sy + gap)).sqrt(),
    )
}

// Shading and detection thresholds can make the contrast-weighted core
// smaller than the geometric diameter. Estimate that optical bias on the
// stationary ball from a before/after difference, in this same burst.
fn diameter_gain<const W: usize, const H: usize>(
    background: &[u8],
    after: &[u8],
    [x, y, d]: [f64; 3],
) -> f64 {
    let (bias, threshold) = contrast_gate(after, background);
    let mut m = [0.; 6];
    for row in (y - d).max(0.) as usize..=((y + d) as usize).min(H - 1) {
        for col in (x - d).max(0.) as usize..=((x + d) as usize).min(W - 1) {
            let (u, v) = (col as f64 - x, row as f64 - y);
            let p = row * W + col;
            let w = background[p] as i16 - after[p] as i16 + bias;
            if w >= threshold && u * u + v * v <= (0.7 * d).powi(2) {
                for (s, z) in m.iter_mut().zip([1., u, v, u * u, u * v, v * v]) {
                    *s += w as f64 * z;
                }
            }
        }
    }
    if m[0] < 6. * d * d {
        return 1.;
    }
    let [_, u, v, uu, uv, vv] = m.map(|s| s / m[0]);
    let (minor, major) = axes(uu - u * u, vv - v * v, uv - u * v);
    if u.hypot(v) > 0.3 * d || minor < 0.65 * d || major > 1.6 * d || major > 1.7 * minor {
        return 1.;
    }
    (d / minor).clamp(0.85, 1.3)
}

impl<const W: usize, const H: usize> Pixels<'_, W, H> {
    // Polished faces can break into opposite-polarity components on a
    // dark shaft. Give the landmark regressor context from *both* sides
    // of the component, including the apparent edge of the frame.
    fn context(&self, x: f64, y: f64, d: f64) -> [f64; 5] {
        let mut acc = [0.; 6];
        for j in -5..=5 {
            for i in -5..=5 {
                let (u, v) = (0.4 * i as f64, 0.4 * j as f64);
                let col = (x + u * d).round() as isize;
                let row = (y + v * d).round() as isize;
                if !(0..W as isize).contains(&col) || !(0..H as isize).contains(&row) {
                    continue;
                }
                let p = row as usize * W + col as usize;
                let delta = self.now[p] as i16 - self.background[p] as i16 - self.bias;
                let w = ((delta.abs() as f64 - 8.) / 45.).clamp(0., 1.);
                for (s, z) in
                    acc.iter_mut()
                        .zip([1., u, v, u.abs(), v.abs(), delta.signum() as f64])
                {
                    *s += w * z;
                }
            }
        }
        let n = acc[0].max(1.);
        [acc[1] / n, acc[2] / n, acc[3] / n, acc[4] / n, acc[5] / n]
    }

    fn component(
        &self,
        group: &[usize],
        a: [f64; 3],
        positive: bool,
        obj: Object,
    ) -> Option<Proposal> {
        let [ax, ay, d] = a;
        let ball = obj == Object::Ball;
        let bottom = group.iter().map(|p| p / W).max()? as f64;
        // A dark shaft often merges into the club. Restrict the motion
        // moments to the distal head-sized region, preserving the full span
        // as a classifier cue. A ball uses the whole bright streak.
        let mut xmin = W;
        let mut xmax = 0;
        let mut top = H;
        let mut m = [0.; 9];
        let mut area = 0.;
        for &p in group {
            let (x, y) = (p % W, p / W);
            top = top.min(y);
            if !ball && bottom - y as f64 > 2.55 * d {
                continue;
            }
            xmin = xmin.min(x);
            xmax = xmax.max(x);
            let (x, y) = (x as f64, y as f64);
            let w = (self.now[p] as i16 - self.background[p] as i16 - self.bias).abs() as f64;
            let temporal = (self.now[p].abs_diff(self.previous[p]) as f64
                + self.now[p].abs_diff(self.next[p]) as f64)
                / 2.;
            area += 1.;
            for (sum, v) in m.iter_mut().zip([
                1.,
                x,
                y,
                x * x,
                x * y,
                y * y,
                w,
                temporal,
                self.now[p] as f64,
            ]) {
                *sum += w * v;
            }
        }
        let weight = m[0];
        let [_, x, y, xx, xy, yy, contrast, temporal, light] = m.map(|s| s / weight);
        let (dx, dy) = ((x - ax) / d, (y - ay) / d);
        let (sx, sy) = (xx - x * x, yy - y * y);
        let (minor, major) = axes(sx, sy, xy - x * y);
        let width = (xmax + 1 - xmin) as f64 / d;
        let height = (bottom + 1. - top as f64) / d;
        let thickness = minor / d;
        let length = major / d;
        if temporal < 4. || area < 0.06 * d * d || thickness < 0.18 {
            return None;
        }
        if ball {
            if xmax == W - 1
                || top == 0
                || bottom == (H - 1) as f64
                || dx < 0.65
                || dy > 2. + 0.28 * dx
                || dy < -3. - 2. * dx
                || thickness > 2.65
                || length > 12.
            {
                return None;
            }
        } else if dx > 0.1
            || (xmin == 0 && width < 1.)
            || dy > 8. - 0.5 * dx
            || dy < -12. + 0.7 * dx
            || width > 12.
            || length > 12.
        {
            return None;
        }
        // A flight streak is usually aligned with the ray from address.
        // Suppress this cue on round blobs where the long axis is unstable.
        let transverse = (sx * dy * dy + sy * dx * dx - 2. * (xy - x * y) * dx * dy)
            / (dx * dx + dy * dy).max(1e-5);
        let misalignment = ((transverse - minor * minor / 16.) / (sx + sy)).clamp(0., 1.);
        let compact = area / (width * height.min(if ball { height } else { 2.55 }) * d * d);
        let ratio = temporal / contrast;
        let [mx, my, wx, wy, sign] = if ball { [0.; 5] } else { self.context(x, y, d) };
        // Deterministic training perturbations, not extra independent
        // observations. Model dimmer luma and the effect of finite exposure
        // on the long axis, contrast, extent and fill of a moving component.
        // Do not change measured positions, minor axis or labels.
        let features = |gain: f64, spread: f64| {
            [
                1.,
                if positive { 1. } else { -1. },
                (gain * contrast / 80.).min(1.5),
                (gain * temporal / 80.).min(1.5),
                ratio.min(1.5),
                (gain.sqrt() * light / 255.).min(1.),
                (dx / 24.).clamp(-1.5, 1.5),
                (dy / 8.).clamp(-1.5, 1.5),
                (dy.abs() / (3. + dx.abs())).min(1.5),
                ((width + spread) / 3.).min(1.5),
                ((height + 0.25 * spread) / 3.).min(1.5),
                (compact / (1. + 0.16 * spread)).min(1.),
                thickness.min(2.),
                (length.hypot(spread) / 3.).min(1.5),
                thickness / length.hypot(spread),
                (thickness - 1.).abs().min(1.5),
                ((area / (d * d) + thickness * spread * 0.72) / 3.).min(1.5),
                ((bottom - y) / d + 0.125 * spread).min(1.5),
                ((xmax as f64 - x) / d + 0.5 * spread).min(2.),
                misalignment / (1. + spread),
                mx,
                my,
                wx,
                wy,
                sign,
                if ball { 0. } else { (xy - x * y) / (sx + sy) },
                if ball { 0. } else { (2. - x / d).max(0.) },
            ]
        };
        Some(Proposal {
            x,
            y,
            diameter: if ball { minor } else { 0. },
            f: features(1., 0.),
            dim: features(0.4, 0.),
            blurred: features(0.28, 2.5),
        })
    }
}

#[derive(Default)]
struct Frame {
    ball: Vec<Proposal>,
    club: Vec<Proposal>,
}

fn extract<const W: usize, const H: usize>(
    frames: &[u8],
    times: &[f64],
    a: [f64; 3],
) -> Result<Vec<Frame>, String> {
    extract_objects::<W, H, true>(frames, times, a)
}

fn extract_objects<const W: usize, const H: usize, const INCLUDE_CLUB: bool>(
    frames: &[u8],
    times: &[f64],
    a: [f64; 3],
) -> Result<Vec<Frame>, String> {
    let size = W * H;
    if times.len() < 3
        || frames.len() != times.len().saturating_mul(size)
        || times.iter().any(|t| !t.is_finite())
        || times.windows(2).any(|w| w[0] >= w[1])
        || !(0.0..W as f64).contains(&a[0])
        || !(0.0..H as f64).contains(&a[1])
        || !(2.0..=80.).contains(&a[2])
    {
        return Err("invalid Lead pixels, clock or address".into());
    }
    let at = |i| &frames[i * size..(i + 1) * size];
    // A short native burst can have just two frames before departure.
    // Keep the moving ball out of the background in that case.
    let background: Vec<u8> = if W == WIDTH && times[2] >= 0. {
        at(0).to_vec()
    } else {
        (0..size)
            .map(|p| {
                let (u, v, w) = (at(0)[p], at(1)[p], at(2)[p]);
                u.min(v).max(w.min(u.max(v)))
            })
            .collect()
    };
    let mut mask = vec![0u8; size];
    let gain = diameter_gain::<W, H>(&background, at(times.len() - 1), a);
    let mut group = Vec::new();
    let mut result = Vec::with_capacity(times.len());
    for i in 0..times.len() {
        // The first image has no preceding motion evidence.
        if i == 0 {
            result.push(Frame::default());
            continue;
        }
        let (bias, threshold) = contrast_gate(at(i), &background);
        let pixels = Pixels::<W, H> {
            now: at(i),
            previous: at(i.saturating_sub(1)),
            next: at((i + 1).min(times.len() - 1)),
            background: &background,
            bias,
        };
        let mut frame = Frame::default();
        for (m, (&n, &b)) in mask.iter_mut().zip(pixels.now.iter().zip(&background)) {
            let delta = n as i16 - b as i16 - bias;
            *m = if delta.abs() < threshold {
                0
            } else if delta > 0 {
                1
            } else {
                2
            };
        }
        // Four-neighbour connected components of signed temporal contrast.
        for first in 0..size {
            let kind = mask[first];
            if kind == 0 {
                continue;
            }
            mask[first] = 0;
            group.clear();
            group.push(first);
            let mut head = 0;
            while head < group.len() {
                let p = group[head];
                head += 1;
                let mut visit = |q| {
                    if mask[q] == kind {
                        mask[q] = 0;
                        group.push(q);
                    }
                };
                if p % W > 0 {
                    visit(p - 1);
                }
                if p % W < W - 1 {
                    visit(p + 1);
                }
                if p >= W {
                    visit(p - W);
                }
                if p < size - W {
                    visit(p + W);
                }
            }
            if group.len() < 5 || group.len() > size / 6 {
                continue;
            }
            // Include both polarities. The departing club often resembles
            // a dark ball-sized streak and provides useful hard negatives.
            if first % W >= (a[0] - 5. * a[2]).max(0.) as usize {
                if let Some(mut p) = pixels.component(&group, a, kind == 1, Object::Ball) {
                    p.diameter *= gain;
                    frame.ball.push(p);
                }
            }
            if INCLUDE_CLUB {
                if let Some(p) = pixels.component(&group, a, kind == 1, Object::Club) {
                    frame.club.push(p);
                }
            }
        }
        result.push(frame);
    }
    Ok(result)
}

struct Node {
    frame: usize,
    point: Observation,
    score: f64,
    prev: Option<usize>,
}

// Search from address outwards, reversing time on the incoming club.
// Changes in perspective permit smooth acceleration and missed frames.
fn link(frames: &[Frame], times: &[f64], a: [f64; 3], obj: Object, model: &Model) -> Track {
    let ball = obj == Object::Ball;
    let sign = if ball { 1. } else { -1. };
    let d = a[2];
    let mut nodes: Vec<Node> = vec![];
    let mut best = None;
    let mut best_score = 0.;
    for frame in 0..frames.len() {
        let i = if ball {
            frame
        } else {
            frames.len() - 1 - frame
        };
        let options = if ball {
            &frames[i].ball
        } else {
            &frames[i].club
        };
        let mut points: Vec<_> = options
            .iter()
            .map(|p| model.detect(p, times[i], d, obj))
            .filter(|p| p[4] > if ball { 0.24 } else { 0.16 })
            .collect();
        points.sort_by(|p, q| q[4].total_cmp(&p[4]));
        for mut point in points.into_iter().take(16) {
            // A truncated head may be little more than the shaft. Give
            // such observations less influence on the speed estimate.
            if !ball {
                if point[1] < 0.8 * d {
                    continue;
                }
                point[4] *= (point[1] / (2. * d)).min(1.);
            }
            let [t, x, y, _, confidence] = point;
            let dx = sign * (x - a[0]) / d;
            let dy = (y - a[1]) / d;
            if dx < if ball { 0.35 } else { 0.95 } {
                continue;
            }
            let reward = confidence * 1.6 + 0.15;
            let mut score = reward - 0.07 * dx - 0.04 * dy.abs();
            let mut prev = None;
            for (k, n) in nodes.iter().enumerate().rev() {
                if frame == n.frame {
                    continue;
                }
                if frame - n.frame > 4 {
                    break;
                }
                let p = n.point;
                let dt = (t - p[0]).abs() * 240.;
                let vx = sign * (x - p[1]) / d / dt;
                let vy = (y - p[2]) / d / dt;
                if !(0.3..=17.).contains(&vx) || vy.abs() > 2. * vx + 1. {
                    continue;
                }
                let mut penalty = 0.18 * (dt - 1.).max(0.);
                if ball {
                    let miss = (dy * vx - dx * vy).abs() / vx.hypot(vy);
                    if miss > 1.3 + dx * 0.18 {
                        continue;
                    }
                    penalty += 0.5 * miss / (1. + dx * 0.1);
                }
                if let Some(j) = n.prev {
                    let q = nodes[j].point;
                    let old_dt = (p[0] - q[0]).abs() * 240.;
                    let prev_x = sign * (p[1] - q[1]) / d / old_dt;
                    let prev_y = (p[2] - q[2]) / d / old_dt;
                    let dv = (vx - prev_x).hypot(vy - prev_y);
                    let relative = dv / (0.8 + vx.max(prev_x));
                    if relative > if ball { 0.62 } else { 0.85 } {
                        continue;
                    }
                    penalty += relative * if ball { 1.8 } else { 1.2 };
                }
                let next = n.score + reward - penalty;
                if next > score {
                    score = next;
                    prev = Some(k);
                }
            }
            if prev.is_some() && score > best_score {
                best_score = score;
                best = Some(nodes.len());
            }
            nodes.push(Node {
                frame,
                point,
                score,
                prev,
            });
        }
    }
    let mut path = vec![];
    while let Some(k) = best {
        path.push(nodes[k].point);
        best = nodes[k].prev;
    }
    if ball {
        path.reverse();
    }
    path
}

impl Default for Tracker {
    fn default() -> Self {
        Self {
            native: true,
            ball: Model::default(),
            club: Model::default(),
        }
    }
}

impl Tracker {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn is_main(&self) -> bool {
        self.native
    }

    /// Accumulate one labelled training clip. Use a fresh tracker and
    /// replay the entire training split when new scenes are available.
    pub fn add(
        &mut self,
        frames: &[u8],
        times: &[f64],
        address: [f64; 3],
        labels: &[Value],
    ) -> Result<(), String> {
        if labels.len() != times.len() {
            return Err("inconsistent Lead target length".into());
        }
        if !self.native {
            return Err("archived detector cannot accept Main training data".into());
        }
        let extracted = extract::<WIDTH, HEIGHT>(frames, times, address)?;
        let target = |row: &Value, name: &str| -> Result<Option<[f64; 2]>, String> {
            if row[format!("{name}_target")] != true || row[format!("{name}_visible")] != true {
                return Ok(None);
            }
            let px = &row[format!("{name}_px")];
            Ok(Some([
                px[0].as_f64().ok_or("target x")?,
                px[1].as_f64().ok_or("target y")?,
            ]))
        };
        // Validate the whole clip before adding any examples. A malformed
        // last frame must not leave a partial duplicate after a retry.
        let mut truth = Vec::with_capacity(labels.len());
        for row in labels {
            truth.push((target(row, "ball")?, target(row, "club")?));
        }
        for (p, (ball, club)) in extracted.iter().zip(truth) {
            self.ball.supervise(&p.ball, ball, address[2], Object::Ball);
            self.club.supervise(&p.club, club, address[2], Object::Club);
        }
        Ok(())
    }

    /// Fit both models and release the training examples.
    pub fn fit(&mut self) -> Result<(), String> {
        let ball = self.ball.counts().map_err(|e| format!("ball model: {e}"))?;
        let club = self.club.counts().map_err(|e| format!("club model: {e}"))?;
        self.ball.fit(ball);
        self.club.fit(club);
        Ok(())
    }

    /// Return flight and approach tracks in chronological order. Each
    /// observation contains the measured frame time, x, y, apparent diameter
    /// (zero for a club) and an uncalibrated classifier score. Missing
    /// frames are never filled, and a missing track is empty.
    pub fn predict(
        &self,
        frames: &[u8],
        times: &[f64],
        address: [f64; 3],
    ) -> Result<(Track, Track), String> {
        if self.ball.positives == 0 || self.club.positives == 0 {
            return Err("tracker is not fitted".into());
        }
        let extracted = if self.native {
            extract::<WIDTH, HEIGHT>(frames, times, address)?
        } else {
            extract::<960, 540>(frames, times, address)?
        };
        let run = |obj, model| link(&extracted, times, address, obj, model);
        Ok((run(Object::Ball, &self.ball), run(Object::Club, &self.club)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const W: usize = WIDTH;
    const H: usize = HEIGHT;
    const SIZE: usize = W * H;
    fn disk(image: &mut [u8], x: usize, y: usize, r: usize, luma: u8) {
        for j in y - r..=y + r {
            for i in x - r..=x + r {
                if i.abs_diff(x).pow(2) + j.abs_diff(y).pow(2) <= r * r {
                    image[j * W + i] = luma;
                }
            }
        }
    }

    #[test]
    fn fit_link_and_replay_independent_of_trigger() {
        let address = [300., 250., 12.];
        let mut tracker = Tracker::new();
        let mut labels = vec![];
        let mut frames = vec![101; 12 * SIZE];
        let mut times = vec![];
        for (i, image) in frames.chunks_mut(SIZE).enumerate() {
            let elapsed = i.saturating_sub(6);
            let ball = [300 + 55 * elapsed, 250 - 12 * elapsed];
            let club = [300 - 38 * (6usize.saturating_sub(i)), 250];
            disk(image, ball[0], ball[1], 6, 230);
            // Simulate a missing ball frame and two types of clutter.
            if i == 9 {
                disk(image, ball[0], ball[1], 6, 101);
            }
            if (3..6).contains(&i) {
                disk(image, club[0] - 4, club[1], 12, 30);
            }
            if i == 4 || i == 8 {
                disk(image, 470, 120, 4, 175);
                disk(image, 172, 135, 4, 70);
            }
            times.push((i as f64 - 6.) / 240.);
            labels.push(
                json!({"club_target": (3..6).contains(&i), "club_visible": true,
                "club_px": club, "ball_target": i > 6, "ball_visible": i != 9,
                "ball_px": ball}),
            );
        }
        assert!(tracker.predict(&frames, &times, address).is_err());
        tracker.add(&frames, &times, address, &labels).unwrap();
        tracker.fit().unwrap();
        assert_eq!(tracker.ball.positives, 4);
        assert_eq!(tracker.club.positives, 3);
        let serialized = serde_json::to_vec(&tracker).unwrap();
        let copy: Tracker = serde_json::from_slice(&serialized).unwrap();
        let shifted: Vec<_> = times.iter().map(|t| t + 0.009).collect();
        let (ball, club) = copy.predict(&frames, &shifted, address).unwrap();
        assert_eq!(ball.len(), 4, "{ball:?}");
        assert_eq!(club.len(), 3, "{club:?}");
        assert_eq!(ball[0][0], shifted[7]);
        assert!((ball[0][3] - 12.).abs() < 1.);
        assert!((club[0][1] - 186.).abs() < 1.);
        // Previously unseen dimmer, elongated motion. A shaft-like
        // distractor crosses the flight side without originating at address.
        for (i, image) in frames.chunks_mut(SIZE).enumerate().skip(7) {
            image.fill(101);
            let x = 300 + 55 * (i - 6);
            let y = 250 - 12 * (i - 6);
            for s in 0..=30 {
                disk(image, x + s - 15, y + 3 - s / 5, 5, 131);
                disk(image, x + 42, 66 + s, 2, 170);
            }
        }
        let (blurred, _) = copy.predict(&frames, &times, address).unwrap();
        assert_eq!(blurred.len(), 5, "{blurred:?}");
        assert!((blurred[2][1] - 465.).abs() < 2.);
        // Global exposure change and independent sensor noise.
        let mut state = 5u32;
        for (i, p) in frames.iter_mut().enumerate() {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let gain = if i >= 7 * SIZE { 16 } else { 0 };
            *p = (*p as i32 + gain + (state >> 16) as i32 % 31 - 15).clamp(0, 255) as u8;
        }
        let (noisy, _) = copy.predict(&frames, &times, address).unwrap();
        assert_eq!(noisy.len(), 5, "{noisy:?}");
        assert!((noisy[2][1] - 465.).abs() < 2.);
        frames.fill(128);
        assert_eq!(
            copy.predict(&frames, &times, address).unwrap(),
            (vec![], vec![])
        );
    }

    #[test]
    fn diameter_gain_requires_a_disappearing_ball() {
        let after = vec![70; SIZE];
        let mut before = after.clone();
        let address = [310., 240., 14.];
        disk(&mut before, 310, 240, 6, 210);
        assert_eq!(diameter_gain::<W, H>(&before, &before, address), 1.);
        let gain = diameter_gain::<W, H>(&before, &after, address);
        assert!((gain * 12. - 14.).abs() < 0.5);
    }

    #[test]
    fn invalid_inputs_are_errors() {
        let mut tracker = Tracker::new();
        assert!(tracker.fit().is_err());
        assert!(tracker.add(&[], &[0.], [0.; 3], &[]).is_err());
        let pixels = vec![0; SIZE * 3];
        assert!(extract::<W, H>(&pixels, &[0., 1., 1.], [25., 10., 5.]).is_err());
        assert!(extract::<W, H>(&pixels, &[0., 1., 2.], [25., 10., f64::NAN]).is_err());
    }
}
