use super::*;

const R: f64 = 28.;
const DOTS: [DVec2; 3] = [
    DVec2::new(-0.60, -0.20),
    DVec2::new(-0.16, -0.42),
    DVec2::new(0.50, 0.34),
];

fn scene(dots: &[DVec2], turn: [f64; 3], elongation: f64) -> (Window, Vec<[f64; 5]>) {
    let mut frames = vec![55; FRAME * 3];
    let mut track = vec![];
    let times: Vec<_> = (0..3).map(|i| i as f64 / 240.).collect();
    for (i, t) in times.iter().enumerate() {
        let center = DVec2::new(835. + 125. * i as f64, 550.);
        let rot = DVec2::from_angle(turn[i]);
        let marks: Vec<_> = dots.iter().map(|&p| center + R * rot.rotate(p)).collect();
        for y in 500..600 {
            for x in center.x as usize - 72..center.x as usize + 72 {
                let p = point((x, y));
                if ((p - center) / DVec2::new(elongation, 1.)).length() <= R {
                    frames[i * FRAME + y * WIDTH + x] = if marks.iter().any(|m| m.distance(p) < 2.2)
                    {
                        49
                    } else {
                        207 + 6 * i as u8
                    };
                }
            }
        }
        track.push([*t, center.x, center.y, 2. * R, 0.93]);
    }
    (
        Window {
            mode: "fixture".into(),
            frames,
            times,
            address: [590., 550., 2. * R],
            camera: json!({"profile":PROFILE,"width":WIDTH,"height":HEIGHT,"clock_hz":240,
            "lens":"main","view":"lead","focal":1350.,"cx":959.5,"cy":539.5}),
            trigger_s: 0.,
            trigger_confidence: 0.8,
        },
        track,
    )
}

#[test]
fn translating_marked_ball_requires_consistent_spherical_motion() {
    let (mut w, track) = scene(&DOTS, [0., 0.31, 0.62], 1.);
    let r = inspect(&w, &track);
    assert_eq!(r["silhouette_count"], 3);
    assert_eq!(r["marker_frame_count"], 3, "{r}");
    assert_eq!(r["rotation_count"], 1, "{r}");
    let observation = &r["rotations"][0];
    assert_eq!(
        observation["candidate_tracks_px"].as_array().unwrap().len(),
        3
    );
    for step in observation["relative_rotation_vectors_rad"]
        .as_array()
        .unwrap()
    {
        assert!((step[2].as_f64().unwrap() - 0.31).abs() < 0.06);
    }
    assert!(r["spin_axis_deg"].is_null() && r["spin_rpm"].is_null());
    w.camera["focal"] = Value::Null;
    assert_eq!(inspect(&w, &track)["rotation_count"], 0);
}

#[test]
fn no_rotation_from_uniform_brightness_static_marks_reversal_or_symmetry() {
    let triangle = [0., 1., 2.].map(|k| DVec2::from_angle(k * std::f64::consts::TAU / 3.) * 0.45);
    for (marks, angles) in [
        (&[][..], [0.; 3]),
        (&DOTS, [0.; 3]),
        (&DOTS, [0., 0.31, 0.]),
        (&triangle, [0., 0.31, 0.62]),
    ] {
        let (w, track) = scene(marks, angles, 1.);
        let r = inspect(&w, &track);
        assert_eq!(r["silhouette_count"], 3);
        assert_eq!(r["rotation_count"], 0, "{r}");
        assert!(r["rotation_reason"].is_string());
    }
}

#[test]
fn elongation_is_only_a_shape_cue() {
    let (w, track) = scene(&DOTS, [0., 0.31, 0.62], 1.65);
    let r = inspect(&w, &track);
    let first = &r["frames"][0];
    assert!((first["minor_px"].as_f64().unwrap() - 2. * R).abs() < 3.);
    assert!((first["major_px"].as_f64().unwrap() - 2. * R * 1.65).abs() < 3.);
    assert!(first["major_direction_deg"].as_f64().unwrap().abs() < 2.);
    assert!(first["marker_reason"].is_string());
    assert_eq!(r["marker_frame_count"], 0);
    assert_eq!(r["rotation_count"], 0);
}

#[test]
fn changing_camera_bearing_and_dropped_frames_are_not_optical_spin() {
    let (mut w, mut track) = scene(&DOTS, [0.; 3], 1.);
    for (i, shift) in [0, 95, 190].into_iter().enumerate() {
        let frame = &mut w.frames[i * FRAME..(i + 1) * FRAME];
        for row in frame.as_chunks_mut::<WIDTH>().0 {
            row.rotate_right(shift);
        }
        track[i][1] += shift as f64;
    }
    let r = inspect(&w, &track);
    assert_eq!(r["marker_frame_count"], 3);
    assert_eq!(r["rotation_count"], 0);
    let (mut w, mut track) = scene(&DOTS, [0., 0.31, 0.62], 1.);
    w.times[2] += 1. / 240.;
    track[2][0] = w.times[2];
    assert_eq!(inspect(&w, &track)["rotation_count"], 0);
}

#[test]
fn bad_frame_index_flat_crops_invalid_window_and_clipping_abstain() {
    let (mut w, mut track) = scene(&DOTS, [0., 0.31, 0.62], 1.);
    track[0][0] -= 0.00005;
    track[1][1] = 9.;
    w.frames[FRAME * 2..].fill(45);
    let r = inspect(&w, &track);
    assert_eq!(r["silhouette_count"], 0);
    for row in r["frames"].as_array().unwrap() {
        assert!(row["reason"].is_string() && row["center_px"].is_null());
    }
    w.frames.pop();
    assert_eq!(inspect(&w, &track)["rotation_count"], 0);
}
