use super::*;

fn window() -> Window {
    Window {
        mode: "test".into(),
        times: vec![-0.008, -0.004, 0., 0.004, 0.008],
        frames: vec![150; 5 * AREA],
        address: [650., 490., 40.],
        camera: json!({}),
        trigger_s: 0.,
        trigger_confidence: 1.,
    }
}

const SEED: [f64; 5] = [-0.004, 480., 460., 0., 0.92];

fn rectangle(image: &mut [u8]) {
    for y in 429..=491 {
        image[y * WIDTH + 413..=y * WIDTH + 502].fill(40);
    }
}

fn rod(image: &mut [u8], x: f64, curve: f64) {
    for y in 0..429 {
        let t = (429 - y) as f64;
        let start =
            (x + 0.20 * t + curve * (t / 320. * std::f64::consts::PI).sin()).round() as usize;
        image[y * WIDTH + start..y * WIDTH + start + 10].fill(42);
    }
}

#[test]
fn image_evidence_recovers_contour_and_projected_lean() {
    let mut w = window();
    let im = &mut w.frames[AREA..2 * AREA];
    rectangle(im);
    rod(im, 475., 4.);
    let result = inspect(&w, &[SEED]);
    let row = &result["frames"][0];
    let head = &row["silhouette"];
    assert_eq!(row["frame_index"], 1);
    assert!(
        head["right_edge"]["angle_from_image_down_deg"]
            .as_f64()
            .unwrap()
            .abs()
            < 2.
    );
    assert!(
        head["major_axis"]["angle_clockwise_from_right_deg"]
            .as_f64()
            .unwrap()
            .abs()
            < 2.
    );
    let shaft = &row["shaft"];
    let lean = shaft["lean_from_image_up_deg"].as_f64().unwrap();
    assert!((lean - 0.2_f64.atan().to_degrees()).abs() < 1.);
    let offset = shaft["midpoint_offset_px"].as_f64().unwrap();
    assert!((1.5..5.).contains(&offset));
    assert_eq!(result["bend_frames"], 1);
}

#[test]
fn static_pixels_or_unsupported_track_cannot_create_club_features() {
    let mut w = window();
    for im in w.frames.as_chunks_mut::<AREA>().0 {
        rectangle(im);
        rod(im, 475., 0.);
    }
    let invalid = [0.045, 480., 460., 0., 0.9];
    let result = inspect(&w, &[SEED, SEED, invalid]);
    assert_eq!(result["tracked_frames"], 1);
    assert_eq!(result["silhouette_frames"], 0);
    assert_eq!(result["shaft_frames"], 0);
    w.frames.pop();
    assert_eq!(inspect(&w, &[SEED])["tracked_frames"], 0);
}

#[test]
fn unsupported_or_competing_rods_keep_head_but_withhold_shaft() {
    let mut w = window();
    rectangle(&mut w.frames[AREA..2 * AREA]);
    let result = inspect(&w, &[SEED]);
    assert_eq!(result["silhouette_frames"], 1);
    assert_eq!(result["shaft_frames"], 0);
    let im = &mut w.frames[AREA..2 * AREA];
    rod(im, 435., 0.);
    rod(im, 475., 0.);
    let result = inspect(&w, &[SEED]);
    assert_eq!(
        result["frames"][0]["reason"],
        "competing moving shaft lines"
    );
    assert_eq!(result["shaft_frames"], 0);
}

#[test]
fn near_round_motion_has_no_reliable_long_axis() {
    let mut w = window();
    let image = &mut w.frames[AREA..AREA * 2];
    for y in 425..=495 {
        image[y * WIDTH + 445..=y * WIDTH + 515].fill(210);
    }
    let result = inspect(&w, &[SEED]);
    assert_eq!(result["silhouette_frames"], 1);
    assert!(result["frames"][0]["silhouette"]["major_axis"].is_null());
}

#[test]
fn equidistant_silhouettes_do_not_force_head_selection() {
    let mut w = window();
    let im = &mut w.frames[AREA..2 * AREA];
    for y in 430..490 {
        for x in [390, 500] {
            im[y * WIDTH + x..y * WIDTH + x + 71].fill(38);
        }
    }
    let row = &inspect(&w, &[SEED])["frames"][0];
    assert_eq!(row["reason"], "ambiguous head contour");
    assert!(row["silhouette"].is_null() && row["shaft"].is_null());
}

#[test]
fn lean_can_be_supported_without_enough_span_for_curvature() {
    let mut w = window();
    let im = &mut w.frames[AREA..2 * AREA];
    rectangle(im);
    // Only 4.5 ball diameters of the shaft are visible above the head.
    for y in 249..429 {
        im[y * WIDTH + 478..y * WIDTH + 488].fill(32);
    }
    let result = inspect(&w, &[SEED]);
    assert_eq!(result["shaft_frames"], 1);
    assert_eq!(result["bend_frames"], 0);
    let shaft = &result["frames"][0]["shaft"];
    assert!(shaft["lean_from_image_up_deg"].as_f64().unwrap().abs() < 1e-6);
    assert!(shaft["midpoint_offset_px"].is_null());
}
