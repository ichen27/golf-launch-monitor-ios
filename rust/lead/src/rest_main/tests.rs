use super::*;
use glam::DVec3;

const BALL: DVec2 = DVec2::new(298.37, 741.42);
const FOCAL: DVec2 = DVec2::new(1360., 1378.);
const PRINCIPAL: DVec2 = DVec2::new(950., 542.);
const DEPTH: f64 = 0.81;

// Render by ray-to-sphere distance, independently of the tangent-ellipse fit.
fn render(frame: &mut [u8], center: DVec2, depth: f64) {
    let ray = |p: DVec2| ((p - PRINCIPAL) / FOCAL).extend(1.);
    let ball: DVec3 = ray(center) * depth;
    for y in 670..810 {
        for x in 220..380 {
            let direction = ray(DVec2::new(x as f64, y as f64)).normalize();
            let distance = direction.cross(ball).length() - RADIUS;
            let ramp = (distance * FOCAL.x / (depth * 0.65)).exp();
            frame[y * WIDTH + x] = (65. + 160. / (1. + ramp)).round() as u8;
        }
    }
}

fn fixture() -> Window {
    let mut frame = vec![65; FRAME];
    render(&mut frame, BALL, DEPTH);
    Window {
        frames: frame.repeat(COUNT),
        times: (-12..=-7).map(|i| f64::from(i) / 239.76).collect(),
        // A deliberately incorrect setup depth and a small address-seed error.
        address: [
            BALL.x + 1.2,
            BALL.y - 0.9,
            2. * RADIUS * (FOCAL.x * FOCAL.y).sqrt() / 0.91,
        ],
        camera: json!({"profile":PROFILE,"lens":"main","view":"lead","clock_hz":240,
        "width":WIDTH,"height":HEIGHT,"cx":PRINCIPAL.x,"cy":PRINCIPAL.y,
        "focal":FOCAL.x,"fy":FOCAL.y}),
        mode: "device".into(),
        trigger_s: f64::NAN,
        trigger_confidence: f64::NAN,
    }
}

fn rejected(w: &Window) {
    let v = inspect(w);
    assert_eq!(v["accepted"], false, "{v}");
    assert!(
        v["reason"].is_string()
            && v["depth_ratio"].is_null()
            && v["measured_diameter_px"].is_null()
            && v["center_px"].is_null()
    );
}

#[test]
fn native_large_off_axis_ball_recovers_depth_without_flight() {
    let mut w = fixture();
    let v = inspect(&w);
    assert_eq!(v["accepted"], true, "{v}");
    assert_eq!(v["frame_count"], COUNT);
    let center = DVec2::from_array(serde_json::from_value(v["center_px"].clone()).unwrap());
    assert!(center.distance(BALL) < 0.2, "{v}");
    assert!(
        (v["depth_ratio"].as_f64().unwrap() - DEPTH / 0.91).abs() < 0.005,
        "{v}"
    );
    assert!(v["measured_diameter_px"].as_f64().unwrap() > 70.);
    // Adding an entirely blank impact and post-impact frame must change nothing.
    w.times.extend([0., 0.0042]);
    w.frames.resize(FRAME * (COUNT + 2), 0);
    assert_eq!(v, inspect(&w));
}

#[test]
fn rejects_motion_size_change_and_one_occluded_frame() {
    let mut w = fixture();
    let i = 2 * FRAME;
    render(
        &mut w.frames[i..i + FRAME],
        BALL + DVec2::new(3., 0.),
        DEPTH,
    );
    rejected(&w);
    render(&mut w.frames[i..i + FRAME], BALL, DEPTH + 0.05);
    rejected(&w);
    render(&mut w.frames[i..i + FRAME], BALL, DEPTH);
    for y in 670..810 {
        w.frames[i + y * WIDTH + 220..i + y * WIDTH + 300].fill(30);
    }
    rejected(&w);
    w.frames.fill(90);
    rejected(&w);
}

#[test]
fn rejects_untrusted_geometry_clocks_and_incomplete_frames() {
    let mut w = fixture();
    w.camera["lens"] = json!("ultraWide");
    rejected(&w);
    w.camera["lens"] = json!("main");
    w.address[0] = 15.;
    rejected(&w);
    w.address[0] = BALL.x;
    w.times[1] = w.times[0];
    rejected(&w);
    w.times[1] = -11. / 240.;
    w.times[5] = -0.016;
    rejected(&w);
    w.times[5] = -7. / 240.;
    w.frames.pop();
    rejected(&w);
}
