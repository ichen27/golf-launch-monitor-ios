//! Clearance and attachment checks for the archived closed hand surfaces.
use super::*;
use crate::npz::Reader;
use std::collections::{HashMap, HashSet};
type Cell = [i32; 3];
fn cell(p: V) -> Cell {
    p.floor().as_ivec3().to_array()
}
fn visit(low: V, high: V, mut callback: impl FnMut(Cell)) {
    let [a, b, c] = cell(low);
    let [x, y, z] = cell(high);
    for i in a..=x {
        for j in b..=y {
            for k in c..=z {
                callback([i, j, k]);
            }
        }
    }
}
fn intersects(start: V, end: V, [a, b, c]: [V; 3]) -> bool {
    let direction = end - start;
    let (u, v) = (b - a, c - a);
    let h = direction.cross(v);
    let det = u.dot(h);
    if det.abs() <= 1e-10 {
        return false;
    }
    let q = (start - a).cross(u);
    let alpha = (start - a).dot(h) / det;
    let beta = direction.dot(q) / det;
    let t = v.dot(q) / det;
    alpha >= 0. && beta >= 0. && alpha + beta <= 1. && t > 0. && t < 1.
}
fn crossings(mesh: &Surface, other: &Surface) -> usize {
    let mut triangles = HashMap::<Cell, Vec<usize>>::new();
    for (i, face) in other.faces.iter().enumerate() {
        let [a, b, c] = face.map(|k| other.points[k] * 1000.);
        visit(a.min(b).min(c), a.max(b).max(c), |cell| {
            triangles.entry(cell).or_default().push(i)
        });
    }
    let mut hits = 0;
    let mut tested = HashSet::new();
    for &[a, b, c] in &mesh.faces {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            if i >= j {
                continue;
            }
            let (p, q) = (mesh.points[i] * 1000., mesh.points[j] * 1000.);
            tested.clear();
            visit(p.min(q), p.max(q), |cell| {
                if let Some(batch) = triangles.get(&cell) {
                    for &k in batch {
                        if tested.insert(k)
                            && intersects(p, q, other.faces[k].map(|v| other.points[v] * 1000.))
                        {
                            hits += 1;
                        }
                    }
                }
            })
        }
    }
    hits
}

pub fn load(path: &Path) -> Result<[Surface; 2]> {
    let mut file = Reader::open(path)?;
    let mut read = |side: &str| -> Result<Surface> {
        let points = file
            .rows::<3>(&format!("{side}points"))?
            .into_iter()
            .map(V::from_array)
            .collect::<Vec<_>>();
        let normals = file
            .rows::<3>(&format!("{side}normals"))?
            .into_iter()
            .map(V::from_array)
            .collect::<Vec<_>>();
        let (shape, indices) = file.int_array(&format!("{side}faces"))?;
        if points.is_empty()
            || normals.len() != points.len()
            || points
                .iter()
                .chain(&normals)
                .any(|p| !p.is_finite() || p.abs().max_element() > 1.0001)
            || shape != [indices.len() / 3, 3]
            || indices.is_empty()
            || indices.iter().any(|&k| k < 0 || k as usize >= points.len())
        {
            return Err("invalid baked grasp".into());
        }
        let faces = indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|f| f.map(|v| v as usize))
            .collect::<Vec<_>>();
        if faces.iter().any(|&[i, j, k]| {
            let [a, b, c] = [i, j, k].map(|i| points[i]);
            a.distance(b).max(a.distance(c)).max(b.distance(c)) > 0.003
        }) {
            return Err("unexpected voxel edge length".into());
        }
        Ok(Surface {
            points,
            normals,
            faces,
        })
    };
    Ok([read("Lead")?, read("Trail")?])
}
fn rounded(v: f64) -> Result<f64> {
    if !v.is_finite() {
        return Err("missing grip contact band".into());
    }
    Ok((v * 1e4).round_ties_even() / 1e4)
}
pub fn summary([lead, trail]: &[Surface; 2]) -> Result<Value> {
    let mut gaps = json!({});
    let mut count = 0;
    for (i, mesh) in [lead, trail].into_iter().enumerate() {
        count += crossings(mesh, if i == 0 { trail } else { lead });
        let bands: &[(&str, f64)] = if i == 0 {
            &[
                ("Little", 64.),
                ("Ring", 45.),
                ("Middle", 25.),
                ("Index", 5.),
                ("Thumb", -13.),
            ]
        } else {
            &[
                ("Ring", -21.),
                ("Middle", -41.),
                ("Index", -65.),
                ("Thumb", -62.),
            ]
        };
        for &(name, height) in bands {
            let minimum = mesh
                .faces
                .iter()
                .filter_map(|f| {
                    let center = f.iter().map(|&k| mesh.points[k]).sum::<V>() * (1000. / 3.);
                    let inside = (center.z - height).abs() < 5.
                        && if name == "Thumb" {
                            center.y < -13.
                        } else {
                            center.y > 5.
                        };
                    inside.then(|| center.x.hypot(center.y) - fingers::CORE_MM)
                })
                .fold(f64::INFINITY, f64::min);
            gaps[format!("{}{name}", SIDES_LABEL[i])] = json!(rounded(minimum)?);
        }
    }
    let mut bins = HashMap::<Cell, Vec<V>>::new();
    for &v in &lead.points {
        let p = v * 1000.;
        bins.entry(cell(p)).or_default().push(p);
    }
    let mut gap = [f64::INFINITY; 2];
    for &v in &trail.points {
        let p = v * 1000.;
        let index = if p.x > 0. && p.y > 20. && p.z > 0. {
            0
        } else if p.y < -20. && p.x.abs() < 10. && p.z < -4. {
            1
        } else {
            continue;
        };
        if !gap[index].is_finite() {
            gap[index] = lead
                .points
                .iter()
                .map(|&q| q.distance(v) * 1000.)
                .fold(f64::INFINITY, f64::min);
        }
        if gap[index] > 4. {
            for &q in &lead.points {
                gap[index] = gap[index].min(q.distance(v) * 1000.);
            }
        } else {
            let d = V::splat(gap[index]);
            visit(p - d, p + d, |cell| {
                if let Some(candidates) = bins.get(&cell) {
                    for &q in candidates {
                        gap[index] = gap[index].min(q.distance(p));
                    }
                }
            });
        }
    }
    Ok(
        json!({"skin_edge_crossings":count,"finger_envelope_gap_mm":gaps,"little_glove_gap_mm":rounded(gap[0])?,"thumb_palm_gap_mm":rounded(gap[1])?}),
    )
}
pub fn audit(path: &Path) -> Result<Value> {
    summary(&load(path)?)
}

#[test]
fn distinguish_thin_clearance_from_piercing() {
    let tri = [
        V::new(-1., -1., 0.),
        V::new(1., -1., 0.),
        V::new(0., 1., 0.),
    ];
    assert!(intersects(-V::Z, V::Z, tri));
    assert!(!intersects(-V::Z, V::Z, tri.map(|p| p + V::Z * 1.01)));
}
