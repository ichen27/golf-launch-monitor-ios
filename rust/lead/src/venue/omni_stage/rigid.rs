//! Interpolate the grip once and compose each fixed mount after rotation.
//! Linear interpolation of an entire matrix would shrink the rotating club.
use super::*;
use crate::venue::variants::grip::legacy;
use glam::DQuat;
fn normalize(m: DMat4) -> Result<(V, DQuat)> {
    let rotation = M::from_mat4(m);
    let q = DQuat::from_mat3(&rotation).normalize();
    let p = m.w_axis.truncate();
    if !m.is_finite()
        || !q.is_finite()
        || !m.abs_diff_eq(DMat4::from_rotation_translation(q, p), 1e-7)
    {
        return Err("invalid rigid transform".into());
    }
    Ok((p, q))
}
fn channel(frames: &[(f64, DMat4)], reference: &[(f64, DMat4)]) -> Result<String> {
    if frames.is_empty() || frames.len() != reference.len() {
        return Err("synchronized hand and club keys required".into());
    }
    let mount = reference[0].1.inverse() * frames[0].1;
    normalize(mount)?;
    let mut positions = String::new();
    let mut orientations = String::new();
    let mut previous = None;
    let mut last = f64::NEG_INFINITY;
    for (&(tick, m), &(time, r)) in frames.iter().zip(reference) {
        if !tick.is_finite() || tick <= last || tick != time {
            return Err("synchronized hand and club keys required".into());
        }
        if !(r.inverse() * m).abs_diff_eq(mount, 1e-7) {
            return Err("club mount moves relative to the grip".into());
        }
        let (p, mut q) = normalize(r)?;
        if previous.is_some_and(|last: DQuat| last.dot(q) < 0.) {
            q = -q;
        }
        writeln!(positions, "{tick}: {},", tuple(p.to_array())).unwrap();
        writeln!(
            orientations,
            "{tick}: ({}, {}, {}, {}),",
            q.w, q.x, q.y, q.z
        )
        .unwrap();
        last = tick;
        previous = Some(q);
    }
    Ok(format!("double3 xformOp:translate.timeSamples = {{\n{positions}}}\nquatd xformOp:orient.timeSamples = {{\n{orientations}}}\nmatrix4d xformOp:transform:mount = {}\nuniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:orient\", \"xformOp:transform:mount\"]\n",matrix(mount)))
}
fn hands(samples: &[(f64, Value)], length: f64) -> Result<Vec<(f64, DMat4)>> {
    samples
        .iter()
        .map(|(t, pose)| {
            let (p, m) = legacy::frame(pose, length).map_err(|e| e.to_string())?;
            Ok((
                *t,
                DMat4::from_translation(p) * DMat4::from_mat3(m.transpose()),
            ))
        })
        .collect()
}
pub(super) fn club(samples: &[(f64, Value)], length: f64, wood: bool) -> Result<[String; 3]> {
    let grip = hands(samples, length)?;
    let mut keys: [Vec<(f64, DMat4)>; 3] =
        std::array::from_fn(|_| Vec::with_capacity(samples.len()));
    for (tick, p) in samples {
        for (rows, m) in keys.iter_mut().zip(pose_transforms(p, wood)?) {
            rows.push((*tick, m));
        }
    }
    Ok([
        channel(&keys[0], &keys[0])?,
        channel(&keys[1], &grip)?,
        channel(&keys[2], &grip)?,
    ])
}
pub(crate) fn hand_motion(samples: &[(f64, Value)], length: f64) -> Result<String> {
    let grip = hands(samples, length)?;
    channel(&grip, &grip)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_rig_keeps_the_grip_mount() -> dimple_ios_tools::Result<()> {
        use crate::venue::omni_stage::{library, scenes};
        use std::path::Path;
        let (Ok(arc), Ok(capture)) = (std::env::var("ARC_LAB_ROOT"), std::env::var("IMC_MANIFEST"))
        else {
            return Ok(());
        };
        let (plan, swing) =
            library::pilot(&scenes::events()?, Path::new(&arc), Path::new(&capture))?;
        let mut keys = Vec::new();
        for tick in (0..=720).filter(|k| k % 4 == 0 || (420..=444).contains(k)) {
            let v = swing.sample((tick - 432) as f64 / 240., &plan["scene"]["golfer"])?;
            keys.push((tick as f64, v));
        }
        assert_eq!(keys.len(), 199);
        let length = plan["length"].as_f64().ok_or("missing fitted length")?;
        let [_, head, shaft] = club(&keys, length, false)?;
        let hand = hand_motion(&keys, length)?;
        let body = |s: String| s.split("matrix4d").next().unwrap().to_owned();
        let shared = body(hand);
        assert_eq!(body(head), shared);
        assert_eq!(body(shaft), shared);
        Ok(())
    }
    #[test]
    fn rotating_grip_and_fixed_mount() -> Result<()> {
        let a = DMat4::from_rotation_y(10_f64.to_radians());
        let b = DMat4::from_rotation_y(100_f64.to_radians());
        assert!(((a + b) * 0.5).determinant() < 0.6);
        let reference = [(0., a), (4., b)];
        for z in [0., -0.82, -0.87] {
            let mount = DMat4::from_translation(V::Z * z);
            let mut keys = reference.map(|(t, r)| (t, r * mount));
            let layer = channel(&keys, &reference)?;
            assert!(layer.contains("quatd xformOp:orient.timeSamples"));
            for i in 0..=16 {
                let q = normalize(a)?.1.slerp(normalize(b)?.1, i as f64 / 16.);
                let grip = DMat4::from_quat(q);
                let m = grip * mount;
                assert!((m.determinant() - 1.).abs() < 1e-12);
                assert!((grip.inverse() * m).abs_diff_eq(mount, 1e-10));
                if i == 16 {
                    assert!(m.abs_diff_eq(keys[1].1, 1e-12));
                }
            }
            keys[1].1.w_axis.z += 0.001;
            assert!(channel(&keys, &reference).is_err());
            assert!(channel(&keys[..1], &reference).is_err());
        }
        Ok(())
    }
}
