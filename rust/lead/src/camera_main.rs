//! Main at 1080p240. The FOV is from the Dec 20 Lead recording. The poses,
//! centered principal point and pinhole approximation are simulation hypotheses.
use crate::camera::{number, xyz, Camera, SIGN};
use glam::DVec3;
use serde_json::{json, Value};

pub const WIDTH: usize = 1920;
pub const HEIGHT: usize = 1080;
pub const PROFILE: &str = "lead-main-1080-v1";
pub const SET: &str = "dimple-lead-main-set-v1";
pub const MAIN_FOV: f64 = 70.65229797363281;
pub fn main_focal() -> f64 {
    0.5 * WIDTH as f64 / (MAIN_FOV.to_radians() * 0.5).tan()
}

/// Reframe the rig before computing either the rolling or instantaneous labels.
/// Move back for approach room, then aim a little downrange and above address.
pub fn configure(template: &Value) -> Result<Value, String> {
    Camera::new(template)?;
    if template["lens"] != "ultraWide" {
        return Err("expected the original pose source".into());
    }
    let old = xyz(&template["eye"])?;
    let x = 0.12 + 0.5 * old.x;
    let y = 0.9 + 0.4 * (old.y - 0.6);
    let z = x.hypot(y) * (1.25 + (old.z - 0.9) * 0.16).clamp(1.22, 1.32);
    let eye = DVec3::new(x, y, z);
    // Aim for 37% of width and 61% of height before applying the small roll.
    let sx = -0.13 * WIDTH as f64 / main_focal();
    let sy = 0.11 * HEIGHT as f64 / main_focal();
    let depth = eye.length() / (1. + sx * sx + sy * sy).sqrt();
    let yaw = (-sx * depth / x.hypot(y)).asin() - x.atan2(y);
    let (s, c) = yaw.sin_cos();
    let h = DVec3::new(s, -c, 0.);
    let pitch = z.atan2((-eye).dot(h)) - sy.atan();
    let (sp, cp) = pitch.sin_cos();
    let forward = cp * h - sp * DVec3::Z;
    let right = DVec3::new(c, s, 0.);
    let up = sp * h + cp * DVec3::Z;
    // Map the pilot's ±5° roll distribution into the live ±1.5° guide.
    let roll = (number(&template["roll_deg"])? * 0.3).clamp(-1.5, 1.5);
    let (sr, cr) = roll.to_radians().sin_cos();
    let axes = [
        (cr * right + sr * up).to_array(),
        (cr * up - sr * right).to_array(),
        forward.to_array(),
    ];
    let out = json!({"view":"lead","landscape":true,"lens":"main","profile":PROFILE,
        "sensor_size":[WIDTH,HEIGHT],"width":WIDTH,"height":HEIGHT,"clock_hz":240,
        "cx":959.5,"cy":539.5,"focal":main_focal(),"horizontal_fov_deg":MAIN_FOV,
        "eye":eye.to_array(),"matrix":axes,"pitch_deg":pitch.to_degrees(),"roll_deg":roll,
        "mount":"main","world_axes":["forward_m","right_m","up_m"],
        "projection":"rectilinear","residual_distortion_measured":false});
    require(&out)?;
    Ok(out)
}

/// A closer physical stand position for the larger projected address balls
/// in the Dec 20 take. Keep focal length, aim, tilt and time base unchanged.
/// This never resizes a frame or substitutes for a new physical calibration.
pub fn near(template: &Value) -> Result<Value, String> {
    let mut camera = configure(template)?;
    let eye = xyz(&camera["eye"])? * 0.775;
    camera["eye"] = json!(eye.to_array());
    camera["mount"] = json!("main-near");
    require(&camera)?;
    Ok(camera)
}

pub fn require(v: &Value) -> Result<(), String> {
    if v["profile"] != PROFILE || v["lens"] != "main" {
        return Err("expected a native Main capture".into());
    }
    Camera::new(v).map(|_| ())
}

// USD looks down -Z. Convert target-right to stage axes and use the exact
// same eye as the solver. Changing the sidecar alone would invalidate labels.
pub fn usd(camera: &Value, origin: DVec3) -> Result<String, String> {
    require(camera)?;
    let axes = &camera["matrix"];
    let row = |v: DVec3, w: i32| format!("({}, {}, {}, {w})", v.x, v.y, v.z);
    let r = row(xyz(&axes[0])? * SIGN, 0);
    let u = row(xyz(&axes[1])? * SIGN, 0);
    let b = row(-xyz(&axes[2])? * SIGN, 0);
    let t = row(origin + xyz(&camera["eye"])? * SIGN, 1);
    let f = number(&camera["focal"])? * 36. / WIDTH as f64;
    Ok(format!(
        r#"    over "Lead" {{
        float focalLength = {f}
        float horizontalAperture = 36
        float verticalAperture = 20.25
        matrix4d xformOp:transform = ({r}, {u}, {b}, {t})
        uniform token[] xformOpOrder = ["xformOp:transform"]
    }}
"#
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn old() -> Value {
        json!({"view":"lead","landscape":true,"lens":"ultraWide","sensor_size":[1920,1080],
          "clock_hz":240,"width":960,"height":540,"cx":479.5,"cy":269.5,
          "focal":360.38961669234845,"horizontal_fov_deg":106.20069885253906,
          "eye":[0.25,0.8,0.95],"matrix":[[1,0,0],[0,-0.8,0.6],[0,-0.6,-0.8]],"roll_deg":0.})
    }
    #[test]
    fn main_reframes_address_and_preserves_both_tracks() {
        let m = configure(&old()).unwrap();
        let camera = Camera::new(&m).unwrap();
        let [u, v, d] = camera.project([0.; 3]);
        assert!((u - 709.9).abs() < 1e-7 && (v - 658.3).abs() < 1e-7);
        assert!((30.0..45.0).contains(&d));
        for point in [[-0.6, 0., 0.08], [1.0, 0., 0.2]] {
            let [x, y, _] = camera.project(point);
            assert!((0.0..1920.).contains(&x) && (0.0..1080.).contains(&y));
        }
        let layer = usd(&m, DVec3::ZERO).unwrap();
        assert!(layer.contains("float focalLength = 25.") && layer.contains("over \"Lead\""));
    }
    #[test]
    fn close_mount_changes_physical_distance_without_cropping() {
        let m = configure(&old()).unwrap();
        let close = near(&old()).unwrap();
        let a = Camera::new(&m).unwrap().project([0.; 3]);
        let b = Camera::new(&close).unwrap().project([0.; 3]);
        assert_eq!(m["matrix"], close["matrix"]);
        assert_eq!(m["focal"], close["focal"]);
        assert_eq!(close["mount"], "main-near");
        assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
        assert!((a[2] - b[2] * 0.775).abs() < 1e-9);
        assert_ne!(
            usd(&m, DVec3::ZERO).unwrap(),
            usd(&close, DVec3::ZERO).unwrap()
        );
    }

    #[test]
    fn reject_mixed_optics_and_downsampled_inputs() {
        assert!(require(&old()).is_err());
        for (key, value) in [
            ("width", json!(960)),
            ("height", json!(540)),
            ("cx", json!(479.5)),
            ("horizontal_fov_deg", json!(106.20069885253906)),
            ("lens", json!("ultraWide")),
            ("clock_hz", json!(120)),
            ("focal", json!(360.38961669234845)),
        ] {
            let mut m = configure(&old()).unwrap();
            m[key] = value;
            assert!(require(&m).is_err(), "{key}");
        }
    }
}
