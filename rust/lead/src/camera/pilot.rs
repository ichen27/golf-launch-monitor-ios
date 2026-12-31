//! Original four-venue pilot. The track functions run at the time each
//! landmark crosses its sensor row, independently of the presentation clock.
use super::*;
use crate::{
    archive::{COUNT, HEIGHT, HZ, IMPACT, WIDTH},
    launch::RADIUS,
};

type Point = [f64; 3];

/// The caller owns the random stream. Consume the six unit draws in the
/// original order for every trial, including rejected camera placements.
pub fn sample(mut uniform: impl FnMut() -> f64, tee_m: f64, close: bool) -> Result<Value, String> {
    if !tee_m.is_finite() || tee_m < 0. {
        return Err("expected nonnegative tee gap in metres".into());
    }
    let mut draw = |low: f64, high: f64| (high - low).mul_add(uniform(), low);
    for _ in 0..400 {
        let eye = if close {
            [draw(0.05, 0.40), draw(0.60, 1.00), draw(0.52, 0.97)]
        } else {
            [draw(0.05, 0.43), draw(0.80, 1.50), draw(0.72, 1.43)]
        };
        let (az, pitch, roll) = (draw(0., 42.), draw(33., 66.), draw(-5., 5.));
        let (s, c) = (az - 90.).to_radians().sin_cos();
        let (k, h) = (-pitch).to_radians().sin_cos();
        let (v, u) = roll.to_radians().sin_cos();
        let right = DVec3::new(-s, c, 0.);
        let up = DVec3::new(-k * c, -k * s, h);
        let forward = DVec3::new(h * c, h * s, k);
        let basis = DMat3::from_cols(u * right + v * up, u * up - v * right, forward);
        let cam = Camera {
            eye: DVec3::from_array(eye),
            axes: basis.transpose(),
            focal: FOCAL,
            width: WIDTH,
            height: HEIGHT,
        };
        let [x, y, d] = cam.project([0., 0., RADIUS + tee_m]);
        let accepted = if close {
            (215.0..=405.).contains(&x) && (320.0..=380.).contains(&y) && (14.0..=17.5).contains(&d)
        } else {
            (240.0..=420.).contains(&x) && (200.0..=365.).contains(&y) && (7.0..=16.).contains(&d)
        };
        if accepted {
            let spec = json!({
                "view":"lead","landscape":true,"lens":"ultraWide","sensor_size":[1920,1080],
                "clock_hz":240,"width":WIDTH,"height":HEIGHT,"cx":479.5,"cy":269.5,"focal":FOCAL,
                "eye":eye,"matrix":basis.to_cols_array_2d(),"horizontal_fov_deg":HORIZONTAL_FOV,
                "pitch_deg":pitch,"roll_deg":roll,"mount":if close {"close"}else{"standard"},
                "world_axes":["forward_m","right_m","up_m"]
            });
            Camera::new(&spec)?;
            return Ok(spec);
        }
    }
    Err("could not place address inside the Lead guide".into())
}

#[derive(Clone, Copy, Debug)]
pub struct Exposure {
    pub readout_s: f64,
    pub exposure_s: f64,
    pub hit: bool,
    pub first_contact_s: Option<f64>,
}

impl Default for Exposure {
    fn default() -> Self {
        Self {
            readout_s: 0.,
            exposure_s: 0.,
            hit: true,
            first_contact_s: None,
        }
    }
}

impl Exposure {
    pub fn validate(&self, times: &[f64]) -> Result<(), String> {
        if times.len() != COUNT
            || times.iter().any(|x| !x.is_finite())
            || times
                .windows(2)
                .any(|v| (v[1] - v[0] - 1. / HZ).abs() > 1e-10)
            || times[IMPACT].abs() > 0.5 / HZ + 1e-10
            || !(0.0..=1. / HZ).contains(&self.readout_s.abs())
            || !(0.0..=1. / HZ).contains(&self.exposure_s)
            || self
                .first_contact_s
                .is_some_and(|t| !t.is_finite() || t <= 0.)
        {
            return Err("invalid 240 Hz sequence, trigger phase or exposure".into());
        }
        Ok(())
    }
}

pub(super) fn frames(
    camera: &Value,
    times: &[f64],
    ball: impl Fn(f64) -> Result<Point, String>,
    club: impl Fn(f64) -> Result<Point, String>,
    clock: Exposure,
    solver: RowSolver,
) -> Result<Vec<Value>, String> {
    let cam = Camera::new(camera)?;
    clock.validate(times)?;
    let mut out = Vec::with_capacity(COUNT);
    for (i, &t) in times.iter().enumerate() {
        let tick = i as i64 - IMPACT as i64;
        let mut f = json!({"tick":tick,"time_s":t,"readout_s":clock.readout_s,
            "exposure_s":clock.exposure_s,"hit":clock.hit,"first_contact_s":clock.first_contact_s});
        for (name, n) in [("ball", 3), ("club", 2)] {
            let (p, px, mid) = cam.row(t, clock.readout_s, solver, |s| {
                if name == "ball" {
                    ball(s)
                } else {
                    club(s)
                }
            })?;
            let inside = (-0.5..cam.width as f64 - 0.5).contains(&px[0])
                && (-0.5..cam.height as f64 - 0.5).contains(&px[1]);
            f[format!("{name}_m")] = json!(p);
            f[format!("{name}_px")] = json!(&px[..n]);
            f[format!("{name}_row_s")] = json!(mid);
            f[format!("{name}_in_frame")] = json!(inside);
            f[format!("{name}_visible")] = if inside { Value::Null } else { json!(false) };
            f[format!("{name}_target")] = json!(false);
        }
        out.push(f);
    }
    Ok(out)
}

/// Apply independent renderer visibility bits to the geometric labels.
/// Offscreen landmarks remain invisible even when a renderer supplies true.
pub fn visibility(frames: &mut [Value], visible: &[[bool; 2]]) -> Result<(), String> {
    if frames.len() != COUNT || visible.len() != COUNT {
        return Err("expected one visibility pair per frame".into());
    }
    for (f, flags) in frames.iter_mut().zip(visible) {
        for (name, &seen) in ["ball", "club"].iter().zip(flags) {
            let inside = f[format!("{name}_in_frame")]
                .as_bool()
                .ok_or("missing field of view check")?;
            f[format!("{name}_visible")] = json!(inside && seen);
            f[format!("{name}_target")] = json!(target(f, name));
        }
    }
    Ok(())
}

/// Generate v1 labels from a continuous path or an interpolated USD pose.
pub fn labels(
    camera: &Value,
    times: &[f64],
    ball: impl Fn(f64) -> Result<Point, String>,
    club: impl Fn(f64) -> Result<Point, String>,
    clock: Exposure,
    visible: Option<&[[bool; 2]]>,
) -> Result<Vec<Value>, String> {
    let mut output = frames(camera, times, ball, club, clock, RowSolver::Pilot)?;
    if let Some(flags) = visible {
        visibility(&mut output, flags)?;
    }
    Ok(output)
}

fn interpolate(
    times: &[f64],
    track: &[Point],
    ball: bool,
) -> Result<impl Fn(f64) -> Result<Point, String>, String> {
    if track.len() != COUNT || track.iter().flatten().any(|v| !v.is_finite()) {
        return Err("expected a finite 3D landmark per image".into());
    }
    let mut t = times.to_vec();
    let mut p: Vec<_> = track.iter().copied().map(DVec3::from_array).collect();
    if ball && !t.contains(&0.) {
        // An off-phase clock must not interpolate launch into a pre-hit frame.
        let i = t.partition_point(|&s| s < 0.);
        t.insert(i, 0.);
        p.insert(i, p[i - 1]);
    }
    Ok(move |s: f64| {
        let i = t.partition_point(|&v| v < s).clamp(1, t.len() - 1);
        let f = (s - t[i - 1]) / (t[i] - t[i - 1]);
        Ok((p[i - 1] + f * (p[i] - p[i - 1])).to_array())
    })
}

pub fn sampled_labels(
    camera: &Value,
    times: &[f64],
    ball: &[Point],
    club: &[Point],
    clock: Exposure,
    visible: Option<&[[bool; 2]]>,
) -> Result<Vec<Value>, String> {
    clock.validate(times)?;
    labels(
        camera,
        times,
        interpolate(times, ball, true)?,
        interpolate(times, club, false)?,
        clock,
        visible,
    )
}
