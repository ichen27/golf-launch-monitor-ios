//! Apparent departure time from the first moving ball centers. The intercept
//! is a timing proxy, not a measurement of deformation or contact duration.
use super::{Track, P};
use lead::{
    camera_main::{HEIGHT, WIDTH},
    field::Window,
};
use serde_json::{json, Value};

pub(super) struct Event {
    pub time: f64,
    pub direction: P,
    pub center: P,
    pub speed: f64,
    pub velocity: P,
    pub radii: Value,
}

fn radius(w: &Window, i: usize, p: P, r: f64, dir: P) -> Option<f64> {
    // Measure both edges across the motion streak. Along the streak, blur
    // lengthens the apparent diameter. Exclude one-sided/occluded sections.
    let image = &w.frames[i * WIDTH * HEIGHT..(i + 1) * WIDTH * HEIGHT];
    let sample = |v: P| {
        let (x, y) = (v.x.round(), v.y.round());
        if !(1.0..(WIDTH - 1) as f64).contains(&x) || !(1.0..(HEIGHT - 1) as f64).contains(&y) {
            return None;
        }
        let j = y as usize * WIDTH + x as usize;
        Some((image[j] as f64 * 2. + image[j - 1] as f64 + image[j + 1] as f64) / 4.)
    };
    let mut widths = Vec::new();
    for dx in [-0.2, 0., 0.2] {
        let c = p + dir * r * dx;
        let edge = |side: f64| {
            let normal = P::new(-dir.y, dir.x) * side;
            ((0.6 * r) as usize..=(1.5 * r) as usize)
                .filter_map(|k| {
                    // Score the local edge at a pixel boundary. A wide
                    // difference alone gives a plateau on a crisp edge.
                    let d = k as f64 + 0.5;
                    let inner = sample(c + normal * (d - 2.5))?;
                    let outer = sample(c + normal * (d + 2.5))?;
                    let slope = sample(c + normal * (d - 0.5))? - sample(c + normal * (d + 0.5))?;
                    (inner > 180. && inner - outer > 14. && slope > 0.)
                        .then_some((d, inner - outer + slope))
                })
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|v| v.0)
        };
        if let (Some(a), Some(b)) = (edge(1.), edge(-1.)) {
            widths.push((a + b) * 0.5);
        }
    }
    widths.sort_by(f64::total_cmp);
    widths.get(widths.len() / 2).copied()
}

fn departure(times: &[f64], rest: P, d: f64, ball: &Track) -> Option<(f64, P)> {
    let mut samples = ball.iter().enumerate().skip(10).filter_map(|(i, b)| {
        let p = P::from_array((*b)?) - rest;
        (p.x > 0.1 * d && p.length() > 0.22 * d).then_some((times[i], p))
    });
    let (first, a) = samples.next()?;
    let mut candidates = vec![];
    for (second, b) in samples.take(3) {
        let dt = second - first;
        if dt <= 0. || dt > 0.014 {
            continue;
        }
        let u = (b - a) / dt;
        if u.x < d * 40. || u.length() > d * 2400. {
            continue;
        }
        let time = first - a.dot(u) / u.length_squared();
        let off = (a - u * (first - time)).length() / d;
        if off < 1.25 && time <= first && (-0.011..=0.0045).contains(&time) {
            let weight = 1. / (1. + (off / 0.50).powi(2) + (dt / 0.010).powi(2));
            candidates.push((time, u, weight));
        }
    }
    let mass = candidates.iter().map(|v| v.2).sum::<f64>();
    if mass == 0. {
        return None;
    }
    let t = candidates.iter().map(|v| v.0 * v.2).sum::<f64>() / mass;
    let v = candidates.iter().map(|v| v.1 * v.2).sum::<P>() / mass;
    Some((t, v.normalize()))
}

pub(super) fn locate(w: &Window, head: &Track, ball: &Track) -> Option<Event> {
    let [x, y, d] = w.address;
    let (time, direction) = departure(&w.times, P::new(x, y), d, ball)?;
    let k = w.times.partition_point(|v| *v < time);
    let j = k.checked_sub(1)?;
    let a = P::from_array(head[j]?);
    let b = P::from_array(head[k]?);
    let dt = w.times[k] - w.times[j];
    if b.x <= a.x || dt <= 0. {
        return None;
    }
    let center = a.lerp(b, (time - w.times[j]) / dt);
    let speed = b.distance(a) / dt;
    let radii=ball.iter().enumerate().take(16).skip(10).filter_map(|(i,p)|{
        let p=P::from_array((*p)?);
        Some(json!({"frame":i,"center_px":p.to_array(),"observed_radius_px":radius(w,i,p,d/2.,direction)}))
    }).collect::<Vec<_>>();
    Some(Event {
        time,
        direction,
        center,
        speed,
        velocity: (b - a) / dt,
        radii: json!(radii),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cross_section_requires_two_edges_and_a_head_bracket() {
        let mut w = Window {
            mode: "marked".into(),
            frames: vec![110; 37 * WIDTH * HEIGHT],
            times: (0..37).map(|i| (i as f64 - 12.) / 240.).collect(),
            address: [500., 500., 40.],
            camera: Value::Null,
            trigger_s: 0.,
            trigger_confidence: 1.,
        };
        let p = P::new(560., 500.);
        assert!(radius(&w, 12, p, 20., P::X).is_none());
        for y in 480..520 {
            let j = (12 * HEIGHT + y) * WIDTH + 560;
            w.frames[j - 35..j + 35].fill(230);
        }
        assert_eq!(radius(&w, 12, p, 20., P::X), Some(20.));
        let mut ball = vec![None; 37];
        ball[12] = Some(p.to_array());
        ball[13] = Some([660., 500.]);
        let mut head = vec![None; 37];
        head[11] = Some([460., 500.]);
        assert!(locate(&w, &head, &ball).is_none());
        head[12] = Some([520., 500.]);
        let e = locate(&w, &head, &ball).unwrap();
        assert!(e.center.distance(P::new(484., 500.)) < 1e-8);
    }
    #[test]
    fn subframe_intercept_is_independent_of_the_review_marker() {
        let times = (0..37).map(|k| (k as f64 - 12.) / 240.).collect::<Vec<_>>();
        let mut points = vec![None; 37];
        let rest = P::new(500., 500.);
        let t = -0.00532;
        for i in [11, 12, 14] {
            points[i] = Some((rest + P::new(22000., -5300.) * (times[i] - t)).to_array());
        }
        let (fit, dir) = departure(&times, rest, 44., &points).unwrap();
        assert!((fit - t).abs() < 1e-9 && dir.y < 0.);
        points[12..].fill(None);
        assert!(departure(&times, rest, 44., &points).is_none());
        points[12] = Some(rest.to_array());
        assert!(departure(&times, rest, 44., &points).is_none());
    }
}
