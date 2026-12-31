//! The optional finger test may articulate links but cannot move the wrists
//! relative to the paired club or change any link length.
use super::*;
use std::collections::BTreeSet;

fn coords(value: &Value) -> Result<Vec<V>> {
    let rows: Vec<[f64; 3]> = serde_json::from_value(value.clone())?;
    if rows.len() != 50 || rows.iter().flatten().any(|v| !v.is_finite()) {
        return Err("expected two 25-joint hand frames".into());
    }
    Ok(rows.into_iter().map(V::from_array).collect())
}

pub fn hand_frame(frame: &Value, matrices: &[DMat4], wrists: &[[V; 2]]) -> Result<Value> {
    let names: Vec<String> = serde_json::from_value(frame["names"].clone())?;
    let parents: Vec<i64> = serde_json::from_value(frame["parents"].clone())?;
    let roles: Vec<String> = serde_json::from_value(frame["role"].clone())?;
    let radii: Vec<f64> = serde_json::from_value(frame["radius_m"].clone())?;
    let xyz = coords(&frame["xyz_m"])?;
    if [names.len(), parents.len(), roles.len(), radii.len()] != [50; 4]
        || names.iter().any(String::is_empty)
        || names.iter().collect::<BTreeSet<_>>().len() != 50
        || radii.iter().any(|r| !r.is_finite() || *r <= 0.)
        || matrices.len() != wrists.len()
        || matrices.is_empty()
    {
        return Err("invalid hand metadata".into());
    }
    let mut children = Vec::new();
    let mut lengths = Vec::new();
    let mut links = Vec::new();
    for (i, &parent) in parents.iter().enumerate() {
        let base = (i / 25) * 25;
        if i == base {
            if roles[i] != "wrist"
                || parent != -1
                || roles[i..i + 25]
                    .iter()
                    .filter(|r| r.as_str() == "tip")
                    .count()
                    != 5
            {
                return Err("each hand needs one root and five tips".into());
            }
            for (m, w) in matrices.iter().zip(wrists) {
                if m.transform_point3(xyz[i]).distance(w[i / 25]) > 5e-5 {
                    return Err("hand root disconnected from animated wrist".into());
                }
            }
        } else {
            if parent < base as i64 || parent >= i as i64 {
                return Err("invalid hand hierarchy".into());
            }
            let offset = xyz[i] - xyz[parent as usize];
            if offset.length() < 1e-6 {
                return Err("coincident hand landmarks".into());
            }
            children.push(i);
            lengths.push(offset.length());
            links.push(offset.normalize().to_array());
        }
    }
    let mut out = json!({"child":children,"length_m":lengths,"unit_vector":links,"names":names,"parents":parents,"role":roles,"xyz_m":frame["xyz_m"],"radius_m":radii});
    if let Some(open) = frame.get("open_xyz_m") {
        let track = open
            .as_array()
            .filter(|a| a.len() == 31)
            .ok_or("expected 31 finger test frames")?;
        for (t, item) in track.iter().enumerate() {
            let sample = coords(item)?;
            for (i, p) in sample.iter().enumerate() {
                if (t == 0 || i % 25 == 0) && !p.abs_diff_eq(xyz[i], 1e-6) {
                    return Err("finger test must start closed and keep wrist origins fixed".into());
                }
            }
            for (&child, &length) in children.iter().zip(&lengths) {
                if (sample[child].distance(sample[parents[child] as usize]) - length).abs() > 1e-5 {
                    return Err("finger test changes a link length".into());
                }
            }
        }
        out["open_xyz_m"] = open.clone();
    }
    Ok(out)
}
