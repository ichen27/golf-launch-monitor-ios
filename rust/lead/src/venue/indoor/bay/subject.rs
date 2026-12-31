//! Scene geometry projected into an upright address frame.
use super::*;
pub(super) fn sphere(
    f: &mut Frame,
    c: Camera,
    xyz: V,
    color: Rgb,
    r: &mut Rng,
    hard: bool,
) -> Result<()> {
    let p = c.project(xyz)?;
    let radius = R * c.focal / (xyz - c.eye).dot(c.axes.z_axis);
    let extent = P::splat(radius + 2.);
    area(f, p - extent, p + extent, |q, rgb| {
        let P { x: u, y: v } = (q - p) / radius;
        let depth = (1. - u * u - v * v).max(0.).sqrt();
        let light = (0.32 * depth - 0.9 * v - 0.22 * u).clamp(0., 1.);
        let gain = 0.78 + 0.30 * light + 0.09 * depth - 0.26 * (v - 0.28).max(0.);
        let shine = if hard {
            r.normal() * 3. + (-22. * ((u + 0.38).powi(2) + (v + 0.55).powi(2))).exp() * 25.
        } else {
            0.
        };
        let alpha = (0.5 + radius - (q - p).length()).clamp(0., 1.);
        for (a, b) in rgb.iter_mut().zip(color) {
            *a = (*a as f64 * (1. - alpha) + (b as f64 * gain + shine) * alpha) as u8
        }
    });
    Ok(())
}
pub(super) fn shadow(f: &mut Frame, c: Camera, p: V, [w, h]: [usize; 2], tone: f32) -> Result<()> {
    let center = c.project(p)?.round();
    let size = P::new((w + 2) as f64, (h + 2) as f64);
    let lo = (center - size).max(P::ZERO);
    let hi = (center + size + P::ONE).min(P::new(f.width as f64, f.height as f64));
    if hi.x <= lo.x || hi.y <= lo.y {
        return Ok(());
    }
    let mut mask = vec![];
    area(f, lo, hi, |q, _| {
        let d = ((q - center) / P::new(w as f64, h as f64)).length();
        mask.push(tone * (0.5 + (1. - d as f32) * h as f32).clamp(0., 1.));
    });
    let values = image::smooth(&mask, (hi.x - lo.x) as usize, 1.2, Some(5));
    let mut iter = values.into_iter();
    area(f, lo, hi, |_, rgb| {
        let gain = 1. - iter.next().unwrap() / 255.;
        *rgb = rgb.map(|a| (a as f32 * gain) as u8)
    });
    Ok(())
}
fn tube(f: &mut Frame, c: Camera, a: V, b: V, r: f64, s: f64, paint: Rgb) -> Result<()> {
    let radius = |p: V, x: f64| x * c.focal / (p - c.eye).dot(c.axes.z_axis);
    let (r, s) = (radius(a, r), radius(b, s));
    let (x, y) = (c.project(a)?.round(), c.project(b)?.round());
    let lo = (x - P::splat(r)).min(y - P::splat(s)).floor();
    let hi = (x + P::splat(r)).max(y + P::splat(s)).ceil();
    let d = y - x;
    let n = (d.length_squared() - (s - r).powi(2)).max(1e-9);
    area(f, lo, hi, |p, rgb| {
        let t = (((p - x).dot(d) + r * (s - r)) / n).clamp(0., 1.);
        let alpha = (r + t * (s - r) + 0.5 - (p - x - t * d).length()).clamp(0., 1.);
        if alpha > 0. {
            let P { x: u, y: v } = (p - lo) / (hi - lo);
            let gain = 0.53
                + 0.38 * u
                + 0.18 * (-((u - 0.78) / 0.18).powi(2)).exp()
                + 0.08 * (22. * u + 4. * v).sin()
                + 0.05 * (32. * v - 7. * u).sin() * (13. * v).sin();
            blend(rgb, paint.map(|a| (gain * a as f64) as u8), alpha)
        }
    });
    Ok(())
}
pub(super) fn golfer(f: &mut Frame, c: Camera, r: &mut Rng, grip: V) -> Result<()> {
    let trousers = if r.uniform() < 0.65 {
        [195., 182., 167.]
    } else {
        [58., 63., 74.]
    };
    let shirt = [[27, 30, 40], [56, 79, 99], [71, 82, 79], [132, 70, 59]][r.index(4)];
    let skin = [176, 118, 88];
    shadow(f, c, V::new(0., -1.08, 0.), [109, 35], 115.)?;
    for sign in [1., -1.] {
        let x = sign * 0.235;
        let knee = V::new(sign * 0.18, -0.72, 0.47);
        shadow(f, c, V::new(x, -0.91, 0.), [55, 15], 135.)?;
        tube(
            f,
            c,
            V::new(x, -0.91, 0.055),
            V::new(x, -0.65, 0.048),
            0.056,
            0.056,
            [144, 139, 128],
        )?;
        tube(
            f,
            c,
            V::new(x, -0.91, 0.082),
            V::new(x, -0.75, 0.055),
            0.055,
            0.068,
            [216, 212, 202],
        )?;
        let tone = trousers.map(|a| (a * if sign > 0. { 0.78 } else { 0.94 }) as u8);
        tube(
            f,
            c,
            V::new(sign * 0.1, -0.85, 0.89),
            knee,
            0.132,
            0.108,
            tone,
        )?;
        tube(f, c, knee, V::new(x, -0.84, 0.115), 0.104, 0.088, tone)?;
    }
    if c.eye.z > 1.5 {
        return Ok(());
    }
    let chest = V::new(0., -0.61, 1.375);
    tube(f, c, V::new(0., -0.86, 0.91), chest, 0.178, 0.171, shirt)?;
    tube(f, c, chest, V::new(0., -0.55, 1.52), 0.083, 0.07, skin)?;
    tube(
        f,
        c,
        V::new(0., -0.51, 1.53),
        V::new(0., -0.54, 1.62),
        0.103,
        0.111,
        skin,
    )?;
    tube(
        f,
        c,
        V::new(0., -0.56, 1.636),
        V::new(0., -0.51, 1.666),
        0.11,
        0.082,
        shirt,
    )?;
    tube(
        f,
        c,
        V::new(0., -0.49, 1.625),
        V::new(0., -0.36, 1.568),
        0.047,
        0.023,
        shirt,
    )?;
    for sign in [1., -1.] {
        let shoulder = V::new(sign * 0.16, -0.61, 1.365);
        let elbow = V::new(sign * 0.122, -0.55, 1.04);
        let hand = grip + V::new(sign * 0.014, 0., sign * 0.041);
        tube(f, c, shoulder, elbow, 0.079, 0.055, skin)?;
        tube(f, c, elbow, hand, 0.052, 0.035, skin)?;
        tube(
            f,
            c,
            shoulder,
            V::new(sign * 0.158, -0.575, 1.21),
            0.093,
            0.075,
            shirt,
        )?;
        tube(
            f,
            c,
            hand,
            grip,
            0.047,
            0.05,
            if sign > 0. { [223, 221, 215] } else { skin },
        )?;
    }
    Ok(())
}
pub(super) fn club(f: &mut Frame, c: Camera, head: V, grip: V, wood: bool) -> Result<()> {
    let pivot = head + V::new(0., -0.043, 0.014);
    let scale = c.focal / (head - c.eye).dot(c.axes.z_axis);
    let uv = |p| c.project(p).map(|v| v.round());
    if c.eye.z < 1.5 && head.z < 0.06 {
        line(
            f,
            &[
                uv(head.with_z(0.))?,
                uv(grip.with_z(0.) - V::new(0.07, 0.13, 0.))?,
            ],
            2.,
            [66, 69, 47],
            1.,
        );
    }
    for (w, paint) in [(0.011, [44, 48, 53]), (0.005, [185, 190, 193])] {
        line(
            f,
            &[uv(pivot)?, uv(grip)?],
            (scale * w).round().max(1.),
            paint,
            1.,
        );
    }
    line(
        f,
        &[uv(pivot)?, uv(pivot.lerp(grip, 0.10))?],
        (scale * 0.013).round().max(2.),
        [61, 61, 68],
        1.,
    );
    if wood {
        let p = uv(head + V::new(-0.044, 0., 0.006))?;
        for (x, y, w, h, paint) in [
            (0., 0., 0.054, 0.040, [21, 23, 31]),
            (-0.007, -0.011, 0.044, 0.026, [46, 53, 58]),
            (-0.009, -0.023, 0.025, 0.009, [106, 114, 121]),
        ] {
            oval(
                f,
                p + P::new(x, y) * scale,
                P::new(w, h) * scale,
                9_f64.to_radians(),
                paint,
            );
        }
    } else {
        let mut pts = [P::ZERO; 5];
        let corners = [
            [-0.024, -0.046, 0.007],
            [-0.021, 0.043, 0.020],
            [-0.014, 0.052, 0.002],
            [0., 0.044, -0.018],
            [0., -0.039, -0.018],
        ];
        for (a, b) in pts.iter_mut().zip(corners) {
            *a = uv(head + V::from(b))?;
        }
        let lo = pts.into_iter().reduce(P::min).unwrap();
        let hi = pts.into_iter().reduce(P::max).unwrap();
        area(f, lo, hi, |p, rgb| {
            let mut inside = false;
            for (a, b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
                if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y)
                {
                    inside = !inside
                }
            }
            if inside {
                *rgb = [39, 41, 46]
            }
        });
        line(
            f,
            &pts[..2],
            (0.009 * scale).round().max(1.),
            [118, 117, 126],
            1.,
        );
        line(
            f,
            &pts[3..],
            (0.007 * scale).round().max(1.),
            [27, 27, 30],
            1.,
        );
    }
    Ok(())
}
