//! Optional native-luma evidence on the outgoing track. A long bright blob
//! can reflect exposure, projection or occlusion. Elongation is not compression.
use crate::{
    camera_main::{HEIGHT, PROFILE, WIDTH},
    field::Window,
};
use glam::DVec2;
use serde_json::{json, Value};
mod markers;
#[cfg(test)]
mod tests;
const FRAME: usize = WIDTH * HEIGHT;
const RAYS: usize = 32;
type Pixel = (usize, usize);

#[derive(Debug)]
struct Shape {
    center: DVec2,
    minor: f64,
    major: f64,
    angle: f64,
    contour: Vec<[f64; 2]>,
    marks: Vec<DVec2>,
    marker_reason: Option<&'static str>,
}

fn point((x, y): Pixel) -> DVec2 {
    DVec2::new(x as f64, y as f64)
}

fn luminance(image: &[u8], p: DVec2) -> f64 {
    let x = p.x.floor() as usize;
    let y = p.y.floor() as usize;
    let (dx, dy) = (p.x - x as f64, p.y - y as f64);
    let row = |i| image[i] as f64 * (1. - dx) + image[i + 1] as f64 * dx;
    let j = y * WIDTH + x;
    row(j) * (1. - dy) + row(j + WIDTH) * dy
}

fn direction(i: usize) -> DVec2 {
    DVec2::from_angle(std::f64::consts::TAU * i as f64 / RAYS as f64)
}

// Four-connected components in a bounded square. A region touching the
// search boundary has no reliable extent. Indices here are local to the tile.
fn component(mask: &mut [bool], n: usize, seed: usize) -> Option<Vec<usize>> {
    let mut indices = vec![seed];
    mask[seed] = false;
    let mut i = 0;
    while i < indices.len() {
        let p = indices[i];
        if p < n || p >= n * (n - 1) || p.is_multiple_of(n) || p % n == n - 1 {
            return None;
        }
        for k in [p - 1, p + 1, p - n, p + n] {
            if std::mem::take(&mut mask[k]) {
                indices.push(k);
            }
        }
        i += 1;
    }
    Some(indices)
}

// The second moments of a filled ellipse give the squared full diameters
// divided by 16. Internal dark markings perturb these estimates, so also
// demand edge support in every direction on the original pixel grid.
fn outline(image: &[u8], track: &[f64; 5]) -> Result<Shape, &'static str> {
    let [_, x, y, d, confidence] = *track;
    let seed = DVec2::new(x, y);
    if !seed.is_finite() || !(10.0..=110.).contains(&d) || !(0.01..=1.).contains(&confidence) {
        return Err("invalid detection");
    }
    let r = 0.5 * d;
    let half = (2.7 * r).ceil() + 2.;
    if seed.min_element() < half || x + half >= WIDTH as f64 || y + half >= HEIGHT as f64 {
        return Err("crop touches frame boundary");
    }
    let mut ring =
        std::array::from_fn::<_, RAYS, _>(|i| luminance(image, seed + direction(i) * r * 1.85));
    let mut core =
        std::array::from_fn::<_, RAYS, _>(|i| luminance(image, seed + direction(i) * r * 0.46));
    ring.sort_by(f64::total_cmp);
    core.sort_by(f64::total_cmp);
    let background = ring[RAYS / 2];
    let white = core[RAYS / 2];
    if white - background < 28. {
        return Err("insufficient bright silhouette contrast");
    }
    let threshold = (white + background) * 0.5;
    let n = 2 * half as usize + 1;
    let corner = (
        x.floor() as usize - half as usize,
        y.floor() as usize - half as usize,
    );
    let pixel = |i: usize| (corner.0 + i % n, corner.1 + i / n);
    let mut mask: Vec<_> = (0..n * n)
        .map(|i| {
            let (x, y) = pixel(i);
            image[y * WIDTH + x] as f64 >= threshold
        })
        .collect();
    let start = (0..n * n)
        .filter(|&i| mask[i])
        .min_by(|&a, &b| {
            point(pixel(a))
                .distance_squared(seed)
                .total_cmp(&point(pixel(b)).distance_squared(seed))
        })
        .filter(|&i| point(pixel(i)).distance(seed) < 0.45 * r)
        .ok_or("no bright seed")?;
    let blob = component(&mut mask, n, start).ok_or("partial or merged silhouette")?;
    let count = blob.len() as f64;
    let center = blob.iter().map(|&i| point(pixel(i))).sum::<DVec2>() / count;
    if center.distance(seed) > 0.4 * r {
        return Err("displaced silhouette");
    }
    let (mut xx, mut yy, mut xy) = (0., 0., 0.);
    for &i in &blob {
        let delta = point(pixel(i)) - center;
        xx += delta.x * delta.x / count;
        yy += delta.y * delta.y / count;
        xy += delta.x * delta.y / count;
    }
    let gap = (xx - yy).hypot(2. * xy);
    let minor = (8. * (xx + yy - gap)).sqrt();
    let major = (8. * (xx + yy + gap)).sqrt();
    if !(0.65..=1.37).contains(&(minor / d))
        || !(1.0..=2.9).contains(&(major / minor))
        || count < 0.82 * std::f64::consts::FRAC_PI_4 * minor * major
    {
        return Err("fragmented or implausible silhouette");
    }
    let angle = 0.5 * (2. * xy).atan2(xx - yy);
    let along = DVec2::from_angle(angle);
    let mut contour = vec![];
    for i in 0..RAYS {
        let u = direction(i);
        let extent = 0.5 / (u.dot(along) / major).hypot(u.dot(along.perp()) / minor);
        let limit = 0.24 * extent + 0.75;
        let mut previous = extent - limit;
        let q = center + u * previous;
        if q.min_element() < 1. || q.x >= (WIDTH - 1) as f64 || q.y >= (HEIGHT - 1) as f64 {
            return Err("clipped silhouette");
        }
        let mut value = luminance(image, q);
        for j in 1..=16 {
            let t = extent + limit * (j as f64 / 8. - 1.);
            let p = center + u * t;
            if p.min_element() < 1. || p.x >= (WIDTH - 1) as f64 || p.y >= (HEIGHT - 1) as f64 {
                return Err("clipped silhouette");
            }
            let v = luminance(image, p);
            if value >= threshold && v < threshold {
                let a = (value - threshold) / (value - v);
                contour.push((center + u * (previous + (t - previous) * a)).to_array());
                break;
            }
            value = v;
            previous = t;
        }
    }
    if contour.len() < 29 {
        return Err("insufficient boundary support");
    }
    let marks = if minor < 22. || major > 1.14 * minor || contour.len() != RAYS {
        Err("small, elongated or incomplete silhouette")
    } else {
        markers::candidates(image, center, 0.5 * minor, white)
    };
    let marker_reason = match &marks {
        Err(reason) => Some(*reason),
        Ok(v) if v.len() != 3 => Some("need three distinct interior marks"),
        _ => None,
    };
    Ok(Shape {
        center,
        minor,
        major,
        angle,
        contour,
        marks: marks.unwrap_or_default(),
        marker_reason,
    })
}

pub(super) fn inspect(w: &Window, ball: &[[f64; 5]]) -> Value {
    let valid = w.camera["profile"] == PROFILE
        && w.camera["width"] == WIDTH
        && w.camera["height"] == HEIGHT
        && w.camera["clock_hz"] == 240
        && w.camera["view"] == "lead"
        && w.camera["lens"] == "main"
        && w.times.len().checked_mul(FRAME) == Some(w.frames.len())
        && w.times.iter().all(|t| t.is_finite())
        && w.times.windows(2).all(|p| p[0] < p[1])
        && ball.windows(2).all(|p| p[0][0] < p[1][0]);
    let mut frames = vec![];
    let mut rotation_inputs = vec![];
    let mut supported = 0;
    let mut marked = 0;
    for track in ball {
        let t = track[0];
        let index = w.times.iter().position(|&u| u == t);
        let shape = match index {
            Some(i) if valid => outline(&w.frames[i * FRAME..(i + 1) * FRAME], track),
            _ => Err("invalid native window or unmatched frame time"),
        };
        let mut row = json!({"frame_index":index,"time_s":t,"accepted":false,"reason":null,
            "center_px":null,"minor_px":null,"major_px":null,"elongation_px":null,
            "major_direction_deg":null,"silhouette_px":[],"marker_candidates_px":[],"marker_reason":null});
        match shape {
            Err(reason) => row["reason"] = json!(reason),
            Ok(s) => {
                supported += 1;
                marked += usize::from(!s.marks.is_empty());
                if let Some(index) = index {
                    if let Some(entry) = markers::view(&w.camera, &s, index, t) {
                        rotation_inputs.push(entry)
                    }
                }
                row["accepted"] = json!(true);
                row["center_px"] = json!(s.center.to_array());
                row["minor_px"] = json!(s.minor);
                row["major_px"] = json!(s.major);
                row["elongation_px"] = json!(s.major - s.minor);
                if s.major > 1.1 * s.minor {
                    row["major_direction_deg"] = json!(s.angle.to_degrees());
                }
                row["silhouette_px"] = json!(s.contour);
                row["marker_candidates_px"] =
                    json!(s.marks.iter().map(|p| p.to_array()).collect::<Vec<_>>());
                row["marker_reason"] = json!(s.marker_reason);
            }
        }
        frames.push(row);
    }
    let rotations = markers::rotations(&rotation_inputs);
    json!({"frames":frames,"silhouette_count":supported,"marker_frame_count":marked,
        "rotation_count":rotations.len(),"rotations":rotations,"spin_rpm":null,"spin_axis_deg":null,
        "rotation_reason":if !valid{Some("invalid Main window")}else if rotations.is_empty(){Some("need three consecutive sharp views with unambiguous rigid mark motion")}else{None},
        "limits":"Luma contour, clockwise image orientation and candidate texture only. Elongation mixes blur and perspective. Relative rotations assume a sphere, calibrated pinhole and negligible within-ball scan. Physical spin and logo identity are unverified."})
}
