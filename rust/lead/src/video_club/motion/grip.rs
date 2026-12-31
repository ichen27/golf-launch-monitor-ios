//! Seat both wrist sockets as one rigid handle, then bend the articulated
//! rig so that a correction does not stretch an arm or slide a planted foot.
use super::*;
pub(super) type Pair = [V; 2];
fn seated(shoulders: &[Pair], target: &[V], local: &[Pair]) -> Result<Vec<V>> {
    let pair: Vec<_> = target
        .iter()
        .zip(local)
        .map(|(&v, d)| d.map(|w| v + w))
        .collect();
    let mut centers: Vec<_> = rig::grip(shoulders, &pair)?
        .iter()
        .zip(local)
        .map(|(p, d)| 0.5 * (p[0] + p[1]) - 0.5 * (d[0] + d[1]))
        .collect();
    for (i, center) in centers.iter_mut().enumerate() {
        for _ in 0..3 {
            for j in 0..2 {
                let v = *center + local[i][j] - shoulders[i][j];
                let d = v.length();
                *center += unit(v)? * (d.clamp(0.064, UPPER + LOWER - 0.0001) - d);
            }
        }
    }
    Ok(centers)
}

fn avoid_body(
    mut center: Vec<V>,
    shaft: &[V],
    body: &[Body],
    length: f64,
    local: &[Pair],
    chest: &[V],
) -> Result<Vec<V>> {
    let n = center.len();
    let shoulders: Vec<_> = body.iter().map(|p| [p[6], p[10]]).collect();
    for _ in 0..6 {
        let mut targets: Vec<(Vec<V>, f64)> = vec![];
        for (j, r) in [(4, 0.168), (3, 0.116), (2, 0.159), (1, 0.165)] {
            targets.push((body.iter().map(|p| p[j]).collect(), r));
        }
        for mix in [0.35, 0.65] {
            targets.push((body.iter().map(|p| p[2].lerp(p[1], mix)).collect(), 0.17));
        }
        for (i, k) in [6, 10].into_iter().enumerate() {
            let upper = rig::limb(
                &body.iter().map(|p| p[k]).collect::<Vec<_>>(),
                &body.iter().map(|p| p[k + 1]).collect::<Vec<_>>(),
                &(0..n).map(|j| center[j] + local[j][i]).collect::<Vec<_>>(),
                UPPER,
                LOWER,
                chest,
            )?;
            for (f, r) in [
                (0., 0.10),
                (0.21, 0.096),
                (0.44, 0.08),
                (0.68, 0.065),
                (0.87, 0.052),
            ] {
                targets.push(((0..n).map(|j| body[j][k] + f * upper[j][0]).collect(), r));
            }
        }
        for (base, radius) in targets {
            let delta: Vec<_> = (0..n)
                .map(|j| {
                    let v = center[j] - base[j];
                    v + shaft[j] * (-v.dot(shaft[j])).clamp(-0.092, length - 0.08)
                })
                .collect();
            let amount: Vec<_> = delta
                .iter()
                .map(|v| (radius - v.length()).max(0.))
                .collect();
            if amount.iter().all(|&v| v < 0.001) {
                continue;
            }
            let guide = gaussian(
                &(0..n).map(|j| delta[j] * amount[j]).collect::<Vec<_>>(),
                2.6,
            );
            let movement: Vec<_> = (0..n)
                .map(|j| {
                    let g = guide[j] - shaft[j] * shaft[j].dot(guide[j]);
                    let v = if g.length() > 1e-6 { g } else { delta[j] };
                    v * amount[j] / v.length().max(1e-7)
                })
                .collect();
            let proposal: Vec<_> = center
                .iter()
                .zip(gaussian(&movement, 1.12))
                .map(|(&p, d)| p + d)
                .collect();
            center = seated(&shoulders, &proposal, local)?;
        }
    }
    Ok(center)
}

fn typical(values: impl Iterator<Item = V> + Clone) -> V {
    V::from_array(from_fn(|i| {
        percentile(values.clone().map(|v| v[i]).collect(), 0.5).expect("setup samples")
    }))
}
fn descent(amount: &[f64]) -> Vec<f64> {
    let n = amount.len();
    let peak: Vec<_> = (0..n)
        .map(|i| {
            amount[i]
                .max(amount[i.saturating_sub(1)])
                .max(amount[(i + 1).min(n - 1)])
        })
        .collect();
    let padded: Vec<_> = (-4..n as isize + 4)
        .map(|i| {
            let k = i.rem_euclid(2 * n as isize) as usize;
            peak[k.min(2 * n - 1 - k)]
        })
        .collect();
    gaussian(&padded, 1.)[4..4 + n].to_vec()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn adjust(
    center: &mut Vec<V>,
    axes: &[M],
    body: &[Body],
    world: &[World],
    head: &[V],
    prior: &Prior,
    cfg: &Settings<'_>,
    fixed: &[bool],
) -> Result<(Vec<Body>, f64)> {
    let n = body.len();
    let hit = cfg.hit;
    let fps = cfg.fps;
    let local: Vec<_> = axes
        .iter()
        .map(|&r| assets::wrist_offsets(cfg.lefty).map(|v| r * v))
        .collect();
    let sweet = assets::sweet_spot(cfg.club, cfg.lefty)?;
    let clearance: Vec<_> = axes.iter().map(|m| height(head, *m)).collect();
    let ground = if cfg.club == "Driver" { 0.018 } else { 0.002 };
    let idle = prior.start.floor() as usize + 1;
    let ball = typical((0..idle).map(|i| center[i] + axes[i] * sweet));
    let setup = typical(center[..idle].iter().copied());
    for v in &mut center[..idle] {
        *v = setup.lerp(*v, 0.25);
    }
    let bounds = V::new(0.24, 0., 0.19);
    let delta = (ball - center[hit] - axes[hit] * sweet).clamp(-bounds, bounds);
    let mut weights = vec![];
    for (i, v) in center.iter_mut().enumerate() {
        let approach = bell((i as f64 - hit as f64) / (0.105 * (hit - cfg.top) as f64).max(0.55));
        let address = bell((i as f64 - prior.start).max(0.) / (0.085 * fps).max(1.));
        let weight = approach.max(address);
        *v += approach * delta;
        v.y = (v.y + weight * (ground - clearance[i] - v.y)).max(0.001 - clearance[i]);
        weights.push(weight);
    }
    let mut shoulders: Vec<_> = body.iter().map(|p| [p[6], p[10]]).collect();
    let initial = seated(&shoulders, center, &local)?;
    let lower = descent(
        &(0..n)
            .map(|i| (initial[i].y - center[i].y).clamp(0., 0.115) * weights[i])
            .collect::<Vec<_>>(),
    );
    let mut shifted = body.to_vec();
    for i in 0..n {
        for x in &mut shifted[i] {
            x.y -= lower[i];
        }
        shoulders[i] = [shifted[i][6], shifted[i][10]];
        center[i].y = (center[i].y - lower[i] * (1. - weights[i])).max(0.001 - clearance[i]);
    }
    let shaft: Vec<_> = axes.iter().map(|a| -a.z_axis).collect();
    let back: Vec<_> = world.iter().map(|w| -w[2].z_axis).collect();
    *center = avoid_body(
        seated(&shoulders, center, &local)?,
        &shaft,
        &shifted,
        prior.length,
        &local,
        &back,
    )?;
    if cfg.smooth > 0. {
        let mid: Vec<_> = (0..n)
            .map(|i| (center[i] + 0.5 * (local[i][0] + local[i][1])).to_array())
            .collect();
        let target = refine::smooth_samples(&mid, fixed, cfg.smooth * 1.35)?;
        let proposal: Vec<_> = (0..n)
            .map(|i| {
                center[i]
                    + (V::from_array(target[i]) - V::from_array(mid[i])).clamp_length_max(0.135)
            })
            .collect();
        for (i, x) in seated(&shoulders, &proposal, &local)?
            .into_iter()
            .enumerate()
        {
            if !fixed[i] {
                center[i] = x;
            }
        }
    }
    if cfg.address_backoff_mm > 0. {
        let end = (prior.start + (0.17 * fps).max(3.)).min(cfg.top as f64);
        let amount = |i: usize| {
            let t = ((i as f64 - prior.start - 0.5) / (end - prior.start - 0.5).max(0.01))
                .clamp(0., 1.);
            if i >= cfg.top {
                0.
            } else {
                1. - t * t * (3. - 2. * t)
            }
        };
        let proposal: Vec<_> = (0..n)
            .map(|i| center[i] - V::X * cfg.sign() * amount(i) * cfg.address_backoff_mm / 1000.)
            .collect();
        for (i, x) in seated(&shoulders, &proposal, &local)?
            .into_iter()
            .enumerate()
        {
            if amount(i) > 0. {
                center[i] = x;
            }
        }
    }
    for _ in 0..6 {
        let gaps: Vec<_> = (0..n)
            .map(|i| (0.0008 - center[i].y - clearance[i]).max(0.))
            .collect();
        if gaps.iter().all(|&v| v < 0.0001) {
            break;
        }
        for (p, g) in center.iter_mut().zip(gaps) {
            p.y += g;
        }
        *center = seated(&shoulders, center, &local)?;
    }
    Ok((shifted, lower.into_iter().fold(0., f64::max)))
}

pub(super) fn articulate(
    body: &[Body],
    shifted: &[Body],
    out: &mut [World],
    center: &[V],
    axes: &[M],
    cfg: &Settings<'_>,
) -> Result<()> {
    let shaft: Vec<_> = axes.iter().map(|a| -a.z_axis).collect();
    let offsets = assets::wrist_offsets(cfg.lefty);
    for (j, sign) in [1., -1.].into_iter().enumerate() {
        let k = 6 + 4 * j;
        let shoulder: Vec<_> = shifted.iter().map(|x| x[k]).collect();
        let wrist: Vec<_> = center
            .iter()
            .zip(axes)
            .map(|(&p, &m)| p + m * offsets[j])
            .collect();
        let mut arms = rig::limb(
            &shoulder,
            &shifted.iter().map(|x| x[k + 1]).collect::<Vec<_>>(),
            &wrist,
            UPPER,
            LOWER,
            &out.iter().map(|w| -w[2].z_axis).collect::<Vec<_>>(),
        )?;
        path::bend(&mut arms, &shoulder, center, &shaft)?;
        if cfg.elbow_smooth > 0. {
            refine::smooth_hinge(&mut arms, cfg.elbow_smooth)?;
        }
        for (i, [a, b, normal]) in arms.into_iter().enumerate() {
            for (index, bone) in [(k, a), (k + 1, b)] {
                let x = sign * unit(bone)?;
                let y = sign * normal;
                out[i][index] = M::from_cols(x, y, x.cross(y));
            }
            out[i][k + 2] = axes[i];
        }
        let k = 13 + 4 * j;
        let legs = rig::limb(
            &shifted.iter().map(|x| x[k]).collect::<Vec<_>>(),
            &body.iter().map(|x| x[k + 1]).collect::<Vec<_>>(),
            &body.iter().map(|x| x[k + 2]).collect::<Vec<_>>(),
            rig::THIGH,
            rig::CALF,
            &out.iter().map(|w| w[0].z_axis).collect::<Vec<_>>(),
        )?;
        for (i, [a, b, normal]) in legs.into_iter().enumerate() {
            for (index, bone) in [(k, a), (k + 1, b)] {
                let y = -unit(bone)?;
                let x = -normal;
                out[i][index] = M::from_cols(x, y, x.cross(y));
            }
        }
    }
    Ok(())
}
