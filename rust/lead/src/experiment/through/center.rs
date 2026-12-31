//! Use paired reflections on a narrow head to distinguish the body from
//! the shaft junction. Leave the existing path alone without a clear pair.
use glam::DVec2 as P;
use lead::{
    camera_main::{HEIGHT, WIDTH},
    field::Window,
};
const AREA: usize = WIDTH * HEIGHT;

fn highlights(w: &Window, i: usize, p: P, ball: Option<P>) -> Vec<(P, f64)> {
    let d = w.address[2];
    let cur = &w.frames[i * AREA..(i + 1) * AREA];
    let mut pixels = vec![];
    let lo = (p - P::new(1.55, 1.03) * d).max(P::splat(8.));
    let hi = (p + P::new(1.33, 0.82) * d).min(P::new((WIDTH - 8) as f64, (HEIGHT - 8) as f64));
    for y in lo.y as usize..hi.y as usize {
        for x in lo.x as usize..hi.x as usize {
            let j = WIDTH * y + x;
            let v = cur[j];
            if v < 219 || v.saturating_sub(w.frames[27 * AREA + j]) < 18 {
                continue;
            }
            let shine = |h: usize| v.saturating_sub(cur[j - h * WIDTH].max(cur[j + h * WIDTH]));
            let strength = shine(4).max(shine(7));
            if strength < 24 {
                continue;
            }
            let a = P::new(x as f64, y as f64);
            if ball.is_some_and(|q| q.distance(a) < 0.54 * d) {
                continue;
            }
            pixels.push((
                a,
                ((v - 218) as f64 / 28.).min(1.) * (strength as f64 / 60.).min(1.),
            ));
        }
    }
    // A dense patch of bright pixels is not an isolated metal reflection.
    if pixels.len() as f64 > 0.35 * d * d {
        return vec![];
    }
    let mut out = Vec::new();
    for _ in 0..6 {
        let mut best = (P::ZERO, 0.);
        for &(pivot, _) in pixels.iter().step_by(3) {
            let mut center = P::ZERO;
            let mut mass = 0.;
            for &(v, s) in &pixels {
                let z = (pivot - v).abs();
                if z.x < 0.27 * d && z.y < 0.135 * d {
                    center += v * s;
                    mass += s;
                }
            }
            if mass > best.1 {
                best = (center / mass, mass)
            }
        }
        if best.1 < 0.005 * d * d {
            break;
        }
        pixels.retain(|(a, _)| {
            let z = (*a - best.0).abs();
            z.x > 0.50 * d || z.y > 0.235 * d
        });
        out.push(best)
    }
    out
}
fn locate(p: P, d: f64, spots: &[(P, f64)]) -> Option<P> {
    let mut score = 0.;
    let mut found = None;
    for &(upper, s) in spots {
        let h = (upper - p) / d;
        if !(0.04..=0.74).contains(&h.x) || !(-0.78..=-0.32).contains(&h.y) {
            continue;
        }
        for &(lower, t) in spots {
            let v = (lower - upper) / d;
            if !(0.33..=1.10).contains(&v.y) || !(-1.86..=0.73).contains(&v.x) || v.length() < 0.55
            {
                continue;
            }
            // The upper reflection is near the hosel. When the head turns
            // edge-on the lower reflection can pass below it or to its
            // right. Use a soft offset toward the body in this Lead view.
            let target = upper + d * P::new(0.55 * v.x + 0.21 * v.y, v.y + 0.13 + v.x * 0.07);
            let r = (target - p).length() / d;
            if r > 1.1 {
                continue;
            }
            let q = (s.min(t) + 0.20 * s.max(t))
                / (1. + (h.x - 0.36).powi(2) + (h.y + 0.54).powi(2) + 0.33 * r * r);
            if q > score {
                score = q;
                found = Some(target)
            }
        }
    }
    found
}

pub(super) fn refine(w: &Window, points: &mut [Option<[f64; 2]>], ball: &[Option<[f64; 2]>]) {
    let [_, _, d] = w.address;
    let mut adjustments = vec![None; points.len()];
    for (i, point) in points.iter().enumerate() {
        let Some(p) = point.map(P::from_array) else {
            continue;
        };
        let spots = highlights(w, i, p, ball[i].map(P::from_array));
        adjustments[i] = locate(p, d, &spots).map(|q| q - p);
    }
    // Require nearby evidence of the same pattern. Broad heads can show
    // several isolated streaks that resemble a pair for a single exposure.
    for (i, point) in points.iter_mut().enumerate() {
        let Some(delta) = adjustments[i] else {
            continue;
        };
        if (i.saturating_sub(2)..(i + 3).min(adjustments.len()))
            .any(|j| i != j && adjustments[j].is_some_and(|v| v.distance(delta) < 0.63 * d))
        {
            *point = point.map(|v| (P::from_array(v) + 0.9 * delta).to_array());
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rechecks_the_body_only_when_a_pair_recurs() {
        let mut w = Window {
            mode: "marked".into(),
            frames: vec![130; 37 * AREA],
            times: (0..37).map(|i| (i as f64 - 12.) / 240.).collect(),
            address: [550., 500., 44.],
            camera: serde_json::Value::Null,
            trigger_s: 0.,
            trigger_confidence: 1.,
        };
        let mut head = vec![None; 37];
        let mut ball = vec![None; 37];
        for i in [8, 12, 13, 15] {
            let x = 100 + 40 * i;
            head[i] = Some([x as f64, 500.]);
            for y in [480, 511] {
                for v in y..y + 3 {
                    let start = i * AREA + v * WIDTH + x + 10;
                    w.frames[start..start + 15].fill(255);
                }
            }
        }
        ball[15] = Some([717., 512.]);
        let original = head.clone();
        refine(&w, &mut head, &ball);
        assert_eq!(head[8], original[8]);
        assert_eq!(head[14], None);
        assert_eq!(head[15], original[15]);
        for i in [12, 13] {
            let [x, y] = head[i].unwrap();
            assert!(x > original[i].unwrap()[0] + 12. && y > 510.);
        }
    }
}
