//! Rigid wrist sockets and regularized club fitting. Ray residuals measure
//! agreement with annotations, not accuracy against measured face angles.
use super::*;
use rig::{gaussian, LOWER, UPPER};
use std::{array::from_fn, f64::consts::TAU};
pub(crate) mod reference;
pub use reference::{fit_rays, ray_error, reference, Prior};
#[derive(Clone, Copy, Default)]
pub struct Settings<'a> {
    pub top: usize,
    pub hit: usize,
    pub fps: f64,
    pub club: &'a str,
    pub lefty: bool,
    pub events: Option<[usize; 4]>,
    pub review_keys: &'a [usize],
    pub recheck_keys: &'a [usize],
    pub detail_keys: &'a [usize],
    pub detail_asset: Option<&'a Path>,
    pub smooth: f64,
    pub elbow_smooth: f64,
    pub address_backoff_mm: f64,
}
impl Settings<'_> {
    pub fn sign(&self) -> f64 {
        if self.lefty {
            -1.
        } else {
            1.
        }
    }
}

pub struct Solution {
    pub body: Vec<Body>,
    pub world: Vec<World>,
    pub center: Vec<V>,
    pub axes: Vec<M>,
    pub stats: Value,
}
mod clearance;
mod grip;
mod path;
mod sampling;
fn bell(v: f64) -> f64 {
    (-0.5 * v * v).exp()
}
fn height(head: &[V], m: M) -> f64 {
    let up = m.transpose().y_axis;
    head.iter()
        .map(|v| up.dot(*v))
        .fold(f64::INFINITY, f64::min)
}
pub(crate) fn axes(direction: V, perpendicular: V, roll: f64) -> Result<M> {
    let z = -unit(direction)?;
    let x = unit(perpendicular - perpendicular.dot(z) * z)?;
    let (s, c) = roll.sin_cos();
    let front = c * x + s * z.cross(x);
    Ok(M::from_cols(front, z.cross(front), z))
}
fn align(
    cfg: &Settings<'_>,
    prior: &Prior,
    view: &Value,
    rays: &[Value],
    hands: &[V],
    body: &[Body],
) -> Result<(Vec<M>, usize)> {
    let n = hands.len();
    let start = prior.start;
    let hit = cfg.hit;
    let (mut shaft, used, mut across) = fit_rays(&prior.shaft, view, rays, &prior.across, hit)?;
    let mut lie = assets::spec(cfg.club)?.lie_deg.to_radians();
    let tilt = (-shaft[0].y).atan2(shaft[0].z);
    if vector(&view["toward"])?.x.abs() > 0.76
        && rays
            .iter()
            .any(|r| number(&r["key"]).is_ok_and(|x| x <= start))
    {
        lie = tilt.clamp(lie - 0.135, lie + 0.08);
    }
    let tee = V::new(0., -lie.sin(), lie.cos());
    for i in 0..n {
        let idle = (1. - (i as f64 - start).max(0.) / (0.07 * cfg.fps).max(1.)).clamp(0., 1.);
        let strike = bell((i as f64 - hit as f64) / (0.085 * (hit - cfg.top) as f64));
        let blend = idle.max(strike);
        let lateral = shaft[i].x.clamp(-0.195, 0.14);
        let posed = tee * (1. - lateral * lateral).sqrt() + lateral * V::X;
        shaft[i] = unit(shaft[i].lerp(posed, blend))?;
        across[i] = across[i].lerp(cfg.sign() * V::X, blend);
    }
    path::depth(&mut shaft, &mut across, hands, body, view, rays, prior, hit)?;
    let mut axes = vec![];
    for i in 0..n {
        axes.push(self::axes(shaft[i], across[i], prior.roll[i])?);
    }
    if cfg.smooth > 0. {
        axes = refine::fit_spans(&axes, view, rays, prior.length, hit, start as usize)?;
    }
    for _ in 0..4 {
        let mut adjust = vec![V::ZERO; n];
        for (i, pair) in axes.windows(2).enumerate() {
            let a = rotvec(pair[0] * pair[1].transpose());
            let delta = a * (1. - 83_f64.to_radians() / a.length().max(1e-9)).max(0.);
            adjust[i] += delta;
            adjust[i + 1] -= delta;
        }
        adjust[hit] = V::ZERO;
        for (axis, delta) in axes.iter_mut().zip(adjust) {
            *axis = M::from_quat(Q::from_scaled_axis(-0.52 * delta)) * *axis;
        }
    }
    Ok((axes, used))
}
fn align_hands(center: &mut [V], view: &Value, rays: &[Value]) -> Result<()> {
    let right = vector(&view["right"])?;
    let down = -vector(&view["up"])?;
    let scale = number(&view["scale"])?;
    if scale <= 0. {
        return Err("camera scale must be positive".into());
    }
    let mut shift = vec![V::ZERO; center.len()];
    let mut support = vec![0_f64; center.len()];
    for ray in rays.iter().filter(|r| r["source"] == "manual") {
        let k = index(&ray["key"])?;
        let pixel = P::new(number(&ray["hand_x"])?, number(&ray["hand_y"])?);
        let target = (pixel - point(&view["center"])?) / scale;
        let diff =
            right * (target.x - center[k].dot(right)) + down * (target.y - center[k].dot(down));
        for i in 0..center.len() {
            let w = bell((i as f64 - k as f64) / 2.5);
            shift[i] += w * diff.clamp_length_max(0.18);
            support[i] += w;
        }
    }
    for (i, v) in center.iter_mut().enumerate() {
        *v += shift[i] * 0.86 / support[i].max(1.);
    }
    Ok(())
}
pub fn solve(
    body: &[Body],
    world: &[World],
    cfg: &Settings<'_>,
    camera: &Value,
    rays: &[Value],
    head: &[V],
) -> Result<Solution> {
    if !(0.0..=4.).contains(&cfg.smooth)
        || !(0.0..=4.).contains(&cfg.elbow_smooth)
        || !(0.0..=60.).contains(&cfg.address_backoff_mm)
    {
        return Err("smoothing or address backoff out of range".into());
    }
    if head.is_empty()
        || body.len() != world.len()
        || head.iter().any(|v| !v.is_finite())
        || body.iter().flatten().any(|v| !v.is_finite())
        || world.iter().flatten().any(|v| !v.is_finite())
    {
        return Err("invalid head geometry or rig inputs".into());
    }
    let n = body.len();
    let hit = cfg.hit;
    let hands: Vec<_> = body.iter().map(|x| 0.5 * (x[8] + x[12])).collect();
    let prior = reference(cfg, &hands)?;
    let (mut axes, used) = align(cfg, &prior, camera, rays, &hands, body)?;
    let offsets = assets::wrist_offsets(cfg.lefty);
    let mean = 0.5 * (offsets[0] + offsets[1]);
    let mut center: Vec<_> = (0..n).map(|i| hands[i] - axes[i] * mean).collect();
    align_hands(&mut center, camera, rays)?;
    path::roll(&mut axes, body, &center, cfg, prior.start);
    let fixed: Vec<_> = (0..n)
        .map(|i| i as f64 <= prior.start || i == hit)
        .collect();
    if cfg.smooth > 0. {
        axes = refine::smooth_twist(&axes, &fixed, cfg.smooth * 3.)?;
    }
    let (shifted, drop) = grip::adjust(&mut center, &axes, body, world, head, &prior, cfg, &fixed)?;
    let mut world = world.to_vec();
    grip::articulate(body, &shifted, &mut world, &center, &axes, cfg)?;
    let positions = |w: &[World]| -> Vec<Body> {
        w.iter()
            .zip(&shifted)
            .map(|(r, p)| rig::positions(p[0], r))
            .collect()
    };
    let mut motion = Solution {
        body: positions(&world),
        world,
        center,
        axes,
        stats: Value::Null,
    };
    clearance::repair(&mut motion, head, prior.length, cfg)?;
    motion.body = positions(&motion.world);
    let mut gap = 0_f64;
    let mut movement = 0_f64;
    let mut face = vec![];
    let mut ground = vec![];
    let sweet = assets::sweet_spot(cfg.club, cfg.lefty)?;
    for (i, p) in motion.body.iter().enumerate() {
        let c = motion.center[i];
        let a = motion.axes[i];
        for (j, d) in [8, 12].into_iter().zip(offsets) {
            gap = gap.max(p[j].distance(c + a * d));
        }
        movement = movement.max(hands[i].distance(0.5 * (p[8] + p[12])));
        ground.push(c.y + height(head, a));
        face.push(c + a * sweet);
    }
    let shaft: Vec<_> = motion.axes.iter().map(|a| -a.z_axis).collect();
    let residual = |dirs: &[V]| -> Result<Value> {
        if rays.is_empty() {
            return Ok(Value::Null);
        }
        let values = ray_error(dirs, camera, rays)?
            .into_iter()
            .map(f64::abs)
            .collect();
        Ok(json!(percentile(values, 0.5)?))
    };
    let step = motion
        .axes
        .windows(2)
        .map(|v| rotvec(v[1] * v[0].transpose()).length())
        .fold(0., f64::max);
    let diff = face[hit] - face[0];
    motion.stats = json!({"ray_count":rays.len(),"rays_used":used,"marked_directions":rays.iter().filter(|r|r["source"]=="manual").count(),"impact_ray":rays.iter().any(|r|index(&r["key"])==Ok(hit)),
"prior_ray_median_deg":residual(&prior.shaft)?,"fitted_ray_median_deg":residual(&shaft)?,"max_grip_gap_mm":1000.*gap,"min_head_height_mm":1000.*ground.iter().copied().fold(f64::INFINITY,f64::min),"impact_sole_height_mm":1000.*ground[hit],"max_pelvis_drop_mm":1000.*drop,"max_hand_shift_mm":1000.*movement,"max_club_step_deg":step.to_degrees(),"setup_strike_offset_mm":1000.*diff.x.hypot(diff.z),"estimated_direction":cfg.sign()as i32});
    Ok(motion)
}

#[cfg(test)]
mod tests;
