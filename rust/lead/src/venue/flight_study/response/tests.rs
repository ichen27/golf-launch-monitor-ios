use super::*;
use crate::impact::contact::random::Rng;
use apply::softened;
const CENTER: P = P::new(110., 127.);

fn disc(turf: [u8; 3], ball: [u8; 3]) -> Frame {
    let mut image = Frame::blank([256; 2], turf);
    for (i, p) in image.pixels.iter_mut().enumerate() {
        if P::new((i % 256) as f64, (i / 256) as f64).distance(CENTER) <= 11. {
            *p = ball;
        }
    }
    image
}
fn sharp() -> Frame {
    disc([84, 110, 71], [201, 198, 207])
}
fn close(v: &Value, target: f64, tolerance: f64) {
    assert!(
        (number(v).unwrap() - target).abs() <= tolerance,
        "{v} outside {target} ± {tolerance}"
    );
}
fn quiet(image: &Frame) -> Result<Value> {
    measure(&vec![image.clone(); 3], CENTER)
}
#[test]
fn quiet_tiles_spokes_and_even_odd_shutter() -> Result<()> {
    let image = sharp();
    let mut rng = Rng::new(3);
    let frames = (0..8)
        .map(|i| {
            let mut frame = image.clone();
            for p in &mut frame.pixels {
                let noise = 2. * rng.normal() + if i % 2 == 0 { 3. } else { -3. };
                *p = p.map(|v| (v as f64 + noise).round_ties_even() as u8);
            }
            frame
        })
        .collect::<Vec<_>>();
    let stats = measure(&frames, CENTER)?;
    close(&stats["noise_sigma"], 2., 0.2);
    close(&stats["alternating_luma"], 3., 0.2);
    close(&stats["radius_px"], 11., 0.5);
    assert!(number(&stats["noise_correlation"])? < 0.1);
    for (key, expected) in [
        ("background_rgb", [84., 110., 71.]),
        ("ball_rgb", [201., 198., 207.]),
    ] {
        for (v, x) in list(&stats[key])?.iter().zip(expected) {
            close(v, x, 1.);
        }
    }
    let soft = quiet(&softened(image, 1.8))?;
    assert!(number(&soft["edge_width_px"])? > number(&stats["edge_width_px"])? + 1.);
    Ok(())
}
#[test]
fn response_preserves_geometry_and_color_anchors() -> Result<()> {
    let image = sharp();
    let target = quiet(&softened(disc([128, 140, 90], [220, 219, 210]), 1.4))?;
    let profile = fit_response(&image, CENTER, &target)?;
    assert!(number(&profile["blur_sigma_px"])? > 1.);
    let output = apply_response(&image, &profile, 11, 3)?;
    let stats = quiet(&output)?;
    close(
        &stats["edge_width_px"],
        number(&target["edge_width_px"])?,
        0.22,
    );
    close(&stats["radius_px"], number(&target["radius_px"])?, 0.3);
    for k in ["ball_rgb", "background_rgb"] {
        for (v, t) in list(&stats[k])?.iter().zip(list(&target[k])?) {
            close(v, number(t)?, 1.);
        }
    }
    assert_eq!(image.pixels, sharp().pixels);
    Ok(())
}
#[test]
fn correlated_grain_and_flicker_are_keyed_to_the_sensor_tick() -> Result<()> {
    let image = sharp();
    let mut target = quiet(&image)?;
    target["noise_sigma"] = json!(2.8);
    target["noise_correlation"] = json!(0.6);
    target["alternating_luma"] = json!(4.);
    let profile = fit_response(&image, CENTER, &target)?;
    let frames = (0..8)
        .map(|i| apply_response(&image, &profile, 12, i))
        .collect::<Result<Vec<_>>>()?;
    let stats = measure(&frames, CENTER)?;
    close(&stats["noise_sigma"], 2.8, 0.35);
    close(&stats["noise_correlation"], 0.6, 0.14);
    close(&stats["alternating_luma"], 4., 0.3);
    assert_eq!(
        frames[5].pixels,
        apply_response(&image, &profile, 12, 5)?.pixels
    );
    assert_ne!(frames[0].pixels, frames[2].pixels);
    assert_ne!(
        frames[0].pixels,
        apply_response(&image, &profile, 88, 0)?.pixels
    );
    assert_ne!(
        frames[1].pixels,
        apply_response(&image, &profile, 12, -1)?.pixels
    );
    Ok(())
}
#[test]
fn bounded_detail_cannot_insert_a_ball_or_invert_a_blur() -> Result<()> {
    let image = sharp();
    let target = quiet(&image)?;
    let soft = softened(image, 1.4);
    let mut profile = fit_response(&soft, CENTER, &target)?;
    assert!(number(&profile["detail_gain"])? > 0.);
    assert_eq!(profile["blur_sigma_px"], 0.);
    let enhanced = apply_response(&soft, &profile, 3, 7)?;
    assert!(enhanced
        .pixels
        .iter()
        .flatten()
        .zip(soft.pixels.iter().flatten())
        .all(|(&x, &y)| x.abs_diff(y) <= 12));
    assert!(
        number(&quiet(&enhanced)?["edge_width_px"])? < number(&quiet(&soft)?["edge_width_px"])?
    );
    let empty = Frame::blank([256; 2], [0; 3]);
    assert_eq!(
        apply_response(&empty, &profile, 3, 20)?.pixels,
        empty.pixels
    );
    assert!(fit_response(&empty, CENTER, &target).is_err());
    profile["detail_gain"] = json!(2);
    assert!(apply_response(&soft, &profile, 3, 7).is_err());
    Ok(())
}
#[test]
fn invalid_inputs_fail_before_export() -> Result<()> {
    let image = sharp();
    let target = quiet(&image)?;
    assert!(measure(&vec![image.clone(); 2], CENTER).is_err());
    assert!(measure(&vec![image.clone(); 3], P::new(16., 4.)).is_err());
    assert!(measure(
        &[image.clone(), image.clone(), Frame::blank([255; 2], [0; 3])],
        CENTER
    )
    .is_err());
    for (k, v) in [
        ("noise_sigma", Value::Null),
        ("edge_width_px", json!(-2)),
        ("ball_rgb", json!([10, 11, 260])),
        ("noise_correlation", json!(2.5)),
        ("alternating_luma", json!(100)),
    ] {
        let mut bad = target.clone();
        bad[k] = v;
        assert!(fit_response(&image, CENTER, &bad).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "requires LEAD_PACKAGE and the 18 original 1080p calibration movies"]
fn original_calibration_windows() -> Result<()> {
    let root = super::super::tests::expansion().join("../../phone-capture-1219/v1/same");
    let mut count = 0;
    for name in ["behind-varying", "trail-varying", "trail-steady"] {
        let expected = read(&root.join(format!("{name}.json")))?;
        let manifest = read(&root.join(format!("{name}-input.json")))?;
        let records = list(&manifest)?
            .iter()
            .map(decode)
            .collect::<Result<Vec<_>>>()?;
        count += records.len();
        let measured = aggregate(&records)?;
        for key in [
            "radius_px",
            "edge_width_px",
            "alternating_luma",
            "noise_sigma",
            "noise_correlation",
        ] {
            let a = number(&measured[key])?;
            let b = number(&expected[key])?;
            assert!((a - b).abs() < 0.001, "{name} {key} {a} vs {b}");
        }
        for key in ["background_rgb", "ball_rgb"] {
            assert!(crate::venue::point(&measured[key])?
                .abs_diff_eq(crate::venue::point(&expected[key])?, 0.01));
        }
    }
    assert_eq!(count, 18);
    Ok(())
}
