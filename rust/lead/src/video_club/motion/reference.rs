//! Segment the source clock using reviewed events and construct a priored
//! shaft path in the tilted swing plane. These angles are inferred.
use super::*;
use std::collections::BTreeSet;

pub(crate) fn pchip(t: f64, keys: &[f64], values: &[f64]) -> f64 {
    let n = keys.len();
    assert!(n >= 3 && n == values.len());
    let slope = |i: usize| (values[i + 1] - values[i]) / (keys[i + 1] - keys[i]);
    let span = |i: usize| keys[i + 1] - keys[i];
    let edge = |i, j| {
        let a = slope(i);
        let b = slope(j);
        let d = ((2. * span(i) + span(j)) * a - span(i) * b) / (span(i) + span(j));
        if a * d <= 0. {
            0.
        } else if a * b < 0. && d.abs() > 3. * a.abs() {
            3. * a
        } else {
            d
        }
    };
    let derivative = |i: usize| {
        if i == 0 {
            return edge(0, 1);
        }
        if i == n - 1 {
            return edge(n - 2, n - 3);
        }
        let a = slope(i - 1);
        let b = slope(i);
        if a * b <= 0. {
            return 0.;
        }
        let w1 = 2. * span(i) + span(i - 1);
        let w2 = span(i) + 2. * span(i - 1);
        (w1 + w2) / (w1 / a + w2 / b)
    };
    if t <= keys[0] {
        return values[0];
    }
    if t >= keys[n - 1] {
        return values[n - 1];
    }
    let i = keys.partition_point(|&v| v <= t) - 1;
    let u = (t - keys[i]) / span(i);
    let v = 1. - u;
    values[i] * (2. * u + 1.) * v * v
        + values[i + 1] * (1. + 2. * v) * u * u
        + span(i) * u * v * (v * derivative(i) - u * derivative(i + 1))
}

pub struct Prior {
    pub shaft: Vec<V>,
    pub across: Vec<V>,
    pub roll: Vec<f64>,
    pub length: f64,
    pub start: f64,
    pub phase: Vec<f64>,
}
pub fn reference(cfg: &Settings<'_>, hands: &[V]) -> Result<Prior> {
    let n = hands.len();
    let fps = cfg.fps;
    if cfg.top == 0 || cfg.top >= cfg.hit || cfg.hit >= n || !fps.is_finite() || fps <= 0. {
        return Err("missing swing landmarks".into());
    }
    let top = cfg.top as f64;
    let hit = cfg.hit as f64;
    let swing = hit - top;
    let [toe, mid, down, follow] = if let Some(events) = cfg.events {
        let [a, b, c, d] = events;
        if !(0 < a && a < b && b < cfg.top && cfg.top < c && c < cfg.hit && cfg.hit < d && d < n) {
            return Err("source events out of order".into());
        }
        events.map(|v| v as f64)
    } else {
        let begin = cfg
            .top
            .saturating_sub((1.2 * fps).round_ties_even() as usize);
        let ys = &hands[begin..=cfg.top];
        let (lo, hi) = ys
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| {
                (l.min(p.y), h.max(p.y))
            });
        let at = ys
            .iter()
            .rposition(|v| v.y < lo + 0.28 * (hi - lo))
            .map_or(top * 0.54, |i| (begin + i) as f64);
        let toe = at.clamp(
            (0.12 * top).max(top - 0.54 * fps),
            top - 0.18 * top.min(fps),
        );
        [
            toe,
            toe + 0.44 * (top - toe),
            top + 0.52 * swing,
            hit + 0.36 * swing,
        ]
    };
    let start = (toe - (0.46 * fps).min(1.28 * (top - toe))).max(0.);
    let spec = assets::spec(cfg.club)?;
    let lie = spec.lie_deg.to_radians();
    let turn =
        (231. + 65. * (hands[cfg.top].y - 1.34) + if cfg.club == "Driver" { 8. } else { 0. })
            .clamp(201., 274.);
    let wrap = (follow + 0.5).max(hit + 1.19 * swing);
    let end = (wrap + 0.5).max(hit + 1.97 * swing);
    let knots = [
        start,
        toe,
        mid,
        top,
        down,
        hit,
        follow,
        wrap,
        end,
        end + 1.6 * swing,
    ];
    let side = cfg.sign();
    let target = side * V::X;
    let base = V::new(0., -lie.sin(), lie.cos());
    let normal = V::new(0., lie.cos(), lie.sin());
    let mut out = Prior {
        shaft: vec![],
        across: vec![],
        roll: vec![],
        length: spec.shaft_span_m,
        start,
        phase: vec![],
    };
    for t in 0..n {
        let curve = |v: [f64; 10]| pchip(t as f64, &knots, &v).to_radians();
        let a = curve([-2., -90., -154., -turn, -162., -6., 141., 277., 310., 254.]);
        let tilt = curve([0., -10., 0., 2., -1., 0., -9., 19., 30., 7.]);
        let plane = base * a.cos() + target * a.sin();
        out.shaft.push(plane * tilt.cos() + normal * tilt.sin());
        out.across.push(target * a.cos() - base * a.sin());
        out.roll
            .push(side * curve([0., -60., -82., -96., -71., -3., 77., 102., 116., 110.]));
        out.phase.push(a);
    }
    Ok(out)
}
pub fn ray_error(direction: &[V], camera: &Value, rays: &[Value]) -> Result<Vec<f64>> {
    if rays.is_empty() {
        return Ok(vec![]);
    }
    let right = vector(&camera["right"])?;
    let down = -vector(&camera["up"])?;
    rays.iter()
        .map(|r| {
            let d = direction.get(index(&r["key"])?).ok_or("ray outside clip")?;
            let uv = P::new(d.dot(right), d.dot(down));
            let delta = P::new(number(&r["dx"])?, number(&r["dy"])?);
            Ok(uv.perp_dot(delta).atan2(uv.dot(delta)).to_degrees())
        })
        .collect()
}

pub fn fit_rays(
    prior: &[V],
    camera: &Value,
    rays: &[Value],
    sideways: &[V],
    hit: usize,
) -> Result<(Vec<V>, usize, Vec<V>)> {
    let n = prior.len();
    if n != sideways.len() || hit >= n {
        return Err("inconsistent ray clock".into());
    }
    if rays.is_empty() {
        return Ok((prior.to_vec(), 0, sideways.to_vec()));
    }
    let errors = ray_error(prior, camera, rays)?;
    let slow = (n as f64 / 130.).max(1.);
    let mut band = vec![[0.1, 0., 0.]; n];
    let mut b = vec![[0.]; n];
    for (kernel, w) in [
        (&[-1., 1.][..], 1.6 * slow.powi(2)),
        (&[1., -2., 1.][..], 3.2 * slow.powi(4)),
    ] {
        for row in 0..=n.saturating_sub(kernel.len()) {
            if n < kernel.len() {
                break;
            }
            for (i, &a) in kernel.iter().enumerate() {
                for (j, &x) in kernel[..=i].iter().enumerate() {
                    band[row + i][i - j] += w * a * x;
                }
            }
        }
    }
    let mut accepted = 0;
    let mut seen = BTreeSet::new();
    let mut hit_ok = false;
    let mut late = vec![(hit + 6, 0.)];
    for (r, error) in rays.iter().zip(errors) {
        let k = index(&r["key"])?;
        let confidence = number(&r["confidence"])?;
        if !(0.0..=1.).contains(&confidence) || !seen.insert(k) {
            return Err("expected valid confidence and unique keys".into());
        }
        let manual = r["source"] == "manual";
        let mut angle = error.to_radians();
        let w = if manual && k > hit + 9 {
            if late.len() > 1 {
                let &(prev, a) = late.last().unwrap();
                if k <= prev {
                    return Err("expected ordered late rays".into());
                }
                angle = rig::unwrap(a, angle);
            }
            late.push((k, angle));
            50.
        } else if error.abs() < if manual { 135. } else { 65. } {
            (if manual { 96. } else { 17. }) / (1. + (error.abs() / 48.).powi(2))
        } else {
            continue;
        } * confidence.powi(2);
        band[k][0] += w;
        b[k][0] += w * angle;
        accepted += 1;
        hit_ok |= k == hit;
    }
    if late.len() > 1 {
        for i in hit + 7..n {
            band[i][0] += 1.2;
            b[i][0] += 1.3 * rig::linear(&late, i);
        }
    }
    if !hit_ok {
        band[hit][0] += 52.;
    }
    let angles = refine::cholesky(band, b)?;
    let axis = vector(&camera["toward"])?;
    let (shaft, across) = angles
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let q = Q::from_scaled_axis(-a[0] * axis);
            (q * prior[i], q * sideways[i])
        })
        .unzip();
    Ok((shaft, accepted, across))
}
