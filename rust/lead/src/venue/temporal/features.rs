//! Causal color and motion at the last stable address. The previous frame
//! is sampled at the current coordinates, so a refreshed lock cannot create
//! a motion signal on its own.
use super::*;
use crate::{
    impact::contact::random::Rng,
    zones::{locate, SIDE, SIZE},
};
pub const STATES: [&str; 6] = [
    "empty",
    "stationary",
    "obstructed",
    "practice",
    "strike",
    "departing",
];
pub const STRIKE: usize = 4;
pub const HISTORY: [usize; 10] = [0, 1, 2, 3, 4, 5, 6, 8, 11, 16];
pub type Raw = [f32; 33];
pub type Anchor = [f32; 5];
pub const INPUTS: usize = 33 * (HISTORY.len() + 3);
pub type Window = [f32; INPUTS];

fn mean(v: &[f32]) -> f32 {
    // The archived reductions on short, contiguous probe arrays accumulate
    // eight lanes at once, then reduce them in pairs.
    if v.len() < 8 {
        return v.iter().sum::<f32>() / v.len() as f32;
    }
    let (rows, tail) = v.as_chunks::<8>();
    let mut a = [0.; 8];
    for r in rows {
        for (x, y) in a.iter_mut().zip(r) {
            *x += y;
        }
    }
    let s = ((a[0] + a[1]) + (a[2] + a[3])) + ((a[4] + a[5]) + (a[6] + a[7]));
    tail.iter().fold(s, |x, y| x + y) / v.len() as f32
}
fn signal(rgb: &[u8], before: &[u8], i: usize, a: Anchor) -> Raw {
    let [cx, cy, r, score, time] = a;
    let mut row = [0.; 33];
    row[1] = score;
    row[2] = r / 8.;
    row[3] = (1. - (i as f64 - f64::from(time)) / 60.).max(0.) as f32;
    let mut colors = [[0f32; 3]; 3];
    let mut changes = [0f32; 84];
    let mut brightness = [0f32; 84];
    for (ring, radius) in [0., 0.42, 0.82, 1.4, 2.2, 3.55, 5.].into_iter().enumerate() {
        for j in 0..12 {
            let (sin, cos) = (j as f64 * std::f64::consts::PI / 6.).sin_cos();
            let dx = (f64::from(r) * (radius * cos)).round_ties_even();
            let dy = (f64::from(r) * (radius * sin)).round_ties_even();
            let start = 3 * ((f64::from(cy) + dy) as usize * SIDE + (f64::from(cx) + dx) as usize);
            let index = ring * 12 + j;
            let group = if ring < 3 {
                0
            } else if ring < 5 {
                1
            } else {
                2
            };
            for k in 0..3 {
                let color = rgb[start + k] as f32 / 255.;
                colors[group][k] += color;
                brightness[index] += color;
                changes[index] += (color - before[start + k] as f32 / 255.).abs();
            }
            changes[index] /= 3.;
            brightness[index] /= 3.;
        }
    }
    for (g, range) in [0..36, 36..60, 60..84].into_iter().enumerate() {
        let delta = &changes[range.clone()];
        let light = &mut brightness[range];
        let n = light.len() as f32;
        let avg = mean(light);
        for v in light.iter_mut() {
            *v = (*v - avg).powi(2);
        }
        for v in &mut colors[g] {
            *v /= n;
        }
        let c = colors[g];
        row[4 + 6 * g..10 + 6 * g].copy_from_slice(&[
            mean(&c),
            c[0] - c[1],
            c[0] - c[2],
            mean(light).sqrt(),
            mean(delta),
            delta.iter().filter(|&&d| d > 0.08).count() as f32 / n,
        ]);
    }
    row[0] = colors[0]
        .into_iter()
        .zip(colors[1])
        .map(|(a, b)| (a - b).abs())
        .sum::<f32>()
        / 3.;
    let mut sums = [0u32; 5];
    let mut max = [0u32; 5];
    let mut large = 0;
    for y in 0..19 {
        for x in 0..19 {
            let start = 3 * ((y * 10 + 5) * SIDE + x * 10 + 5);
            let d = (0..3)
                .map(|k| u32::from(rgb[start + k].abs_diff(before[start + k])))
                .sum::<u32>();
            large += usize::from(d > 68);
            let q = 1 + usize::from(x >= 9) + 2 * usize::from(y >= 9);
            for k in [0, q] {
                sums[k] += d;
                max[k] = max[k].max(d);
            }
        }
    }
    row[22] = (f64::from(sums[0]) / (765. * 361.)) as f32;
    row[23] = large as f32 / 361.;
    row[24] = max[0] as f32 / 765.;
    for (j, n) in [81., 90., 90., 100.].into_iter().enumerate() {
        row[25 + 2 * j] = (f64::from(sums[j + 1]) / (765. * n)) as f32;
        row[26 + 2 * j] = max[j + 1] as f32 / 765.;
    }
    row
}
pub fn signals(rgb: &[u8]) -> Result<(Vec<Raw>, Vec<Anchor>)> {
    let (frames, remainder) = rgb.as_chunks::<SIZE>();
    if frames.is_empty() || !remainder.is_empty() {
        return Err("expected whole 192px RGB frames".into());
    }
    let mut raw = Vec::with_capacity(frames.len());
    let mut anchors = Vec::with_capacity(frames.len());
    let mut previous: Option<(f64, usize, usize)> = None;
    let mut a = [96., 105., 6., 0., 0.];
    for (i, frame) in frames.iter().enumerate() {
        if i % 10 == 0 {
            let (score, x, y, r) = locate(frame)?;
            if previous
                .is_some_and(|(s, u, v)| s.min(score) > 0.10 && x.abs_diff(u) + y.abs_diff(v) <= 5)
            {
                a = [x as f32, y as f32, r as f32, score as f32, i as f32];
            }
            previous = Some((score, x, y));
        }
        anchors.push(a);
        raw.push(signal(frame, &frames[i.saturating_sub(1)], i, a));
    }
    Ok((raw, anchors))
}
pub fn window(raw: &[Raw], i: usize) -> Result<Window> {
    let current = raw.get(i).ok_or("invalid frame")?;
    let mut out = [0.; INPUTS];
    for (k, x) in out.as_chunks_mut::<33>().0.iter_mut().enumerate() {
        if let Some(&lag) = HISTORY.get(k) {
            *x = raw[i.saturating_sub(lag)];
        } else {
            let lag = [4, 8, 16][k - HISTORY.len()];
            let old = raw[i.saturating_sub(lag)];
            *x = std::array::from_fn(|j| current[j] - old[j]);
        }
    }
    Ok(out)
}
pub fn peaks(prob: &[f64], threshold: f64, dead: usize) -> Result<Vec<usize>> {
    if !(threshold > 0. && threshold <= 1.) || dead == 0 {
        return Err("invalid firing criteria".into());
    }
    let mut alerts = vec![];
    let mut next = 0;
    for (i, &p) in prob.iter().enumerate() {
        if p >= threshold && i >= next {
            alerts.push(i);
            next = i.saturating_add(dead);
        }
    }
    Ok(alerts)
}
/// Training-only stochastic sensor floor. Each panel is sampled independently.
pub fn sensor_floor(raw: &mut [Raw], rng: &mut Rng) {
    let base = 0.002 + 0.021 * rng.uniform();
    for (columns, scale) in [
        (&[8, 14, 20, 22, 25, 27, 29, 31][..], 1.),
        (&[24, 26, 28, 30, 32][..], 3.5),
    ] {
        for row in raw.iter_mut() {
            for &i in columns {
                let floor = base * scale * (0.5 + rng.uniform());
                row[i] = f64::from(row[i]).hypot(floor) as f32;
            }
        }
    }
    let jitter = 0.0005 + 0.0085 * rng.uniform();
    for row in raw.iter_mut() {
        for i in [4, 10, 16] {
            row[i] = (f64::from(row[i]) + jitter * rng.normal()) as f32;
        }
    }
    for row in raw {
        row[0] = (f64::from(row[0]) + jitter * rng.normal()).max(0.) as f32;
    }
}
pub fn sample(states: &[usize], rng: &mut Rng) -> Result<Vec<usize>> {
    if states.iter().any(|&v| v >= 6) {
        return Err("unknown state".into());
    }
    let mut keep = BTreeSet::new();
    for (class, limit) in [12, 18, 16, 20, 16, 16].into_iter().enumerate() {
        let ids: Vec<_> = states
            .iter()
            .enumerate()
            .filter_map(|(i, &y)| (class == y).then_some(i))
            .collect();
        if ids.len() > limit {
            for j in rng.sample(ids.len(), limit)? {
                keep.insert(ids[j]);
            }
        } else {
            keep.extend(ids);
        }
    }
    for (j, p) in states.windows(2).enumerate() {
        if (p[0] == 0) != (p[1] == 0) {
            for (i, &state) in states
                .iter()
                .enumerate()
                .take(j + 8)
                .skip((j + 1).saturating_sub(5))
            {
                if state == 0 {
                    keep.insert(i);
                }
            }
        }
    }
    Ok(keep.into_iter().collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn truly_causal_windows_and_peaks() -> Result<()> {
        let mut rng = Rng::new(3);
        let pixels: Vec<_> = (0..36 * SIZE)
            .map(|_| (20 + rng.index(220)) as u8)
            .collect();
        let (raw, _) = signals(&pixels)?;
        let (before, _) = signals(&pixels[..22 * SIZE])?;
        for i in 0..22 {
            assert_eq!(window(&raw, i)?, window(&before, i)?);
            assert_eq!(window(&raw, i)?[..33], raw[i]);
        }
        assert!(signals(&pixels[1..]).is_err());
        assert_eq!(peaks(&[0., 0.6, 0.7, 0., 0.9], 0.5, 3)?, [1, 4]);
        assert!(peaks(&[], 0., 1).is_err());
        Ok(())
    }
    #[test]
    fn sampled_edges_and_nonzero_training_floor() -> Result<()> {
        let mut states = vec![0; 350];
        states[40..130].fill(1);
        let sampled = sample(&states, &mut Rng::new(3))?;
        for i in (35..40).chain(130..137) {
            assert!(sampled.contains(&i));
        }
        let mut a = [[0.; 33]; 26];
        let mut b = a;
        sensor_floor(&mut a, &mut Rng::new(25));
        sensor_floor(&mut b, &mut Rng::new(25));
        assert_eq!(a, b);
        assert!(a.iter().all(|x| x[22] > 0.));
        Ok(())
    }
}
