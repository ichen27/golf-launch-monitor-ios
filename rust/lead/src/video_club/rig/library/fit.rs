//! Center on the pelvis, recover stance and ground contact, and hold the
//! observed wrist pair at the fixed anatomical span of the common rig.
use super::*;

fn median(v: impl Iterator<Item = f64>) -> f64 {
    percentile(v.collect(), 0.5).expect("nonempty samples")
}
fn center(v: impl Iterator<Item = V> + Clone) -> V {
    V::from_array(from_fn(|i| median(v.clone().map(|x| x[i]))))
}
fn reflect(v: &[V], sigma: f64) -> Vec<V> {
    let n = v.len();
    let k = (4. * sigma + 0.5) as isize;
    let raw: Vec<_> = (-k..n as isize + k)
        .map(|i| {
            let m = i.rem_euclid(2 * n as isize) as usize;
            v[m.min(2 * n - 1 - m)]
        })
        .collect();
    gaussian(&raw, sigma)[k as usize..][..n].to_vec()
}
fn interpolate(
    obs: &[Observation],
    keys: &[usize],
    valid: &[usize],
    length: usize,
    sigma: f64,
) -> Result<Vec<Landmarks>> {
    let mut centered: Vec<Landmarks> = valid
        .iter()
        .map(|&i| {
            let sample = obs[i].map(|p| V::from_slice(&p));
            let hips = (sample[23] + sample[24]) / 2.;
            sample.map(|p| p - hips)
        })
        .collect();
    let torso = median(centered.iter().map(|p| ((p[11] + p[12]) / 2.).length()));
    if torso < 0.1 {
        return Err("degenerate torso".into());
    }
    let scale = (0.505 / torso).clamp(0.82, 1.23);
    for p in centered.iter_mut().flatten() {
        *p *= scale;
    }
    let mut out = vec![[V::ZERO; 33]; length];
    for j in 0..33 {
        let samples: Vec<_> = centered
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let a = centered[i.saturating_sub(1)][j];
                let b = centered[(i + 1).min(centered.len() - 1)][j];
                let med = p[j].clamp(a.min(b), a.max(b));
                (
                    keys[valid[i]],
                    if p[j].distance(med) > 0.14 { med } else { p[j] },
                )
            })
            .collect();
        let raw: Vec<_> = (0..length).map(|i| linear(&samples, i)).collect();
        for (p, v) in out.iter_mut().zip(gaussian(&raw, sigma)) {
            p[j] = v;
        }
    }
    Ok(out)
}
fn stance(p: &mut [Landmarks], early: usize, sigma: f64) -> Result<(Vec<V>, Vec<Trunk>)> {
    let flat = V::new(1., 0., 1.);
    let mut line = center(p[..early].iter().map(|x| x[27] - x[28])) * flat;
    let hips = center(p[..early].iter().map(|x| x[23] - x[24])) * flat;
    if line.length() < 0.12 || line.dot(hips) <= 0. {
        line = hips;
    }
    if line.length() < 1e-5 {
        return Err("no horizontal stance".into());
    }
    let left = line.normalize();
    let rot = M::from_cols(left, V::Y, left.cross(V::Y)).transpose();
    for x in p.iter_mut().flatten() {
        *x = rot * *x;
    }
    let mid: Vec<_> = p.iter().map(|x| 0.5 * (x[27] + x[28])).collect();
    let start = center(mid[..early].iter().copied());
    let mut roots = reflect(
        &mid.iter().map(|&x| start - x).collect::<Vec<_>>(),
        2. * sigma,
    );
    for v in &mut roots {
        *v = v.clamp(V::new(-0.19, -0.09, -0.14), V::new(0.19, 0.07, 0.14)) + 0.88 * V::Y;
    }
    let half = (line.length() * 0.5).clamp(0.13, 0.29);
    let span = |r: V| r.x.hypot(r.z);
    let mut pitch: Vec<P> = p
        .iter()
        .map(|x| {
            P::from_array(from_fn(|j| {
                let d = x[31 + j] - x[29 + j];
                (-d.y).atan2(span(d))
            }))
        })
        .collect();
    let bias = P::from_array(from_fn(|j| median(pitch[..early].iter().map(|v| v[j]))));
    for v in &mut pitch {
        *v = (*v - bias - P::splat(0.09)).clamp(P::ZERO, P::splat(1.12));
        *v -= P::splat(v.min_element());
    }
    for (x, angle) in p.iter_mut().zip(gaussian(&pitch, 1.45 * sigma)) {
        for j in 0..2 {
            x[31 + j].y = x[29 + j].y - span(x[31 + j] - x[29 + j]).max(1e-6) * angle[j].tan();
        }
    }
    let body = trunk_frames(p)?;
    let mut anchors = vec![[V::ZERO; 2]; p.len()];
    for (j, s) in [1., -1.].into_iter().enumerate() {
        let angle = foot_pitch(&p.iter().map(|x| x[31 + j] - x[29 + j]).collect::<Vec<_>>());
        for (i, theta) in angle.into_iter().enumerate() {
            let mut a = V::new(s * half, 0.070 * theta.cos() + 0.198 * theta.sin(), 0.);
            a += 0.3 * flat * (p[i][27 + j] + roots[i] - a).clamp(V::splat(-0.09), V::splat(0.09));
            anchors[i][j] = a;
            let hip = 0.098 * s * body[i].pelvis.x_axis;
            let h = flat * (hip + roots[i] - a);
            let reach = (0.86 * 0.86 - h.length_squared()).max(0.2).sqrt();
            roots[i].y = roots[i].y.min(a.y + reach - hip.y);
        }
    }
    for ((x, r), a) in p.iter_mut().zip(&roots).zip(anchors) {
        for v in &mut *x {
            *v += *r;
        }
        for (j, anchor) in a.into_iter().enumerate() {
            let delta = anchor - x[27 + j];
            for k in [27, 29, 31] {
                x[k + j] += delta;
            }
        }
    }
    Ok((roots, body))
}
fn wrists(p: &mut [Landmarks], roots: &[V], body: &[Trunk], sigma: f64) -> Result<(f64, f64, f64)> {
    let sep: Vec<_> = p.iter().map(|x| x[15] - x[16]).collect();
    let mut pairs = vec![];
    let mut push = vec![];
    for (i, v) in reflect(&sep, 1.4 * sigma).into_iter().enumerate() {
        let axis = unit(if v.length() > 0.01 {
            v
        } else {
            V::new(0.1, 0.1, 0.)
        })?;
        let mid = (p[i][15] + p[i][16]) / 2.;
        let pair = [mid + 0.0525 * axis, mid - 0.0525 * axis];
        let clearance = |v: V| {
            let q = body[i].chest.transpose() * (v - roots[i]);
            let side = ((0.28 - q.x.abs()) / 0.113).clamp(0., 1.);
            let vertical =
                ((q.y + 0.16) / 0.115).clamp(0., 1.) * ((0.705 - q.y) / 0.106).clamp(0., 1.);
            let w = side * vertical;
            (0.175 - q.z).clamp(0., 0.40) * w * w * (3. - 2. * w)
        };
        push.push(clearance(pair[0]).max(clearance(pair[1])));
        pairs.push(pair);
    }
    let envelope = gaussian(&push, 0.82 * sigma);
    for (v, env) in push.iter_mut().zip(envelope) {
        *v = env.max(*v - 0.018);
    }
    let push = gaussian(&push, 0.4);
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for (i, x) in p.iter_mut().enumerate() {
        for j in 0..2 {
            let delta = pairs[i][j] + push[i] * body[i].chest.z_axis - x[15 + j];
            for k in [15, 17, 19, 21] {
                x[k + j] += delta;
            }
        }
        let h = (x[15].y + x[16].y) / 2. - roots[i].y;
        lo = lo.min(h);
        hi = hi.max(h);
    }
    Ok((
        push.into_iter().fold(0., f64::max),
        median(sep.iter().map(|v| v.length())),
        hi - lo,
    ))
}
pub fn fit(obs: &[Observation], keys: &[usize], length: usize) -> Result<(Vec<Landmarks>, Value)> {
    if obs.len() != keys.len()
        || keys.len() < 3
        || keys[0] != 0
        || keys.last().copied() != length.checked_sub(1)
        || keys.windows(2).any(|w| w[0] >= w[1])
    {
        return Err("expected ordered observations covering clip".into());
    }
    let valid: Vec<_> = obs
        .iter()
        .enumerate()
        .filter_map(|(i, a)| a.iter().flatten().all(|x| x.is_finite()).then_some(i))
        .collect();
    if valid.len() < 3 {
        return Err("insufficient observed poses".into());
    }
    let sigma = (median(keys.windows(2).map(|w| (w[1] - w[0]) as f64)) * 0.77).max(0.85);
    let mut p = interpolate(obs, keys, &valid, length, sigma)?;
    let early = ((length as f64 * 0.09).round_ties_even() as usize).max(3);
    let (roots, body) = stance(&mut p, early, sigma)?;
    let (shift, span, rise) = wrists(&mut p, &roots, &body, sigma)?;
    let mut prev = 0;
    let mut gap = 0;
    for i in valid.iter().copied().chain(std::iter::once(keys.len())) {
        gap = gap.max(i - prev);
        prev = i + 1;
    }
    let visibility = |j: usize| {
        valid
            .iter()
            .map(|&i| obs[i][j][5] + obs[i][j + 1][5])
            .sum::<f64>()
            / (valid.len() * 2) as f64
    };
    let round = |v: f64| (v * 10000.).round_ties_even() / 10000.;
    Ok((
        p,
        json!({"max_clearance_shift_m":round(shift),"sample_count":keys.len(),"observed":valid.len(),"coverage":round(valid.len()as f64/keys.len()as f64),"longest_missed_run":gap,"hand_visibility":round(visibility(15)),"foot_visibility":round(visibility(27)),"wrist_span_raw_m":round(span),"hand_rise_m":round(rise)}),
    ))
}
