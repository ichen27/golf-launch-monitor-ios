//! Lead Main and archival Ultra Wide projection. Input metres are forward, right and up from address.
pub use crate::camera_main::{main_focal, MAIN_FOV};
use crate::{flight, motion::Motion};
use glam::{DMat3, DMat4, DVec3};
use serde_json::{json, Value};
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
            Some("main") if v["profile"] == crate::camera_main::PROFILE => {
                (1920, 1080, main_focal(), MAIN_FOV)
            }
            Some("ultraWide") => (960, 540, 360.38961669234845, 106.20069885253906),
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
    fn row(
        &self,
        t: f64,
        scan: f64,
        position: impl Fn(f64) -> Result<[f64; 3], String>,
    ) -> Result<([f64; 3], [f64; 3], f64), String> {
        let mut mid = t;
        for _ in 0..24 {
            let p = position(mid)?;
            let px = self.project(p);
            let next = t + scan * (((px[1] + 0.5) / self.height as f64).clamp(0., 1.) - 0.5);
            if (mid - next).abs() < 1e-11 {
                return Ok((p, px, mid));
            }
            mid = next;
        }
        Err("row clock did not converge".into())
    }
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
    let cam = Camera::new(&scene["camera"])?;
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
    let mut frames = vec![];
    let mut transforms = vec![];
    let mut velocities = vec![];
    for tick in -12..=24 {
        let t = (tick as f64 - phase) / 240.;
        let mut f = json!({"tick":tick,"time_s":t,"readout_s":scan,"exposure_s":dt,"hit":true,"first_contact_s":stop});
        for name in ["ball", "club"] {
            let (p, px, mid) = cam.row(t, scan, |s| {
                if name == "club" {
                    Ok(club(s))
                } else {
                    flight::position(trace, s.max(0.))
                }
            })?;
            let inside = (-0.5..cam.width as f64 - 0.5).contains(&px[0])
                && (-0.5..cam.height as f64 - 0.5).contains(&px[1]);
            f[format!("{name}_m")] = json!(p);
            f[format!("{name}_px")] = json!(&px[..if name == "ball" { 3 } else { 2 }]);
            f[format!("{name}_row_s")] = json!(mid);
            f[format!("{name}_in_frame")] = json!(inside);
            f[format!("{name}_visible")] = if inside { Value::Null } else { json!(false) };
            f[format!("{name}_target")] = json!(false);
            if name == "club" {
                transforms.push(motion.matrix(mid));
                let h = 1e-5;
                velocities.push(
                    ((DVec3::from_array(club(mid + h)) - DVec3::from_array(club(mid - h)))
                        / (2. * h))
                        .to_array(),
                );
            }
        }
        frames.push(f);
    }
    scene["frames"] = json!(frames);
    scene["club"]["club_local_to_usd"] = json!(transforms);
    scene["club"]["club_landmark_velocities_mps"] = json!(velocities);
    Ok(())
}

#[cfg(test)]
mod tests {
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
        let (_, p, t) = c.row(0., 0.001, |s| Ok([0., 0.25 + s, 1.])).unwrap();
        assert!((t - 0.001 * ((p[1] + 0.5) / 540. - 0.5)).abs() < 1e-10 && t < 0.);
        let mut f = json!({"tick":1,"ball_row_s":0.0002,"hit":true,"ball_visible":true,"ball_px":[0,0,5],"exposure_s":0.0006});
        assert!(!target(&f, "ball"));
        f["exposure_s"] = json!(0.);
        assert!(target(&f, "ball"));
        f["ball_visible"] = Value::Null;
        assert!(!target(&f, "ball"));
    }
}
