use super::{
    color, globe,
    terrain::{smooth, Ground},
    Mesh, Meshes, R, YARD,
};
use crate::Result;
use glam::{DVec3 as V, Vec3};
use std::f64::consts::TAU;

pub(super) const MARKER: f64 = 0.127 / (2. * YARD);
const HOLE: f64 = 0.108 / (2. * YARD);
const POLE: f64 = 2.286 / YARD;

impl Mesh {
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.points
            .iter()
            .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), &p| {
                (lo.min(p), hi.max(p))
            })
    }
    fn append(&mut self, other: Self) {
        let offset = self.points.len() as u32;
        self.points.extend(other.points);
        self.colors.extend(other.colors);
        self.faces
            .extend(other.faces.into_iter().map(|f| f.map(|i| i + offset)));
    }
    pub fn validate(&self) -> bool {
        !self.faces.is_empty()
            && self.points.len() == self.colors.len()
            && self.points.iter().all(|p| p.is_finite())
            && self
                .colors
                .iter()
                .all(|c| c.is_finite() && c.min_element() >= 0. && c.max_element() <= 1.)
            && self.faces.iter().all(|f| {
                if f.iter().any(|&i| i as usize >= self.points.len()) {
                    return false;
                }
                let [a, b, d] = f.map(|i| self.points[i as usize]);
                (b - a).cross(d - a).length() > 1e-12
            })
    }
}
pub fn validate(meshes: &Meshes) -> Result<()> {
    for (key, m) in meshes {
        if !m.validate() {
            return Err(format!("Invalid Cove triangles or colors for {key}").into());
        }
    }
    for (key, mm) in [("ball", 42.67), ("marker", 127.), ("pole", 12.7)] {
        let (lo, hi) = meshes.get(key).ok_or("Missing reference piece")?.bounds();
        let error = ((hi - lo) * YARD as f32 * 1000. - Vec3::splat(mm)).abs();
        if if key == "pole" {
            error.x.max(error.z) > 0.0002
        } else {
            error.max_element() >= 0.25
        } {
            return Err(format!("Invalid diameter for {key}").into());
        }
    }
    let g = Ground::load()?;
    if g.sand().iter().any(|&[x, z]| g.cuts(x, z)[1] >= 0.)
        || g.greens().iter().any(|&[x, z]| g.cuts(x, z)[0] >= 0.)
    {
        return Err("Cove anchor falls outside its cut".into());
    }
    Ok(())
}
pub(super) fn lattice(cols: u32, rows: u32, point: impl Fn(u32, u32) -> (V, Vec3)) -> Mesh {
    let mut m = Mesh::default();
    m.points.reserve((rows * cols) as usize);
    m.colors.reserve((rows * cols) as usize);
    m.faces.reserve(((rows - 1) * (cols - 1) * 2) as usize);
    for j in 0..rows {
        for i in 0..cols {
            let (p, c) = point(i, j);
            m.points.push(p.as_vec3());
            m.colors.push(c.clamp(Vec3::ZERO, Vec3::ONE));
            if i + 1 < cols && j + 1 < rows {
                let a = j * cols + i;
                let b = a + cols;
                m.faces.extend([[a, b, a + 1], [b, b + 1, a + 1]]);
            }
        }
    }
    m
}
pub(super) fn turned(profile: &[(f64, f64, &str)], steps: u32) -> Mesh {
    lattice(steps + 1, profile.len() as u32, |i, j| {
        let (r, y, tint) = profile[j as usize];
        let a = TAU * i as f64 / steps as f64;
        (V::new(r * a.cos(), y, r * a.sin()), color(tint))
    })
}
fn flag() -> Mesh {
    let base = color("e94128").as_dvec3();
    lattice(30, 14, |i, j| {
        let u = i as f64 / 29.;
        let v = j as f64 / 13.;
        let flutter = (8. * u - 1.4 * v).sin();
        let sewn = smooth(0.9, 0.98, u) * 0.16 + smooth(0.83, 1., v) * 0.07;
        let p = V::new(
            0.508 / YARD * u,
            POLE - (1. - v) * 0.3556 / YARD - 0.026 * u + 0.019 * u * flutter,
            0.072 * flutter * u,
        );
        (
            p,
            (base * (0.93 + 0.08 * flutter) + V::splat(sewn)).as_vec3(),
        )
    })
}
fn landscape(g: &Ground) -> Mesh {
    let base = color("719157");
    let mut ground = lattice(401, 721, |i, j| {
        let x = -100. + 0.5 * i as f64;
        let z = 340. - 0.5 * j as f64;
        (V::new(x, g.height(x, z), z), base)
    });
    // Traverse south like Unity, preserving the south-west to north-east diagonal.
    for f in &mut ground.faces {
        f.reverse();
    }
    ground
}
fn hills() -> Mesh {
    let mut m = Mesh::default();
    for (j, (ring, tint)) in [(410., "476766"), (550., "4b717f"), (740., "67889f")]
        .into_iter()
        .enumerate()
    {
        let j = j as f64;
        let base = color(tint).as_dvec3();
        m.append(lattice(460, 32, |i, k| {
            let a = -2.85 + 2.905 * i as f64 / 459.;
            let t = k as f64 / 31.;
            let s = a + 0.82 * j;
            let mut skyline = 31.
                + j * 15.
                + 10. * (5. * s).cos()
                + 8. * (9. * s + 1.).sin()
                + 3. * (16. * s).sin()
                + 2. * (33. * s + 0.7).cos()
                + 1.4 * (65. * s).sin();
            skyline += 2.2 * (a * 148. + j).sin() + 0.96 * (a * 305.).sin() + 1.6 * (a * 73.).cos();
            skyline = (skyline + 20.) * (1. - smooth(-0.55 + 0.06 * j, 0.052, a)) - 19.;
            let radial = ring - (1. - t) * (ring - 204.) + 9. * (12. * s + 4. * t).sin();
            let mut y = -24. + (skyline + 24.) * t.powf(1.65) + (21. * s + 2. * t).sin() * 4. * t;
            y += ((106. * a + 8. * t).sin() + 0.7 * (53. * a + 11. * t).sin()) * 2.2 * t;
            let shade = 0.8
                + 0.12 * t
                + 0.08 * (21. * s + 3. * t).sin()
                + 0.082 * (68. * a + t * 9.).sin()
                + 0.047 * (123. * a + 16. * t).cos();
            (
                V::new(radial * a.sin(), y, 160. + radial * a.cos()),
                (base * shade).as_vec3(),
            )
        }))
    }
    m
}
pub fn components() -> Result<Meshes> {
    let mut meshes = super::vegetation::specimens()?;
    let g = Ground::load()?;
    let cup = turned(
        &[
            (0.00001, 0.002, "161a16"),
            (0.66 * HOLE, 0.002, "171d16"),
            (0.80 * HOLE, 0.003, "342f20"),
            (0.87 * HOLE, 0.005, "605946"),
            (0.94 * HOLE, 0.006, "dcdab6"),
            (HOLE, 0.007, "f5e8c4"),
            (HOLE + 0.003, 0.002, "544f34"),
        ],
        48,
    );
    let pole = turned(
        &[
            (0.00635 / YARD, -0.015, "f8f4e5"),
            (0.00635 / YARD, POLE, "f8f4e5"),
            (0.0001, POLE, "f8f4e5"),
        ],
        16,
    );
    let water = lattice(60, 60, |i, j| {
        (
            V::new(10. + 56. * i as f64 / 59., -9., 28. + 62. * j as f64 / 59.),
            color("397a7a"),
        )
    });
    let ocean = lattice(40, 48, |i, j| {
        (
            V::new(
                -900. + 1800. * i as f64 / 39.,
                -11.1,
                -590. + 1530. * j as f64 / 47.,
            ),
            color("39788f"),
        )
    });
    for (name, m) in [
        ("ball", globe(R, "fbfaf6", 144, true, false)),
        ("marker", globe(MARKER, "235895", 36, false, false)),
        ("stone", globe(1., "948777", 36, false, true)),
        ("cup", cup),
        ("pole", pole),
        ("flag", flag()),
        ("water", water),
        ("ocean", ocean),
        ("ground", landscape(&g)),
        ("hills", hills()),
    ] {
        meshes.insert(name.into(), m);
    }
    validate(&meshes)?;
    Ok(meshes)
}
