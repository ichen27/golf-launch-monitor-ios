use super::*;
use serde_json::{json, Value};

const ADDRESS: [f64; 3] = [300., 250., 12.];

fn fixture() -> Value {
    let mut weights = [0.0; 27];
    weights[0] = 2.0;
    weights[2] = 0.7;
    let mut offset = [[0.0; 27]; 2];
    offset[0][0] = 0.032;
    offset[1][0] = -0.023;
    json!({"native": true, "ball": {
        "weights":weights, "offset":offset, "positives":8, "negatives":12
    }})
}

fn clock() -> [f64; 7] {
    [-501, -250, 0, 251, 501, 752, 1002].map(|t| t as f64 / 60000.)
}

fn track(
    model: &[u8],
    pixels: &mut [u8],
    times: &[f64],
    range: i32,
    address: [f64; 3],
    out: &mut [f64],
) -> i32 {
    // SAFETY: these slices are live for the entire call and independently owned.
    unsafe {
        dimple_play_track(
            model.as_ptr(),
            model.len(),
            pixels.as_mut_ptr(),
            pixels.len(),
            times.as_ptr(),
            times.len(),
            2,
            range,
            address[0],
            address[1],
            address[2],
            out.as_mut_ptr(),
            out.len() / 5,
        )
    }
}

#[test]
fn packed_ball_rows_match_research_tracker_exactly() {
    let staged = fixture();
    let weights = serde_json::to_vec(&staged).unwrap();
    let mut original = staged.clone();
    original["club"] = staged["ball"].clone();
    let research: tracker::Tracker = serde_json::from_value(original.clone()).unwrap();
    assert!(research.is_main());
    assert!(serde_json::from_value::<tracker::Tracker>(staged).is_err());
    assert!(serde_json::from_value::<tracker::MainBallTracker>(original).is_err());

    let times = clock();
    let mut pixels = vec![48; times.len() * FRAME];
    for (i, image) in pixels.chunks_exact_mut(FRAME).enumerate() {
        let step = i.saturating_sub(1);
        let (x, y) = (300 + 48 * step, 250 - 10 * step);
        for j in y - 6..=y + 6 {
            for k in x - 6..=x + 6 {
                if k.abs_diff(x).pow(2) + j.abs_diff(y).pow(2) <= 36 {
                    image[j * WIDTH + k] = 220;
                }
            }
        }
    }
    let mut full = pixels.clone();
    for p in &mut full {
        *p = ((i32::from(*p) - 16).clamp(0, 219) as f64 * 255. / 219.).round() as u8;
    }
    let (expected, _) = research.predict(&full, &times, ADDRESS).unwrap();
    assert_eq!(expected.len(), 5);
    assert_eq!(expected[0][0], 0.);
    let mut out = [-1.; 35];
    assert_eq!(
        track(&weights, &mut pixels, &times, 1, ADDRESS, &mut out),
        5
    );
    assert_eq!(pixels, full);
    assert_eq!(&out[..25], expected.as_flattened());
    assert_eq!(&out[25..], &[-1.; 10]);

    let mut short = [-1.; 20];
    assert_eq!(
        track(&weights, &mut full, &times, 0, ADDRESS, &mut short),
        SHORT_OUTPUT
    );
    assert_eq!(short, [-1.; 20]);
    assert_eq!(full, pixels);
    full.fill(53);
    assert_eq!(
        track(&weights, &mut full, &times, 0, ADDRESS, &mut short),
        0
    );
    assert_eq!(short, [-1.; 20]);
}

#[test]
fn limit_window_and_keep_true_trigger_time() {
    let full: Vec<_> = (-12..=24).map(|i| i as f64 / 240.).collect();
    assert!(valid_clock(&full, 12));
    assert!(valid_clock(&clock(), 2));
    assert!(!valid_clock(&full, 13));
    assert!(!valid_clock(&full, usize::MAX));
    assert!(!valid_clock(&full[1..], 12));
    assert!(!valid_clock(&clock()[..6], 2));
    assert!(!valid_clock(&clock().map(|t| t + 13.), 2));
    assert!(!valid_clock(&clock().map(|t| t * 1.2), 2));
    let mut gap = clock();
    gap[4] = gap[3] + 0.006;
    assert!(!valid_clock(&gap, 2));
    gap[4] = f64::NAN;
    assert!(!valid_clock(&gap, 2));
    let mut values = [0, 15, 16, 17, 128, 234, 235, 255];
    expand_video_range(&mut values);
    assert_eq!(values, [0, 0, 0, 1, 130, 254, 255, 255]);
}

#[test]
fn invalid_inputs_leave_output_untouched() {
    let mut pixels = vec![0; FRAME * 7];
    let mut output = [9.; 35];
    let weights = serde_json::to_vec(&fixture()).unwrap();
    let times = clock();
    assert_eq!(
        track(&weights, &mut pixels[1..], &times, 0, ADDRESS, &mut output),
        INVALID_BUFFER
    );
    assert_eq!(
        track(&weights, &mut pixels, &times, -1, ADDRESS, &mut output),
        INVALID_BURST
    );
    assert_eq!(
        track(&weights, &mut pixels, &times, 0, [f64::NAN; 3], &mut output),
        INVALID_BURST
    );
    assert_eq!(
        track(b"{}", &mut pixels, &times, 0, ADDRESS, &mut output),
        INVALID_TRACKER
    );
    let mut archived = fixture();
    archived["native"] = json!(false);
    let legacy = serde_json::to_vec(&archived).unwrap();
    assert_eq!(
        track(&legacy, &mut pixels, &times, 0, ADDRESS, &mut output),
        INVALID_TRACKER
    );
    assert_eq!(output, [9.; 35]);
}
