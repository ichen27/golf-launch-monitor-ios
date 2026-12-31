//! Shortest paths over discrete tilt, roll and bend angles. The path
//! penalties favor a continuous solution across neighboring source keys.
use super::*;

fn search<const N: usize>(
    n: usize,
    grid: [f64; N],
    cost: impl Fn(usize, f64) -> f64,
    step: impl Fn(usize, f64) -> f64,
) -> Vec<f64> {
    let mut previous: Vec<[usize; N]> = Vec::with_capacity(n - 1);
    let mut price: [f64; N] = grid.map(|a| cost(0, a));
    for i in 1..n {
        let mut link = [0; N];
        let next = from_fn(|j| {
            let mut best = f64::INFINITY;
            for (k, &p) in price.iter().enumerate() {
                let v = p + step(i, grid[k] - grid[j]);
                if v < best {
                    best = v;
                    link[j] = k;
                }
            }
            best + cost(i, grid[j])
        });
        previous.push(link);
        price = next;
    }
    let mut k = (0..N)
        .min_by(|&i, &j| price[i].total_cmp(&price[j]))
        .unwrap();
    let mut result = vec![grid[k]];
    for src in previous.iter().rev() {
        k = src[k];
        result.push(grid[k]);
    }
    result.reverse();
    result
}
fn fixed(i: usize, hit: usize, start: f64, sharp: f64, width: f64) -> f64 {
    bell((i as f64 - hit as f64) / sharp).max(bell((i as f64 - start).max(0.) / width))
}
#[allow(clippy::too_many_arguments)]
pub(super) fn depth(
    shaft: &mut [V],
    across: &mut [V],
    hands: &[V],
    body: &[Body],
    view: &Value,
    rays: &[Value],
    prior: &Prior,
    hit: usize,
) -> Result<()> {
    let eye = vector(&view["toward"])?;
    let mut flat = vec![];
    let mut raw = vec![];
    for &v in shaft.iter() {
        let d = v.dot(eye).clamp(-0.999999, 0.999999);
        let h = v - d * eye;
        flat.push(h / h.length().max(1e-8));
        raw.push(d.asin());
    }
    let mut observed = vec![None; shaft.len()];
    for r in rays
        .iter()
        .filter(|r| r["source"] == "manual" && r.get("head_x").is_some())
    {
        let i = index(&r["key"])?;
        let length = (number(&r["head_x"])? - number(&r["hand_x"])?)
            .hypot(number(&r["head_y"])? - number(&r["hand_y"])?);
        let ratio = length / (number(&view["scale"])? * (prior.length - 0.08));
        observed[i] = Some((ratio.min(1.), number(&r["confidence"])?));
    }
    let hold = |i| fixed(i, hit, prior.start, 1.05, 1.4);
    let theta = search(
        shaft.len(),
        from_fn::<_, 43, _>(|i| ((i as f64 - 21.) * 4.).to_radians()),
        |i, a| {
            let (s, c) = a.sin_cos();
            let direction = flat[i] * c + eye * s;
            let mut value = ((a - raw[i]) / 0.51).powi(2) + hold(i) * ((a - raw[i]) / 0.07).powi(2);
            if let Some((span, confidence)) = observed[i] {
                value += confidence * ((c - span) / 0.15).powi(2);
            }
            for (j, radius) in [
                (4, 0.185),
                (3, 0.145),
                (2, 0.194),
                (1, 0.183),
                (6, 0.117),
                (10, 0.117),
            ] {
                let v = body[i][j] - hands[i];
                let z = v.dot(direction).clamp(0.03, prior.length - 0.075);
                let dist = (v - z * direction).length();
                value += ((radius - dist) / 0.028).max(0.).powi(2);
            }
            value
        },
        |i, diff| ((diff + raw[i] - raw[i - 1]) / 0.21).powi(2),
    );
    let delta = theta
        .into_iter()
        .zip(raw)
        .map(|(a, b)| a - b)
        .collect::<Vec<_>>();
    for (i, change) in gaussian(&delta, 1.).into_iter().enumerate() {
        let turn = Q::from_scaled_axis(flat[i].cross(eye) * change * (1. - hold(i)));
        shaft[i] = turn * shaft[i];
        across[i] = turn * across[i];
    }
    Ok(())
}

pub(super) fn roll(axes: &mut [M], body: &[Body], center: &[V], cfg: &Settings<'_>, start: f64) {
    let hand = assets::wrist_offsets(cfg.lefty);
    let mut angles = search(
        axes.len(),
        from_fn::<_, 36, _>(|i| ((i as f64 - 18.) * 10.).to_radians()),
        |i, a| {
            let basis = axes[i] * M::from_rotation_z(a);
            let shaft = axes[i].z_axis;
            let mut value = a * a * (0.47 + 80. * fixed(i, cfg.hit, start, 0.68, 2.));
            for (j, k) in [6, 10].into_iter().enumerate() {
                let offset = basis * hand[j];
                let wrist = center[i] + offset;
                let shoulder = body[i][k];
                let v = wrist - shoulder;
                let d = v.length();
                let axis = v / d.max(1e-7);
                let reach = d.clamp(0.064, UPPER + LOWER - 0.0001);
                let along = (UPPER * UPPER - LOWER * LOWER + reach * reach) / (2. * reach);
                let height = (UPPER * UPPER - along * along).max(0.).sqrt();
                let hint = body[i][k + 1] - shoulder;
                let pole = hint - axis * hint.dot(axis);
                let elbow = shoulder + along * axis + height * pole / pole.length().max(1e-7);
                value += ((d - reach).max(0.) / 0.042).powi(2);
                for f in [0.08, 0.15, 0.25, 0.4, 0.6, 0.85, 1.] {
                    let x = offset.lerp(elbow - center[i], f);
                    let radial = (x - shaft * x.dot(shaft).min(0.102)).length();
                    let radius = 0.043 - 0.003 * f;
                    value += ((radius - radial).max(0.) / 0.009).powi(2);
                }
                let outer = (elbow - wrist).dot(offset - shaft * offset.dot(shaft)) / 0.05;
                value += ((outer + 0.012).min(0.) / 0.13).powi(2);
            }
            value
        },
        |_, d| (rig::unwrap(0., d) / 0.45).powi(2),
    );
    for i in 1..angles.len() {
        angles[i] = rig::unwrap(angles[i - 1], angles[i]);
    }
    let smoothed = gaussian(&angles, 0.86);
    let base = TAU * (smoothed[cfg.hit] / TAU).round_ties_even();
    for (i, basis) in axes.iter_mut().enumerate() {
        let corrected = smoothed[i]
            - base
            - (smoothed[cfg.hit] - base) * bell((i as f64 - cfg.hit as f64) / 1.02);
        *basis *= M::from_rotation_z(corrected);
    }
}
pub(super) fn bend(arms: &mut [[V; 3]], shoulder: &[V], center: &[V], shaft: &[V]) -> Result<()> {
    let axis = arms
        .iter()
        .map(|p| unit(p[0] + p[1]))
        .collect::<Result<Vec<_>>>()?;
    let theta = search(
        arms.len(),
        from_fn::<_, 31, _>(|i| ((i as f64 - 15.) * 6.).to_radians()),
        |i, a| {
            let elbow = shoulder[i] + Q::from_axis_angle(axis[i], a) * arms[i][0];
            let wrist = shoulder[i] + arms[i][0] + arms[i][1];
            let mut value = a * a;
            for (anchor, tests) in [
                (
                    wrist,
                    &[
                        (0.10, 0.041),
                        (0.17, 0.044),
                        (0.26, 0.044),
                        (0.4, 0.049),
                        (0.60, 0.049),
                        (0.8, 0.051),
                        (1., 0.055),
                    ][..],
                ),
                (
                    shoulder[i],
                    &[
                        (0.2, 0.087),
                        (0.32, 0.088),
                        (0.46, 0.073),
                        (0.58, 0.067),
                        (0.76, 0.058),
                    ][..],
                ),
            ] {
                for &(f, r) in tests {
                    let v = anchor.lerp(elbow, f) - center[i];
                    let z = v.dot(shaft[i]).clamp(-0.101, 0.90);
                    value += ((r - (v - z * shaft[i]).length()) / 0.005).max(0.).powi(2);
                }
            }
            value
        },
        |_, d| (d / 0.38).powi(2),
    );
    for (i, a) in gaussian(&theta, 0.64).into_iter().enumerate() {
        let q = Q::from_axis_angle(axis[i], a);
        arms[i] = arms[i].map(|v| q * v);
    }
    Ok(())
}
