//! Dated Ultra Wide Lead only. This takes the approved older motion plans
//! through the same native Kit batch protocol as the three-view sweep.
use super::*;
use crate::{
    impact::contact::random::Rng,
    venue::{
        flight_study::optics::{Camera, REST},
        ultrawide::{self, audit},
    },
};
use glam::DMat3;
use std::ops::Range;
const PAINT: [[f64; 3]; 6] = [
    [0.96, 0.96, 0.96],
    [0.97, 0.86, 0.015],
    [0.49, 0.96, 0.014],
    [1., 0.245, 0.008],
    [0.97, 0.09, 0.32],
    [0.33, 0.77, 0.97],
];
const PROBE: [i32; 8] = [-12, -4, -1, 0, 2, 6, 12, 22];
fn face_table() -> Result<Value> {
    use sha2::{Digest, Sha256};
    let raw = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../vision/lead-faces.json"
    ));
    if format!("{:x}", Sha256::digest(raw)) != check::LEAD_FACE_HASH {
        return Err("unexpected club face reference".into());
    }
    Ok(serde_json::from_slice(raw)?)
}
pub fn batches(
    signature: &str,
    indices: Option<&str>,
    start: usize,
    size: Option<usize>,
    groups: usize,
) -> Result<Vec<Range<usize>>> {
    let base = check::Collection::Lead
        .offset(signature)
        .ok_or("unexpected trajectory package")? as usize;
    let blocks = if let Some(value) = indices {
        if start != 0 || size.is_some_and(|v| v != 1) || groups != 1 {
            return Err("use indices alone or contiguous groups".into());
        }
        let text = value.trim();
        let data = if text.starts_with('[') {
            text.to_string()
        } else {
            format!("[{text}]")
        };
        let ids: Vec<usize> = serde_json::from_str(&data)?;
        if ids.is_empty()
            || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
            || ids.iter().any(|&i| i >= base + 10000)
        {
            return Err("expected distinct integer package indices".into());
        }
        ids.into_iter().map(|i| i..i + 1).collect::<Vec<_>>()
    } else {
        let n = size.unwrap_or(2);
        if n == 0
            || groups == 0
            || n.checked_mul(groups).is_none_or(|v| v > 10000)
            || start >= base + 10000
        {
            return Err("invalid batch size or group count".into());
        }
        (0..groups)
            .map(|i| start + i * n..start + (i + 1) * n)
            .collect::<Vec<_>>()
    };
    if blocks
        .iter()
        .any(|r| r.start < base || r.end > base + 10000)
    {
        return Err("camera seed outside this package".into());
    }
    Ok(blocks)
}
fn camera(rng: &mut Rng, tee: f64) -> Result<Value> {
    let mut draw = |lo: f64, hi: f64| lo + (hi - lo) * rng.uniform();
    for _ in 0..400 {
        let eye = V::new(draw(0.05, 0.43), draw(0.80, 1.50), draw(0.72, 1.43));
        let [az, pitch, roll] = [draw(0., 42.), draw(33., 66.), draw(-5., 5.)].map(f64::to_radians);
        let right = V::new(az.cos(), az.sin(), 0.);
        let forward = V::new(
            az.sin() * pitch.cos(),
            -az.cos() * pitch.cos(),
            -pitch.sin(),
        );
        let up = forward.cross(right);
        let m = DMat3::from_cols(
            right * roll.cos() + up * roll.sin(),
            up * roll.cos() - right * roll.sin(),
            forward,
        );
        let trial = Camera {
            eye,
            matrix: m.transpose(),
            focal: audit::FOCAL,
        };
        let p = trial.project(REST + tee * V::Z);
        if (240.0..=420.).contains(&p.pixel.x)
            && (200.0..=365.).contains(&p.pixel.y)
            && (7.0..=16.).contains(&(p.radius * 2.))
        {
            return Ok(
                json!({"width":960,"height":540,"cx":479.5,"cy":269.5,"focal":audit::FOCAL,"eye":eye.to_array(),"matrix":m.to_cols_array_2d(),
                "horizontal_fov_deg":audit::HORIZONTAL_FOV,"pitch_deg":pitch.to_degrees(),"roll_deg":roll.to_degrees()}),
            );
        }
    }
    Err("address outside the Lead guide".into())
}
fn motion<'a>(venue: &str, i: usize, vi: usize, rows: &'a [Value]) -> Result<&'a Value> {
    let mut pools = Vec::<Vec<&Value>>::new();
    for row in rows {
        if !list(&row["venues"])?.iter().any(|v| v == venue) {
            continue;
        }
        if let Some(group) = pools.iter_mut().find(|g| g[0]["club"] == row["club"]) {
            group.push(row);
        } else {
            pools.push(vec![row]);
        }
    }
    let n = pools.iter().map(Vec::len).sum::<usize>();
    if n == 0 {
        return Err("no valid motions for venue".into());
    }
    let mut rng = Rng::from_words([vi as u32, u32::try_from(i / n)?, 2513, 0]);
    for group in &mut pools {
        *group = rng
            .permutation(group.len())
            .into_iter()
            .map(|k| group[k])
            .collect();
    }
    let mut offset = i % n;
    for j in 0..pools.iter().map(Vec::len).max().unwrap_or(0) {
        let active = pools.iter().filter_map(|g| g.get(j)).collect::<Vec<_>>();
        let order = rng.permutation(active.len());
        if offset < order.len() {
            return Ok(active[order[offset]]);
        }
        offset -= order.len();
    }
    Err("missing motion slot".into())
}
pub fn scenario(venue: &str, index: usize, rows: &[Value], dense: bool) -> Result<Value> {
    let vi = VENUES
        .iter()
        .position(|&v| v == venue)
        .ok_or("invalid venue")?;
    let row = motion(venue, index, vi, rows)?;
    let tee = number(&row["tee_m"])?;
    let seed = u32::try_from(index)?
        .checked_mul(4)
        .ok_or("index overflow")?
        + vi as u32;
    let mut rng = Rng::from_words([seed, 912224, 0, 0]);
    let light = (index + vi) % 5;
    let level = super::scenario::LIGHTS[light].1 * (0.88 + (1.15 - 0.88) * rng.uniform());
    let noise = (0.45 + (1.55 - 0.45) * rng.uniform()) * 3.0f64.min(1. / level.sqrt());
    let exposure: f64 = [0.25, 0.5, 0.5, 0.5, 1., 2., 3.5][rng.index(7)] / 1000.;
    let readout = [0., 0.8, 1.8, 3., 3., 3., 3.5][rng.index(7)] / 1000.;
    let color = if index == 0 || rng.uniform() < 0.4 {
        0
    } else {
        rng.index(PAINT.len())
    };
    let step = if dense {
        exposure.min(0.00025)
    } else {
        exposure
    };
    let taps = (((readout + exposure) / step).ceil() as usize).max(3);
    let mut spec = json!({"id":row["id"],"club":row["club"],"venue":venue,"tee_m":tee,"seed":seed,"view":"lead","split":ultrawide::split(row)?,
        "light":audit::LEVELS[light],"level":level,"read_noise":noise,"shot_noise":0.018*noise,"exposure_s":exposure,"readout_s":readout,
        "shutter_samples":taps,"stationary":(index+2*vi)%11==8,"ball_color":audit::COLORS[color]});
    spec["outfit"] = json!(rng.index(OUTFITS.len()));
    spec["clutter"] = json!(rng.index(4));
    spec["impact_tick"] = json!(-0.45 + 0.9 * rng.uniform());
    spec["camera"] = camera(&mut rng, tee)?;
    Ok(spec)
}

/// Solve the rolling exposure midpoint for a single moving material point.
pub fn at_row(
    camera: &Camera,
    tick: f64,
    readout: f64,
    position: impl Fn(f64) -> Result<V>,
) -> Result<(V, [f64; 3], f64)> {
    let mut mid = tick;
    for _ in 0..12 {
        let xyz = position(mid)?;
        if (camera.matrix * (xyz - camera.eye)).z <= 0. {
            return Ok((xyz, [-10000.; 3], mid));
        }
        let p = camera.project(xyz);
        let row = ((p.pixel.y + 0.5) / 540.).clamp(0., 1.);
        let t = tick + 240. * readout * (row - 0.5);
        if (t - mid).abs() < 1e-6 {
            return Ok((xyz, [p.pixel.x, p.pixel.y, p.radius * 2.], mid));
        }
        mid = t;
    }
    Err("nonconvergent rolling shutter projection".into())
}
fn annotations(
    package: &Path,
    clip: &Value,
    motion: &Motion,
    anchor: V,
    ticks: &[i32],
) -> Result<Value> {
    let id = string(&clip["id"])?;
    let camera = Camera::read(&clip["camera"])?;
    let gear = tool::Tool::load(&package.join(format!("Variants/{id}.usdc")))?;
    let face = crate::venue::point(&face_table()?[string(&clip["club"])?])?;
    let stationary = clip["stationary"] == true;
    let hit = 324. - number(&clip["impact_tick"])?;
    let readout = number(&clip["readout_s"])?;
    let tee = number(&clip["tee_m"])?;
    let mut ball = Vec::new();
    let mut club = Vec::new();
    let mut bp = Vec::new();
    let mut cp = Vec::new();
    let mut bt = Vec::new();
    let mut ct = Vec::new();
    for &t in ticks {
        let (p, xy, mid) = at_row(&camera, t as f64, readout, |time| {
            Ok(motion.center(if stationary { 324. } else { hit + time }) + tee * V::Z)
        })?;
        ball.push(p.to_array());
        bp.push(xy);
        bt.push(mid);
        let (p, xy, mid) = at_row(&camera, t as f64, readout, |time| {
            let local = gear.at(hit + time)?.transform_point3(face)
                - if stationary { V::Z * 0.21 } else { V::ZERO };
            let world = V::new(local.x, -local.z, local.y);
            Ok((world - anchor) * V::new(1., -1., 1.) + REST)
        })?;
        club.push(p.to_array());
        cp.push([xy[0], xy[1]]);
        ct.push(mid);
    }
    Ok(
        json!({"centers_m":ball,"ball_px":bp,"ball_row_ticks":bt,"club_m":club,"club_px":cp,"club_row_ticks":ct}),
    )
}
pub fn chroma(rgb: &[[u8; 3]], width: usize) -> Result<Vec<u8>> {
    if width == 0
        || !width.is_multiple_of(2)
        || width
            .checked_mul(2)
            .is_none_or(|n| !rgb.len().is_multiple_of(n))
    {
        return Err("expected even RGB raster".into());
    }
    let mut out = Vec::with_capacity(rgb.len() / 2);
    for pair in rgb.chunks(width * 2) {
        for i in (0..width).step_by(2) {
            let [r, g, b] = std::array::from_fn(|j| {
                [i, i + 1, i + width, i + width + 1]
                    .into_iter()
                    .map(|k| pair[k][j] as f32)
                    .sum::<f32>()
                    * 0.25
            });
            for n in [
                -0.168736 * r - 0.331264 * g + 0.5 * b,
                0.5 * r - 0.418688 * g - 0.081312 * b,
            ] {
                out.push((128. + n).round_ties_even().clamp(0., 255.) as u8);
            }
        }
    }
    Ok(out)
}
mod capture;
pub use capture::run;
#[cfg(test)]
mod tests;
