//! BGR frame operations used by the archived burst experiment.
use super::{Result, P};

#[derive(Clone, Copy)]
pub struct Bgr<'a> {
    pub(super) data: &'a [u8],
    pub(super) width: usize,
    pub(super) height: usize,
}

impl<'a> Bgr<'a> {
    pub fn new(data: &'a [u8], width: usize, height: usize) -> Result<Self> {
        if width == 0
            || height == 0
            || width.checked_mul(height).and_then(|n| n.checked_mul(3)) != Some(data.len())
        {
            return Err("invalid BGR image".into());
        }
        Ok(Self {
            data,
            width,
            height,
        })
    }
    pub fn frame(data: &'a [u8]) -> Result<Self> {
        match data.len() {
            1_555_200 => Self::new(data, 960, 540),
            6_220_800 => Self::new(data, 1920, 1080),
            _ => Err("expected 960 by 540 or 1920 by 1080 BGR image".into()),
        }
    }
    pub(super) fn crop(self, [x0, y0, x1, y1]: [usize; 4]) -> Result<Vec<u8>> {
        if x1 > self.width || y1 > self.height || x1 <= x0 || y1 <= y0 {
            return Err("invalid image crop".into());
        }
        let mut out = Vec::with_capacity((x1 - x0) * (y1 - y0) * 3);
        for j in y0..y1 {
            let at = j * self.width;
            out.extend_from_slice(&self.data[(at + x0) * 3..(at + x1) * 3]);
        }
        Ok(out)
    }
    pub(super) fn analysis(self) -> Result<Vec<f64>> {
        let [w, h] = [self.width, self.height];
        match (w, h) {
            (960, 540) => Ok(self
                .data
                .as_chunks::<3>()
                .0
                .iter()
                .map(|&p| gray(p) as f64)
                .collect()),
            (1920, 1080) => Ok((0..960 * 540)
                .map(|i| {
                    let index = (i / 960 * 2 * w + i % 960 * 2) * 3;
                    let pixel = std::array::from_fn(|j| {
                        let a = index + j;
                        let b = a + 3 * w;
                        ((self.data[a] as u16
                            + self.data[a + 3] as u16
                            + self.data[b] as u16
                            + self.data[b + 3] as u16
                            + 2)
                            / 4) as u8
                    });
                    gray(pixel) as f64
                })
                .collect()),
            _ => Err("expected 1x or 2x full field".into()),
        }
    }
}

pub(super) fn gray([b, g, r]: [u8; 3]) -> u8 {
    ((3735 * b as u32 + 19235 * g as u32 + 9798 * r as u32 + 16384) >> 15) as u8
}

pub(super) fn median3(frames: &[Vec<u8>]) -> Result<Vec<u8>> {
    let [a, b, c] = frames else {
        return Err("need three background frames".into());
    };
    if a.len() != b.len() || b.len() != c.len() {
        return Err("mismatched background frames".into());
    }
    Ok(a.iter()
        .zip(b)
        .zip(c)
        .map(|((&x, &y), &z)| x.max(y).min(z.max(x.min(y))))
        .collect())
}

fn mirror(x: isize, n: usize, edge: bool) -> usize {
    if n <= 1 {
        return 0;
    }
    let m = n as isize - isize::from(!edge);
    let at = x.rem_euclid(2 * m);
    if at >= n as isize {
        (2 * m - at - isize::from(edge)) as usize
    } else {
        at as usize
    }
}
pub(super) fn blur(input: &[f64], w: usize, sigma: f64, radius: usize, edge: bool) -> Vec<f64> {
    let h = input.len() / w;
    let mut weights = (0..=radius * 2)
        .map(|i| (-0.5 * ((i as f64 - radius as f64) / sigma).powi(2)).exp())
        .collect::<Vec<_>>();
    let sum = weights.iter().sum::<f64>();
    for x in &mut weights {
        *x /= sum;
    }
    let mut tmp = vec![0.; input.len()];
    let mut out = vec![0.; input.len()];
    for (k, &weight) in weights.iter().enumerate() {
        let dx = k as isize - radius as isize;
        let cols = (0..w)
            .map(|x| mirror(x as isize + dx, w, edge))
            .collect::<Vec<_>>();
        for (src, row) in input.chunks_exact(w).zip(tmp.chunks_exact_mut(w)) {
            for (v, &j) in row.iter_mut().zip(&cols) {
                *v += weight * src[j];
            }
        }
    }
    for (k, &weight) in weights.iter().enumerate() {
        for (i, row) in out.chunks_exact_mut(w).enumerate() {
            let offset = mirror((i + k) as isize - radius as isize, h, edge) * w;
            for (v, &x) in row.iter_mut().zip(&tmp[offset..]) {
                *v += weight * x;
            }
        }
    }
    out
}

// Integer 5x5 Gaussian at sigma 1 with reflect-101 borders.
fn gaussian(a: &[u8], w: usize) -> Vec<u8> {
    let h = a.len() / w;
    let kernel = [14u32, 62, 104, 62, 14];
    let mut tmp = vec![0u16; a.len()];
    for (i, &weight) in kernel.iter().enumerate() {
        let cols = (0..w)
            .map(|x| mirror((x + i) as isize - 2, w, false))
            .collect::<Vec<_>>();
        for (src, dst) in a.chunks_exact(w).zip(tmp.chunks_exact_mut(w)) {
            for (v, &col) in dst.iter_mut().zip(&cols) {
                *v += weight as u16 * src[col] as u16;
            }
        }
    }
    let mut out = vec![0; a.len()];
    for (y, row) in out.chunks_exact_mut(w).enumerate() {
        let lines: [usize; 5] = std::array::from_fn(|k| w * mirror((y + k) as isize - 2, h, false));
        for (x, v) in row.iter_mut().enumerate() {
            let value = kernel
                .iter()
                .zip(lines)
                .map(|(k, j)| k * tmp[j + x] as u32)
                .sum::<u32>();
            *v = ((value + 32768) >> 16) as u8;
        }
    }
    out
}

pub(super) fn islands(
    mut mask: Vec<bool>,
    w: usize,
    mut consume: impl FnMut(&[usize], usize, usize),
) {
    let h = mask.len() / w;
    let mut stack = vec![];
    for i in 0..mask.len() {
        if !mask[i] {
            continue;
        }
        let (mut x0, mut y0) = (i % w, i / w);
        let (mut x1, mut y1) = (x0, y0);
        stack.clear();
        stack.push(i);
        mask[i] = false;
        let mut n = 0;
        while n < stack.len() {
            let j = stack[n];
            n += 1;
            let (x, y) = (j % w, j / w);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            for row in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for col in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let at = row * w + col;
                    if mask[at] {
                        mask[at] = false;
                        stack.push(at);
                    }
                }
            }
        }
        consume(&stack, x1 + 1 - x0, y1 + 1 - y0);
    }
}

pub fn candidates(image: Bgr<'_>, back: Bgr<'_>, scale: usize, offset: P) -> Result<Vec<[f64; 7]>> {
    if image.width != back.width || image.height != back.height || !matches!(scale, 1 | 2) {
        return Err("expected matching BGR images and 1x or 2x scale".into());
    }
    let width = image.width;
    let (pixels, prior) = (image.data.as_chunks::<3>().0, back.data.as_chunks::<3>().0);
    let delta: Vec<u8> = pixels
        .iter()
        .zip(prior)
        .map(|(a, b)| gray(std::array::from_fn(|j| a[j].abs_diff(b[j]))))
        .collect();
    let average = gaussian(&delta, width);
    let mut hits = vec![];
    let s = scale as f64;
    for threshold in [23, 47] {
        islands(
            average.iter().map(|&v| v > threshold).collect(),
            width,
            |indices, w, h| {
                let area = indices.len() as f64 / s.powi(2);
                let w = w as f64 / s;
                let h = h as f64 / s;
                if !(area > 12. && area < 525. && w > 2.5 && w < 35. && h > 2.5 && h < 37.5) {
                    return;
                }
                let contrast = |i: usize| {
                    (0..3)
                        .map(|k| pixels[i][k] as f64 - prior[i][k] as f64)
                        .sum::<f64>()
                        / 3.
                };
                let mean = indices.iter().map(|&i| contrast(i)).sum::<f64>() / indices.len() as f64;
                let weight =
                    |i: usize| (if mean > 0. { contrast(i) } else { -contrast(i) }).clamp(0., 100.);
                let point = |i: usize| P::new((i % width) as f64, (i / width) as f64);
                let mut center = P::ZERO;
                let (mut mass, mut green) = (0., 0.);
                for &i in indices {
                    let wt = weight(i);
                    mass += wt;
                    green += pixels[i][1] as f64;
                    center += wt * point(i);
                }
                if mass == 0. {
                    return;
                }
                center /= mass;
                let mut cov = P::ZERO;
                let mut xy = 0.;
                for &i in indices {
                    let d = point(i) - center;
                    cov += weight(i) * d * d;
                    xy += weight(i) * d.x * d.y;
                }
                let radius = (cov.x - cov.y).hypot(2. * xy);
                let minor = (cov.element_sum() - radius) / (2. * mass);
                let major = (cov.element_sum() + radius) / (2. * mass);
                if minor < 0.25 * s * s {
                    return;
                }
                let pos = (center + 0.5) / s - 0.5 + offset;
                hits.push([
                    pos.x,
                    pos.y,
                    4. * minor.sqrt() / s,
                    4. * major.sqrt() / s,
                    mean,
                    green / indices.len() as f64,
                    threshold as f64,
                ]);
            },
        );
    }
    Ok(hits)
}
