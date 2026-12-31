//! Five full-pose checks include the two hand meshes in the equipment
//! transform and deform the ten clothing meshes before taking extrema.
use super::*;
use crate::motion::{fk, read_body_range};
pub(super) fn sample(stage: &Path, gear: &[DMat4]) -> Result<Value> {
    let source = usdcat(stage, Some("/PlayerIron"))?;
    let nodes = prims(&source)?;
    let mount = nodes
        .iter()
        .find(|p| p.path == "/PlayerIron")
        .ok_or("missing actor")?
        .transform()?;
    let links = nodes
        .iter()
        .find(|p| p.kind == "Skeleton")
        .ok_or("missing skeleton")?;
    let bindings = vector::<336>(links.get("bindTransforms")?)?;
    let bind: [DMat4; 21] =
        std::array::from_fn(|k| DMat4::from_cols_slice(&bindings[k * 16..k * 16 + 16]).inverse());
    let body = read_body_range(&source, 0, 593)?;
    let mut result = json!({});
    for mesh in nodes.iter().filter(|p| p.kind == "Mesh") {
        let name = mesh.path.rsplit('/').next().ok_or("missing mesh name")?;
        let (points, _) = mesh.shape()?;
        let weights = if mesh.path.starts_with("/PlayerIron/Equipment/") {
            None
        } else {
            Some(mesh.skin(points.len())?)
        };
        for tick in [4, 251, 324, 450, 592] {
            let mut lo = V::splat(f64::INFINITY);
            let mut hi = V::splat(f64::NEG_INFINITY);
            let joints = fk(&body[tick]);
            let transforms: [DMat4; 21] = std::array::from_fn(|i| {
                DMat4::from_rotation_translation(joints[i].q, joints[i].p) * bind[i]
            });
            for (i, &point) in points.iter().enumerate() {
                let p = V::from(point.map(f64::from));
                let q = if let Some(w) = &weights {
                    let b = &w[i];
                    transforms[b.ids[0]].transform_point3(p) * b.weights[0]
                        + transforms[b.ids[1]].transform_point3(p) * b.weights[1]
                } else {
                    gear[tick].transform_point3(p)
                };
                let p = mount.transform_point3(q);
                lo = lo.min(p);
                hi = hi.max(p);
            }
            if !lo.is_finite() || !hi.is_finite() {
                return Err("invalid mesh bounds".into());
            }
            result[tick.to_string()][name] = json!([lo.to_array(), hi.to_array()]);
        }
    }
    for row in object(&result)?.values() {
        if object(row)?.len() != 27 {
            return Err("incomplete pose bounds".into());
        }
    }
    Ok(result)
}
#[cfg(test)]
pub(super) fn compare(a: &Value, b: &Value) -> Result<f64> {
    let mut peak = 0_f64;
    for (tick, row) in object(a)? {
        for (name, data) in object(row)? {
            let computed: [[f64; 3]; 2] = serde_json::from_value(data.clone())?;
            let original: [[f64; 3]; 2] = serde_json::from_value(b[tick][name].clone())?;
            for (p, q) in computed.as_flattened().iter().zip(original.as_flattened()) {
                peak = peak.max((p - q).abs());
            }
        }
    }
    Ok(peak)
}
