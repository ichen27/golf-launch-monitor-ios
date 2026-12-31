//! Generic rigid club landmarks and a contact-anchored, two-sided trajectory.
//! The estimator only fits a hypothesis to image evidence. It cannot identify
//! exact face geometry, shaft bending, highlight motion or physical rotation.
use super::{
    image::blur,
    json, median, parse, read,
    rotation::{geometry, read_burst, sample, Burst},
    BurstCamera, Path, Result, Value, FLIP, M, P, RADIUS, V,
};
use crate::spin_evidence::simulation::direction;
use glam::DQuat;
use std::array::from_fn;

mod solve;
use solve::solve;

pub const PARAMETERS: [&str; 18] = [
    "offset_m",
    "height_m",
    "face_deg",
    "loft_deg",
    "roll_deg",
    "club_mph",
    "attack_deg",
    "path_deg",
    "wx",
    "wy",
    "wz",
    "delta_wx",
    "delta_wy",
    "delta_wz",
    "recoil_scale",
    "vertical_release_mps",
    "vertical_arc",
    "lateral_arc",
];
pub type Parameters = [f64; 18];
pub struct Geometry {
    pub parts: Vec<usize>,
    pub points: Vec<V>,
    pub center: V,
    pub prior: Parameters,
    pub spread: Parameters,
    pub recoil: V,
    pub ball: V,
    pub wood: bool,
}
pub struct Pose {
    pub parameters: Parameters,
    pub support: [f64; 5],
    pub wood: bool,
}

fn model(wood: bool, nominal: f64, scale: f64) -> (Vec<usize>, Vec<V>, V) {
    let mut points = vec![];
    let line = |out: &mut Vec<(usize, V)>, part: usize, a: V, b: V, n: usize| {
        for j in 0..n {
            out.push((part, a.lerp(b, j as f64 / (n - 1) as f64)));
        }
    };
    let (center, joint) = if wood {
        for k in 0..36 {
            let (s, c) = (k as f64 * std::f64::consts::TAU / 36.).sin_cos();
            points.push((1, V::new(-44. + 40. * s, 59. * c, 22. * s)));
        }
        for z in [0., 12., 24.] {
            line(
                &mut points,
                2,
                V::new(-57., -35., z),
                V::new(-57., 35., z),
                10,
            );
        }
        line(
            &mut points,
            0,
            V::new(-52., 4., 18.),
            V::new(-52., 28., 18.),
            8,
        );
        (V::new(-43., 0., 0.), V::new(-25., -47., 10.))
    } else {
        line(
            &mut points,
            0,
            V::new(-6., -35., 15.),
            V::new(-6., 35., 27.),
            18,
        );
        line(
            &mut points,
            1,
            V::new(-19., -35., -16.),
            V::new(-19., 35., -16.),
            17,
        );
        line(
            &mut points,
            1,
            V::new(-15., 39., -14.),
            V::new(-8., 39., 23.),
            10,
        );
        line(
            &mut points,
            1,
            V::new(-15., -36., -13.),
            V::new(-10., -36., 12.),
            7,
        );
        for z in [-10., 0., 10.] {
            line(
                &mut points,
                2,
                V::new(-14., -31., z),
                V::new(-14., 32., z),
                10,
            );
        }
        (V::new(-10., 0., 0.), V::new(-4., -41., 2.))
    };
    let shaft = M::from_rotation_y(nominal.to_radians()) * direction(-90., 60.);
    line(&mut points, 3, joint + shaft * 23., joint + shaft * 72., 9);
    line(
        &mut points,
        4,
        joint + shaft * 77.,
        joint + shaft * 190.,
        18,
    );
    let (parts, body) = points
        .into_iter()
        .map(|(i, p)| (i, p * (0.001 * scale)))
        .unzip();
    (parts, body, center * (0.001 * scale))
}

pub fn setup(
    camera: BurstCamera,
    ball: P,
    [s, e, b]: [f64; 3],
    speed: f64,
    wood: bool,
    scale: f64,
) -> Result<Geometry> {
    let aa = if wood { 1. } else { -3. };
    let loft = (e + (e - aa) * 0.22).clamp(8., 54.);
    let nominal = if wood {
        12.
    } else if e > 28. {
        45.
    } else if e > 18. {
        29.
    } else {
        22.
    };
    let (parts, points, center) = model(wood, nominal, scale);
    let prior = [
        0.,
        0.,
        b * 1.18,
        loft,
        0.,
        speed,
        aa,
        -2.,
        0.,
        -24.,
        -25.,
        0.,
        0.,
        0.,
        1.,
        0.,
        0.36,
        -0.22,
    ];
    let spread = [
        0.016, 0.010, 2., 4., 5., 7., 4., 5., 12., 14., 16., 12., 22., 32., 0.22, 3., 0.11, 0.11,
    ];
    let recoil = s * 0.44704 * direction(b, e) * 0.04593 / if wood { 0.203 } else { 0.256 };
    Ok(Geometry {
        parts,
        points,
        center,
        prior,
        spread,
        recoil,
        ball: geometry(camera, ball)?,
        wood,
    })
}

/// Native sensor projections in time-major order.
pub fn forward(camera: BurstCamera, ctx: &Geometry, times: &[f64], q: &Parameters) -> Vec<P> {
    let r = M::from_rotation_z(q[2].to_radians())
        * M::from_rotation_y(-q[3].to_radians())
        * M::from_rotation_x(q[4].to_radians());
    let center = ctx.ball + camera.rotation * (r * (ctx.center - V::new(RADIUS, q[0], q[1])));
    let incoming = direction(q[7], q[6]);
    let mut output = Vec::with_capacity(times.len() * ctx.points.len());
    for &t in times {
        let u = t * q[5] * 0.44704;
        let post = t.max(0.);
        let dist = u - post * ctx.recoil.x * q[14];
        let mut pos = u * incoming + post * (-ctx.recoil * q[14] + V::Z * q[15]);
        pos.y += q[17] * dist * dist;
        pos.z += q[16] * dist * dist;
        let angular = t * V::new(q[8], q[9], q[10]) + post * V::new(q[11], q[12], q[13]);
        let basis = M::from_quat(DQuat::from_scaled_axis(angular)) * r;
        let transform = camera.rotation * basis;
        let axis = camera.rotation * pos + center;
        for &point in &ctx.points {
            let xyz = axis + transform * (point - ctx.center);
            output.push(
                xyz.truncate() / xyz.z.max(0.12) * (camera.focal * 2.) * FLIP
                    + P::new(959.5, 539.5),
            );
        }
    }
    output
}

/// Recompute the exposure row for each landmark. Interpolate only among
/// samples on the same side of impact so recoil cannot leak before contact.
pub fn project(camera: BurstCamera, ctx: &Geometry, times: &[f64], q: &Parameters) -> Vec<P> {
    if camera.readout == 0. {
        return forward(camera, ctx, times, q);
    }
    let step = 0.003;
    let span = times.iter().map(|t| t.abs()).fold(0., f64::max) + camera.readout.abs();
    let half = (span / step).ceil().max(3.) as isize;
    let grid: Vec<_> = (-half..=half).map(|i| i as f64 * step).collect();
    let knots = forward(camera, ctx, &grid, q);
    let n = ctx.points.len();
    let mut out = Vec::with_capacity(times.len() * n);
    for &time in times {
        for j in 0..n {
            let mut x = time / step;
            let mut p = P::ZERO;
            for _ in 0..4 {
                let mid = (x.abs().round_ties_even() as isize).clamp(1, half - 1)
                    * if x < 0. { -1 } else { 1 };
                let d = x - mid as f64;
                let at = (mid + half) as usize * n + j;
                let (a, b, c) = (knots[at - n], knots[at], knots[at + n]);
                p = b + 0.5 * d * ((c - a) + d * (a + c - 2. * b));
                let row = ((p.y + 0.5) / 1080. - 0.5).clamp(-0.5, 0.5);
                x = (time + camera.readout * row) / step;
            }
            out.push(p);
        }
    }
    out
}

#[derive(Clone, Copy)]
pub struct Options {
    pub scale: f64,
    pub prior_strength: f64,
    pub only: Option<[bool; 5]>,
    pub difference: bool,
    pub known_family: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            scale: 1.,
            prior_strength: 1.,
            only: None,
            difference: false,
            known_family: false,
        }
    }
}
pub fn fit(
    burst: &Burst,
    launch: [f64; 3],
    speed: f64,
    wood: bool,
    options: Options,
) -> Result<Option<Pose>> {
    let Burst {
        camera,
        ball,
        origin,
        width,
        height,
        ..
    } = *burst;
    if !burst.valid()
        || width < 270
        || height < 260
        || !launch.iter().all(|v| v.is_finite())
        || !(launch[0] > 0.
            && launch[0] < 250.
            && speed > 0.
            && speed <= 160.
            && options.prior_strength > 0.
            && options.prior_strength <= 20.)
        || !(0.7..=1.3).contains(&options.scale)
        || options.only.is_some_and(|mask| !mask.contains(&true))
    {
        return Err("need an ordered grayscale burst and a calibrated launch".into());
    }
    let local = ball * 2. + 0.5 - origin;
    let extent = P::new(width as f64, height as f64);
    if origin.min_element() < 0.
        || (origin + extent).cmpgt(P::new(1920., 1080.)).any()
        || local.min_element() < 0.
        || local.cmpge(extent).any()
    {
        return Err("expected a crop containing the resting ball".into());
    }
    let (times, frames): (Vec<_>, Vec<_>) = burst
        .times
        .iter()
        .copied()
        .zip(&burst.images)
        .filter(|(t, _)| t.abs() < 0.015)
        .unzip();
    if [-1., 1.]
        .iter()
        .any(|side| times.iter().filter(|&&t| side * t > 0.001).count() < 2)
    {
        return Ok(None);
    }
    let bg = burst.background(true);
    for side in [-1., 1.] {
        if times
            .iter()
            .zip(&frames)
            .filter(|&(&t, frame)| side * t > 0.001 && *frame != &bg)
            .count()
            < 2
        {
            return Ok(None);
        }
    }
    let mut ctx = setup(camera, ball, launch, speed, wood, options.scale)?;
    if wood && !options.known_family {
        let projected = project(camera, &ctx, &times, &ctx.prior);
        let mut areas = vec![];
        for ((&t, frame), p) in times
            .iter()
            .zip(&frames)
            .zip(projected.chunks_exact(ctx.points.len()))
        {
            if !(-0.014 < t && t < -0.003) {
                continue;
            }
            let center = p
                .iter()
                .zip(&ctx.parts)
                .filter(|&(_, &i)| i == 2)
                .map(|(p, _)| *p)
                .sum::<P>()
                / 30.
                - origin;
            let mut count = 0;
            for y in 0..160 {
                for x in 0..160 {
                    let at = center + P::new(x as f64, y as f64) - 79.5;
                    count += i32::from(sample(frame, width, at) - sample(&bg, width, at) < -65.);
                }
            }
            areas.push(count as f64);
        }
        let Some(area) = median(areas) else {
            return Ok(None);
        };
        let scale = options.scale * if 850. < area && area < 3000. { 0.8 } else { 1. };
        ctx = setup(camera, ball, launch, speed, area > 850., scale)?;
    }
    solve(burst, &ctx, &times, &frames, &bg, options)
}

pub fn replay(movie: &Path, cfg: &Value, launch: [f64; 3]) -> Result<Option<Pose>> {
    let Some(burst) = read_burst(movie, cfg)? else {
        return Ok(None);
    };
    let flag = |key: &str| {
        cfg.get(key)
            .map(parse::<bool>)
            .transpose()
            .map(|v| v.unwrap_or(false))
    };
    let options = Options {
        difference: flag("difference")?,
        known_family: flag("known_family")?,
        ..Default::default()
    };
    fit(
        &burst,
        launch,
        parse(&cfg["club_mph"])?,
        flag("wood")?,
        options,
    )
}
pub fn run(args: &[String]) -> Result<()> {
    let [movie, setup] = args else {
        return Err("club-pose MOVIE SETUP".into());
    };
    let cfg = read(Path::new(setup))?;
    let pose = replay(Path::new(movie), &cfg, parse(&cfg["launch"])?)?;
    let result = pose.map(|p| {
        let parameters = PARAMETERS
            .into_iter()
            .zip(p.parameters)
            .collect::<std::collections::BTreeMap<_, _>>();
        json!({"parameters":parameters,"support":p.support,"wood":p.wood})
    });
    println!("{}", json!(result));
    Ok(())
}
