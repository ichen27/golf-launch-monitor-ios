use super::*;
use crate::{
    archive::{COUNT, HZ, IMPACT},
    impact::contact::random::Rng,
    launch::RADIUS,
};
use std::{env, fs, path::PathBuf};

const VISIBLE: [[bool; 2]; COUNT] = [[true; 2]; COUNT];
fn camera(seed: u64, close: bool, tee: f64) -> Value {
    let mut random = Rng::new(seed);
    sample(|| random.uniform(), tee, close).unwrap()
}
fn times() -> [f64; COUNT] {
    std::array::from_fn(|i| (i as f64 - IMPACT as f64 - 0.25) / HZ)
}
fn ball(t: f64) -> Result<[f64; 3], String> {
    Ok([35. * t.max(0.), 0., RADIUS + 6. * t.max(0.)])
}
fn face(t: f64) -> Result<[f64; 3], String> {
    Ok([25. * t - RADIUS, 0., RADIUS])
}

#[test]
fn mount_guide_and_usd_projection() {
    for close in [false, true] {
        for seed in 0..8 {
            let cam = camera(seed, close, 0.02);
            let view = Camera::new(&cam).unwrap();
            let xyz = DVec3::new(0., 0., RADIUS + 0.02);
            let [x, y, d] = view.project(xyz.to_array());
            if close {
                assert!(
                    (215.0..=405.).contains(&x)
                        && (320.0..=380.).contains(&y)
                        && (14.0..=17.5).contains(&d)
                );
            } else {
                assert!(
                    (240.0..=420.).contains(&x)
                        && (200.0..=365.).contains(&y)
                        && (7.0..=16.).contains(&d)
                );
            }
            // USD camera looks down local -Z. USD and the pinhole's world
            // frames have opposite signs for the rightward coordinate.
            let axes = |j: usize| (SIGN * super::xyz(&cam["matrix"][j]).unwrap()).extend(0.);
            let mount = DMat4::from_cols(axes(0), axes(1), -axes(2), (SIGN * view.eye).extend(1.));
            let local = mount.inverse().transform_point3(xyz * SIGN);
            let expected = DVec3::new(479.5, 269.5, 0.)
                + DVec3::new(local.x, -local.y, 2. * RADIUS) * FOCAL / -local.z;
            assert!(expected.distance(DVec3::new(x, y, d)) < 1e-9);
            assert!(view.project([0.1, 0., xyz.z])[0] > x);
        }
    }
    assert!(sample(|| 0., -0.01, false).is_err());
    assert!(sample(|| 0., 0., true).is_err());
}

#[test]
fn row_times_and_subframe_contact() {
    let cam = camera(5, false, 0.);
    let times = times();
    let exposure = Exposure {
        readout_s: 0.003,
        exposure_s: 0.001,
        ..Exposure::default()
    };
    let exact = labels(&cam, &times, ball, face, exposure, Some(&VISIBLE)).unwrap();
    let points = times.map(|t| ball(t).unwrap());
    let head = times.map(|t| face(t).unwrap());
    let linear = sampled_labels(&cam, &times, &points, &head, exposure, Some(&VISIBLE)).unwrap();
    for (a, b) in exact.iter().zip(linear) {
        for name in ["ball", "club"] {
            let py = number(&a[format!("{name}_px")][1]).unwrap();
            let mid =
                number(&a["time_s"]).unwrap() + 0.003 * (((py + 0.5) / 540.).clamp(0., 1.) - 0.5);
            assert!((number(&a[format!("{name}_row_s")]).unwrap() - mid).abs() < 1e-9);
            let field = format!("{name}_m");
            assert!(xyz(&a[&field]).unwrap().distance(xyz(&b[&field]).unwrap()) < 1e-8);
        }
    }
    assert_eq!(exact[12]["ball_target"], false);
    assert_eq!(exact[12]["club_target"], false);
    assert_eq!(exact[0]["club_target"], false);
    assert_eq!(exact[11]["club_target"], true);
    assert_eq!(exact[13]["ball_target"], true);
}

#[test]
fn invalid_clock_motion_and_visibility_are_rejected() {
    let cam = camera(5, false, 0.);
    let mut bad = times();
    bad[17] += 0.001;
    let normal = Exposure::default();
    assert!(labels(&cam, &bad, ball, face, normal, None).is_err());
    assert!(labels(
        &cam,
        &times(),
        ball,
        face,
        Exposure {
            readout_s: 0.005,
            ..normal
        },
        None
    )
    .is_err());
    assert!(labels(&cam, &times(), ball, face, normal, Some(&VISIBLE[..35])).is_err());
    assert!(labels(&cam, &times(), ball, |_| Ok([f64::NAN; 3]), normal, None).is_err());
    let behind = (xyz(&cam["eye"]).unwrap() - xyz(&cam["matrix"][2]).unwrap()).to_array();
    let frames = labels(&cam, &times(), ball, |_| Ok(behind), normal, Some(&VISIBLE)).unwrap();
    assert!(frames.iter().all(|f| f["club_target"] == false
        && f["club_visible"] == false
        && f["club_px"] == json!([-10000., -10000.])));
}

#[test]
fn unknown_occluded_contact_and_stationary() {
    let cam = camera(5, false, 0.);
    let clock = Exposure::default();
    let unknown = labels(&cam, &times(), ball, face, clock, None).unwrap();
    assert!(unknown[13]["ball_visible"].is_null());
    assert!(unknown
        .iter()
        .all(|f| f["ball_target"] == false && f["club_target"] == false));
    let mut seen = VISIBLE;
    seen[13][0] = false;
    let frames = labels(
        &cam,
        &times(),
        ball,
        face,
        Exposure {
            first_contact_s: Some(0.008),
            exposure_s: 0.002,
            ..clock
        },
        Some(&seen),
    )
    .unwrap();
    assert_eq!(frames[13]["ball_target"], false);
    assert_eq!(frames[14]["ball_target"], false);
    let miss = labels(
        &cam,
        &times(),
        |_| ball(0.),
        face,
        Exposure {
            hit: false,
            ..clock
        },
        Some(&VISIBLE),
    )
    .unwrap();
    assert!(miss.iter().all(|f| f["ball_target"] == false));
    assert!(miss.iter().any(|f| f["club_target"] == true));
}

#[test]
#[ignore = "requires LEAD_RUNS/lead-scenes-01"]
fn original_camera_and_landmark_projections() {
    let root = PathBuf::from(env::var_os("LEAD_RUNS").unwrap()).join("lead-scenes-01");
    let read =
        |file: PathBuf| -> Value { serde_json::from_slice(&fs::read(file).unwrap()).unwrap() };
    let book = read(root.join("collection.json"));
    let mut max_px = 0_f64;
    let mut cases = 0;
    for item in book["cases"].as_array().unwrap() {
        let id = item["id"].as_str().unwrap();
        let scene = read(root.join("scenes").join(id).join("scene.json"));
        let expected = &scene["camera"];
        let actual = camera(
            scene["seed"].as_u64().unwrap(),
            expected["mount"] == "close",
            number(&scene["conditions"]["tee_m"]).unwrap(),
        );
        for (key, value) in expected.as_object().unwrap() {
            if key == "matrix" {
                for (r, a) in value
                    .as_array()
                    .unwrap()
                    .iter()
                    .zip(actual[key].as_array().unwrap())
                {
                    assert!(xyz(r).unwrap().distance(xyz(a).unwrap()) < 1e-13, "{id}");
                }
            } else {
                assert_eq!(&actual[key], value, "{id} {key}");
            }
        }
        let sensor = Camera::new(&actual).unwrap();
        for f in scene["frames"].as_array().unwrap() {
            for name in ["ball", "club"] {
                let p = sensor.project(xyz(&f[format!("{name}_m")]).unwrap().to_array());
                for (e, v) in f[format!("{name}_px")].as_array().unwrap().iter().zip(p) {
                    max_px = max_px.max((number(e).unwrap() - v).abs());
                }
                let expected = number(&f["time_s"]).unwrap()
                    + number(&scene["readout_s"]).unwrap()
                        * (((p[1] + 0.5) / 540.).clamp(0., 1.) - 0.5);
                assert!((number(&f[format!("{name}_row_s")]).unwrap() - expected).abs() < 1e-9);
            }
        }
        cases += 1;
    }
    assert_eq!(cases, 32);
    assert!(max_px < 1e-5, "peak projection difference {max_px}");
    eprintln!("Reproduced {cases} pilot mounts and row clocks. Peak pixel difference {max_px}.");
}
