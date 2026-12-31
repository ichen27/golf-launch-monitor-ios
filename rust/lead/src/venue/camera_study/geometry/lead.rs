//! Recover only absent launches in the historical square Lead jig.
use super::*;
use crate::{impact::kernel, npz::Reader};
use zune_core::{colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;
const W: usize = 960;
const H: usize = 540;
const PRINCIPAL: P = P::new(479.5, 269.5);
type Point = (usize, P);

pub(super) fn frames(path: &Path) -> Result<Vec<u8>> {
    let mut file = Reader::open(path)?;
    let (_, data) = file.bytes("jpeg")?;
    let ends = file.integers("ends")?;
    if ends.is_empty() || ends.len() > 240 || ends.last().copied() != Some(data.len() as i64) {
        return Err("invalid burst frame index".into());
    }
    let mut frames = Vec::with_capacity(ends.len() * W * H);
    let mut start = 0;
    for end in ends {
        let end = usize::try_from(end)?;
        let bytes = data
            .get(start..end)
            .filter(|x| !x.is_empty())
            .ok_or("invalid frame range")?;
        let options = DecoderOptions::default()
            .set_max_width(W)
            .set_max_height(H)
            .jpeg_set_out_colorspace(ColorSpace::Luma);
        let mut decoder = JpegDecoder::new_with_options(std::io::Cursor::new(bytes), options);
        decoder.decode_headers().map_err(|e| e.to_string())?;
        if decoder.dimensions() != Some((W, H)) {
            return Err("unsupported burst resolution".into());
        }
        let gray = decoder.decode().map_err(|e| e.to_string())?;
        if gray.len() != W * H {
            return Err("invalid grayscale frame".into());
        }
        frames.extend(gray);
        start = end;
    }
    Ok(frames)
}

// Separable 5x5 close, with a neutral value outside the field of view.
fn close(mask: &mut [u8], w: usize) {
    let mut tmp = vec![0; mask.len()];
    for dilate in [true, false] {
        let step = |a: u8, b: u8| if dilate { a.max(b) } else { a.min(b) };
        for (src, dst) in mask.chunks_exact(w).zip(tmp.chunks_exact_mut(w)) {
            for (x, d) in dst.iter_mut().enumerate() {
                *d = src[x.saturating_sub(2)..w.min(x + 3)]
                    .iter()
                    .copied()
                    .reduce(step)
                    .unwrap();
            }
        }
        for (y, dst) in mask.chunks_exact_mut(w).enumerate() {
            dst.copy_from_slice(&tmp[y * w..(y + 1) * w]);
            for j in y.saturating_sub(2)..H.min(y + 3) {
                for (d, &v) in dst.iter_mut().zip(&tmp[j * w..(j + 1) * w]) {
                    *d = step(*d, v);
                }
            }
        }
    }
}
fn contour(mask: &[u8], w: usize, start: usize) -> Option<f64> {
    let d = w as isize;
    let steps = [-1, -d - 1, -d, 1 - d, 1, d + 1, d, d - 1];
    let mut current = start;
    let mut index = 0;
    let mut first = None;
    let mut area = 0.;
    let point = |i: usize| P::new((i % w) as f64, (i / w) as f64);
    for _ in 0..8 * mask.len() {
        let k = (0..8)
            .map(|j| (index + j) % 8)
            .find(|&k| mask[current.checked_add_signed(steps[k]).unwrap()] != 0)?;
        let next = current.checked_add_signed(steps[k])?;
        if current == start && first == Some(next) {
            return Some(f64::abs(area) * 0.5);
        }
        first.get_or_insert(next);
        area += point(current).perp_dot(point(next));
        index = (k + if k % 2 == 0 { 6 } else { 5 }) % 8;
        current = next;
    }
    None
}
fn streaks(frames: &[u8], first: usize, rest: V) -> Vec<Point> {
    let left = (rest.x + rest.z * 0.5) as usize;
    let w = W - left;
    let bg = &frames[..W * H];
    let mut points = vec![];
    let mut mask = vec![0; w * H];
    let mut component = vec![];
    for (j, image) in frames
        .as_chunks::<{ W * H }>()
        .0
        .iter()
        .enumerate()
        .skip(first)
        .take(18)
    {
        let mut changed = false;
        for (y, row) in mask.chunks_exact_mut(w).enumerate() {
            let offset = y * W + left;
            for (x, m) in row.iter_mut().enumerate() {
                *m = u8::from(image[offset + x].saturating_sub(bg[offset + x]) > 22);
                changed |= *m != 0;
            }
        }
        if !changed {
            continue;
        }
        close(&mut mask, w);
        let mut candidates = vec![];
        for start in 0..mask.len() {
            if mask[start] != 1 {
                continue;
            }
            component.clear();
            component.push(start);
            mask[start] = 2;
            let (mut x, mut y, mut right, mut bottom) = (w, H, 0, 0);
            let mut i = 0;
            while i < component.len() {
                let k = component[i];
                let (cx, cy) = (k % w, k / w);
                x = x.min(cx);
                right = right.max(cx);
                y = y.min(cy);
                bottom = bottom.max(cy);
                for yy in cy.saturating_sub(1)..H.min(cy + 2) {
                    for xx in cx.saturating_sub(1)..w.min(cx + 2) {
                        let n = yy * w + xx;
                        if mask[n] == 1 {
                            mask[n] = 2;
                            component.push(n);
                        }
                    }
                }
                i += 1;
            }
            if x == 0
                || y == 0
                || right + 1 >= w
                || bottom + 1 >= H
                || !(13..=150).contains(&(right + 1 - x))
                || !(12..=100).contains(&(bottom + 1 - y))
                || contour(&mask, w, start).is_none_or(|a| a <= 118.)
            {
                continue;
            }
            let center = P::new(
                left as f64 + (x + right) as f64 * 0.5,
                (y + bottom) as f64 * 0.5,
            );
            let delta = center - rest.truncate();
            let slope = delta.y / delta.x;
            if slope <= -1.6 || slope >= 0.75 {
                continue;
            }
            let normal = delta.perp().normalize();
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for &k in &component {
                let t = P::new((k % w) as f64, (k / w) as f64).dot(normal);
                lo = lo.min(t);
                hi = hi.max(t);
            }
            let thickness = hi - lo + 1.;
            if thickness <= 0.76 * rest.z || thickness >= 1.68 * rest.z {
                continue;
            }
            let mut gain = 0.;
            for yy in y..=bottom {
                for xx in x..=right {
                    let k = yy * W + xx + left;
                    let a = bg[k] as f64;
                    let b = image[k] as f64;
                    if b - a > 18. {
                        gain += (b * b - a * a) / (65026. - a * a);
                    }
                }
            }
            if gain >= 60. {
                candidates.push((j, center));
            }
        }
        points.extend(candidates.into_iter().rev());
    }
    points
}

pub(super) fn track(rest: V, points: &[Point]) -> Option<Vec<Point>> {
    if !(4..=256).contains(&points.len()) {
        return None;
    }
    let delta: Vec<_> = points.iter().map(|(_, p)| *p - rest.truncate()).collect();
    let mut best = vec![];
    let mut support = 0;
    for &direction in &delta {
        let normal = direction.perp().try_normalize()?;
        let errors: Vec<_> = delta.iter().map(|d| d.dot(normal).abs()).collect();
        let count = errors.iter().filter(|&&e| e < 4.).count();
        if count > support {
            support = count;
            best = errors;
        }
    }
    let mut chosen: Vec<(f64, Point)> = vec![];
    for (&p, e) in points.iter().zip(best) {
        if e >= 4. {
            continue;
        }
        if let Some(entry) = chosen.iter_mut().find(|(_, v)| v.0 == p.0) {
            if e < entry.0 {
                *entry = (e, p);
            }
        } else {
            chosen.push((e, p));
        }
    }
    let track: Vec<_> = chosen.into_iter().map(|(_, p)| p).collect();
    (track.len() >= 4
        && track.windows(2).all(|p| p[1].1.x > p[0].1.x)
        && track.last()?.1.x - track[0].1.x >= 160.)
        .then_some(track)
}
pub(super) fn solve(first: usize, rest: V, m: &Value, track: &[Point]) -> Result<Option<Value>> {
    let (s, c) = 58f64.to_radians().sin_cos();
    let field = |k: &str| m[k].as_f64().ok_or("missing Lead calibration");
    let f = field("focal")?;
    let readout = field("readout")?;
    let start = rest.truncate() - PRINCIPAL;
    let z0 = (field("height")? - field("tee")? - RADIUS) / (s + c * start.y / f);
    if !(0.7..=4.).contains(&z0) {
        return Err("invalid Lead placement".into());
    }
    let data: Vec<_> = track
        .iter()
        .map(|(frame, p)| {
            let d = *p - rest.truncate();
            (
                (*frame as f64 - first as f64) / FPS + readout * d.y / H as f64,
                d,
            )
        })
        .collect();
    let mut gram = vec![vec![0.; 3]; 3];
    let mut rhs = [[0.]; 3];
    for &(t, d) in &data {
        let x = [t, 1., t * d.x];
        for i in 0..3 {
            for j in 0..3 {
                gram[i][j] += x[i] * x[j];
            }
            rhs[i][0] += x[i] * d.x;
        }
    }
    if kernel::solve(gram, &mut rhs).is_err() {
        return Ok(None);
    }
    let [[a], [b], [k]] = rhs;
    if a <= 0.01 {
        return Ok(None);
    }
    let impact = -b / a;
    if impact.abs() > 0.03 || (1. - k * impact).abs() < 1e-4 {
        return Ok(None);
    }
    let rate = -k / (1. - k * impact);
    let mut total = P::ZERO;
    let mut square = 0.;
    for &(t, d) in &data {
        let dt = t - impact;
        total += dt * d * (1. + rate * dt);
        square += dt * dt;
    }
    let vel = (total / square + start * rate) * z0 / f;
    let residual = |p: Params| {
        let mut result = Vec::with_capacity(track.len() * 2);
        let speed = norm(&p[1..]);
        for &(t, d) in &data {
            let tau = t - p[0];
            let motion = tau * (1. - 0.5 * 0.0045 * speed * tau);
            let drop = 4.903325 * tau * tau;
            let depth = z0 + p[3] * motion + s * drop;
            let coords = motion * P::new(p[1], p[2]) + P::new(0., drop * c);
            result.extend(((start * z0 + f * coords) / depth.max(0.1) - start - d).to_array());
        }
        result
    };
    let Some(p) = fit([impact, vel.x, vel.y, rate * z0], 0.5, 24, true, residual) else {
        return Ok(None);
    };
    let [dt, vx, vy, vz] = p;
    let v = V::new(vx, s * vy - c * vz, -c * vy - s * vz);
    let [_, elevation, direction] = angles(v);
    let errors: Vec<_> = residual(p)
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[x, y]| x.hypot(*y))
        .collect();
    if !(-0.75..=2.5).contains(&(dt * FPS))
        || dt >= data[0].0
        || errors.iter().any(|&e| e >= 2.5)
        || v.length() <= 5.
        || v.length() >= 92.
        || elevation <= 0.5
        || elevation >= 60.
        || direction.abs() >= 30.
    {
        return Ok(None);
    }
    let median = calibration::percentile(errors, 0.5);
    if median >= 1. {
        return Ok(None);
    }
    let centers: Vec<_> = track.iter().map(|&(j, p)| [j as f64, p.x, p.y]).collect();
    Ok(Some(
        json!({"speed_mps":v.length(),"elevation_deg":elevation,"azimuth_deg":direction,
        "lead_recovery":{"centers":centers,"median_px":median,
        "impact_seconds":first as f64/FPS+dt+start.y*readout/H as f64}}),
    ))
}
pub(super) fn recover(
    raw: &Value,
    burst: impl FnOnce() -> Result<(Value, Vec<u8>)>,
) -> Result<Option<Value>> {
    if ["speed_mps", "elevation_deg", "azimuth_deg"]
        .iter()
        .any(|k| !raw[k].is_null())
        || raw["rest"].is_null()
    {
        return Ok(None);
    }
    let [x, y, d, t] =
        vector(&raw["raw_detections"][0]).ok_or("missing native resting observation")?;
    if vector::<3>(&raw["rest"]) != Some([x, y, d]) {
        return Err("missing native resting observation".into());
    }
    let first = (t * FPS).round_ties_even() as usize;
    let (m, frames) = burst()?;
    if !frames.len().is_multiple_of(H * W)
        || first < 1
        || first >= frames.len() / (H * W)
        || m["k1"].as_f64() != Some(0.)
        || bounded(&m, "readout", 0., 1. / FPS).is_none()
        || bounded(&m, "exposure", f64::MIN_POSITIVE, 1. / FPS).is_none()
        || bounded(&m, "focal", 250., 2000.).is_none()
        || x < 0.
        || x >= W as f64 - d
        || !(0.0..H as f64).contains(&y)
        || !(10.0..=90.).contains(&d)
    {
        return Err("expected the level 240 fps Lead replay jig".into());
    }
    let rest = V::new(x, y, d);
    let Some(points) = track(rest, &streaks(&frames, first, rest)) else {
        return Ok(None);
    };
    let Some(changes) = solve(first, rest, &m, &points)? else {
        return Ok(None);
    };
    let mut output = raw.clone();
    output
        .as_object_mut()
        .ok_or("invalid native return")?
        .extend(changes.as_object().unwrap().clone());
    Ok(Some(output))
}
