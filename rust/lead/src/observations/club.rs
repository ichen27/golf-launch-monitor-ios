//! Extra observations in the native image plane, conditioned only on the
//! club track and resting diameter. A silhouette axis is not a face normal.
//! The shaft and the contour can both be absent even for a valid track.
use crate::{
    camera_main::{HEIGHT, WIDTH},
    field::Window,
};
use serde_json::{json, Value};

mod head;
mod shaft;
#[cfg(test)]
mod tests;
pub(super) mod wide;
const AREA: usize = WIDTH * HEIGHT;

struct Image<'a> {
    current: &'a [u8],
    reference: [&'a [u8]; 3],
    d: f64,
}

#[derive(Clone, Copy)]
struct Run {
    left: f64,
    right: f64,
    y: f64,
}
impl Run {
    fn width(self) -> f64 {
        self.right - self.left + 1.
    }
    fn x(self) -> f64 {
        (self.left + self.right) * 0.5
    }
}

impl Image<'_> {
    // Average a 3x3 neighborhood to suppress sensor noise. Require a change
    // from the temporal median. A static bright stripe is not shaft evidence.
    fn moving(&self, x: usize, y: usize) -> bool {
        let k = y * WIDTH + x;
        let sum = |f: &[u8]| -> i32 {
            let row = |i| i32::from(f[i - 1]) + i32::from(f[i]) + i32::from(f[i + 1]);
            row(k - WIDTH) + row(k) + row(k + WIDTH)
        };
        let [a, b, c] = self.reference.map(sum);
        let median = a.min(b).max(c.min(a.max(b)));
        (sum(self.current) - median).abs() >= 18 * 9
    }

    fn runs(&self, y: usize, x0: f64, x1: f64, gap: f64) -> Vec<Run> {
        let first = (x0.max(1.).floor() as usize).min(WIDTH - 2);
        let last = (x1.ceil() as usize).min(WIDTH - 2);
        let mut spans = Vec::new();
        let mut start = None;
        let mut end = 0;
        for x in first..=last {
            if self.moving(x, y) {
                start.get_or_insert(x);
                end = x;
            }
            if let Some(a) = start {
                if x - end > gap as usize || x == last {
                    // Edge-touching spans have an unknown extent.
                    if a > first && end < last {
                        spans.push(Run {
                            left: a as f64,
                            right: end as f64,
                            y: y as f64,
                        });
                    }
                    start = None;
                }
            }
        }
        spans
    }
}

struct Line {
    slope: f64,
    intercept: f64,
    rms: f64,
}

impl Line {
    fn x(&self, y: f64) -> f64 {
        self.intercept + self.slope * y
    }
    fn fit(points: &[[f64; 2]]) -> Option<Self> {
        let n = points.len() as f64;
        if n < 2. {
            return None;
        }
        let x = points.iter().map(|p| p[0]).sum::<f64>() / n;
        let y = points.iter().map(|p| p[1]).sum::<f64>() / n;
        let sum = points.iter().map(|p| (p[1] - y).powi(2)).sum::<f64>();
        if sum < 1. {
            return None;
        }
        let slope = points.iter().map(|p| (p[0] - x) * (p[1] - y)).sum::<f64>() / sum;
        let intercept = x - y * slope;
        let rms = (points
            .iter()
            .map(|p| (p[0] - slope * p[1] - intercept).powi(2))
            .sum::<f64>()
            / n)
            .sqrt();
        Some(Self {
            slope,
            intercept,
            rms,
        })
    }
}

fn frame(w: &Window, index: usize, point: [f64; 5]) -> Value {
    let [time, x, y, _, confidence] = point;
    let mut row = json!({"frame_index":index,"time_s":time,"landmark_px":[x,y],"confidence":confidence,
        "silhouette":null,"shaft":null,"reason":null});
    if !(0.0..WIDTH as f64).contains(&x)
        || !(0.0..HEIGHT as f64).contains(&y)
        || !(0.16..=1.).contains(&confidence)
    {
        row["reason"] = json!("invalid or weak club landmark");
        return row;
    }
    let at = |i: usize| &w.frames[i * AREA..(i + 1) * AREA];
    let n = w.times.len();
    let image = Image {
        current: at(index),
        reference: [at(0), at(n / 2), at(n - 1)],
        d: w.address[2],
    };
    match head::find(&image, x, y) {
        Err(reason) => row["reason"] = json!(reason),
        Ok(outline) => {
            row["silhouette"] = outline.measure(image.d);
            match shaft::find(&image, &outline) {
                Ok(line) => row["shaft"] = line,
                Err(reason) => row["reason"] = json!(reason),
            }
        }
    }
    row
}

pub(super) fn inspect(w: &Window, club: &[[f64; 5]]) -> Value {
    let mut frames = vec![];
    let mut seen = std::collections::BTreeSet::new();
    let valid = w.times.len() >= 3
        && w.times.len().checked_mul(AREA) == Some(w.frames.len())
        && w.times.iter().all(|t| t.is_finite())
        && w.times.windows(2).all(|p| p[1] > p[0])
        && (12.0..=80.).contains(&w.address[2]);
    if valid {
        for &p in club {
            if let Ok(i) = w.times.binary_search_by(|t| t.total_cmp(&p[0])) {
                if seen.insert(i) {
                    frames.push(frame(w, i, p))
                }
            }
        }
    }
    let count = |key: &str| frames.iter().filter(|f| f[key].is_object()).count();
    let bends = frames
        .iter()
        .filter(|f| f["shaft"]["midpoint_offset_px"].is_number())
        .count();
    let reason = if !valid {
        Some("invalid native window, timestamps or diameter")
    } else if club.is_empty() {
        Some("no club tracks")
    } else if frames.len() != club.len() {
        Some("unmatched or duplicate track time")
    } else {
        None
    };
    json!({"attempted":club.len(),"tracked_frames":frames.len(),"silhouette_frames":count("silhouette"),"shaft_frames":count("shaft"),
        "bend_frames":bends,"frames":frames,"reason":reason,
        "limitations":"Native image coordinates, x right and y down. Moving edges may include blur or shadows. A projected shaft offset includes perspective, scan and lens effects. No anatomical heel, toe, hosel, grooves, 3D face pose or material flex is identified."})
}
