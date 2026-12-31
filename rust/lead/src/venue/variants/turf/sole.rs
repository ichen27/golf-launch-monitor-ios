//! Reconstruct the deflected sole of the shared Y-up iron at 25 µs
//! intervals. The archived actor and player transforms together map
//! (x, y, z) to (x, -z, y) in the Z-up stage.
use super::*;
use crate::{
    local::geometry::{numbers, prims, Prim},
    pilot::tool::{channel, usdcat},
};
use glam::DQuat;
use std::collections::BTreeSet;

struct Sole {
    points: Vec<V>,
    start: V,
    track: Vec<(f64, V)>,
}
fn bracket<T>(track: &[(f64, T)], t: f64) -> Result<(usize, usize, f64)> {
    if track.is_empty() {
        return Err("empty equipment motion".into());
    }
    let end = track.partition_point(|(tick, _)| *tick < t);
    let a = end.saturating_sub(1);
    let b = end.min(track.len() - 1);
    let f = if a == b {
        0.
    } else {
        (t - track[a].0) / (track[b].0 - track[a].0)
    };
    if !(0.0..=1.).contains(&f) {
        return Err("invalid sole interpolation".into());
    }
    Ok((a, b, f))
}
fn checked<T>(track: &[(f64, T)]) -> Result<()> {
    if track.len() < 2
        || track.windows(2).any(|v| v[0].0 >= v[1].0)
        || track.iter().any(|v| !v.0.is_finite())
    {
        return Err("invalid equipment sample order".into());
    }
    Ok(())
}
impl Sole {
    fn read(mesh: &Prim<'_>) -> Result<Self> {
        let data = numbers::<f32>(mesh.get("points")?)?;
        let points = data
            .as_chunks::<3>()
            .0
            .iter()
            .copied()
            .map(|a| V::from_array(a.map(f64::from)))
            .collect::<Vec<_>>();
        let counts = numbers::<usize>(mesh.get("faceVertexCounts")?)?;
        let ids = numbers::<usize>(mesh.get("faceVertexIndices")?)?;
        if points.is_empty()
            || !data.len().is_multiple_of(3)
            || counts.iter().any(|&n| n < 3)
            || counts.iter().try_fold(0usize, |a, &b| a.checked_add(b)) != Some(ids.len())
            || ids.iter().any(|&i| i >= points.len())
            || points.iter().any(|p| !p.is_finite())
        {
            return Err("unsupported sole topology".into());
        }
        let mut edges = BTreeSet::new();
        let mut base = 0;
        for n in counts {
            let face = &ids[base..base + n];
            for (&i, &j) in face.iter().zip(face.iter().cycle().skip(1)) {
                edges.insert((i.min(j), i.max(j)));
            }
            base += n;
        }
        let mut dense = vec![];
        for (a, b) in edges {
            let (p, q) = (points[a], points[b]);
            let count = ((q - p).length() / 0.001).ceil().max(1.) as usize;
            if count > 2000 {
                return Err("invalid iron edge length".into());
            }
            for i in 0..=count {
                dense.push(p.lerp(q, i as f64 / count as f64));
            }
        }
        let mut track = vec![];
        if let Some(raw) = mesh.samples.get("points.timeSamples") {
            for row in raw.lines().map(str::trim).filter(|r| !r.is_empty()) {
                let (tick, values) = row.split_once(':').ok_or("unreadable tip sample")?;
                let (first, _) = values.split_once(')').ok_or("missing tip point")?;
                let value: [f32; 3] = numbers(first)?.try_into().map_err(|_| "bad tip point")?;
                track.push((tick.parse()?, V::from_array(value.map(f64::from))));
            }
            checked(&track)?;
        }
        Ok(Self {
            points: dense,
            track,
            start: points[0],
        })
    }
    fn shift(&self, tick: f64) -> Result<V> {
        if self.track.is_empty() {
            return Ok(V::ZERO);
        }
        let (a, b, f) = bracket(&self.track, tick)?;
        Ok((self.track[a].1.lerp(self.track[b].1, f).as_vec3() - self.start.as_vec3()).as_dvec3())
    }
}
pub fn sweep(
    swing: &Path,
    shot: &Value,
    rise: f64,
    control: bool,
) -> Result<(cut::Cut, Option<cut::Cut>)> {
    let raw = usdcat(swing, Some("/Equipment/Head"))?;
    let objects = prims(&raw)?;
    let lookup = |name: &str| {
        objects
            .iter()
            .find(|p| p.path == name)
            .ok_or_else(|| format!("missing {name}"))
    };
    let gear = lookup("/Equipment")?;
    if !gear
        .get("xformOpOrder")?
        .contains("\"xformOp:translate\", \"xformOp:orient\"")
    {
        return Err("unexpected iron transform".into());
    }
    let parts = [
        Sole::read(lookup("/Equipment/Head/Blade")?)?,
        Sole::read(lookup("/Equipment/Head/Rim")?)?,
    ];
    let p = channel::<3>(&raw, "translate")?;
    let q = channel::<4>(&raw, "orient")?;
    checked(&p)?;
    checked(&q)?;
    if p.len() != q.len() || p.iter().zip(&q).any(|(a, b)| a.0 != b.0) {
        return Err("mismatched equipment transforms".into());
    }
    let quat = |i: usize| {
        let [w, x, y, z] = q[i].1.map(|v| v as f32 as f64);
        DQuat::from_xyzw(x, y, z, w).normalize()
    };
    let ball = point(&shot["ball_m"])?;
    let origin = V::new(ball.x, 0., ball.z);
    let mut field = cut::Sweep::new(rise, 0.00065)?;
    let mut flat = control.then(|| cut::Sweep::new(0., 0.00065)).transpose()?;
    let hit = number(&shot["impact"])?;
    let fps = number(&shot["fps"])?;
    let mut points = vec![];
    for us in (-12000..=16000).step_by(25) {
        let t = us as f64 * 1e-6;
        let tick = hit + fps * t;
        let (a, b, f) = bracket(&p, tick)?;
        let rot = M::from_quat(quat(a).slerp(quat(b), f));
        let center = V::from_array(p[a].1).lerp(V::from_array(p[b].1), f) - origin;
        points.clear();
        for part in &parts {
            let shift = part.shift(tick)?;
            points.extend(part.points.iter().map(|&v| {
                let d = rot * (v + shift) + center;
                V::new(d.z, d.x, d.y)
            }));
        }
        field.observe(t, &points)?;
        if let Some(c) = flat.as_mut() {
            c.observe(t, &points)?;
        }
    }
    Ok((field.finish()?, flat.map(cut::Sweep::finish).transpose()?))
}
