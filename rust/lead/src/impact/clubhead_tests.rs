//! Synthetic checks for the three head profiles. The energy check reconstructs
//! recoil and contact from the five outputs without calling the model's budget
//! or multiplying the impulse by its inverse mass matrix.

use super::*;
use serde_json::json;

pub(in crate::impact) const CASES: [(&str, &str); 3] = [
    ("tsi3", "Driver"),
    ("stealth_plus", "Driver"),
    ("pro241", "7Iron"),
];
const CENTER: Delivery = [81., -4., 0., 0., 25., 0., 0.];

pub(in crate::impact) fn sample(club: &str, delivery: Delivery) -> Value {
    let [speed, attack, path, face, loft, toe, high] = delivery;
    json!({
        "club": club, "hand": "Right",
        "delivery": {
            "club_mph": speed, "attack_deg": attack, "path_deg": path, "face_deg": face,
            "loft_deg": loft, "toe_mm": toe, "high_mm": high
        }
    })
}

fn training_set() -> (Vec<Value>, Vec<Launch>) {
    let rows: Vec<_> = (0..28)
        .map(|i| {
            let mut delivery = CENTER;
            delivery[0] = f64::from(66 + i);
            delivery[4] = f64::from(13 + i % 5);
            delivery[5] = f64::from((i % 9 - 4) * 4);
            delivery[6] = f64::from((i % 7 - 3) * 3);
            sample(if i % 2 == 0 { "7Iron" } else { "Driver" }, delivery)
        })
        .collect();
    let labels = rows
        .iter()
        .map(|r| read(r).unwrap().nominal().contact([0.; 5]).unwrap())
        .collect();
    (rows, labels)
}

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-10, "{actual} vs {expected}");
}

fn direction(yaw: f64, elevation: f64) -> V3 {
    let (sin, cos) = yaw.to_radians().sin_cos();
    let (z, length) = elevation.to_radians().sin_cos();
    V3::new(length * cos, length * sin, z)
}

#[test]
fn center_and_mirrored_strikes() {
    let origin = [0.; 12];
    let zero = json!({"name":"contact_gear","heads":[
        {"centers":[origin],"coef":[[0.,0.,0.]]},
        {"centers":[origin],"coef":[[0.,0.]]}
    ]});
    for (key, club) in CASES {
        let h = Head::from_key(key).unwrap();
        let rows = [0., -20., 20.].map(|toe| sample(club, [90., 0., 0., 0., 0., toe, 0.]));
        let values = prior(key, &rows).unwrap();
        assert_eq!(swap(key, &zero, &rows).unwrap(), values);
        let [Some(center), Some(heel), Some(toe)] = values.as_slice() else {
            panic!("missing prior for {key}")
        };
        close(center[0], 1.8 * 90. / (1. + 0.04593 / (h.mass_g / 1000.)));
        close(center[3], 0.);
        assert!(toe[0] < center[0] && toe[4] < 0. && toe[2] > 0.);
        for (i, sign) in [1., 1., -1., 1., -1.].into_iter().enumerate() {
            close(heel[i], sign * toe[i]);
        }
    }
}

#[test]
fn curvature_changes_moment_arm_without_angle_change() {
    let (rows, _) = training_set();
    let offsets = [V2::new(22., 0.), V2::new(0., -12.)];
    for (key, _) in CASES {
        let h = Head::from_key(key).unwrap();
        let flat = offsets.map(|p| lever(key, "flat", p).unwrap());
        let curved = offsets.map(|p| lever(key, "profile", p).unwrap());
        for (p, arm) in offsets.into_iter().zip(flat) {
            close(arm.y, p.x / 1000.);
            close(arm.z, p.y / 1000.);
        }
        if key == "pro241" {
            assert_eq!(flat, curved);
            continue;
        }
        // Two-dimensional cross product about the CG, evaluated in mm.
        let radius = h.radii_mm.unwrap().x;
        let angle = (22. / radius).atan();
        let depth = h.depth_mm - 22_f64.powi(2) / (2. * radius);
        close(curved[0].y * 1000., 22. * angle.cos() - depth * angle.sin());
        assert!(curved[1].z.abs() < flat[1].z.abs());
        for r in &rows {
            let shot = read(r).unwrap().shot;
            let contact = basis(&shot, key, "profile", [1.; 2]).unwrap();
            let normal = contact.shot.axes.x_axis;
            let expected = direction(shot.delivery[3], shot.delivery[4]);
            assert!(normal.abs_diff_eq(expected, 1e-12));
        }
        let inverse = |name| mobility(key, name, offsets[0], [1.; 2]).unwrap().x_axis.x;
        assert!((inverse("profile") - inverse("flat")).abs() > 1e-7);
    }
}

#[test]
fn units_and_registration() {
    let offsets = [V2::new(20., 0.), V2::new(0., 10.)];
    let [toe, high] = offsets.map(|p| mobility("tsi3", "flat", p, [1.; 2]).unwrap());
    close(toe.x_axis.x, 1. / 0.2025 + 0.020_f64.powi(2) / 0.0004895);
    close(high.x_axis.x, 1. / 0.2025 + 0.010_f64.powi(2) / 0.0003089);
    close(toe.y_axis.x, -0.020 * 0.0404 / 0.0004895);
    close(lever("tsi3", "registered", V2::ZERO).unwrap().z, -0.0069);
    assert!(mobility("tsi3", "restrained", offsets[0], [1.01, 0.]).is_err());
    for fractions in [[0., 0.], [0.4, 0.8], [1., 1.]] {
        for offset in offsets {
            let k = mobility("tsi3", "restrained", offset, fractions).unwrap();
            // Sylvester's criterion for a symmetric positive definite matrix.
            assert!(k.abs_diff_eq(k.transpose(), 1e-12));
            assert!(k.x_axis.x > 0.);
            assert!(k.x_axis.x * k.y_axis.y > k.x_axis.y * k.y_axis.x);
            assert!(k.determinant() > 0.);
        }
    }
}

#[test]
fn only_target_club_roundtrip_and_missing() {
    let (rows, labels) = training_set();
    let before = labels.clone();
    let mut checked = 0;
    for (key, club) in CASES {
        let target = sample(club, CENTER);
        let mut inputs = vec![target.clone(); 6];
        inputs[0]["club"] = json!("PitchingWedge");
        inputs[1]["hand"] = json!("Left");
        inputs[2]["hand"] = Value::Null;
        inputs[3]["delivery"] = json!({});
        inputs[5]["launch"] = json!({"speed_mph": 200});
        inputs[5]["date"] = json!("hidden");
        for variant in VARIANTS {
            let state = fit(key, variant, &rows, &labels).unwrap();
            let bytes = serde_json::to_vec(&state).unwrap();
            let restored: Model = serde_json::from_slice(&bytes).unwrap();
            assert!(predict(&restored, &[]).unwrap().is_empty());
            let batch = predict(&restored, &inputs).unwrap();
            assert_eq!(batch.len(), inputs.len());
            assert!(batch[..4].iter().all(Option::is_none));
            let clean = batch[4].unwrap();
            assert!(clean.iter().all(|v| v.is_finite()));
            // Require exact equality across batch sizes and JSON round trips.
            let single = predict(&state, std::slice::from_ref(&target)).unwrap();
            assert_eq!(single.len(), 1);
            assert_eq!(clean.map(f64::to_bits), batch[5].unwrap().map(f64::to_bits));
            assert_eq!(
                clean.map(f64::to_bits),
                single[0].unwrap().map(f64::to_bits),
                "{key} {variant}"
            );
            checked += 1;
        }
        assert_eq!(prior(key, &inputs[..4]).unwrap(), vec![None; 4]);
    }
    assert_eq!(checked, 33);
    assert_eq!(labels, before);
    assert!(fit("pro241", "profile", &rows, &labels[..1]).is_err());
    assert!(fit("pro241", "missing", &rows, &labels).is_err());
}

pub(in crate::impact) fn check_budget(
    key: &str,
    variant: &str,
    fractions: [f64; 2],
    input: Delivery,
    output: Launch,
) {
    let [speed, attack, path, face, loft, toe, high] = input;
    let [mph, elevation, yaw, rpm, tilt] = output;
    assert!(output.iter().all(|x| x.is_finite()) && mph > 0. && rpm >= 0.);
    let head = Head::from_key(key).unwrap();
    let mh = head.mass_g / 1000.;
    let mb = 0.04593;
    let iz = head.yaw_g_cm2 * 1e-7;
    let iy = head
        .pitch_g_cm2
        .map_or(iz * (38_f64 / 50.).powi(2), |i| i * 1e-7);
    let n = direction(face, loft);
    let right = direction(face + 90., 0.);
    let up = n.cross(right);
    let u = direction(path, attack) * (speed * 0.44704);
    let flight = direction(yaw, elevation);
    let v = flight * (mph * 0.44704);
    let j = mb * v;
    let [d, s, h] = lever(key, variant, V2::new(toe, high)).unwrap().to_array();
    let tz = s * j.dot(n) - d * j.dot(right);
    let ty = d * j.dot(up) - h * j.dot(n);
    let wz = fractions[0] * tz / iz;
    let wy = fractions[1] * ty / iy;
    let recoil = u - j / mh;
    // Twice the total energy, including both rotational degrees of freedom.
    let spin = 0.021335 * rpm * std::f64::consts::PI / 30.;
    let after = mh * recoil.length_squared()
        + mb * (v.length_squared() + 0.4 * spin.powi(2))
        + tz * wz
        + ty * wy;
    assert!(
        after <= mh * u.length_squared() + 1e-8,
        "{key} {variant} {input:?}"
    );

    // Infer the contact normal from the measured angular impulse.
    let lateral = direction(yaw + 90., 0.);
    let (sin, cos) = tilt.to_radians().sin_cos();
    let w = (sin * flight.cross(lateral) - cos * lateral) * spin;
    let t = w.cross(flight) / (2.5 * mph * 0.44704);
    let normal = t + (1. - t.length_squared()).sqrt() * flight;
    assert!(w.abs_diff_eq(2.5 * v.cross(normal), 1e-9));
    assert!(n.dot(normal) >= 7_f64.to_radians().cos() - 1e-10);
    assert!(j.cross(normal).length() <= 0.45 * j.dot(normal) + 1e-10);
    let point = recoil + (wy * h - wz * s) * n + (wz * d) * right - (wy * d) * up;
    let restitution = (v - point).dot(normal) / u.dot(normal);
    assert!(
        (-1e-8..=1. + 1e-8).contains(&restitution),
        "{key} {variant} {input:?}"
    );
}

// Deterministic, independent deliveries over the original stress ranges.
pub(in crate::impact) fn sampler(mut seed: u64) -> impl FnMut(f64, f64) -> f64 {
    move |lo: f64, hi: f64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        lo + (hi - lo) * ((seed >> 11) as f64 / (1_u64 << 53) as f64)
    }
}

#[test]
fn rotating_head_energy_and_restitution() {
    let (rows, labels) = training_set();
    let mut uniform = sampler(38);
    for (key, club) in CASES {
        let deliveries: Vec<_> = (0..180)
            .map(|_| {
                let attack = uniform(-8., 7.);
                let loft = uniform(5., 35.);
                let speed = uniform(40., 120.);
                let toe = uniform(-43., 43.);
                let high = uniform(-20., 22.);
                let face = uniform(-9., 9.);
                [speed, attack, 0., face, loft, toe, high]
            })
            .collect();
        let inputs: Vec<_> = deliveries.iter().map(|&d| sample(club, d)).collect();
        for variant in ["profile", "restrained", "speed"] {
            let state = fit(key, variant, &rows, &labels).unwrap();
            let outputs = predict(&state, &inputs).unwrap();
            assert_eq!(outputs.len(), deliveries.len());
            for (&delivery, launch) in deliveries.iter().zip(outputs) {
                check_budget(key, variant, state.fractions, delivery, launch.unwrap());
            }
        }
    }
}

/// Independent predictions from 3183e89, fitted on the 28 synthetic
/// examples in the fixture. Native serialization and batch invariance are
/// checked exactly above. These bounds apply only across optimizers.
#[test]
fn archived_synthetic_predictions() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/clubhead-v1.json")).unwrap();
    let inputs = fixture["inputs"].as_array().unwrap();
    let labels: Vec<Launch> = serde_json::from_value(fixture["labels"].clone()).unwrap();
    for (key, club) in CASES {
        let target = sample(club, CENTER);
        for variant in VARIANTS {
            let expected: Launch =
                serde_json::from_value(fixture["expected"][key][variant].clone()).unwrap();
            let fitted = fit(key, variant, inputs, &labels).unwrap();
            let actual = predict(&fitted, std::slice::from_ref(&target)).unwrap()[0].unwrap();
            for ((a, b), tolerance) in actual
                .into_iter()
                .zip(expected)
                .zip([0.01, 0.01, 0.01, 1., 0.02])
            {
                assert!((a - b).abs() <= tolerance, "{key}/{variant}: {a} vs {b}");
            }
        }
    }
}
