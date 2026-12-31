//! Dark, near-circular components on a bright sheet. Use native pixel centers.
//! The expected 25 mm pitch / 10 mm diameter ratio determines adjacency.
use super::{Dots, COLS, HEIGHT, ROWS, WIDTH};
use glam::DVec2;

struct Dot {
    center: DVec2,
    size: DVec2,
}

fn dark_mask(image: &[u8]) -> Vec<bool> {
    const STRIDE: usize = WIDTH + 1;
    const R: usize = 32;
    let mut integral = vec![0u32; STRIDE * (HEIGHT + 1)];
    for (y, row) in image.as_chunks::<WIDTH>().0.iter().enumerate() {
        let mut sum = 0;
        for (x, &v) in row.iter().enumerate() {
            sum += u32::from(v);
            let i = y * STRIDE + x + 1;
            integral[i + STRIDE] = integral[i] + sum;
        }
    }
    let mut mask = vec![false; WIDTH * HEIGHT];
    for y in 1..HEIGHT - 1 {
        let top = y.saturating_sub(R);
        let bottom = (y + R + 1).min(HEIGHT);
        for x in 1..WIDTH - 1 {
            let left = x.saturating_sub(R);
            let right = (x + R + 1).min(WIDTH);
            let sum = |col| integral[bottom * STRIDE + col] - integral[top * STRIDE + col];
            let area = ((bottom - top) * (right - left)) as u32;
            let i = y * WIDTH + x;
            mask[i] = sum(right) - sum(left) > area * (u32::from(image[i]) + 32);
        }
    }
    mask
}

fn components(image: &[u8]) -> Result<Vec<Dot>, String> {
    let mut mask = dark_mask(image);
    let mut dots = vec![];
    let mut stack = Vec::new();
    for seed in 0..mask.len() {
        if !mask[seed] {
            continue;
        }
        mask[seed] = false;
        stack.push(seed);
        let mut count = 0;
        let mut low = DVec2::splat(WIDTH as f64);
        let mut high = DVec2::ZERO;
        let mut sum = DVec2::ZERO;
        let mut weight = 0.;
        while let Some(i) = stack.pop() {
            let p = DVec2::new((i % WIDTH) as f64, (i / WIDTH) as f64);
            count += 1;
            low = low.min(p);
            high = high.max(p);
            let w = f64::from(255 - image[i]);
            sum += p * w;
            weight += w;
            // The mask never includes the outermost border.
            for j in [i - 1, i + 1, i - WIDTH, i + WIDTH] {
                if mask[j] {
                    stack.push(j);
                    mask[j] = false;
                }
            }
        }
        let size = high - low + DVec2::ONE;
        let fill = f64::from(count) / (size.x * size.y);
        if size.min_element() >= 8.
            && size.max_element() <= 60.
            && size.max_element() < 1.6 * size.min_element()
            && (0.50..=0.93).contains(&fill)
            && low.min_element() > 2.
            && high.x < (WIDTH - 3) as f64
            && high.y < (HEIGHT - 3) as f64
        {
            dots.push(Dot {
                center: sum / weight,
                size,
            });
            if dots.len() > 512 {
                return Err("too many dark objects, use a plain surround".into());
            }
        }
    }
    Ok(dots)
}

fn neighbor(dots: &[Dot], a: &Dot, axis: DVec2) -> Option<usize> {
    let expected = axis * a.size * 2.5;
    dots.iter()
        .enumerate()
        .filter_map(|(i, b)| {
            if ((b.size / a.size) - DVec2::ONE).abs().max_element() > 0.36 {
                return None;
            }
            let delta = b.center - a.center;
            let error = delta.distance(expected) / expected.length();
            (error < 0.38).then_some((i, error))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|pair| pair.0)
}

pub(super) fn detect(image: &[u8]) -> Result<Dots, String> {
    if image.len() != WIDTH * HEIGHT {
        return Err("expected 1920 × 1080 native luma".into());
    }
    let dots = components(image)?;
    let links: Vec<_> = dots
        .iter()
        .map(|a| [neighbor(&dots, a, DVec2::X), neighbor(&dots, a, DVec2::Y)])
        .collect();
    let mut found = None;
    'origin: for start in 0..dots.len() {
        let mut ids = [start; ROWS * COLS];
        for i in 1..ids.len() {
            let next = if i % COLS == 0 {
                links[ids[i - COLS]][1]
            } else {
                links[ids[i - 1]][0]
            };
            let Some(id) = next else {
                continue 'origin;
            };
            if ids[..i].contains(&id) || (i >= COLS && links[ids[i - COLS]][1] != Some(id)) {
                continue 'origin;
            }
            ids[i] = id;
        }
        if found.is_some() {
            return Err("multiple grid matches, show one target only".into());
        }
        found = Some(ids.map(|i| dots[i].center));
    }
    found.ok_or("need all 9 × 7 dots, long side level and each dot 8–60 px wide".into())
}
