//! Recover the original 20-sample ellipse strips from ten-micrometre
//! sections. Each strip owns its material and is independent at the seam.
use super::*;
use crate::venue::variants::grip::legacy::MIRROR;
use std::{array::from_fn, f64::consts::TAU};

pub const LENGTHS: [usize; 41] = [
    4, 2, 10, 3, 8, 12, 12, 12, 12, 12, 12, 12, 12, 7, 8, 12, 12, 12, 12, 12, 12, 8, 7, 7, 12, 8,
    12, 12, 7, 8, 12, 12, 12, 12, 12, 12, 8, 7, 7, 12, 8,
];
pub const MATERIALS: [&str; 41] = [
    "Trousers", "Belt", "Shirt", "Collar", "Skin", "Skin", "Skin", "Hair", "Cap", "Trim", "Trim",
    "Skin", "Eyes", "Trousers", "Trousers", "Sole", "Shoe", "ShoeTrim", "Laces", "Laces", "Laces",
    "Skin", "Shirt", "Skin", "Glove", "Glove", "Skin", "Eyes", "Trousers", "Trousers", "Sole",
    "Shoe", "ShoeTrim", "Laces", "Laces", "Laces", "Skin", "Shirt", "Skin", "Skin", "Belt",
];
pub type Ring = [V; 20];
pub type Strips = Vec<Vec<Ring>>;
pub fn angle(i: usize) -> f64 {
    i as f64 * TAU / 20.
}
pub fn center(row: &Ring) -> V {
    row.iter().sum::<V>() / 20.
}
pub fn mean(part: &[Ring]) -> V {
    part.iter().map(center).sum::<V>() / part.len() as f64
}

pub fn endpoints() -> [usize; 41] {
    let mut k = 0;
    LENGTHS.map(|v| {
        k += v;
        k - 1
    })
}
pub fn color(style: &Value, key: &str) -> Result<V> {
    let c = point(&style[key])?;
    if !c.is_finite() || c.min_element() < 0. || c.max_element() > 1. {
        return Err(format!("invalid golfer color {key}").into());
    }
    Ok(c)
}
pub fn sample(vertices: &[Ring], ends: &[usize], style: &Value) -> Result<Value> {
    color(style, "shirt")?;
    if ends.len() != MATERIALS.len()
        || ends.windows(2).any(|s| s[1] <= s[0])
        || ends.last().and_then(|v| v.checked_add(1)) != Some(vertices.len())
        || vertices.iter().flatten().any(|v| !v.is_finite())
    {
        return Err("unrecognized whole-swing topology".into());
    }
    let mut rings = vertices
        .iter()
        .map(|row| {
            [
                (row[0] + row[10]) / 2.,
                (row[0] - row[10]) / 2.,
                (row[5] - row[15]) / 2.,
            ]
        })
        .collect::<Vec<_>>();
    for k in [15, 30] {
        let start = ends[k - 1] + 1;
        let ground = vertices[start..=ends[k]]
            .iter()
            .flatten()
            .map(|p| p.z)
            .fold(f64::INFINITY, f64::min);
        for ring in &mut rings[start..=ends[k + 5]] {
            ring[0].z -= ground;
        }
    }
    let coeff = rings
        .iter()
        .map(|r| from_fn::<_, 9, _>(|i| (r[i / 3][i % 3] * 1e5).round_ties_even() as i32))
        .collect::<Vec<_>>();
    Ok(serde_json::json!({"ends":ends,"rings":coeff}))
}
pub fn surface(value: &Value, ends: &[usize]) -> Result<Strips> {
    let provided: Vec<usize> = serde_json::from_value(value["ends"].clone())?;
    let raw: Vec<[f64; 9]> = serde_json::from_value(value["rings"].clone())?;
    if provided != ends
        || provided.len() != 41
        || ends.last().and_then(|v| v.checked_add(1)) != Some(raw.len())
        || ends[0] < 1
        || ends
            .windows(2)
            .any(|p| p[0].checked_add(2).is_none_or(|v| v > p[1]))
    {
        return Err("invalid golfer sample or changed topology".into());
    }
    let mut sections = Vec::with_capacity(41);
    let mut start = 0;
    for &end in ends {
        let part = raw[start..=end]
            .iter()
            .map(|row| {
                let (origin, a, b) = (
                    V::from_slice(row),
                    V::from_slice(&row[3..]),
                    V::from_slice(&row[6..]),
                );
                from_fn(|i| {
                    let (s, c) = angle(i).sin_cos();
                    (origin + c * a + s * b) * MIRROR * 1e-5
                })
            })
            .collect();
        sections.push(part);
        start = end + 1;
    }
    Ok(sections)
}

pub fn points_normals(strips: &[Vec<Ring>]) -> (Vec<V>, Vec<V>) {
    let mut points = vec![];
    let mut normals = vec![];
    for part in strips {
        for (j, ring) in part.iter().enumerate() {
            for (i, &v) in ring.iter().enumerate() {
                let along = part[(j + 1).min(part.len() - 1)][i] - part[j.saturating_sub(1)][i];
                let around = ring[(i + 1) % 20] - ring[(i + 19) % 20];
                let n = along.cross(around);
                points.push(v);
                normals.push(n / n.length().max(1e-12));
            }
        }
    }
    (points, normals)
}

pub fn topology(strips: &[Vec<Ring>], replace_hands: bool) -> (Vec<Vec<usize>>, Vec<&'static str>) {
    let mut faces = vec![];
    let mut names = vec![];
    let mut start = 0;
    for (k, part) in strips.iter().enumerate() {
        if !(replace_hands && matches!(k, 24 | 25 | 39 | 40)) {
            for j in 0..part.len() - 1 {
                let material = if k >= 11 && MATERIALS[k] == "Shirt" && j + 3 == part.len() {
                    "Collar"
                } else {
                    MATERIALS[k]
                };
                for i in 0..20 {
                    let a = start + j * 20 + i;
                    let b = start + j * 20 + (i + 1) % 20;
                    faces.push(vec![a, a + 20, b + 20, b]);
                    names.push(material);
                }
            }
        }
        start += part.len() * 20;
    }
    (faces, names)
}

pub fn validate(strips: &Strips) -> Result<()> {
    if !strips.iter().map(Vec::len).eq(LENGTHS)
        || strips.iter().flatten().flatten().any(|v| !v.is_finite())
    {
        return Err("expected a posed 41-strip golfer".into());
    }
    Ok(())
}
