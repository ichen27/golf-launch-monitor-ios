//! Seeded pinhole cameras and metre-scale short impact stress tests. This
//! procedural view is a detector control, never a source of launch truth.
use super::*;
use crate::{
    impact::contact::random::Rng,
    venue::{
        flight_study::splits,
        media::{blend, Fonts, Frame, Rgb},
    },
    video_club::{
        matched::{basis, camera::Camera},
        render::{review::draw::line, RADIUS as R},
    },
};
use glam::{DVec2 as P, DVec3 as V};
pub mod plates;
mod subject;
fn range(r: &mut Rng, a: f64, b: f64) -> f64 {
    a + (b - a) * r.uniform()
}
pub fn station(view: &str, r: &mut Rng) -> Result<Camera> {
    let (size, eye, yaw, pitch) = match view {
        "behind" => (
            [540, 960],
            V::new(
                -range(r, 2.35, 2.95),
                range(r, -0.51, -0.23),
                range(r, 0.81, 1.07),
            ),
            range(r, -1., 6.),
            range(r, -8., -2.),
        ),
        "trail" => {
            let eye = V::new(
                -range(r, 1.60, 1.96),
                range(r, 0.49, 0.68),
                range(r, 0.80, 0.98),
            );
            (
                [960, 540],
                eye,
                (-eye.y).atan2(-eye.x).to_degrees() - range(r, -2., 10.),
                range(r, -21., -12.),
            )
        }
        "lead" => {
            let (s, c) = 58_f64.to_radians().sin_cos();
            (
                [960, 540],
                V::new(range(r, 0.29, 0.47), 1.90 * c, 1.90 * s),
                range(r, -94., -86.),
                range(r, -61., -55.),
            )
        }
        _ => return Err("expected behind, trail or lead".into()),
    };
    let axes = basis([yaw, pitch, range(r, -1.7, 1.7)].map(f64::to_radians));
    let focal = if view == "lead" {
        range(r, 705., 790.)
    } else {
        range(r, 638., 740.)
    };
    Ok(Camera {
        size,
        eye,
        axes,
        focal,
    })
}
fn area(f: &mut Frame, lo: P, hi: P, mut update: impl FnMut(P, &mut Rgb)) {
    let x1 = (hi.x as usize).min(f.width);
    for y in lo.y as usize..(hi.y as usize).min(f.height) {
        for x in lo.x as usize..x1 {
            update(P::new(x as f64, y as f64), &mut f.pixels[y * f.width + x]);
        }
    }
}
fn oval(f: &mut Frame, p: P, r: P, angle: f64, c: Rgb) {
    let extent = P::splat(r.max_element() + 2.);
    let rotation = P::from_angle(-angle);
    area(f, p - extent, p + extent, |q, rgb| {
        let d = (rotation.rotate(q - p) / r).length();
        blend(rgb, c, ((1. - d) * r.min_element() + 0.5).clamp(0., 1.))
    })
}
fn screen(r: &mut Rng, hard: bool) -> Frame {
    let mut f = Frame::blank([672, 364], [0; 3]);
    let rim = |x: f64| 135. + 8. * (x * 0.014).cos() + 3. * (x * 0.04).sin();
    for (i, rgb) in f.pixels.iter_mut().enumerate() {
        let x = (i % 672) as f64;
        let y = (i / 672) as f64;
        let rough = (x - 672. * 0.47 - 35. * (y * 0.026).cos()).abs() > (y - 100.) * 1.18 + 40.;
        let sky = V::new(85., 139., 218.) + V::new(74., 60., 23.) * (y / 145.).min(1.);
        let field = (V::new(146., 181., 94.) + V::new(51., 42., 36.) * (1. - y / 364.))
            * if rough { 0.82 } else { 1. };
        *rgb = if y > rim(x) { field } else { sky }
            .to_array()
            .map(|a| a as u8);
    }
    if !hard {
        return f;
    }
    for _ in 0..130 {
        let i = r.index(672);
        if i.abs_diff(336) > 95 {
            let v = (45 + r.index(53)) as u8;
            oval(
                &mut f,
                P::new(i as f64, rim(i as f64).floor()),
                P::new((2 + r.index(11)) as f64, (4 + r.index(22)) as f64),
                0.,
                [v, v + 42, v + 7],
            );
        }
    }
    for (a, b, c) in [
        ([334., 99.], [334., 143.], [212, 231, 229]),
        ([336., 334.], [334., 150.], [104, 211, 232]),
    ] {
        line(&mut f, &[P::from(a), P::from(b)], 1., c, 1.)
    }
    for x in 0..15 {
        let h = (15 - x) / 3;
        f.rect(334 + x, 104 - h, 1, 1 + 2 * h, [223, 73, 49]);
    }
    f.rect(7, 230, 103, 124, [49, 60, 89]);
    f.rect(13, 12, 198, 18, [53, 65, 95]);
    static FONTS: std::sync::OnceLock<Option<Fonts>> = std::sync::OnceLock::new();
    let fonts = FONTS.get_or_init(|| Fonts::load().ok());
    if let Some(font) = fonts {
        font.write(
            &mut f,
            (19, 14),
            "RANGE       |       PRACTICE",
            (11, 0, [211, 235, 242]),
            false,
        );
    }
    for j in 0..6 {
        let y = 245 + 19 * j;
        f.rect(11, y + 4, 93, 1, [85, 103, 138]);
        let s = format!("{}.{}  yd", 70 + r.index(140), r.index(10));
        if let Some(font) = fonts {
            font.write(&mut f, (23, y - 10), &s, (11, 0, [166, 224, 250]), false);
        }
    }
    f.rect(562, 198, 99, 157, [51, 78, 82]);
    oval(
        &mut f,
        P::new(613., 277.),
        P::new(24., 69.),
        12_f64.to_radians(),
        [150, 182, 90],
    );
    for j in 0..5 {
        for (r, c) in [
            (7., [72, 76, 93]),
            (3., [203, 230, 239]),
            (2., [72, 76, 93]),
        ] {
            oval(
                &mut f,
                P::new(564., (219 + 29 * j) as f64),
                P::splat(r),
                0.,
                c,
            );
        }
    }
    line(
        &mut f,
        &[P::new(596., 336.), P::new(627., 219.)],
        2.,
        [192, 229, 255],
        1.,
    );
    f
}
fn resized(input: &[f32], n: usize, w: usize, h: usize, mut output: impl FnMut(usize, f32)) {
    let pair = |i: usize, size: usize, src: usize| {
        let q = ((i as f32 + 0.5) * src as f32 / size as f32 - 0.5).max(0.);
        (q as usize, (q as usize + 1).min(src - 1), q.fract())
    };
    let cols = (0..w).map(|i| pair(i, w, n)).collect::<Vec<_>>();
    for y in 0..h {
        let (a, b, q) = pair(y, h, input.len() / n);
        for (x, &(u, v, t)) in cols.iter().enumerate() {
            let interpolate = |j: usize| input[j * n + u] * (1. - t) + input[j * n + v] * t;
            output(y * w + x, interpolate(a) * (1. - q) + interpolate(b) * q);
        }
    }
}
fn room(c: Camera, r: &mut Rng, hard: bool, warm: bool) -> Frame {
    let [w, h] = c.size;
    let ray = |x: f64, y: f64| {
        c.axes
            * V::new(
                (x - w as f64 / 2.) / c.focal,
                (h as f64 / 2. - y) / c.focal,
                1.,
            )
    };
    let edge = range(r, 2.65, 3.55);
    let half = range(r, 0.75, 1.25);
    let spot = hard.then(|| {
        [
            range(r, -0.37, 0.24),
            range(r, 0.7, 1.23),
            range(r, -0.37, 0.08),
            range(r, 0.67, 1.02),
        ]
    });
    let mut level = Vec::with_capacity(w * h / 16);
    for v in (2..h).step_by(4) {
        for u in (2..w).step_by(4) {
            let d = ray(u as f64, v as f64);
            let p = c.eye - d * c.eye.z / d.z.min(-0.001);
            level.push(if d.z >= 0. || p.x >= edge || p.y.abs() >= 3.35 {
                0.
            } else {
                let light = spot
                    .map(|[x, a, y, b]| {
                        0.35 + 0.72
                            * (-0.5 * (((p.x - x) / a).powi(2) + ((p.y - y) / b).powi(2))).exp()
                    })
                    .unwrap_or(1.);
                (light
                    * if p.x.abs() < half && (p.y + 0.32).abs() < 1.19 {
                        1.
                    } else {
                        1.13
                    }) as f32
            });
        }
    }
    let mut base = vec![0.; w * h];
    resized(
        &image::smooth(&level, w / 4, 0.5, Some(3)),
        w / 4,
        w,
        h,
        |i, k| base[i] = k,
    );
    if hard {
        for (step, amp) in [(84, 0.044), (14, 0.019), (3, 0.032), (1, 0.071)] {
            let noise = (0..(h / step) * (w / step))
                .map(|_| r.normal_f32())
                .collect::<Vec<_>>();
            resized(&noise, w / step, w, h, |i, k| base[i] *= 1. + amp * k);
        }
    }
    let gain = range(r, 0.83, 1.18) as f32;
    let tint = if warm {
        [131., 123., 86.]
    } else {
        [151., 168., 115.]
    };
    let panel = (c.eye.z <= 1.5).then(|| screen(r, hard));
    let mut f = Frame::blank(c.size, [0; 3]);
    for (i, p) in f.pixels.iter_mut().enumerate() {
        *p = std::array::from_fn(|j| (base[i] * gain * tint[j] + [7., 9., 14.][j]) as u8);
        if let Some(screen) = &panel {
            let d = ray((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
            let point = c.eye + d * (edge - c.eye.x) / d.x;
            let u = (point.y + 2.8) * 671. / 5.6;
            let v = (3.07 - point.z) * 363. / 3.01;
            if d.x > 0. && (0.0..671.).contains(&u) && (0.0..363.).contains(&v) {
                let j = u as usize + 672 * v as usize;
                let tile = |k: usize| screen.pixels[k].map(f64::from);
                *p = std::array::from_fn(|n| {
                    let lerp = |k| tile(k)[n] * (1. - u.fract()) + tile(k + 1)[n] * u.fract();
                    ((1. - v.fract()) * lerp(j) + v.fract() * lerp(j + 672)).round() as u8
                });
            }
        }
    }
    f
}
fn blur(f: &mut Frame, sigma: f64) {
    for j in 0..3 {
        let v = f.pixels.iter().map(|rgb| rgb[j] as f32).collect::<Vec<_>>();
        for (rgb, x) in f
            .pixels
            .iter_mut()
            .zip(image::smooth(&v, f.width, sigma, Some(5)))
        {
            rgb[j] = x.round_ties_even() as u8
        }
    }
}
fn frame(f: Frame) -> motion::Frame {
    motion::Frame {
        width: f.width,
        height: f.height,
        bytes: f.pixels.into_flattened(),
    }
}
fn generators(seed: u64) -> [Rng; 8] {
    std::array::from_fn(|i| Rng::from_entropy(&[seed as u32, (seed >> 32) as u32, 0, 0, i as u32]))
}
struct Target {
    wood: bool,
    color: Rgb,
    origin: V,
    head: V,
}
fn target(r: &mut Rng) -> Target {
    let wood = r.uniform() < 0.40;
    let color = match r.uniform() {
        v if v < 0.8 => [240, 235, 242],
        v if v < 0.92 => [242, 219, 70],
        _ => [249, 127, 31],
    };
    Target {
        wood,
        color,
        origin: V::new(0., 0., R + if wood { 0.037 } else { 0. }),
        head: V::new(-range(r, 0.023, 0.079), range(r, -0.018, 0.018), R),
    }
}
pub fn render(
    view: &str,
    seed: u64,
    hard: bool,
    present: bool,
    seconds: Option<f64>,
) -> Result<(motion::Frame, Option<[f64; 2]>)> {
    if seconds.is_some_and(|s| !(-0.025..=0.04).contains(&s)) {
        return Err("impact window must be -25 through +40 ms".into());
    }
    let [mut cam, mut scene, mut actor, mut light, mut clutter, mut person, mut detail, mut sensor] =
        generators(seed);
    let c = station(view, &mut cam)?;
    let warm = light.uniform() < if view == "behind" { 0.68 } else { 0.21 };
    let mut f = room(c, &mut scene, hard, warm);
    let Target {
        wood,
        color,
        origin,
        mut head,
    } = target(&mut actor);
    let mut ball = origin;
    if let Some(t) = seconds {
        let dt = t.max(0.);
        ball += V::new(50. * dt, 1.5 * dt, 14. * dt - 4.905 * dt * dt);
        let x = 35. * t;
        head = V::new(x - R, 0.095 * x * x, R + 0.43 * x * x);
    }
    let grip = V::new(0.08 + 0.30 * head.x, -0.435, 0.765);
    if hard {
        subject::golfer(&mut f, c, &mut person, grip)?;
        let n = clutter.index(4);
        let distance = range(&mut clutter, 0.40, 0.86);
        for j in 0..n {
            let spare = V::new(
                range(&mut clutter, -0.38, 0.15),
                distance + j as f64 * 0.051,
                R,
            );
            subject::shadow(&mut f, c, spare - V::new(0.013, 0.025, R), [11, 6], 169.)?;
            subject::sphere(&mut f, c, spare, [240, 235, 242], &mut detail, hard)?;
        }
    }
    if wood {
        line(
            &mut f,
            &[c.project(V::ZERO)?, c.project(V::Z * 0.041)?],
            2.,
            [209, 200, 161],
            1.,
        );
    }
    if present {
        if hard && ball.z < 0.09 {
            let radius = c.focal * R / (origin - c.eye).dot(c.axes.z_axis);
            subject::shadow(
                &mut f,
                c,
                V::new(ball.x - 0.013, ball.y - 0.015, 0.),
                [
                    (radius * 1.25).round_ties_even() as usize,
                    ((radius * 0.67).round_ties_even() as usize).max(2),
                ],
                174.,
            )?;
        }
        subject::sphere(&mut f, c, ball, color, &mut detail, hard)?;
    }
    if hard {
        subject::club(&mut f, c, head, grip, wood)?;
    }
    let power = range(&mut sensor, 0.92, 1.11) as f32;
    let gain = if warm {
        [1., 0.92, 0.83]
    } else {
        [1., 0.987, 0.99]
    }
    .map(|x| x * power);
    blur(&mut f, range(&mut sensor, 0.42, 0.85));
    let noise = if hard {
        range(&mut sensor, 2.2, 5.2) as f32
    } else {
        0.
    };
    if let Some(t) = seconds {
        sensor = Rng::from_entropy(&[seed as u32, ((t + 0.025) * 1e6).round_ties_even() as u32]);
    }
    for rgb in &mut f.pixels {
        for (x, k) in rgb.iter_mut().zip(gain) {
            let n = if hard {
                sensor.normal_f32() * noise
            } else {
                0.
            };
            *x = (*x as f32 * k + n) as u8;
        }
    }
    let p = c.project(ball)?;
    let visible =
        present && p.x >= 0. && p.y >= 0. && p.x < f.width as f64 && p.y < f.height as f64;
    Ok((frame(f), visible.then(|| p.to_array())))
}

fn mkdir(out: &Path) -> Result<()> {
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?
    }
    Ok(fs::create_dir(out)?)
}
pub fn generate_archived(output: &Path, train_count: usize, dev_count: usize) -> Result<Value> {
    if ![train_count, dev_count]
        .iter()
        .all(|x| (1..=10000).contains(x))
    {
        return Err("use 1 to 10000 families per split".into());
    }
    mkdir(output)?;
    let folder = output.join("frames");
    fs::create_dir(&folder)?;
    let mut manifest = vec![];
    let mut train = vec![];
    let mut blind = vec![];
    let mut truth = json!({});
    for (split, start, n) in [
        ("train", 15_230_000, train_count),
        ("dev", 8_640_000, dev_count),
    ] {
        for i in 0..n {
            let seed = (start + i) as u64;
            let event = format!("indoor-{seed}");
            let present = i % 6 != 0;
            for view in VIEWS {
                let mut reference = None;
                for arm in if split == "train" {
                    &ARMS[1..]
                } else {
                    &ARMS[2..]
                } {
                    let (frame, center) = render(view, seed, *arm == "indoor", present, None)?;
                    if center.is_some() != present {
                        return Err("unexpected target visibility".into());
                    }
                    if *arm == "simple" {
                        reference = center
                    } else if split == "train" && center != reference {
                        return Err("render pair changed target geometry".into());
                    }
                    let stem = format!("{event}-{view}-{arm}");
                    let path = folder.join(format!("{stem}.npy"));
                    fs::File::create_new(&path)?.write_all(&study::npy(&frame)?)?;
                    manifest.push(json!({"dataset":"indoor-bay","version":"v1","split":split,"modality":"rendered","event_id":event,"family_id":event,"seed":seed,"view":view,"asset_sha256":digest(&path)?,"variant":arm}));
                    if split == "train" {
                        train.push(json!({"stem":stem,"event_id":event,"view":view,"arm":arm,"center":center}));
                    } else {
                        let panel = format!("sim_{view}");
                        blind.push(json!({"stem":stem,"event_id":event,"view":view,"panel":panel}));
                        truth[stem] = json!({"panel":panel,"status":"static","center":center});
                    }
                }
            }
        }
    }
    let report = splits::check(
        &manifest,
        &splits::Options {
            require_hashes: true,
            ..Default::default()
        },
    )?;
    splits::save(&output.join("inventory.jsonl"), &manifest)?;
    for (k, v) in [
        ("train", json!(train)),
        ("blind", json!(blind)),
        ("key", truth),
    ] {
        save(&output.join(format!("{k}.json")), &v)?
    }
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn three_distinct_geometry_controls() -> Result<()> {
        let mut r = Rng::new(19);
        assert!(station("unknown", &mut r).is_err());
        for view in VIEWS {
            let mut lo = P::splat(10000.);
            let mut hi = P::ZERO;
            for _ in 0..30 {
                let c = station(view, &mut r)?;
                let p = c.eye;
                match view {
                    "lead" => {
                        assert!(p.x > 0. && (p.z.atan2(p.y).to_degrees() - 58.).abs() < 1e-10)
                    }
                    "trail" => assert!(p.y > 0. && p.x < -1.5),
                    _ => assert!(p.y < 0. && p.x < -2.),
                }
                let ball = V::Z * R;
                let q = c.project(ball)?;
                let side = c.axes.x_axis * R;
                let diameter = c.project(ball - side)?.distance(c.project(ball + side)?);
                assert!((6.0..24.).contains(&diameter));
                assert!(
                    q.min_element() > 20.
                        && q.x < c.size[0] as f64 - 20.
                        && q.y < c.size[1] as f64 - 20.
                );
                lo = lo.min(q);
                hi = hi.max(q);
            }
            assert!((hi - lo).min_element() > 25.);
        }
        Ok(())
    }
    #[test]
    fn original_training_coordinates() -> Result<()> {
        let Some(root) = std::env::var_os("LEAD_INDOOR_STUDIES").map(PathBuf::from) else {
            return Ok(());
        };
        let folder = root.join("indoor-flight-20261218/bays");
        for row in study::collect(&folder, &["train.json"])? {
            if let Some(xy) = study::center(&row)? {
                let seed = text(&row["event_id"])?
                    .strip_prefix("indoor-")
                    .unwrap()
                    .parse()?;
                let [mut cam, _, mut actor, ..] = generators(seed);
                let c = station(text(&row["view"])?, &mut cam)?;
                let d = c.project(target(&mut actor).origin)?.distance(P::from(xy));
                assert!(d < 1e-9, "seed {seed} projection offset {d}");
            }
        }
        Ok(())
    }
    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "large raster control tested in release mode"
    )]
    fn paired_projections_and_sensor_noise() -> Result<()> {
        for view in VIEWS {
            let (base, center) = render(view, 5, false, true, None)?;
            let (hard, other) = render(view, 5, true, true, None)?;
            assert_eq!(center, other);
            assert!(other.is_some());
            assert_eq!(
                [hard.width, hard.height],
                if view == "behind" {
                    [540, 960]
                } else {
                    [960, 540]
                }
            );
            assert!(base.bytes != hard.bytes);
            assert!(render(view, 5, true, true, None)?.0.bytes == hard.bytes);
        }
        let (f, center) = render("trail", 8, true, true, None)?;
        let (empty, missing) = render("trail", 8, true, false, None)?;
        let p = P::from(center.unwrap());
        assert!(missing.is_none());
        let mut count = 0;
        for (i, (a, b)) in f.bytes.iter().zip(empty.bytes).enumerate() {
            if *a != b {
                count += 1;
                assert!(p.distance(P::new((i / 3 % 960) as f64, (i / 2880) as f64)) < 55.)
            }
        }
        assert!(count > 5);
        Ok(())
    }
    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "large raster control tested in release mode"
    )]
    fn color_and_impact_window() -> Result<()> {
        let tint = |s| -> Result<[f64; 3]> {
            let (f, q) = render("trail", s, false, true, None)?;
            let [x, y] = q.unwrap().map(|v| v.round() as usize);
            Ok(f.rgb(x, y).map(f64::from))
        };
        let white = V::from(tint(5)?);
        let orange = tint(2)?;
        let yellow = tint(10)?;
        assert!(white.max_element() - white.min_element() < 45.);
        assert!(orange[0] - orange[1] > 60.);
        assert!(yellow[1] - yellow[2] > 70.);
        let x = |t| -> Result<f64> { Ok(render("lead", 10, true, true, Some(t))?.1.unwrap()[0]) };
        assert_eq!(x(-0.01)?, x(0.)?);
        assert!(x(0.005)? - x(0.)? > 30.);
        assert!(x(0.1).is_err());
        Ok(())
    }
}
