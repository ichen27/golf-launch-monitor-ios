//! Signed quantities for the historical Y-up swing viewer. The direction
//! toward the target is positive X. The display plane is fixed at contact.
use super::{Value, V};
use std::collections::BTreeMap;
pub mod audit;
pub mod dynamics;
mod export;
pub use export::{hand_frame, run, sample};

pub fn phases(events: &Value, n: usize) -> Result<[usize; 10], String> {
    if events.as_object().is_none_or(|o| o.len() != 10) {
        return Err("Expected P1 to P10".into());
    }
    let keys = std::array::from_fn(|i| {
        events[format!("P{}", i + 1)].as_u64().unwrap_or(u64::MAX) as usize
    });
    if keys.iter().any(|&k| k >= n) || keys.windows(2).any(|v| v[0] >= v[1]) {
        return Err("Expected ten increasing integer keys inside the clip".into());
    }
    Ok(keys)
}
pub fn unit(v: V) -> Result<V, String> {
    if !v.is_finite() || v.length() < 1e-7 {
        return Err("Undefined angle".into());
    }
    Ok(v.normalize())
}
#[derive(serde::Serialize)]
pub struct Guide {
    pub angle: f64,
    pub normal: [f64; 3],
    pub origin: [f64; 3],
    pub series: BTreeMap<&'static str, Vec<f64>>,
}
pub fn measures(
    joints: &[[V; 21]],
    shaft: &[V],
    head: &[V],
    start: usize,
    impact: usize,
) -> Result<Guide, String> {
    if shaft.len() != joints.len()
        || head.len() != joints.len()
        || start >= joints.len()
        || impact >= joints.len()
        || joints.iter().flatten().chain(head).any(|p| !p.is_finite())
    {
        return Err("mismatched or invalid motion channels".into());
    }
    let turn = |i: usize, j: usize| -> Result<Vec<f64>, String> {
        let mut yaw: Vec<f64> = vec![];
        let mut offset = 0.;
        let mut previous = None;
        for pose in joints {
            let v = pose[i] - pose[j];
            if v.x.hypot(v.z) < 1e-7 {
                return Err("Degenerate horizontal span".into());
            }
            let a = (-v.z).atan2(v.x);
            if let Some(last) = previous {
                let delta: f64 = a - last;
                if delta.abs() > std::f64::consts::PI {
                    offset -= delta.signum() * std::f64::consts::TAU;
                }
            }
            yaw.push(a + offset);
            previous = Some(a);
        }
        let origin = yaw[start];
        Ok(yaw.into_iter().map(|t| (t - origin).to_degrees()).collect())
    };
    let bend = |i: usize| -> Result<Vec<f64>, String> {
        joints
            .iter()
            .map(|j| {
                let u = unit(j[i + 1] - j[i])?;
                let v = unit(j[i + 2] - j[i + 1])?;
                Ok(u.dot(v).clamp(-1., 1.).acos().to_degrees())
            })
            .collect()
    };
    let axis = shaft[impact];
    if axis.y <= 0. || axis.z >= 0. {
        return Err("Expected a right-handed grip above and inside the head".into());
    }
    let angle = axis.y.atan2(-axis.z);
    let normal = V::new(0., angle.cos(), angle.sin());
    let series = BTreeMap::from([
        ("pelvis_deg", turn(13, 17)?),
        ("shoulders_deg", turn(6, 10)?),
        (
            "spine_deg",
            joints
                .iter()
                .map(|j| {
                    let s = (j[6] + j[10]) * 0.5 - j[0];
                    s.z.atan2(s.y).to_degrees()
                })
                .collect(),
        ),
        ("lead_deg", bend(6)?),
        ("trail_deg", bend(10)?),
        (
            "shaft_deg",
            shaft
                .iter()
                .map(|&v| Ok(unit(v)?.y.abs().clamp(0., 1.).asin().to_degrees()))
                .collect::<Result<Vec<_>, String>>()?,
        ),
        (
            "plane_cm",
            head.iter()
                .map(|&p| 100. * (p - head[impact]).dot(normal))
                .collect(),
        ),
        (
            "shift_cm",
            joints
                .iter()
                .map(|j| 100. * (j[0].x - joints[start][0].x))
                .collect(),
        ),
    ]);
    Ok(Guide {
        angle: angle.to_degrees(),
        normal: normal.to_array(),
        origin: head[impact].to_array(),
        series,
    })
}
