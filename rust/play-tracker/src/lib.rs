//! C bridge to the Lead Main detector. The caller verifies the packaged
//! tracker receipt and resolves the same sensor geometry as field/burst.rs.

use std::{panic::catch_unwind, ptr, slice};

mod camera_main {
    pub const WIDTH: usize = 1920;
    pub const HEIGHT: usize = 1080;
}

// Training and inference deliberately share one implementation. Only the
// prediction path is linked into Play.
#[cfg_attr(not(test), allow(dead_code))]
#[path = "../../lead/src/tracker.rs"]
mod tracker;

use camera_main::{HEIGHT, WIDTH};
const FRAME: usize = WIDTH * HEIGHT;
const BEFORE: usize = 12;
const AFTER: usize = 24;
const INVALID_BUFFER: i32 = -1;
const INVALID_BURST: i32 = -2;
const INVALID_TRACKER: i32 = -3;
const SHORT_OUTPUT: i32 = -4;
const INTERNAL_ERROR: i32 = -5;

fn valid_clock(times: &[f64], departure: usize) -> bool {
    // The caller already selected [departure - 12, departure + 24], clipped
    // to available frames, and subtracted the device event from every PTS.
    let n = times.len();
    (7..=BEFORE + AFTER + 1).contains(&n)
        && (2..=BEFORE).contains(&departure)
        && (departure + 5..=departure + AFTER + 1).contains(&n)
        && times[departure] == 0.
        && -times[0] >= 0.006
        && times[n - 1] >= 0.015
        && times
            .windows(2)
            .all(|p| (0.003..=0.0054).contains(&(p[1] - p[0])))
        && (0.0039..=0.0046).contains(&((times[n - 1] - times[0]) / (n - 1) as f64))
}

fn expand_video_range(pixels: &mut [u8]) {
    for p in pixels {
        *p = ((u16::from(p.saturating_sub(16)).min(219) * 255 + 109) / 219) as u8;
    }
}

/// Track one target-right, 1920×1080 Main window. Pass the serialized
/// native ball tracker object, a packed Y-plane scratch buffer and relative
/// PTS in seconds. Video-range input (1) is expanded in place, full range
/// (0) is unchanged. Project the calibrated resting center and diameter into
/// **native** pixel coordinates before calling.
///
/// Each output row is [frame time, x, y, diameter, confidence] without
/// rolling-shutter correction. Return the number of rows (zero for no track)
/// or -1 for buffers, -2 for the burst, -3 for the model, -4 for output
/// capacity, -5 for a failed computation. No partial rows are written.
///
/// # Safety
/// All pointers must remain valid, properly aligned and disjoint for the
/// call. Weights and pixels have byte lengths. Pixels must be uniquely
/// writable. Times addresses count doubles and out addresses writable
/// space for capacity_rows × 5 doubles. No pointer is retained.
#[no_mangle]
pub unsafe extern "C" fn dimple_play_track(
    weights: *const u8,
    weights_len: usize,
    pixels: *mut u8,
    pixels_len: usize,
    times: *const f64,
    count: usize,
    departure: usize,
    video_range: i32,
    x: f64,
    y: f64,
    diameter: f64,
    out: *mut f64,
    capacity_rows: usize,
) -> i32 {
    if weights.is_null()
        || !(1..=1_048_576).contains(&weights_len)
        || pixels.is_null()
        || times.is_null()
        || !times.is_aligned()
        || out.is_null()
        || !out.is_aligned()
        || !(7..=BEFORE + AFTER + 1).contains(&count)
        || pixels_len != count * FRAME
    {
        return INVALID_BUFFER;
    }
    if !matches!(video_range, 0 | 1)
        || !(0.0..WIDTH as f64).contains(&x)
        || !(0.0..HEIGHT as f64).contains(&y)
        || !(2.0..=80.).contains(&diameter)
    {
        return INVALID_BURST;
    }
    catch_unwind(|| {
        // SAFETY: lengths are bounded above and the foreign caller supplies
        // live, disjoint storage as required by the function's contract.
        let clock = unsafe { slice::from_raw_parts(times, count) };
        if !valid_clock(clock, departure) {
            return INVALID_BURST;
        }
        let bytes = unsafe { slice::from_raw_parts(weights, weights_len) };
        let Ok(model) = serde_json::from_slice::<tracker::MainBallTracker>(bytes) else {
            return INVALID_TRACKER;
        };
        let scratch = unsafe { slice::from_raw_parts_mut(pixels, pixels_len) };
        if video_range == 1 {
            expand_video_range(scratch);
        }
        let Ok(ball) = model.predict(scratch, clock, [x, y, diameter]) else {
            return INVALID_TRACKER;
        };
        if ball.len() > capacity_rows {
            return SHORT_OUTPUT;
        }
        if ball.len() > count || ball.iter().flatten().any(|v| !v.is_finite()) {
            return INTERNAL_ERROR;
        }
        // SAFETY: [f64; 5] is contiguous. The result lives in a separate
        // allocation and all rows fit in the caller's output buffer.
        unsafe {
            ptr::copy_nonoverlapping(ball.as_ptr().cast::<f64>(), out, ball.len() * 5);
        }
        ball.len() as i32
    })
    .unwrap_or(INTERNAL_ERROR)
}

#[cfg(test)]
mod tests;
