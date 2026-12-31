//! Pixel-only observations from motion of either polarity. This diagnostic
//! has no access to a supplied trajectory or expected airborne location.
use super::{exposure_arm, Camera, Result, CLOCK, NPIXELS, P, REST};
use std::f64::consts::PI;

#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub pixel: P,
    pub diameter: f64,
    pub features: [f64; 17],
}

/// Quantize the symmetric Gaussian to 8 fractional bits for a separable,
/// integer-preserving convolution of the original 8-bit luma.
pub(crate) fn blur(image: &[u8], width: usize, sigma: f64) -> Vec<u8> {
    let k = [2., 1., 0., 1., 2.].map(|d| (-0.5 * (d / sigma).powi(2)).exp());
    let scale = 256. / k.iter().sum::<f64>();
    let outer = (k[0] * scale).round_ties_even() as u32;
    let inner = ((k[0] + k[1]) * scale).round_ties_even() as u32 - outer;
    let center = 256 - 2 * (outer + inner);
    let mirror = |x: usize, n: usize| {
        let i = x.abs_diff(2);
        if i < n {
            i
        } else {
            2 * n - 2 - i
        }
    };
    let height = image.len() / width;
    let mut tmp = vec![0u16; image.len()];
    for (line, dest) in image.chunks_exact(width).zip(tmp.chunks_exact_mut(width)) {
        for (x, out) in dest.iter_mut().enumerate() {
            let at = |k| line[mirror(x + k, width)] as u32;
            *out = ((at(0) + at(4)) * outer + (at(1) + at(3)) * inner + at(2) * center) as u16;
        }
    }
    let mut result = vec![0; image.len()];
    for (y, dest) in result.chunks_exact_mut(width).enumerate() {
        let rows = [0, 1, 2, 3, 4].map(|k| mirror(y + k, height) * width);
        for (x, out) in dest.iter_mut().enumerate() {
            let [a, b, c, d, e] = rows.map(|r| tmp[x + r] as u32);
            *out = (((a + e) * outer + (b + d) * inner + c * center + 32768) >> 16) as u8;
        }
    }
    result
}

fn neighbors(width: usize) -> [isize; 8] {
    let d = width as isize;
    [-1, -1 - d, -d, 1 - d, 1, 1 + d, d, -1 + d]
}

/// Flood the padded background with four-connectivity. The remaining
/// pixels form the interior including holes of the outer contour.
fn exterior(grid: &mut [u8], stride: usize) {
    let length = grid.len();
    let mut queue = vec![0];
    grid[0] = 2;
    while let Some(i) = queue.pop() {
        let x = i % stride;
        let mut visit = |j: usize| {
            if grid[j] == 0 {
                grid[j] = 2;
                queue.push(j);
            }
        };
        if x > 0 {
            visit(i - 1);
        }
        if x + 1 < stride {
            visit(i + 1);
        }
        if i >= stride {
            visit(i - stride);
        }
        if i + stride < length {
            visit(i + stride);
        }
    }
}

/// Trace pixel centres in an eight-connected boundary. Count each edge in
/// order, including reversed edges on single-pixel spurs.
fn boundary(grid: &[u8], stride: usize, start: usize) -> Option<(f64, f64)> {
    let delta = neighbors(stride);
    let mut area = 0f64;
    let mut perimeter = 0.;
    let mut current = start;
    let mut index = 0;
    let mut first = None;
    for _ in 0..8 * grid.len() {
        let k = (0..8)
            .map(|j| (index + j) % 8)
            .find(|&k| grid[current.checked_add_signed(delta[k]).unwrap()] == 1)?;
        let next = current.checked_add_signed(delta[k])?;
        if current == start && first == Some(next) {
            return Some((area.abs() * 0.5, perimeter));
        }
        first.get_or_insert(next);
        let point = |i: usize| P::new((i % stride) as f64, (i / stride) as f64);
        let a = point(current);
        let b = point(next);
        area += a.perp_dot(b);
        perimeter += a.distance(b);
        index = if k % 2 == 0 { (k + 6) % 8 } else { (k + 5) % 8 };
        current = next;
    }
    None
}

struct Changes<'a> {
    base: &'a [u8],
    frame: &'a [u8],
    diff: Vec<u8>,
    width: usize,
}

impl Changes<'_> {
    fn features(
        &self,
        component: &[usize],
        x0: usize,
        y0: usize,
        w: usize,
        h: usize,
    ) -> Option<Proposal> {
        let stride = w + 2;
        let mut inside = vec![0; stride * (h + 2)];
        let local =
            |i: usize| (i / (self.width + 2) - y0 + 1) * stride + (i % (self.width + 2) - x0 + 1);
        for &i in component {
            inside[local(i)] = 1;
        }
        let (area, perimeter) = boundary(&inside, stride, local(component[0]))?;
        if area < 4. {
            return None;
        }
        exterior(&mut inside, stride);
        let mut pixels = 0.;
        let mut mass = 0.;
        let mut moments = P::ZERO;
        let mut square = P::ZERO;
        let mut mixed = 0.;
        let mut total = P::ZERO;
        let mut energy = P::ZERO;
        let mut absolute = 0.;
        let mut maximum = P::ZERO;
        for y in 0..h {
            for x in 0..w {
                if inside[(y + 1) * stride + x + 1] == 2 {
                    continue;
                }
                let i = (y0 + y - 1) * self.width + x0 + x - 1;
                let weight = self.diff[i] as f64;
                let position = P::new(x as f64, y as f64);
                let gray = self.frame[i] as f64;
                let change = gray - self.base[i] as f64;
                let signal = P::new(gray, change);
                pixels += 1.;
                mass += weight;
                moments += weight * position;
                square += weight * position * position;
                mixed += weight * position.x * position.y;
                total += signal;
                energy += signal * signal;
                absolute += change.abs();
                maximum = maximum.max(P::new(weight, gray));
            }
        }
        if mass <= 0. {
            return None;
        }
        let center = moments / mass;
        let spread = square / mass - center * center;
        let xy = mixed / mass - center.x * center.y;
        let trace = spread.x + spread.y;
        let eccentric = (spread.x - spread.y).hypot(2. * xy) / (trace + 1e-6);
        let diameter = (4. * pixels / PI).sqrt();
        let mean = total / pixels;
        let deviation = (energy / pixels - mean * mean).max(P::ZERO).map(f64::sqrt);
        let (w, h) = (w as f64, h as f64);
        let features = [
            w,
            h,
            diameter,
            area / (w * h),
            4. * PI * area / perimeter.powi(2),
            eccentric,
            center.x / (w - 1.),
            center.y / (h - 1.),
            maximum.x,
            mass / pixels,
            mean.x,
            deviation.x,
            maximum.y,
            mean.y,
            deviation.y,
            total.y / (absolute + 1e-5),
            trace.max(0.).sqrt() / diameter,
        ];
        Some(Proposal {
            pixel: P::new((x0 - 1) as f64, (y0 - 1) as f64) + center,
            diameter,
            features,
        })
    }

    fn contours(&self) -> Vec<Proposal> {
        let stride = self.width + 2;
        let mut mask = vec![0; stride * (self.diff.len() / self.width + 2)];
        for (source, target) in self
            .diff
            .chunks_exact(self.width)
            .zip(mask[stride..].chunks_exact_mut(stride))
        {
            for (&p, v) in source.iter().zip(&mut target[1..]) {
                *v = u8::from(p > 8);
            }
        }
        exterior(&mut mask, stride);
        let offsets = neighbors(stride);
        let mut result = Vec::new();
        let mut component = Vec::new();
        for i in stride..mask.len() - stride {
            if mask[i] != 1 || mask[i - stride] != 2 {
                continue;
            }
            component.clear();
            component.push(i);
            mask[i] = 3;
            let mut next = 0;
            let mut x0 = i % stride;
            let mut x1 = x0;
            let y0 = i / stride;
            let mut y1 = y0;
            while next < component.len() {
                let p = component[next];
                for offset in offsets {
                    let q = p.checked_add_signed(offset).unwrap();
                    if mask[q] != 1 {
                        continue;
                    }
                    mask[q] = 3;
                    component.push(q);
                    x0 = x0.min(q % stride);
                    x1 = x1.max(q % stride);
                    y1 = y1.max(q / stride);
                }
                next += 1;
            }
            let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
            if w.min(h) < 3 || w.max(h) > 46 || w.max(h) * 10 > w.min(h) * 28 {
                continue;
            }
            if let Some(p) = self.features(&component, x0, y0, w, h) {
                result.push(p);
            }
        }
        result.reverse();
        result
    }
}

fn against(base: &[u8], reference: &[u8], frame: &[u8], width: usize) -> Vec<Proposal> {
    if base == frame {
        return Vec::new();
    }
    let mut diff = blur(frame, width, 0.85);
    for (p, &a) in diff.iter_mut().zip(reference) {
        *p = p.abs_diff(a);
    }
    Changes {
        base,
        frame,
        diff,
        width,
    }
    .contours()
}
pub fn proposals(base: &[u8], frame: &[u8], width: usize) -> Result<Vec<Proposal>> {
    if width < 3
        || base.len() != frame.len()
        || !base.len().is_multiple_of(width)
        || base.len() / width < 3
    {
        return Err("expected matching luma rasters".into());
    }
    Ok(against(base, &blur(base, width, 0.85), frame, width))
}

pub type Candidates = Vec<(usize, Proposal)>;
/// Use the first pre-impact exposure for both the lighting choice and
/// foreground subtraction. Filter changes only by the saved resting ball.
pub fn candidates(
    camera: &Camera,
    ticks: &[i32],
    frames: impl IntoIterator<Item = impl AsRef<[u8]>>,
) -> Result<(Candidates, &'static str)> {
    if !CLOCK.eq(ticks.iter().copied()) {
        return Err("expected consecutive samples around event".into());
    }
    let mut frames = frames.into_iter();
    let base = frames.next().ok_or("missing pre-event exposure")?;
    let base = base.as_ref();
    let arm = exposure_arm(base)?;
    let reference = blur(base, 960, 0.85);
    let rest = camera.project(REST);
    let d = 2. * rest.radius;
    let mut rows = Vec::new();
    for &tick in &ticks[1..] {
        let frame = frames.next().ok_or("missing exposure")?;
        let frame = frame.as_ref();
        if frame.len() != NPIXELS {
            return Err("expected native luma raster".into());
        }
        if tick < 1 {
            continue;
        }
        for item in against(base, &reference, frame, 960) {
            let dist = item.pixel.distance(rest.pixel);
            if dist > 4f64.max(0.52 * d)
                && dist < (tick + 1) as f64 * d * 10.
                && (0.14 * d..=1.95 * d).contains(&item.diameter)
            {
                rows.push((tick as usize, item));
            }
        }
    }
    if frames.next().is_some() {
        return Err("extra exposures".into());
    }
    Ok((rows, arm))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_motion_polarities_and_filled_inner_contours() -> Result<()> {
        let mut changed = [128u8; 80 * 80];
        for y in 0..80 {
            for x in 0..80 {
                let p = P::new(x as f64, y as f64);
                if p.distance(P::new(20., 20.)) < 6. {
                    changed[y * 80 + x] = 248;
                }
                if (4. ..=9.).contains(&p.distance(P::new(63., 60.))) {
                    changed[y * 80 + x] = 8;
                }
            }
        }
        let rows = proposals(&[128; 80 * 80], &changed, 80)?;
        assert_eq!(rows.len(), 2);
        assert!(rows[0].pixel.abs_diff_eq(P::new(63., 60.), 1e-7));
        assert!(rows[0].diameter > 19. && rows[0].features[13] < 0.);
        assert!(rows[1].pixel.abs_diff_eq(P::new(20., 20.), 1e-7));
        assert!(rows[1].features[13] > 0.);
        assert!(rows.iter().flat_map(|r| r.features).all(f64::is_finite));
        assert!(proposals(&changed, &changed[..200], 80).is_err());
        Ok(())
    }

    #[test]
    fn empty_windows_never_offer_a_ball_or_accept_partial_clocks() -> Result<()> {
        let camera = super::super::sample(112, "behind", false)?.camera;
        let ticks = CLOCK.collect::<Vec<_>>();
        let empty = vec![0u8; NPIXELS];
        let frames = || std::iter::repeat_n(&empty, 27);
        let (changes, arm) = candidates(&camera, &ticks, frames())?;
        assert!(changes.is_empty());
        assert_eq!(arm, "mixed");
        assert!(candidates(&camera, &ticks[1..], frames()).is_err());
        assert!(candidates(&camera, &ticks, frames().take(26)).is_err());
        Ok(())
    }
}
