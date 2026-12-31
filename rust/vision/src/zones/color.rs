//! Four-connected BallNet proposals. Compute the 29×29 replicated-edge
//! box sum once per pixel, one scanline at a time.
use super::*;
pub fn candidates(rgb: &[u8], width: usize, height: usize, color: bool) -> Result<Vec<Point>> {
    if width == 0
        || height == 0
        || width.checked_mul(height).and_then(|n| n.checked_mul(3)) != Some(rgb.len())
    {
        return Err("invalid RGB frame".into());
    }
    let image = rgb.as_chunks::<3>().0;
    let mut mask = image
        .iter()
        .map(|p| p.iter().all(|&v| v >= 146))
        .collect::<Vec<_>>();
    if color {
        let mut sums = vec![[0u32; 3]; width];
        for offset in 0..29_usize {
            let at = width * offset.saturating_sub(14).min(height - 1);
            for (pixel, count) in image[at..].iter().zip(&mut sums) {
                for k in 0..3 {
                    count[k] += pixel[k] as u32;
                }
            }
        }
        for y in 0..height {
            let mut mean = [0u32; 3];
            for offset in 0..29_usize {
                let p = sums[offset.saturating_sub(14).min(width - 1)];
                for k in 0..3 {
                    mean[k] += p[k];
                }
            }
            for x in 0..width {
                let i = y * width + x;
                let p = image[i];
                for k in 0..3 {
                    mask[i] |= p[k] >= 82 && u32::from(p[k]) >= (mean[k] + 420) / 841 + 34;
                    mean[k] += sums[(x + 15).min(width - 1)][k];
                    mean[k] -= sums[x.saturating_sub(14)][k];
                }
            }
            for (x, p) in sums.iter_mut().enumerate() {
                let above = image[y.saturating_sub(14) * width + x];
                let below = image[(y + 15).min(height - 1) * width + x];
                for k in 0..3 {
                    p[k] += below[k] as u32;
                    p[k] -= above[k] as u32;
                }
            }
        }
    }
    let mut found = vec![];
    let mut pending = vec![];
    for i in 0..mask.len() {
        if !std::mem::take(&mut mask[i]) {
            continue;
        }
        let (mut left, mut right, mut top, mut bottom, mut n) = (width, 0, height, 0, 0usize);
        pending.push(i);
        while let Some(j) = pending.pop() {
            let (x, y) = (j % width, j / width);
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
            n += 1;
            let mut visit = |k: usize| {
                if std::mem::take(&mut mask[k]) {
                    pending.push(k);
                }
            };
            if x > 0 {
                visit(j - 1);
            }
            if x + 1 < width {
                visit(j + 1);
            }
            if y > 0 {
                visit(j - width);
            }
            if y + 1 < height {
                visit(j + width);
            }
        }
        let (w, h) = (right + 1 - left, bottom + 1 - top);
        if n >= 10 && (3..=28).contains(&w) && (3..=28).contains(&h) && w <= 3 * h && h <= 3 * w {
            found.push((n, [(left + w / 2) as f64 - 0.5, (top + h / 2) as f64 - 0.5]));
        }
    }
    found.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    Ok(found.into_iter().take(24).map(|(_, p)| p).collect())
}

/// Half-pixel centres sample integer pixels. The first BallNet training
/// positive can be anywhere between pixels, so keep bilinear weights there.
pub fn patch(image: &[u8], width: usize, point: Point) -> Result<Vec<u8>> {
    if width == 0
        || image.is_empty()
        || !image.len().is_multiple_of(3)
        || !(image.len() / 3).is_multiple_of(width)
        || !point.iter().all(|p| p.is_finite() && p.abs() < 1e7)
    {
        return Err("invalid subpixel crop".into());
    }
    let height = image.len() / 3 / width;
    let [x, y] = point.map(|v| v as f32 - 15.5);
    let [left, top] = [x, y].map(|v| v.floor() as i32);
    let (u, v) = (x - x.floor(), y - y.floor());
    let weights = [(1. - u) * (1. - v), u * (1. - v), (1. - u) * v, u * v]
        .map(|z| (z * 65536.).round_ties_even() as u32);
    let mut pixels = Vec::with_capacity(32 * 32 * 3);
    for j in top..top + 32 {
        let row = |t: i32| t.clamp(0, height as i32 - 1) as usize * width;
        for i in left..left + 32 {
            let col = |s: i32| s.clamp(0, width as i32 - 1) as usize;
            let a = 3 * (row(j) + col(i));
            if u == 0. && v == 0. {
                pixels.extend_from_slice(&image[a..a + 3]);
                continue;
            }
            let offsets = [
                a,
                3 * (row(j) + col(i + 1)),
                3 * (row(j + 1) + col(i)),
                3 * (row(j + 1) + col(i + 1)),
            ];
            for k in 0..3 {
                let value = offsets
                    .iter()
                    .zip(weights)
                    .map(|(&offset, w)| u32::from(image[offset + k]) * w)
                    .sum::<u32>();
                pixels.push(((value + 32768) >> 16).min(255) as u8);
            }
        }
    }
    Ok(pixels)
}
pub fn pair(
    image: &[u8],
    reference: &[u8],
    width: usize,
    point: Point,
) -> Result<(Vec<u8>, Point)> {
    if image.len() != reference.len() {
        return Err("mismatched reference".into());
    }
    let center = point.map(|v| v.floor() + 0.5);
    let a = patch(image, width, center)?;
    let b = patch(reference, width, center)?;
    let mut data = Vec::with_capacity(6144);
    for (left, right) in a.as_chunks::<3>().0.iter().zip(b.as_chunks::<3>().0) {
        data.extend_from_slice(left);
        data.extend_from_slice(right);
    }
    Ok((data, center))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colored_paint_against_mat() -> Result<()> {
        let mut mat = [45, 95, 55].repeat(90 * 120);
        assert!(candidates(&mat, 120, 90, true)?.is_empty());
        for paint in [
            [245, 125, 20],
            [245, 220, 30],
            [148, 32, 15],
            [210, 40, 119],
            [128, 202, 20],
            [240; 3],
        ] {
            for y in 34..46 {
                for x in 44..56 {
                    let i = (120 * y + x) * 3;
                    mat[i..i + 3].copy_from_slice(&paint);
                }
            }
            let white = candidates(&mat, 120, 90, false)?;
            let color = candidates(&mat, 120, 90, true)?;
            assert_eq!(color, [[49.5, 39.5]]);
            if paint == [240; 3] {
                assert_eq!(white, color)
            } else {
                assert!(white.is_empty())
            }
        }
        Ok(())
    }
    #[test]
    fn four_connected_proposals_and_edge_replication() -> Result<()> {
        let mut frame = vec![0; SIZE];
        for (x, y, p) in [(0, 0, [145, 9, 18]), (4, 4, [200; 3]), (100, 100, [255; 3])] {
            for j in y..y + 4 {
                for i in x..x + 4 {
                    let at = (j * SIDE + i) * 3;
                    frame[at..at + 3].copy_from_slice(&p);
                }
            }
        }
        assert_eq!(
            candidates(&frame, SIDE, SIDE, true)?,
            [[1.5, 1.5], [5.5, 5.5], [101.5, 101.5]]
        );
        assert_eq!(
            candidates(&frame, SIDE, SIDE, false)?,
            [[5.5, 5.5], [101.5, 101.5]]
        );
        let crop = patch(&frame, SIDE, [0.5, 0.5])?;
        assert_eq!(&crop[..3], &[145, 9, 18]);
        let (p, center) = pair(&frame, &frame, SIDE, [10.24, 10.7])?;
        assert_eq!(center, [10.5; 2]);
        assert!(p.as_chunks::<6>().0.iter().all(|r| r[..3] == r[3..]));
        assert!(candidates(&[0; 3], 0, 1, true).is_err());
        Ok(())
    }
}
