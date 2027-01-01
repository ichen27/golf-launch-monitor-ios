//! Follow a visible shaft in native sensor coordinates. The direction here is
//! a projection in one frame. It cannot resolve 3-D lean or dynamic loft.
use lead::{
    camera_main::{HEIGHT, WIDTH},
    field::Window,
};
use serde_json::Value;

const AREA: usize = WIDTH * HEIGHT;
const FRAMES: usize = 37;
const ROWS: usize = 42;
type Point = [f64; 2];
type Segment = [Point; 2];

#[derive(Clone, Copy)]
struct Candidate {
    slope: f64,
    offset: f64,
    strength: f64,
    line: Segment,
}

// Both flanks must agree that the middle is lighter (or darker). A shaft
// reflecting a bright lamp can reverse this polarity along its length.
fn ridge(mid: f64, left: f64, right: f64) -> f64 {
    (mid - left.max(right)).max(left.min(right) - mid).max(0.)
}

fn sample(frames: &[u8], index: usize) -> f64 {
    let mut sum = 0u16;
    for q in [index - WIDTH, index, index + WIDTH] {
        sum += u16::from(frames[q - 1]) + u16::from(frames[q]) + u16::from(frames[q + 1]);
    }
    f64::from(sum) / 9.
}

// Look for a line that both crosses the current row and moves past this
// sensor location. Suppress stationary shoe seams and a passing ball.
fn row(w: &Window, i: usize, [cx, cy]: Point, ball: Option<Point>, height: f64) -> Vec<f64> {
    let d = w.address[2];
    let mut result = vec![0.; WIDTH];
    let y = (cy - height * d).round();
    let wide = (0.54 * d).round() as usize;
    let narrow = (0.26 * d).round() as usize;
    if !(1.0..(HEIGHT - 1) as f64).contains(&y) {
        return result;
    }
    let half = (2. + height * 0.7) * d;
    let lo = ((cx - half).max(0.) as usize).max(wide + 1);
    let hi = ((cx + half).max(0.) as usize).min(WIDTH - wide - 1);
    let center = i * AREA + y as usize * WIDTH;
    let luma = |p| sample(&w.frames, p);
    for (x, v) in result.iter_mut().enumerate().take(hi).skip(lo) {
        if ball
            .is_some_and(|[bx, by]| (bx - x as f64).powi(2) + (by - y).powi(2) < (0.8 * d).powi(2))
        {
            continue;
        }
        let p = center + x;
        let mid = luma(p);
        let motion = ridge(mid, luma(p - AREA), luma(p + AREA));
        if motion < 7. {
            continue;
        }
        let contrast = |r: usize| ridge(mid, luma(p - r), luma(p + r));
        let edge = contrast(narrow).max(0.80 * contrast(wide));
        *v = (motion / 38.).min(1.) * (edge / 34.).min(1.);
    }
    // A broad motion streak can have a flat contrast maximum. Favour its
    // centre by pooling over a fraction of the ball diameter.
    let radius = (d * 0.14).round() as usize;
    let mut pooled = vec![0.; WIDTH];
    for x in lo..hi {
        pooled[x] = result[x - radius..=x + radius].iter().sum::<f64>() / (2 * radius + 1) as f64;
    }
    pooled
}

fn candidates(
    w: &Window,
    i: usize,
    head: Point,
    ball: Option<Point>,
    hint: Option<Segment>,
) -> Vec<Candidate> {
    let [cx, cy] = head;
    let d = w.address[2];
    let height = |j: usize| 0.95 + 0.18 * j as f64;
    let evidence: Vec<_> = (0..ROWS)
        .map(|j| row(w, i, head, ball, height(j)))
        .collect();
    let mut result = Vec::new();
    // Search above the head, allowing the hosel offset to change with
    // perspective. A cast shadow on the floor generally runs much flatter.
    for k in -40..=40 {
        let slope = f64::from(k) * 0.015;
        for n in -12..=31 {
            let offset = f64::from(n) * 0.05;
            let point = |h: f64| [cx + d * (offset + slope * (h - 0.65)), cy - d * h];
            let mut strength = 0.;
            let mut supported = [0; ROWS];
            let mut count = 0;
            for (j, r) in evidence.iter().enumerate() {
                let x = point(height(j))[0].round();
                if !(0.0..WIDTH as f64).contains(&x) {
                    continue;
                }
                let value = r[x as usize];
                if value >= 0.12 {
                    supported[count] = j;
                    count += 1;
                }
                strength += value;
            }
            // Trim the outermost vote on each side. One stray pixel above
            // a short glint must not turn it into a long shaft segment.
            if count < 9 || strength < 2.8 {
                continue;
            }
            let (first, last) = (supported[1], supported[count - 2]);
            if last - first < 15 || height(first) > 4.5 {
                continue;
            }
            // Use a prior short local segment only to break close ties.
            if let Some([[hx, hy], _]) = hint {
                if (point((cy - hy) / d)[0] - hx).abs() < 0.18 * d {
                    strength *= 1.035;
                }
            }
            let line = [point(height(first)), point(height(last))];
            result.push(Candidate {
                slope,
                offset,
                strength,
                line,
            });
        }
    }
    result.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    result
}

// Guard against a strong moving shadow winning one exposure outright.
// The gate is a loose image rotation bound per 240 Hz sample. It never
// averages endpoints or creates a line between two observed exposures.
fn consistent(options: &[Vec<Candidate>], peaks: &[Option<Candidate>]) -> Vec<Option<Segment>> {
    let step = 11_f64.to_radians();
    let delta = |a: Candidate, b: Candidate| (a.slope.atan() - b.slope.atan()).abs();
    let mut checked = peaks.to_vec();
    for i in 1..peaks.len() - 1 {
        let (Some(a), Some(p), Some(b)) = (peaks[i - 1], peaks[i], peaks[i + 1]) else {
            continue;
        };
        if delta(a, b) > 2. * step || (delta(a, p) <= step && delta(p, b) <= step) {
            continue;
        }
        // Only reconsider this frame when the two *original* adjacent
        // detections agree. Never let a replacement support another one.
        checked[i] = options[i].iter().copied().find(|&q| {
            delta(a, q) <= step
                && delta(q, b) <= step
                && ((a.offset - q.offset).abs() < 0.85 || (b.offset - q.offset).abs() < 0.85)
        });
    }
    let mut lines: Vec<_> = checked.iter().map(|v| v.map(|p| p.line)).collect();
    for (i, pair) in checked.windows(2).enumerate() {
        // An unresolved jump (including consecutive bad proposals) has
        // no reliable side. Leave both endpoints unreported.
        if matches!(pair,[Some(a),Some(b)] if delta(*a,*b)>step) {
            lines[i] = None;
            lines[i + 1] = None;
        }
    }
    lines
}

/// Return visible [headward, gripward] segment endpoints per exposure, in native pixels.
pub(super) fn follow(
    w: &Window,
    club: &[Option<Point>],
    ball: &[Option<Point>],
    contact: &Value,
) -> Vec<Option<Segment>> {
    let d = w.address[2];
    if w.frames.len() != FRAMES * AREA || !(8.0..=160.).contains(&d) {
        return vec![None; FRAMES];
    }
    let mut peaks = vec![None; FRAMES];
    let mut options = vec![Vec::new(); FRAMES];
    for (i, slot) in options.iter_mut().enumerate().take(FRAMES - 1).skip(1) {
        let Some(&Some(head)) = club.get(i) else {
            continue;
        };
        if !(0.0..WIDTH as f64).contains(&head[0]) || !(0.0..HEIGHT as f64).contains(&head[1]) {
            continue;
        }
        let mask = ball
            .get(i)
            .copied()
            .flatten()
            .or_else(|| (i <= 12).then_some([w.address[0], w.address[1]]));
        let hint = contact["geometry"]["exposures"]
            .as_array()
            .and_then(|xs| xs.iter().find(|x| x["frame"] == i))
            .and_then(|x| serde_json::from_value(x["shaft_line_px"].clone()).ok());
        *slot = candidates(w, i, head, mask, hint);
    }
    // A weak observation requires a nearby independent detection. Neighbors
    // may resolve ambiguity but can never fill an unobserved frame.
    for i in 1..FRAMES - 1 {
        let mut best = 0.;
        for proposal in &options[i] {
            let mut score = proposal.strength;
            let mut agree = false;
            for j in [i - 1, i + 1] {
                if let Some(other) = options[j].first() {
                    let shift = (other.offset - proposal.offset).abs();
                    let delta = (other.slope - proposal.slope).abs();
                    if delta <= 0.17 && shift < 0.85 {
                        agree = true;
                        score *= 1.25;
                    }
                }
            }
            if score > best && (agree || proposal.strength >= 6.) {
                best = score;
                peaks[i] = Some(*proposal);
            }
        }
    }
    consistent(&options, &peaks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn window() -> Window {
        Window {
            frames: vec![0; FRAMES * AREA],
            times: (0..FRAMES).map(|i| (i as f64 - 12.) / 240.).collect(),
            address: [910., 650., 40.],
            camera: Value::Null,
            mode: String::new(),
            trigger_s: 0.,
            trigger_confidence: 1.,
        }
    }

    #[test]
    fn strong_shadow_needs_a_visible_consistent_alternative() {
        let ray = |slope: f64| Candidate {
            slope,
            offset: 0.45,
            strength: 12.,
            line: [[70., 210.], [70. + slope * 180., 30.]],
        };
        let (before, after, shadow, visible) = (ray(-0.06), ray(-0.23), ray(0.55), ray(-0.12));
        let peaks = [Some(before), Some(shadow), Some(after)];
        let mut options = [vec![before], vec![shadow], vec![after]];
        let lines = consistent(&options, &peaks);
        assert_eq!(lines, [Some(before.line), None, Some(after.line)]);
        options[1].push(visible);
        assert_eq!(consistent(&options, &peaks)[1], Some(visible.line));
        let peaks = [Some(before), Some(shadow), Some(shadow), Some(after)];
        let options = [vec![before], vec![shadow], vec![shadow], vec![after]];
        assert!(consistent(&options, &peaks).iter().all(Option::is_none));
    }

    #[test]
    fn follows_reversing_contrast_without_filling_gaps() {
        let mut w = window();
        let mut club = vec![None; FRAMES];
        let mut ball = vec![None; FRAMES];
        for (i, head) in club.iter_mut().enumerate().take(15).skip(8) {
            let cx = 900 + ((i as i32 - 11) * 50);
            if (9..=13).contains(&i) {
                *head = Some([f64::from(cx), 650.]);
            }
            for y in 280..630 {
                let row = i * AREA + y * WIDTH;
                w.frames[row + 620..row + 1150].fill(122);
                // An equally long stationary bright line.
                w.frames[row + 938..row + 948].fill(245);
                if i != 11 && (9..=13).contains(&i) {
                    let x = (cx + 20) as usize + (650 - y) / 8;
                    w.frames[row + x - 5..row + x + 6].fill(if y > 473 { 220 } else { 25 });
                }
            }
        }
        ball[10] = Some([895., 565.]);
        let hint = json!({"geometry":{"exposures":[{
            "frame":11,"shaft_line_px":[[942.,610.],[942.,550.]]
        }]}});
        let lines = follow(&w, &club, &ball, &hint);
        assert_eq!(lines.len(), FRAMES);
        assert_eq!(lines.iter().flatten().count(), 4);
        assert!(lines[11].is_none());
        for i in [9, 10, 12, 13] {
            let [[x, y], [u, v]] = lines[i].unwrap();
            assert!(y - v > 100.);
            assert!(((u - x) / (y - v) - 0.125).abs() < 0.03);
            let expected = club[i].unwrap()[0] + 20. + (650. - y) / 8.;
            assert!((x - expected).abs() < 6.);
        }
    }

    #[test]
    fn rejects_flat_shadow_short_glint_and_missing_data() {
        let mut w = window();
        let mut club = vec![None; FRAMES];
        club[11] = Some([900., 650.]);
        club[12] = Some([900., 650.]);
        for y in 280..630 {
            let x = 920 + (650 - y) * 2;
            let p = 11 * AREA + y * WIDTH + x;
            w.frames[p - 6..p + 6].fill(200);
            if y > 542 {
                let q = 12 * AREA + y * WIDTH + 940;
                w.frames[q - 6..q + 6].fill(225);
            }
        }
        assert!(follow(&w, &club, &[], &Value::Null)
            .iter()
            .all(Option::is_none));
        w.frames.truncate(AREA);
        assert!(follow(&w, &club, &[], &Value::Null)
            .iter()
            .all(Option::is_none));
    }
}
