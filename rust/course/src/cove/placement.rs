use super::{geometry::MARKER, terrain::Ground, Instances, Meshes};
use crate::{random::Rng, Result};
use glam::{Mat4, Vec3, Vec4};

pub(super) fn noise(x: f64, z: f64) -> f64 {
    0.42 * (0.211 * x + 0.052 * z).sin() * (0.335 * z - 0.122 * x).sin()
        + 0.23 * (0.653 * x + 0.972 * z).cos() * (0.84 * z - 0.42 * x).cos()
        + 0.13 * (3.9 * x + 2.6 * z).sin() * (4.8 * z - 2.7 * x).cos()
        + 0.11 * (8.2 * z + 4.3 * x).sin() * (7.1 * x - 2. * z).cos()
}
pub fn transform(x: f64, y: f64, z: f64, scale: [f64; 3], angle: f64) -> Mat4 {
    let a = angle.cos() as f32;
    let b = angle.sin() as f32;
    let [u, v, w] = scale;
    let axis = |a: f32, s: f64| (a as f64 * s) as f32;
    Mat4::from_cols(
        Vec4::new(axis(a, u), 0., axis(-b, u), 0.),
        Vec4::Y * v as f32,
        Vec4::new(axis(b, w), 0., axis(a, w), 0.),
        Vec3::new(x as f32, y as f32, z as f32).extend(1.),
    )
}
fn range(r: &mut Rng, a: f64, b: f64) -> f64 {
    a + (b - a) * r.uniform()
}
fn positions(r: &mut Rng, n: usize, center: [f64; 2], limits: [[f64; 2]; 2]) -> Vec<[f64; 2]> {
    let mut samples = vec![[0.; 2]; n];
    // The production layout draws all east coordinates before drawing north.
    for i in 0..2 {
        let [a, b] = limits[i];
        for row in &mut samples {
            row[i] = center[i] + range(r, a, b);
        }
    }
    samples
}
pub fn placement(meshes: &Meshes) -> Result<Instances> {
    let g = Ground::load()?;
    let mut items = vec![];
    let mut add = |key: &str, t| items.push((key.to_owned(), t));
    for key in ["ground", "water", "ocean", "hills"] {
        add(key, Mat4::IDENTITY);
    }
    let mut rng = Rng::new(5578);
    for x in [-1.6, 1.6] {
        add("marker", transform(x, MARKER, 0.12, [1.; 3], 0.));
    }
    for [x, z] in g.greens() {
        for name in ["cup", "pole", "flag"] {
            add(
                name,
                transform(x, g.height(x, z), z, [1.; 3], 0.16 * z.sin()),
            );
        }
    }
    for tree in &g.woods {
        let (x, z, h, w) = (tree.x, tree.z, tree.h, tree.w);
        let y = g.height(x, z);
        if y < -8.76 {
            continue;
        }
        let name = if h > (314. / 100.) * w {
            "pine"
        } else if x > 0. && z < 106. {
            "willow"
        } else {
            "cypress"
        };
        let (lo, hi) = meshes
            .get(name)
            .ok_or("Missing approved specimen")?
            .bounds();
        let wide = 2.42 * w / (hi.x - lo.x) as f64;
        add(
            name,
            transform(
                x,
                y - 0.24,
                z,
                [wide, h / hi.y as f64, wide],
                7.81 * x + 3.71 * z,
            ),
        );
    }
    for i in 0..23 {
        let a = -98. + i as f64 * (196. / 22.);
        if a.abs() < 23. {
            continue;
        }
        let z = range(&mut rng, 324., 339.);
        let key = ["pine", "cypress"][rng.index(2)];
        add(
            key,
            transform(
                a,
                g.height(a, z) - 0.19,
                z,
                [range(&mut rng, 0.48, 0.92); 3],
                a,
            ),
        );
    }
    let stones = positions(&mut rng, 9000, [0.; 2], [[10., 65.], [27., 90.]]);
    for [x, z] in stones
        .into_iter()
        .filter(|&[x, z]| (g.height(x, z) + 9.).abs() < 0.33)
        .take(140)
    {
        let r = range(&mut rng, 0.2, 0.86);
        add(
            "stone",
            transform(x, g.height(x, z) - 0.06, z, [r, r * 0.84, r * 0.78], x),
        );
    }
    let plants = positions(&mut rng, 16000, [0.; 2], [[-76., 76.], [2., 323.]]);
    for (i, [x, z]) in plants
        .into_iter()
        .enumerate()
        .filter(|&(_, [x, z])| {
            let [green, sand, fair, water] = g.cuts(x, z);
            green > 1.55 && sand > 0.55 && fair > 1.6 && water > 1.23 && noise(x, z) > 0.23
        })
        .take(950)
    {
        let r = rng.uniform();
        let kind = if r < 0.60 {
            "fescue"
        } else if r < 0.79 {
            "lupine"
        } else {
            "broom"
        };
        add(
            kind,
            transform(
                x,
                g.height(x, z) - 0.036,
                z,
                [range(&mut rng, 0.62, 1.36); 3],
                i as f64,
            ),
        );
    }
    for side in [-1., 1.] {
        for i in 0..170 {
            let x = side * range(&mut rng, 2.56, 5.55);
            let z = range(&mut rng, -3., 3.);
            let kind = if i % 14 != 0 {
                "fescue"
            } else if i % 28 != 0 {
                "broom"
            } else {
                "lupine"
            };
            add(
                kind,
                transform(
                    x,
                    g.height(x, z) - 0.035,
                    z,
                    [range(&mut rng, 0.43, 0.89); 3],
                    i as f64,
                ),
            );
        }
    }
    for [cx, cz, w, d, _] in g.bunkers.iter().copied() {
        let near = positions(
            &mut rng,
            350,
            [cx, cz],
            [[-1.5 * w, 1.5 * w], [-1.5 * d, 1.5 * d]],
        );
        for (i, [x, z]) in near
            .into_iter()
            .enumerate()
            .filter(|&(_, [x, z])| {
                let [green, sand, _, coast] = g.cuts(x, z);
                green > 1.2 && sand > 0.28 && sand < 1.75 && coast > 1.2
            })
            .take(22)
        {
            add(
                "fescue",
                transform(
                    x,
                    g.height(x, z) - 0.02,
                    z,
                    [range(&mut rng, 0.24, 0.49); 3],
                    i as f64,
                ),
            );
        }
    }
    Ok(items)
}
