//! Conditional descriptors on the 27 historical RGB strike-zone crops.
//! Image-plane scale comes only from the apparent seated ball radius.
use super::*;
use glam::DVec2 as P;
const W: usize = 192;
const AREA: usize = W * W;
const SIZE: usize = 3 * AREA;
#[derive(Clone, Copy)]
struct Ball {
    p: P,
    r: f64,
    color: [u8; 3],
}
fn ball(image: &[u8], background: &[u8], anchor: Option<Ball>) -> Option<Ball> {
    let mut mask: Vec<_> = image
        .as_chunks::<3>()
        .0
        .iter()
        .zip(background.as_chunks::<3>().0)
        .map(|(i, b)| i[0] > 106 && i[0].saturating_sub(b[0]) > 50)
        .collect();
    let mut best = 0.45;
    let mut result = None;
    let mut stack = vec![];
    for start in 0..AREA {
        if !mask[start] {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (W, W, 0, 0);
        let (mut xsum, mut ysum, mut area) = (0usize, 0usize, 0usize);
        stack.push(start);
        mask[start] = false;
        while let Some(i) = stack.pop() {
            let (x, y) = (i % W, i / W);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            xsum += x;
            ysum += y;
            area += 1;
            for v in y.saturating_sub(1)..W.min(y + 2) {
                for u in x.saturating_sub(1)..W.min(x + 2) {
                    let j = v * W + u;
                    if mask[j] {
                        mask[j] = false;
                        stack.push(j);
                    }
                }
            }
        }
        let (width, height) = (x1 + 1 - x0, y1 + 1 - y0);
        if width.min(height) < 3 || width.max(height) > 28 || !(17..=380).contains(&area) {
            continue;
        }
        let p = P::new(xsum as f64, ysum as f64) / area as f64;
        let r = (area as f64 / std::f64::consts::PI).sqrt();
        let mut score = width.min(height) as f64 / width.max(height) as f64
            + area as f64 / (width * height) as f64;
        let color = image.as_chunks::<3>().0
            [p.y.round_ties_even() as usize * W + p.x.round_ties_even() as usize];
        if let Some(a) = anchor {
            if p.y > a.p.y + 10. || r > 1.5 * a.r {
                continue;
            }
            score -= (r / a.r - 1.).abs()
                + color
                    .iter()
                    .zip(a.color)
                    .map(|(v, c)| v.abs_diff(c) as f64)
                    .sum::<f64>()
                    / 270.;
        } else {
            if p.min_element() < 16. || p.max_element() >= 176. {
                continue;
            }
            score += (area as f64 / 80.).min(1.);
        }
        if score > best {
            best = score;
            result = Some(Ball { p, r, color });
        }
    }
    result
}
fn mirror(i: isize) -> usize {
    let n = i.unsigned_abs();
    if n < W {
        n
    } else {
        2 * W - 2 - n
    }
}
// The native 9x9 normalized box filter reflects the immediate interior at
// the crop boundary. Preserve uint8 rounding before computing the moments.
fn density(mask: &[u8]) -> Vec<u8> {
    let mut horizontal = vec![0u8; AREA];
    let mut result = vec![0; AREA];
    for y in 0..W {
        let mut total: u8 = (-4..=4).map(|k| mask[y * W + mirror(k)]).sum();
        for x in 0..W {
            horizontal[y * W + x] = total;
            total =
                total - mask[y * W + mirror(x as isize - 4)] + mask[y * W + mirror(x as isize + 5)];
        }
    }
    for x in 0..W {
        let mut total: u8 = (-4..=4).map(|k| horizontal[mirror(k) * W + x]).sum();
        for y in 0..W {
            result[y * W + x] = ((u16::from(total) * 255 + 40) / 81) as u8;
            total = total - horizontal[mirror(y as isize - 4) * W + x]
                + horizontal[mirror(y as isize + 5) * W + x];
        }
    }
    result
}

fn head(image: &[u8], reference: &[u8], candidate: Option<Ball>) -> Option<[f64; 6]> {
    let mut moving: Vec<_> = image
        .as_chunks::<3>()
        .0
        .iter()
        .zip(reference.as_chunks::<3>().0)
        .map(|(&[r, g, b], &[u, v, w])| {
            u8::from(
                r.abs_diff(u).max(g.abs_diff(v)).max(b.abs_diff(w)) > 30
                    && g.saturating_sub(r.max(b)) < 14,
            )
        })
        .collect();
    if let Some(c) = candidate {
        let (x, y) = (
            c.p.x.round_ties_even() as i32,
            c.p.y.round_ties_even() as i32,
        );
        let r = (c.r + 1.).round_ties_even() as i32;
        for j in (y - r).max(0)..=(y + r).min(W as i32 - 1) {
            for i in (x - r).max(0)..=(x + r).min(W as i32 - 1) {
                if (i - x).pow(2) + (j - y).pow(2) <= r * r {
                    moving[j as usize * W + i as usize] = 0;
                }
            }
        }
    }
    let weight = density(&moving);
    let (&peak, i) = weight
        .iter()
        .zip(0..AREA)
        .max_by_key(|&(w, i)| (*w, usize::MAX - i))?;
    if peak < 45 {
        return None;
    }
    let (x, y) = (i % W, i / W);
    let mut moments = [0.; 6];
    for j in y.saturating_sub(17)..W.min(y + 18) {
        for i in x.saturating_sub(17)..W.min(x + 18) {
            let index = j * W + i;
            let w = weight[index] as f64 * moving[index] as f64;
            for (sum, v) in moments.iter_mut().zip([1, i, j, i * i, i * j, j * j]) {
                *sum += w * v as f64;
            }
        }
    }
    let [m, sx, sy, xx, xy, yy] = moments;
    if m == 0. {
        return None;
    }
    let x = sx / m;
    let y = sy / m;
    Some([
        x,
        y,
        m / 255.,
        xx / m - x * x,
        xy / m - x * y,
        yy / m - y * y,
    ])
}

fn motion(points: &[Option<P>], scale: f64) -> [f64; 8] {
    let vel: Vec<_> = points
        .windows(2)
        .filter_map(|p| Some(p[1]? - p[0]?))
        .collect();
    if vel.is_empty() {
        return [0.; 8];
    }
    let x = median(vel.iter().map(|p| p.x).collect());
    let y = median(vel.iter().map(|p| p.y).collect());
    let distance = median(vel.iter().map(|p| p.length()).collect());
    [
        vel.len() as f64,
        x,
        y,
        x * scale,
        y * scale,
        x.hypot(y) * scale,
        distance * scale,
        (-y).atan2(x).to_degrees(),
    ]
}
pub(super) fn features(poses: &[u8]) -> Result<Option<Vector>> {
    if poses.len() != 27 * SIZE {
        return Err("expected 27 RGB strike-zone images".into());
    }
    let frames = poses.as_chunks::<SIZE>().0;
    let (seated, background) = (&frames[0], &frames[4]);
    let Some(a) = ball(seated, background, None) else {
        return Ok(None);
    };
    let scale = 0.04267 * 240. / (2. * a.r * 0.44704);
    let mut out = vec![a.p.x, a.p.y, a.r];
    let flight: [Option<Ball>; 8] =
        std::array::from_fn(|i| ball(&frames[i + 19], background, Some(a)));
    let points = flight.map(|b| b.map(|v| v.p));
    out.extend(motion(&[Some(a.p), points[0], points[1], points[2]], scale));
    out.extend(motion(&points[..5], scale));
    for (i, p) in flight[..4].iter().enumerate() {
        out.extend(p.map_or([0.; 5], |v| {
            let d = (v.p - a.p) * scale / (i + 1) as f64;
            [
                d.x,
                d.y,
                d.length(),
                v.r / a.r,
                (-d.y).atan2(d.x).to_degrees(),
            ]
        }));
    }
    out.push(flight.iter().flatten().count() as f64);
    let heads: [Option<[f64; 6]>; 16] = std::array::from_fn(|i| {
        if i < 8 {
            head(&frames[i + 11], seated, None)
        } else {
            head(&frames[i + 11], background, flight[i - 8])
        }
    });
    if heads.iter().all(Option::is_none) && !points.iter().flatten().any(|p| p.distance(a.p) > a.r)
    {
        return Ok(None);
    }
    let centers = heads.map(|v| v.map(|q| P::new(q[0], q[1])));
    for range in [0..8, 4..8, 7..12] {
        out.extend(motion(&centers[range], scale));
    }
    out.extend([
        heads[..7].iter().flatten().count() as f64,
        heads[8..].iter().flatten().count() as f64,
    ]);
    for point in &heads[4..11] {
        out.extend(point.map_or([0.; 6], |[x, y, m, xx, xy, yy]| {
            let rr = a.r * a.r;
            [
                (x - a.p.x) / a.r,
                (y - a.p.y) / a.r,
                m / rr,
                xx / rr,
                xy / rr,
                yy / rr,
            ]
        }));
    }
    let data: Vector = out.try_into().map_err(|_| "bad image width")?;
    Ok(Some(data.map(|v| v as f32 as f64)))
}
#[test]
fn no_motion_across_a_gap() {
    let p = |x, y| Some(P::new(x, y));
    assert_eq!(motion(&[p(2., 1.), None, p(500., 10.)], 3.), [0.; 8]);
    assert_eq!(
        motion(&[p(1., 1.), p(4., 5.), None, p(12., 2.), p(15., 6.)], 2.)[..7],
        [2., 3., 4., 6., 8., 10., 10.]
    );
}
#[test]
fn no_read_and_signed_motion() -> Result<()> {
    let mut rgb = vec![0; 27 * SIZE];
    assert!(features(&rgb)?.is_none());
    for frame in std::iter::once(0usize).chain(11..27) {
        let n = frame.saturating_sub(18) as i32;
        for y in 0..W as i32 {
            for x in 0..W as i32 {
                if (x - 87 - n * 7).pow(2) + (y - 112 + n * 3).pow(2) <= 36 {
                    let offset = frame * SIZE + (y as usize * W + x as usize) * 3;
                    rgb[offset..offset + 3].copy_from_slice(&[230, 140, 44]);
                }
            }
        }
    }
    let x = features(&rgb)?.unwrap();
    assert_eq!(x[3..6], [3., 7., -3.]);
    assert_eq!(x[11..14], [4., 7., -3.]);
    assert!(x.iter().all(|v| v.is_finite()));
    assert!(features(&rgb[SIZE..]).is_err());
    Ok(())
}
