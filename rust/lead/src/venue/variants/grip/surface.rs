//! Edge-interpolated isosurface. Adjacent cells resolve each shared
//! quadrilateral with the same bilinear saddle test.
use super::*;
use std::collections::HashMap;
use volume::Grid;
const EDGES: [[usize; 2]; 12] = [
    [0, 1],
    [2, 3],
    [4, 5],
    [6, 7],
    [0, 2],
    [1, 3],
    [4, 6],
    [5, 7],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
];
const FACES: [[usize; 4]; 6] = [
    [0, 5, 1, 4],
    [2, 7, 3, 6],
    [0, 9, 2, 8],
    [1, 11, 3, 10],
    [4, 10, 6, 8],
    [5, 11, 7, 9],
];

pub(super) fn triangulate(grid: &Grid, data: &[f32]) -> Result<Surface> {
    let mut mesh = Surface {
        points: vec![],
        faces: vec![],
        normals: vec![],
    };
    let mut ids = HashMap::<(usize, usize), usize>::new();
    let gradient =
        |i: usize| V::from_array(grid.stride.map(|s| (data[i - s] - data[i + s]) as f64));
    let offsets = from_fn::<_, 8, _>(|i| [i % 2, (i / 2) % 2, i / 4]);
    let delta = offsets.map(|v| grid.index(v));
    let shifts = offsets.map(|v| V::from_array(v.map(|x| x as f64)));
    let [nx, ny, nz] = grid.shape;
    for x in 1..nx - 2 {
        for y in 1..ny - 2 {
            for z in 1..nz - 2 {
                let start = grid.index([x, y, z]);
                let values = delta.map(|k| data[start + k]);
                let signs = values.map(|v| v > 0.);
                if signs.iter().all(|&v| v == signs[0]) {
                    continue;
                }
                let origin = grid.origin + V::new(x as f64, y as f64, z as f64);
                let mut vertices = [None; 12];
                for (e, [a, b]) in EDGES.into_iter().enumerate() {
                    if signs[a] == signs[b] {
                        continue;
                    }
                    let (i, j) = (start + delta[a], start + delta[b]);
                    let u = values[a] as f64 / (values[a] as f64 - values[b] as f64);
                    let id = *ids.entry((i, j)).or_insert_with(|| {
                        let id = mesh.points.len();
                        mesh.points
                            .push((origin + shifts[a].lerp(shifts[b], u)) * 0.001);
                        mesh.normals
                            .push(gradient(i).lerp(gradient(j), u).normalize());
                        id
                    });
                    vertices[e] = Some(id);
                }
                let mut links = [[usize::MAX; 2]; 12];
                let mut link = |a: usize, b: usize| -> Result<()> {
                    for (u, v) in [(a, b), (b, a)] {
                        let slot = links[u]
                            .iter_mut()
                            .find(|k| **k == usize::MAX)
                            .ok_or("branched surface")?;
                        *slot = v;
                    }
                    Ok(())
                };
                for face in FACES {
                    let mut crossings = [0; 4];
                    let mut count = 0;
                    for e in face {
                        if vertices[e].is_some() {
                            crossings[count] = e;
                            count += 1;
                        }
                    }
                    match count {
                        0 => (),
                        2 => link(crossings[0], crossings[1])?,
                        4 => {
                            let [a, b, c, d] = face;
                            let [p, q] = EDGES[a];
                            let [s, r] = EDGES[c];
                            if values[p] * values[r] >= values[q] * values[s] {
                                link(a, b)?;
                                link(c, d)?;
                            } else {
                                link(a, d)?;
                                link(b, c)?;
                            }
                        }
                        _ => return Err("open cell in hand surface".into()),
                    }
                }
                let mut seen = [false; 12];
                for first in 0..12 {
                    if seen[first] || vertices[first].is_none() {
                        continue;
                    }
                    let mut loop_ids = Vec::with_capacity(6);
                    let mut contour = Vec::with_capacity(6);
                    let mut prev = usize::MAX;
                    let mut next = first;
                    while !seen[next] {
                        seen[next] = true;
                        loop_ids.push(vertices[next].ok_or("missing surface vertex")?);
                        contour.push(next);
                        let [a, b] = links[next];
                        let after = if a == prev { b } else { a };
                        if after == usize::MAX {
                            return Err("open hand contour".into());
                        }
                        prev = next;
                        next = after;
                    }
                    if next != first || loop_ids.len() < 3 {
                        return Err("invalid hand contour".into());
                    }
                    // A diagonal on a shared, ambiguous cell face can also
                    // be chosen by the adjacent cube, making a four-triangle
                    // edge. Keep all diagonals interior to this cube where
                    // possible, then choose the shortest fan.
                    let cost = |i: usize| {
                        let a = mesh.points[loop_ids[i]];
                        (2..loop_ids.len() - 1)
                            .map(|k| {
                                let j = (i + k) % loop_ids.len();
                                let coplanar = FACES
                                    .iter()
                                    .any(|f| f.contains(&contour[i]) && f.contains(&contour[j]));
                                a.distance_squared(mesh.points[loop_ids[j]])
                                    + if coplanar { 1. } else { 0. }
                            })
                            .sum::<f64>()
                    };
                    let anchor = (0..loop_ids.len())
                        .min_by(|&i, &j| cost(i).total_cmp(&cost(j)))
                        .unwrap();
                    loop_ids.rotate_left(anchor);
                    let a = loop_ids[0];
                    for pair in loop_ids[1..].windows(2) {
                        let (b, c) = (pair[0], pair[1]);
                        let normal = (mesh.points[b] - mesh.points[a])
                            .cross(mesh.points[c] - mesh.points[a]);
                        let outward = mesh.normals[a] + mesh.normals[b] + mesh.normals[c];
                        mesh.faces.push(if normal.dot(outward) >= 0. {
                            [a, b, c]
                        } else {
                            [a, c, b]
                        });
                    }
                }
            }
        }
    }
    if mesh.faces.is_empty() || mesh.normals.iter().any(|v| !v.is_finite()) {
        return Err("invalid hand isosurface".into());
    }
    // Match the original nondegenerate single-precision isosurface. Two
    // interpolated edges can terminate at exactly the same grid vertex.
    let mut compact = Surface {
        points: vec![],
        normals: vec![],
        faces: vec![],
    };
    let mut lookup = HashMap::new();
    let mut remap = Vec::with_capacity(mesh.points.len());
    for (&p, &n) in mesh.points.iter().zip(&mesh.normals) {
        let grid_pos = (p * 1000. - grid.origin).as_vec3();
        let key = grid_pos.to_array().map(f32::to_bits);
        remap.push(*lookup.entry(key).or_insert_with(|| {
            let i = compact.points.len();
            compact
                .points
                .push((grid_pos.as_dvec3() + grid.origin) * 0.001);
            compact.normals.push(n);
            i
        }));
    }
    for face in mesh.faces {
        let [a, b, c] = face.map(|i| remap[i]);
        if a != b && b != c && a != c {
            compact.faces.push([a, b, c]);
        }
    }
    Ok(compact)
}

#[cfg(test)]
pub(super) fn closed(mesh: &Surface) {
    let mut counts = HashMap::new();
    for &[a, b, c] in &mesh.faces {
        for (u, v) in [(a, b), (b, c), (c, a)] {
            assert_ne!(u, v);
            *counts.entry((u.min(v), u.max(v))).or_insert(0) += 1;
        }
    }
    let invalid = counts.iter().filter(|(_, n)| **n != 2).collect::<Vec<_>>();
    assert!(
        invalid.is_empty(),
        "{} non-manifold edges, first {:?}",
        invalid.len(),
        invalid
            .first()
            .map(|(&(a, b), n)| (mesh.points[a], mesh.points[b], n))
    );
}

#[test]
fn sphere_surface_faces_outward_and_closes() -> Result<()> {
    let grid = Grid {
        origin: V::splat(-10.),
        shape: [21; 3],
        stride: [441, 21, 1],
        n: 21 * 21 * 21,
    };
    let data = (0..grid.n)
        .map(|i| {
            let v = V::from_array(grid.stride.map(|s| ((i / s) % 21) as f64)) + grid.origin;
            (6.2 - v.length()) as f32
        })
        .collect::<Vec<_>>();
    let mesh = triangulate(&grid, &data)?;
    closed(&mesh);
    for (&p, &n) in mesh.points.iter().zip(&mesh.normals) {
        assert!(p.dot(n) > 0.006);
    }
    for &[i, j, k] in &mesh.faces {
        let a = mesh.points[i];
        let b = mesh.points[j];
        let c = mesh.points[k];
        assert!((b - a).cross(c - a).dot(a) > 0.);
    }
    Ok(())
}
