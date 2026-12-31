//! Motion blur in real 240 Hz frames. Refine a tracked landmark along its
//! measured direction from the two ends of the luminous trail. Never use
//! supplied shot time, expected speed, or TrackMan results.
use glam::DVec2;

const W: usize = 960;
const H: usize = 540;
type Point = [f64; 5];
fn position(p: &Point) -> DVec2 {
    DVec2::new(p[1], p[2])
}
fn direction(track: &[Point], i: usize) -> Option<DVec2> {
    let left = &track[i.saturating_sub(1)];
    let right = &track[(i + 1).min(track.len() - 1)];
    let v = (position(right) - position(left)) / ((right[0] - left[0]) * 240.);
    (v.is_finite() && v.x > 7. && v.length() < 170.).then_some(v)
}
fn sample(frame: &[u8], p: DVec2) -> f64 {
    let (x, y) = (p.x.floor() as usize, p.y.floor() as usize);
    let (s, t) = (p.x - x as f64, p.y - y as f64);
    let row = |j: usize| frame[j * W + x] as f64 * (1. - s) + frame[j * W + x + 1] as f64 * s;
    row(y) * (1. - t) + row(y + 1) * t
}
fn refine(frames: &[u8], i: usize, mut p: Point, velocity: DVec2, a: [f64; 3]) -> Option<Point> {
    let start = position(&p);
    let len = velocity.length();
    let along = velocity / len;
    let across = along.perp();
    let scale = a[2].clamp(6., 30.);
    let radius = (0.66 * len + scale).ceil() as i32;
    let half = (scale * 0.62).ceil() as i32;
    // Do not let a club/address overlap or a clipped streak bias the velocity.
    if (start - DVec2::new(a[0], a[1])).dot(along) < 0.65 * len + scale * 0.6 {
        return None;
    }
    let at = |j: usize| &frames[j * W * H..(j + 1) * W * H];
    let mut profile = Vec::new();
    for x in -radius..=radius {
        let mut intensity = 0.;
        let mut moment = 0.;
        for y in -half..=half {
            let uv = start + along * x as f64 + across * y as f64;
            if !(0.0..959.).contains(&uv.x) || !(0.0..539.).contains(&uv.y) {
                continue;
            }
            let background = sample(at(0), uv).min(sample(at(2), uv));
            let delta = (sample(at(i), uv) - background - 7.).max(0.);
            let w = delta.min(140.);
            intensity += w;
            moment += w * y as f64;
        }
        profile.push((intensity, moment));
    }
    let mut sorted = profile.iter().map(|p| p.0).collect::<Vec<_>>();
    sorted.sort_by(f64::total_cmp);
    let peak = sorted[sorted.len() * 9 / 10];
    if peak < 85. {
        return None;
    }
    let mut span = vec![];
    for threshold in [0.28, 0.45, 0.60] {
        let lev = threshold * peak;
        let cross = |s: (f64, f64)| (lev - s.0) / (s.1 - s.0);
        let l = profile
            .windows(2)
            .position(|w| w[0].0 < lev && w[1].0 >= lev)?;
        let r = profile
            .windows(2)
            .rposition(|w| w[0].0 >= lev && w[1].0 < lev)?;
        if l >= r || l == 0 || r + 2 >= profile.len() {
            return None;
        }
        let x = l as f64 + cross((profile[l].0, profile[l + 1].0)) - radius as f64;
        let z = r as f64 + cross((profile[r].0, profile[r + 1].0)) - radius as f64;
        if (z - x) < 0.4 * len || (z - x) > 1.45 * len + 5. {
            return None;
        }
        span.push((x + z) * 0.5);
    }
    span.sort_by(f64::total_cmp);
    let dx = span[1];
    if span[2] - span[0] > 4. || dx.abs() > len * 0.22 {
        return None;
    }
    let (m, total) = profile
        .iter()
        .filter(|v| v.0 > 0.4 * peak)
        .fold((0., 0.), |(m, t), v| (m + v.1, t + v.0));
    let dy = m / total;
    if !dy.is_finite() || dy.abs() > scale * 0.3 {
        return None;
    }
    let xy = start + dx * along + dy * across;
    p[1] = xy.x;
    p[2] = xy.y;
    Some(p)
}
pub fn centers(frames: &[u8], times: &[f64], track: &[Point], address: [f64; 3]) -> Vec<Point> {
    if times.len() < 3 || frames.len() != W * H * times.len() || track.len() < 2 {
        return vec![];
    }
    track
        .iter()
        .enumerate()
        .filter_map(|(i, &p)| {
            let frame = times.iter().position(|&t| t == p[0])?;
            refine(frames, frame, p, direction(track, i)?, address)
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_blur_and_partial_first_exposure() {
        let mut frames = vec![30; W * H * 6];
        let times: Vec<_> = (0..6).map(|i| i as f64 / 240.).collect();
        let mut trace = vec![];
        for (i, &t) in times.iter().enumerate().skip(3) {
            let x = 300 + (i - 3) * 60;
            for y in 195..206 {
                for u in x - 27..=x + 27 {
                    frames[i * W * H + y * W + u] = 155;
                }
            }
            trace.push([t, x as f64 + 4., 201., 15., 0.9]);
        }
        let corrected = centers(&frames, &times, &trace, [290., 200., 15.]);
        assert_eq!(corrected.len(), 2);
        assert!((corrected[0][1] - 360.).abs() < 0.1);
        assert!((corrected[0][2] - 200.).abs() < 0.1);
        frames.fill(0);
        assert!(centers(&frames, &times, &trace, [290., 200., 15.]).is_empty());
    }
}
