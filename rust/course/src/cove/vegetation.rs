//! Six deterministic coastal plants. All dimensions are in yards. Bark,
//! petals and foliage carry per-vertex sRGB tints and use a Y-up frame.
use super::{Mesh, Meshes};
use crate::{random::Mt19937, Result};
use glam::DVec3 as V;
use std::f64::consts::TAU;
const UP: V = V::Y;
const TURN: f64 = TAU * 0.38196601125;

fn radial(angle: f64) -> V {
    V::new(angle.cos(), 0., angle.sin())
}
fn mix(a: V, b: V, t: f64) -> V {
    a * (1. - t) + b * t
}
fn rgb(x: u32) -> V {
    V::new((x >> 16) as f64, ((x >> 8) & 255) as f64, (x & 255) as f64)
}
struct Plant {
    rng: Mt19937,
    mesh: Mesh,
}
impl Plant {
    fn new(seed: u32) -> Self {
        Self {
            rng: Mt19937::from_words(&[seed]),
            mesh: Mesh::default(),
        }
    }
    // Preserve the old 53-bit MT stream. Changing the number or order of
    // these draws changes the silhouette of every branch downstream.
    fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
        let a = self.rng.draw() >> 5;
        let b = self.rng.draw() >> 6;
        let u = (f64::from(a) * 67108864. + f64::from(b)) / 9007199254740992.;
        lo + (hi - lo) * u
    }
    fn add(&mut self, p: V, c: V) -> u32 {
        let i = self.mesh.points.len() as u32;
        self.mesh.points.push(p.as_vec3());
        self.mesh
            .colors
            .push((c.clamp(V::ZERO, V::splat(255.)) / 255.).as_vec3());
        i
    }
    fn spear(&mut self, a: V, b: V, wing: V, color: V, gradient: f64) {
        let i = self.add(a - wing, color * 0.8);
        self.add(a + wing, color);
        self.add(b, color * gradient);
        self.mesh.faces.push([i, i + 1, i + 2])
    }
    fn petal(&mut self, a: V, b: V, wing: V, color: V, bend: f64, gradient: f64) {
        let m = mix(a, b, bend);
        let i = self.add(a, color * 0.65);
        self.add(m - wing, color);
        self.add(m + wing, color * 0.89);
        self.add(b, color * gradient);
        self.mesh
            .faces
            .extend([[i, i + 1, i + 2], [i + 2, i + 1, i + 3]])
    }
    fn limb(&mut self, path: &[V], widths: &[f64], n: u32) {
        // Carry the previous radial direction along the curved stem.
        assert_eq!(path.len(), widths.len());
        let mut a = radial(self.uniform(0., TAU));
        let stain = (0..n).map(|_| self.uniform(0.68, 1.14)).collect::<Vec<_>>();
        let mut start = 0;
        for (j, (&p, &r)) in path.iter().zip(widths).enumerate() {
            let axis = (path[(j + 1).min(path.len() - 1)] - path[j.saturating_sub(1)]).normalize();
            let b = axis.cross(a).normalize();
            a = b.cross(axis);
            start = self.mesh.points.len() as u32;
            for (k, &tone) in (0..n).zip(&stain) {
                let theta = TAU * f64::from(k) / f64::from(n);
                let side = a * theta.cos() + b * theta.sin();
                let bark = rgb(0x836853) * tone * (0.96 + side.y * 0.22);
                self.add(p + side * r * (0.72 + tone * 0.28), bark);
                if j != 0 {
                    let i = start + k;
                    let h = start + (k + 1) % n;
                    self.mesh.faces.extend([[i - n, h - n, h], [h, i, i - n]])
                }
            }
        }
        for k in 2..n {
            self.mesh.faces.push([start, start + k - 1, start + k]);
        }
    }
    fn roots(&mut self, r: f64) {
        for i in 0..7 {
            let d = radial(TURN * f64::from(i));
            let end = d * r * self.uniform(1.29, 2.12) - UP * 0.11;
            self.limb(
                &[UP * r, (d * 0.89 + UP * 0.33) * r, end],
                &[r * 0.53, r * 0.34, r * 0.03],
                6,
            );
        }
    }
    fn spray(&mut self, a: V, vector: V, breadth: f64, color: V, twist: f64) {
        let side = UP.cross(vector).normalize();
        let wing = (side * twist.cos() + vector.cross(side).normalize() * twist.sin()) * breadth;
        let ridge = wing.cross(vector).normalize() * breadth * 0.29;
        self.petal(a, a + vector, wing * 0.63, color, 0.61, 1.25);
        for k in 0..6 {
            let t = 0.07 + 0.129 * f64::from(k);
            let origin = a + vector * t;
            for sign in [1., -1.] {
                let width = self.uniform(0.62, 1.17) * (1. - (2. * t - 0.8).powi(2) * 0.59);
                let tip = origin
                    + vector * self.uniform(0.25, 0.56)
                    + sign * width * wing
                    + ridge * self.uniform(-1.1, 1.25);
                let tint = color * self.uniform(0.82, 1.13);
                self.petal(
                    origin,
                    tip,
                    vector * 0.112 - sign * wing * 0.126,
                    tint,
                    0.5,
                    1.25,
                );
            }
        }
    }
    fn cypress(mut self) -> Mesh {
        self.roots(0.71);
        let stem = [
            [0., -0.1, 0.],
            [-0.07, 0.52, 0.03],
            [-0.47, 1.75, 0.20],
            [-1.39, 2.69, 0.04],
            [-1.83, 4.27, 0.17],
            [-2.5, 5.63, -0.36],
            [-2.46, 7.7, -0.18],
        ]
        .map(V::from_array);
        self.limb(&stem, &[0.75, 0.56, 0.51, 0.43, 0.35, 0.26, 0.12], 15);
        // Trunk attachment, crook, shelf centre and reach.
        for (index, crook, centre, span) in [
            (2, [0.71, 2.54, -0.95], [2.94, 4.78, -2.59], 1.59),
            (3, [-3.84, 3.4, -0.8], [-6.43, 5.28, -2.21], 1.59),
            (3, [-0.24, 3.68, 1.93], [1.87, 5.63, 3.35], 1.97),
            (3, [-1.82, 4.81, -2.11], [-1.28, 5.87, -4.13], 1.72),
            (4, [-3.23, 4.86, 1.78], [-5.55, 6.33, 3.83], 1.52),
            (4, [-0.18, 5.22, -0.46], [2.53, 6.59, 0.45], 1.54),
            (4, [-4.76, 5.69, 0.01], [-7.91, 6.82, 0.72], 1.85),
            (5, [-1.08, 6.33, 1.52], [-1.05, 7.79, 3.61], 1.92),
            (5, [-3.58, 6.35, -1.56], [-4.89, 7.76, -2.48], 1.69),
            (5, [-1., 7.72, -1.45], [0.07, 8.46, -1.59], 1.37),
            (6, [-3.54, 8.16, 0.14], [-4.67, 8.71, 0.65], 1.68),
            (6, [-2.14, 8.31, 0.01], [-2.15, 9.05, 0.01], 1.59),
        ] {
            let (a, b, c) = (stem[index], V::from_array(crook), V::from_array(centre));
            let r = if index < 5 { 0.213 } else { 0.151 };
            self.limb(
                &[
                    a,
                    mix(a, b, 0.48) - UP * 0.18,
                    b,
                    mix(b, c, 0.57) - UP * 0.29,
                    c,
                ],
                &[r, r * 0.87, r * 0.75, r * 0.53, 0.068],
                8,
            );
            for j in 0..5 {
                let angle = TURN * f64::from(j) + index as f64;
                let direction = radial(angle);
                let end = if j == 0 {
                    c + UP * 0.9
                } else {
                    c + direction * span * self.uniform(0.59, 1.01) + UP * self.uniform(-0.05, 0.59)
                };
                self.limb(
                    &[c, mix(c, end, 0.55) - UP * 0.23, end],
                    &[0.064, 0.044, 0.012],
                    4,
                );
                let tone = self.uniform(0.03, 0.39) + 0.062 * (end.y - 5.);
                let shade = mix(rgb(0x24473a), rgb(0x849c53), tone);
                for k in 0..9 {
                    let ray = radial(TURN * f64::from(k) + angle);
                    let reach = self.uniform(0.84, 1.44);
                    let vector = (ray + direction * 0.22 + UP * self.uniform(0.04, 0.73)) * reach;
                    let breadth = reach * self.uniform(0.33, 0.60);
                    let twist = self.uniform(-1.17, 1.12);
                    self.spray(
                        end,
                        vector,
                        breadth,
                        shade * (0.89 + vector.y * 0.28),
                        twist,
                    );
                }
            }
        }
        self.mesh
    }
    fn pine(mut self) -> Mesh {
        self.roots(0.47);
        let mut trunk = vec![V::new(0., -0.12, 0.), UP * 0.45];
        let mut radii = vec![0.52, 0.36];
        for i in 0..12 {
            let t = f64::from(i) / 11.;
            trunk.push(V::new(
                -0.68 * (4. * t + 0.2).sin(),
                2.5 + 10.8 * t,
                0.34 * (7. * t).sin(),
            ));
            radii.push(0.32 * (1. - t) + 0.036 * t);
        }
        self.limb(&trunk, &radii, 12);
        for (layer, &node) in trunk[2..].iter().enumerate() {
            let t = layer as f64 / 11.;
            for branch in 0..if layer < 9 { 5 } else { 4 } {
                let theta =
                    layer as f64 * TURN + f64::from(branch) * TAU / 5. + self.uniform(-0.33, 0.33);
                let d = radial(theta);
                let span = self.uniform(2.6, 4.03) * (1. - t).powf(0.72) + 0.24;
                let mid = node + d * span * 0.55 + UP * span * self.uniform(-0.19, 0.03);
                let tip = node + d * span + UP * self.uniform(-0.2, 0.61);
                self.limb(&[node, mid, tip], &[0.033 * span, 0.021 * span, 0.009], 5);
                for k in 0..10 {
                    let f = f64::from(k + 1) / 10.;
                    let start = if f < 0.5 {
                        mix(node, mid, 2. * f)
                    } else {
                        mix(mid, tip, 2. * f - 1.)
                    };
                    let side = radial(
                        theta + if k % 2 == 0 { 1. } else { -1. } * self.uniform(0.48, 1.35),
                    );
                    let twig = (side * 0.68 + d * 0.3 + UP * self.uniform(0.15, 0.92))
                        * self.uniform(0.71, 1.42)
                        * (1.13 - t * 0.46);
                    let tone = self.uniform(0.04, 0.33) + 0.28 * t + 0.21 * f;
                    let width = self.uniform(0.36, 0.65) * (1.18 - t * 0.59);
                    let twist = self.uniform(-1.26, 1.24);
                    self.spray(
                        start,
                        twig,
                        width,
                        mix(rgb(0x193c34), rgb(0x719659), tone),
                        twist,
                    );
                }
            }
        }
        self.mesh
    }
    fn willow(mut self) -> Mesh {
        self.roots(0.64);
        let stem = [
            [0., -0.1, 0.],
            [0.06, 0.47, -0.08],
            [0.22, 1.66, 0.],
            [0.05, 2.56, 0.06],
            [-0.46, 3.98, 0.21],
            [-0.29, 5.17, 0.12],
            [-0.45, 6.47, 0.56],
        ]
        .map(V::from_array);
        self.limb(&stem, &[0.72, 0.52, 0.46, 0.41, 0.32, 0.21, 0.13], 14);
        for j in 0..12 {
            let t = j as f64 / 11.;
            let d = radial(j as f64 * TURN);
            let origin = stem[2 + j / 3];
            let elbow = origin + d * self.uniform(0.83, 1.67) + UP * 1.7;
            let crown = UP * (6.59 + 3.15 * t) + d * (4.6 - 3.4 * t);
            self.limb(
                &[origin, elbow, mix(elbow, crown, 0.63) + UP * 0.53, crown],
                &[0.19, 0.14, 0.094, 0.046],
                7,
            );
            for fork in 0..3 {
                let theta = TURN * j as f64 + f64::from(fork - 1) * 1.16;
                let span = radial(theta) * self.uniform(1.3, 1.81);
                let start = crown + span + UP * self.uniform(-0.45, 0.17);
                let knee = crown + span * 0.56 + UP * self.uniform(0.33, 0.73);
                self.limb(&[crown, knee, start], &[0.073, 0.039, 0.012], 4);
                let shade = mix(
                    rgb(0x426139),
                    rgb(0xb2bc63),
                    self.uniform(0.04, 0.52) + t * 0.36,
                );
                for k in 0..4 {
                    let ray = radial(theta + TURN * f64::from(k));
                    let vector = ray * self.uniform(1.09, 1.74) + UP * self.uniform(0.02, 0.56);
                    let twist = self.uniform(-0.81, 0.81);
                    self.spray(knee, vector, 0.62, shade, twist);
                }
                for k in 0..9 {
                    let k = f64::from(k);
                    let ray = radial(theta + TURN * k);
                    let reach = (start.y - 0.62).min(self.uniform(2.5, 6.89));
                    let tint = shade * self.uniform(0.83, 1.12);
                    let mut sail = start;
                    for m in 0..6 {
                        let m = f64::from(m);
                        let f = (m + 1.) / 6.;
                        let end = start + (ray * 1.05 + span * 0.32) * (1. - (1. - f).powi(5))
                            - UP * reach * f.powf(1.4)
                            + radial(3. * m + k) * 0.07;
                        let width = 0.17 * (1.38 - f);
                        self.petal(sail, end, radial(k + 0.4 * m) * width, tint, 0.42, 1.04);
                        for sign in [-1., 1.] {
                            let tip = end + ray * sign * width * 1.7 - UP * 0.24;
                            self.spear(
                                mix(sail, end, 0.24),
                                tip,
                                radial(2.44 * k + 0.27 * m) * width * 0.53,
                                tint,
                                1.23,
                            );
                        }
                        sail = end;
                    }
                }
            }
        }
        self.mesh
    }
    fn fescue(mut self) -> Mesh {
        for i in 0..34 {
            let angle = TURN * f64::from(i);
            let d = radial(angle);
            let base = d * self.uniform(0., 0.13);
            let height = self.uniform(0.21, 0.39);
            let mid = base + d * 0.054 + UP * height * 0.76;
            let tip = mid + d * self.uniform(0.053, 0.164) + UP * self.uniform(-0.08, 0.14);
            let color = mix(rgb(0x918644), rgb(0xdeb772), self.uniform(0., 1.));
            let wing = radial(angle + 1.35) * self.uniform(0.007, 0.014);
            self.spear(base, mid, wing, color, 0.95);
            self.spear(mid, tip, wing * 0.69, color, 1.23);
        }
        for i in 0..6 {
            let d = radial(f64::from(i) * TURN);
            let tip = UP * self.uniform(0.44, 0.64) + d * 0.114;
            self.spear(
                d * 0.04,
                tip,
                radial(f64::from(i) * TURN + 1.5) * 0.005,
                rgb(0xc9a55e),
                1.23,
            );
            for k in 0..4 {
                let k = f64::from(k);
                let a = tip * (1. - k * 0.031);
                self.petal(
                    a,
                    a + d * 0.037 + UP * (0.051 - k * 0.01),
                    radial(k * TURN) * 0.007,
                    rgb(0xeac880),
                    0.5,
                    1.25,
                );
            }
        }
        self.mesh
    }
    fn flowers(mut self, lupine: bool) -> Mesh {
        for i in 0..if lupine { 6 } else { 9 } {
            let i = f64::from(i);
            let d = radial(TURN * i);
            let stem = d * 0.029;
            let tip = if lupine {
                UP * self.uniform(0.44, 0.69) + d * self.uniform(0.09, 0.21)
            } else {
                UP * self.uniform(0.22, 0.53) + d * self.uniform(0.12, 0.29)
            };
            self.spear(
                stem,
                tip,
                radial(1.57 + TURN * i) * 0.008,
                rgb(0x607038),
                1.23,
            );
            for k in 0..10 {
                let ray = radial(f64::from(k) * TURN + i);
                let base = mix(
                    stem,
                    tip,
                    if lupine {
                        0.22 + 0.27 * f64::from(k / 5)
                    } else {
                        0.11 + 0.066 * f64::from(k)
                    },
                );
                let length = self.uniform(0.07, 0.125);
                let leaf = mix(rgb(0x325542), rgb(0x819546), self.uniform(0., 1.));
                self.petal(
                    base,
                    base + (ray + UP * 0.69) * length,
                    radial(f64::from(k) * TURN + i + 1.57) * 0.016,
                    leaf,
                    0.69,
                    1.25,
                )
            }
            if lupine {
                for k in 0..22 {
                    let k = f64::from(k);
                    let f = k / 21.;
                    let base = mix(stem, tip, 0.61 + f * 0.39);
                    let top = base + radial(TURN * k) * (0.054 * (1. - f) + 0.016 * f) + UP * 0.029;
                    let shade = mix(rgb(0x5545a4), rgb(0xcab3e7), f.powf(1.5));
                    self.petal(
                        base,
                        top,
                        radial(TURN * k + 1.57) * 0.024,
                        shade,
                        0.68,
                        1.25,
                    );
                }
            } else {
                for k in 0..5 {
                    let k = f64::from(k);
                    let base = mix(stem, tip, 1. - 0.074 * k);
                    let top = base + radial(k * TURN) * 0.037 + UP * 0.029;
                    for side in [-1., 1.] {
                        self.petal(
                            base,
                            top + d * side * 0.024,
                            radial(1.8 * k) * 0.019,
                            rgb(0xf1c54e),
                            0.69,
                            1.25,
                        );
                    }
                }
            }
        }
        self.mesh
    }
}
pub(super) fn specimens() -> Result<Meshes> {
    let plants = [
        ("cypress", Plant::new(142).cypress()),
        ("pine", Plant::new(932).pine()),
        ("willow", Plant::new(426).willow()),
        ("fescue", Plant::new(287).fescue()),
        ("lupine", Plant::new(532).flowers(true)),
        ("broom", Plant::new(992).flowers(false)),
    ];
    let mut meshes = Meshes::new();
    for (name, mesh) in plants {
        if mesh
            .points
            .iter()
            .chain(&mesh.colors)
            .any(|v| !v.is_finite())
        {
            return Err(format!("non-finite {name} specimen").into());
        }
        meshes.insert(name.to_owned(), mesh);
    }
    Ok(meshes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_integer_seed_and_uniform_draw_order() {
        let mut rng = Plant::new(42);
        for x in [
            0.6394267984578837,
            0.025010755222666936,
            0.27502931836911926,
        ] {
            assert_eq!(rng.uniform(0., 1.), x)
        }
    }
    #[test]
    fn each_species_preserves_the_authored_topology_and_scale() -> Result<()> {
        let plants = specimens()?;
        assert_eq!(plants.len(), 6);
        for (name, n, faces) in [
            ("cypress", 29511, 16349),
            ("pine", 30789, 16649),
            ("willow", 27920, 13108),
            ("fescue", 318, 122),
            ("lupine", 786, 390),
            ("broom", 747, 369),
        ] {
            let mesh = &plants[name];
            assert_eq!(mesh.points.len(), n, "{name}");
            assert_eq!(mesh.faces.len(), faces, "{name}");
            assert_eq!(mesh.colors.len(), n);
            assert!(mesh
                .colors
                .iter()
                .all(|c| c.min_element() >= 0. && c.max_element() <= 1.));
            let height = mesh.points.iter().map(|p| p.y).fold(0., f32::max);
            assert!(
                if n > 1000 {
                    (8.0..16.).contains(&height)
                } else {
                    (0.3..0.8).contains(&height)
                },
                "{name} {height}"
            );
            for face in &mesh.faces {
                let [a, b, c] = face.map(|i| mesh.points[i as usize]);
                assert!(
                    (b - a).cross(c - a).length_squared() > 0.,
                    "collapsed {name} triangle"
                );
            }
        }
        Ok(())
    }
}
