//! Lead Main and archival Ultra Wide projection. Input metres are forward, right and up from address.
pub use crate::camera_main::{main_focal, MAIN_FOV};
use crate::{flight, motion::Motion};
use glam::{DMat3, DMat4, DVec3};
use serde_json::{json, Value};
mod pilot;
pub use pilot::{labels, sample, sampled_labels, visibility, Exposure};
#[cfg(test)]
mod tests;

pub const FOCAL: f64 = 360.38961669234845;
pub const HORIZONTAL_FOV: f64 = 106.20069885253906;
pub const SIGN: DVec3 = DVec3::new(1., -1., 1.);
pub struct Camera {
    eye: DVec3,
    axes: DMat3,
    focal: f64,
    pub(crate) width: usize,
    pub(crate) height: usize,
}

pub fn xyz(v: &Value) -> Result<DVec3, String> {
    let a: [f64; 3] = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    Ok(DVec3::from_array(a))
}
pub fn number(v: &Value) -> Result<f64, String> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or("missing or invalid number".into())
}
impl Camera {
    pub fn new(v: &Value) -> Result<Self, String> {
        let m = &v["matrix"];
        let axes = DMat3::from_cols(xyz(&m[0])?, xyz(&m[1])?, xyz(&m[2])?).transpose();
        let eye = xyz(&v["eye"])?;
        let focal = number(&v["focal"])?;
        let (width, height, expected, fov) = match v["lens"].as_str() {
            Some("main")
                if v["profile"] == crate::camera_main::PROFILE && v["mount"] == "main-setup" =>
            {
                let fov = 2. * (960. / focal).atan().to_degrees();
                let s = &v["sensor"];
                if !(50.0..=85.).contains(&fov)
                    || number(&s["fx"])? != focal
                    || (number(&s["fy"])? / focal - 1.).abs() > 0.025
                    || (number(&s["cx"])? - 959.5).abs() >= 96.
                    || (number(&s["cy"])? - 539.5).abs() >= 54.
                    || (number(&s["format_fov_deg"])? - fov).abs() > 6.
                    || !v["distortion_correction"].is_boolean()
                    || number(&v["readout_s"])?.abs() > 1. / 240.
                    || !(0.0..=1. / 240.).contains(&number(&v["exposure_s"])?)
                    || (number(&v["horizontal_fov_deg"])? - fov).abs() > 1e-8
                {
                    return Err("invalid Main setup intrinsics or clock".into());
                }
                (1920, 1080, focal, number(&v["horizontal_fov_deg"])?)
            }
            Some("main") if v["profile"] == crate::camera_main::PROFILE => {
                (1920, 1080, main_focal(), MAIN_FOV)
            }
            Some("ultraWide") => (960, 540, FOCAL, HORIZONTAL_FOV),
            _ => return Err("unsupported Lead camera".into()),
        };
        if v["view"] != "lead"
            || v["landscape"] != true
            || v["sensor_size"] != json!([1920, 1080])
            || v["width"] != width
            || v["height"] != height
            || v["horizontal_fov_deg"].as_f64() != Some(fov)
            || v["clock_hz"] != 240
            || v["cx"] != (width as f64 - 1.) / 2.
            || v["cy"] != (height as f64 - 1.) / 2.
            || (focal - expected).abs() > 1e-8
            || m.as_array().is_none_or(|rows| rows.len() != 3)
            || !eye.is_finite()
            || eye.min_element() <= 0.
            || axes.determinant() < 0.
            || !(axes * axes.transpose()).abs_diff_eq(DMat3::IDENTITY, 1e-6)
            || axes.z_axis.z >= 0.
            || axes.x_axis.x <= 0.
        {
            return Err("expected Lead horizontal camera calibration".into());
        }
        Ok(Self {
            eye,
            axes,
            focal,
            width,
            height,
        })
    }
    pub fn project(&self, p: [f64; 3]) -> [f64; 3] {
        let p = self.axes * (DVec3::from_array(p) - self.eye);
        if p.z <= 0. {
            return [-10000.; 3];
        }
        let s = self.focal / p.z;
        [
            (self.width as f64 - 1.) / 2. + s * p.x,
            (self.height as f64 - 1.) / 2. - s * p.y,
            0.04267 * s,
        ]
    }
    /// Evaluate one rolling-shutter sample on the original delivery clock.
    pub fn delivery_ball(
        &self,
        trace: &Value,
        time: f64,
        readout: f64,
    ) -> Result<([f64; 3], [f64; 3], f64), String> {
        if !time.is_finite() || !readout.is_finite() || readout.abs() > 1. / 240. {
            return Err("invalid delivery clock".into());
        }
        self.row(time, readout, RowSolver::Delivery, |s| {
            flight::position(trace, s.max(0.))
        })
    }
    fn row(
        &self,
        t: f64,
        scan: f64,
        solver: RowSolver,
        position: impl Fn(f64) -> Result<[f64; 3], String>,
    ) -> Result<([f64; 3], [f64; 3], f64), String> {
        // Preserve each version's fixed point stopping rule. One extra
        // iteration changes the archived sensor time and landmark coordinates.
        let (limit, tolerance) = match solver {
            RowSolver::Pilot => (20, 1e-9),
            RowSolver::Delivery => (24, 1e-11),
        };
        let mut mid = t;
        for _ in 0..limit {
            let p = position(mid)?;
            let px = self.project(p);
            if !p.iter().chain(&px).all(|x| x.is_finite()) {
                return Err("nonfinite Lead landmark".into());
            }
            let next = t + scan * (((px[1] + 0.5) / self.height as f64).clamp(0., 1.) - 0.5);
            if (mid - next).abs() < tolerance {
                return Ok((p, px, mid));
            }
            mid = next;
        }
        Err("row clock did not converge".into())
    }
}

#[derive(Clone, Copy)]
enum RowSolver {
    Pilot,
    Delivery,
}

pub fn target(f: &Value, name: &str) -> bool {
    let Some(tick) = f["tick"].as_i64() else {
        return false;
    };
    let Some(t) = f[format!("{name}_row_s")].as_f64() else {
        return false;
    };
    let Some(dt) = f["exposure_s"].as_f64() else {
        return false;
    };
    if f[format!("{name}_visible")] != true || tick == 0 {
        return false;
    }
    match name {
        "club" => tick != -12 && t + dt / 2. < 0.,
        "ball" => {
            f["hit"] == true
                && t - dt / 2. > 0.
                && f["ball_px"][2].as_f64().unwrap_or(0.) >= 2.
                && f["first_contact_s"]
                    .as_f64()
                    .is_none_or(|stop| t + dt / 2. < stop)
        }
        _ => false,
    }
}

pub fn label(scene: &mut Value, motion: &Motion, trace: &Value) -> Result<(), String> {
    let origin = xyz(&scene["club"]["tool_origin_usd_m"])?;
    let point = xyz(&scene["club"]["landmark_local_m"])?;
    let dt = number(&scene["exposure_s"])?;
    let scan = number(&scene["readout_s"])?;
    let phase = number(&scene["phase"])?;
    if !(0.0..=1. / 240.).contains(&dt) || scan.abs() > 1. / 240. || phase.abs() > 0.5 {
        return Err("bad clock".into());
    }
    let stop = number(&trace["summary"]["hang_s"])?;
    let club = |s| {
        ((DMat4::from_cols_array_2d(&motion.matrix(s)).transform_point3(point) - origin) * SIGN)
            .to_array()
    };
    let times: Vec<_> = (-12..=24)
        .map(|tick| (tick as f64 - phase) / 240.)
        .collect();
    let frames = pilot::frames(
        &scene["camera"],
        &times,
        |s| flight::position(trace, s.max(0.)),
        |s| Ok(club(s)),
        Exposure {
            readout_s: scan,
            exposure_s: dt,
            hit: true,
            first_contact_s: Some(stop),
        },
        RowSolver::Delivery,
    )?;
    let mut transforms = vec![];
    let mut velocities = vec![];
    for frame in &frames {
        let mid = number(&frame["club_row_s"])?;
        transforms.push(motion.matrix(mid));
        let h = 1e-5;
        velocities.push(
            ((DVec3::from_array(club(mid + h)) - DVec3::from_array(club(mid - h))) / (2. * h))
                .to_array(),
        );
    }
    scene["frames"] = json!(frames);
    scene["club"]["club_local_to_usd"] = json!(transforms);
    scene["club"]["club_landmark_velocities_mps"] = json!(velocities);
    Ok(())
}

#[cfg(test)]
mod row_tests {
    use super::*;
    #[test]
    fn row_and_visibility() {
        let c = Camera {
            eye: DVec3::ZERO,
            axes: DMat3::IDENTITY,
            focal: 360.,
            width: 960,
            height: 540,
        };
        assert_eq!(c.project([0., 0., -1.]), [-10000.; 3]);
        let (_, p, t) = c
            .row(0., 0.001, RowSolver::Delivery, |s| Ok([0., 0.25 + s, 1.]))
            .unwrap();
        assert!((t - 0.001 * ((p[1] + 0.5) / 540. - 0.5)).abs() < 1e-10 && t < 0.);
        let mut f = json!({"tick":1,"ball_row_s":0.0002,"hit":true,"ball_visible":true,"ball_px":[0,0,5],"exposure_s":0.0006});
        assert!(!target(&f, "ball"));
        f["exposure_s"] = json!(0.);
        assert!(target(&f, "ball"));
        f["ball_visible"] = Value::Null;
        assert!(!target(&f, "ball"));
    }
}
