//! Cypress Cove comparison assets, in Unity yards.
use glam::{DVec3, Mat4, Vec3};
use std::{
    collections::BTreeMap,
    f64::consts::{PI, TAU},
};
use terrain::smooth;
pub mod camera;
pub mod terrain;
pub const YARD: f64 = 0.9144;
pub const R: f64 = 0.04267 / (2. * YARD);

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub points: Vec<Vec3>,
    pub faces: Vec<[u32; 3]>,
    pub colors: Vec<Vec3>,
}
pub type Meshes = BTreeMap<String, Mesh>;
pub type Instances = Vec<(String, Mat4)>;
pub(super) fn color(tint: &str) -> Vec3 {
    let rgb = u32::from_str_radix(tint, 16).expect("RGB hex");
    Vec3::new(
        (rgb >> 16) as f32,
        ((rgb >> 8) & 255) as f32,
        (rgb & 255) as f32,
    ) / 255.
}
/// A pole fan avoids collapsed triangles. Recesses lie inside the nominal radius.
pub fn globe(r: f64, tint: &str, detail: usize, dimple: bool, stone: bool) -> Mesh {
    assert!(detail >= 4 && detail.is_multiple_of(2));
    let mut mesh = Mesh::default();
    let n = detail as u32;
    let end = (n / 2 - 1) * n;
    let marks = if dimple {
        (0..336)
            .map(|i| {
                let a = i as f64 * PI * (3. - 5f64.sqrt());
                let h = (i as f64 + 0.5) / 168. - 1.;
                let b = (1. - h * h).sqrt();
                DVec3::new(b * a.cos(), h, b * a.sin())
            })
            .collect::<Vec<_>>()
    } else {
        vec![]
    };
    let base = color(tint).as_dvec3();
    for i in 0..end + 2 {
        let t = (i % n) as f64 * TAU / n as f64;
        let p = (i / n + 1) as f64 * TAU / n as f64 - PI / 2.;
        let mut v = if i == end {
            -DVec3::Y
        } else if i > end {
            DVec3::Y
        } else {
            DVec3::new(p.cos() * t.cos(), p.sin(), p.cos() * t.sin())
        };
        let mut c = 1.;
        if dimple {
            let dist = marks
                .iter()
                .map(|q| v.distance_squared(*q))
                .fold(f64::INFINITY, f64::min)
                .sqrt();
            let dip = 1. - smooth(0.02, 0.087, dist);
            v *= 1. - 0.011 * dip;
            c = 1. - 0.09 * dip;
        }
        if stone {
            let [x, y, z] = v.to_array();
            let ridge = (4. * x + 6. * y).sin() * (6. * z - y).cos();
            c = 0.77 + 0.23 * ridge + 0.22 * y;
            v *= 1. + (0.135 * ridge + 0.036 * (13. * x + 8. * z).sin() * (9. * y + 2. * x).cos());
            v.y *= 0.65;
            // The original coordinate views were updated in-place.
            let [x, y, z] = v.to_array();
            c *= 1.
                + 0.135 * (14. * y + 8. * x).sin() * (9. * z).cos()
                + 0.074 * (22. * z - 17. * x).cos();
        }
        mesh.points.push((v * r).as_vec3());
        mesh.colors
            .push((base * c).as_vec3().clamp(Vec3::ZERO, Vec3::ONE));
        if i < end - n {
            let k = i / n * n + (i + 1) % n;
            mesh.faces.extend([[i, i + n, k], [k, i + n, k + n]]);
        }
    }
    for i in 0..n {
        let k = (i + 1) % n;
        mesh.faces
            .extend([[i, k, end], [k + end - n, i + end - n, end + 1]]);
    }
    mesh
}
mod geometry;
mod placement;
mod vegetation;
pub use geometry::{components, validate};
pub use placement::{placement, transform};
pub mod finishes;
pub mod preview;

mod labels;
pub mod media;
pub mod review;
#[cfg(test)]
mod tests;
