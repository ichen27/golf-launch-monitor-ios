//! Parametric clothing and body shells on the fixed reference skeleton.
//! The forearms end at the sockets. Hands belong to the equipment asset.
use super::*;
use std::{collections::BTreeMap, f64::consts::TAU};
const N: usize = 20;
type Ring = [f64; 4];
type Weights = (usize, usize, f64);

#[derive(Default)]
struct Part {
    points: Vec<V>,
    faces: Vec<Vec<usize>>,
    ids: Vec<usize>,
    weights: Vec<f32>,
}
#[derive(Default)]
struct BodyMesh(BTreeMap<&'static str, Part>);
fn ring([a, b, c]: [f64; 3]) -> Ring {
    [a, b, c, 0.]
}
fn fixed(i: usize) -> impl Fn(f64) -> Weights {
    move |_| (i, i, 0.)
}
fn blend(i: usize, j: usize, start: f64, end: f64) -> impl Fn(f64) -> Weights {
    move |t| (i, j, ((t - start) / (end - start)).clamp(0., 1.))
}
impl BodyMesh {
    fn loft(
        &mut self,
        label: &'static str,
        rings: &[Ring],
        weights: impl Fn(f64) -> Weights,
        center: V,
        side: f64,
    ) {
        let part = self.0.entry(label).or_default();
        let first = part.points.len();
        for &[y, a, b, d] in rings {
            let (left, right, w) = weights(y);
            for i in 0..N {
                let (s, c) = (i as f64 * TAU / N as f64).sin_cos();
                let point = if side == 0. {
                    V::new(a * c, y, b * s + d)
                } else {
                    V::new(side * y, a * c, b * s + d)
                };
                part.points.push(point + center + 0.94 * V::Y);
                part.ids.extend([left, right]);
                part.weights.extend([(1. - w) as f32, w as f32]);
            }
        }
        let mut add = |mut face: Vec<usize>| {
            if side == 1. {
                face.reverse();
            }
            part.faces.push(face);
        };
        add((first..first + N).collect());
        for j in 0..rings.len() - 1 {
            let row = first + j * N;
            for i in 0..N {
                let a = row + i;
                let b = row + (i + 1) % N;
                add(vec![a, a + N, b + N, b]);
            }
        }
        add((part.points.len() - N..part.points.len()).rev().collect());
    }
    fn oval(&mut self, label: &'static str, joint: usize, center: [f64; 3], [x, y, z]: [f64; 3]) {
        let rings: [Ring; 9] = std::array::from_fn(|i| {
            let (s, c) = (-1.49 + 2.98 * i as f64 / 8.).sin_cos();
            [y * s, x * c, z * c, 0.]
        });
        self.loft(label, &rings, fixed(joint), V::from_array(center), 0.);
    }
    fn torso(&mut self) {
        let trunk = |y| {
            if y < 0.22 {
                blend(0, 1, 0.04, 0.22)(y)
            } else {
                blend(1, 2, 0.22, 0.46)(y)
            }
        };
        self.loft(
            "Polo",
            &[
                [0.019, 0.143, 0.093],
                [0.067, 0.148, 0.098],
                [0.080, 0.153, 0.101],
                [0.092, 0.148, 0.095],
                [0.102, 0.156, 0.10],
                [0.12, 0.152, 0.096],
                [0.155, 0.149, 0.094],
                [0.235, 0.158, 0.097],
                [0.33, 0.173, 0.112],
                [0.417, 0.183, 0.12],
                [0.48, 0.197, 0.104],
                [0.51, 0.199, 0.096],
                [0.542, 0.176, 0.084],
                [0.569, 0.092, 0.077],
            ]
            .map(ring),
            trunk,
            V::ZERO,
            0.,
        );
        self.loft(
            "Trim",
            &[
                [0.550, 0.104, 0.084],
                [0.566, 0.099, 0.081],
                [0.591, 0.077, 0.071],
            ]
            .map(ring),
            fixed(2),
            V::ZERO,
            0.,
        );
        self.loft(
            "Polo",
            &[
                [0.569, 0.085, 0.075],
                [0.578, 0.082, 0.074],
                [0.596, 0.076, 0.070],
            ]
            .map(ring),
            fixed(2),
            V::ZERO,
            0.,
        );
        self.loft(
            "Trim",
            &[
                [0.44, 0.013, 0.004, 0.115],
                [0.49, 0.015, 0.005, 0.102],
                [0.552, 0.014, 0.005, 0.083],
            ],
            fixed(2),
            V::ZERO,
            0.,
        );
        for (y, z) in [(0.462, 0.114), (0.497, 0.104), (0.532, 0.093)] {
            self.oval("White", 2, [0., y, z], [0.004, 0.004, 0.003]);
        }
        self.loft(
            "Slacks",
            &[
                [-0.093, 0.086, 0.074],
                [-0.065, 0.145, 0.091],
                [-0.02, 0.164, 0.109],
                [0.015, 0.16, 0.105],
                [0.059, 0.149, 0.099],
            ]
            .map(ring),
            fixed(0),
            V::ZERO,
            0.,
        );
        self.loft(
            "Rubber",
            &[[0.018, 0.161, 0.107], [0.052, 0.154, 0.104]].map(ring),
            fixed(0),
            V::ZERO,
            0.,
        );
        self.oval("Silver", 0, [0., 0.036, 0.107], [0.034, 0.020, 0.006]);
    }
    fn head(&mut self) {
        self.loft(
            "Skin",
            &[
                [0.524, 0.063, 0.060],
                [0.586, 0.057, 0.056],
                [0.638, 0.055, 0.055],
                [0.690, 0.068, 0.060],
            ]
            .map(ring),
            blend(2, 3, 0.54, 0.62),
            V::ZERO,
            0.,
        );
        self.loft(
            "Skin",
            &[
                [-0.114, 0.028, 0.037, 0.041],
                [-0.104, 0.047, 0.064, 0.029],
                [-0.08, 0.065, 0.083, 0.015],
                [-0.025, 0.077, 0.094, 0.005],
                [0.023, 0.078, 0.094, 0.],
                [0.074, 0.063, 0.076, 0.],
                [0.097, 0.027, 0.039, 0.],
            ],
            fixed(4),
            0.74 * V::Y,
            0.,
        );
        self.oval("Skin", 4, [0., 0.711, 0.095], [0.013, 0.020, 0.012]);
        for s in [-1., 1.] {
            self.oval("Skin", 4, [s * 0.075, 0.726, 0.], [0.012, 0.027, 0.016]);
        }
        self.loft(
            "White",
            &[
                [0.756, 0.085, 0.102],
                [0.775, 0.086, 0.103],
                [0.812, 0.081, 0.094],
                [0.84, 0.055, 0.059],
                [0.85, 0.013, 0.016],
            ]
            .map(ring),
            fixed(4),
            V::ZERO,
            0.,
        );
        self.loft(
            "Trim",
            &[[0.757, 0.086, 0.103], [0.766, 0.087, 0.104]].map(ring),
            fixed(4),
            V::ZERO,
            0.,
        );
        self.oval("White", 4, [0., 0.755, 0.108], [0.087, 0.008, 0.064]);
        self.oval("Trim", 4, [0., 0.85, 0.], [0.009, 0.005, 0.009]);
    }
    fn limbs(&mut self, k: usize, s: f64, lefty: bool) {
        let arm = 6 + k;
        let fore = 7 + k;
        let shoulder = 0.52 * V::Y;
        self.loft(
            "Polo",
            &[
                [0.132, 0.017, 0.019],
                [0.145, 0.043, 0.053],
                [0.173, 0.060, 0.069],
                [0.21, 0.066, 0.074],
                [0.253, 0.064, 0.071],
                [0.30, 0.06, 0.066],
                [0.313, 0.061, 0.065],
                [0.335, 0.058, 0.063],
            ]
            .map(ring),
            fixed(arm),
            shoulder,
            s,
        );
        self.loft(
            "Trim",
            &[[0.315, 0.063, 0.066], [0.335, 0.060, 0.064]].map(ring),
            fixed(arm),
            shoulder,
            s,
        );
        self.loft(
            "Skin",
            &[
                [0.30, 0.049, 0.053],
                [0.37, 0.052, 0.051],
                [0.414, 0.049, 0.049],
                [0.475, 0.04, 0.041],
                [0.505, 0.038, 0.04],
                [0.521, 0.036, 0.039],
                [0.538, 0.038, 0.04],
                [0.59, 0.041, 0.042],
                [0.662, 0.036, 0.037],
                [0.748, 0.027, 0.028],
                [0.794, 0.024, 0.024],
                [0.802, 0.018, 0.018],
            ]
            .map(ring),
            blend(arm, fore, 0.49, 0.55),
            shoulder,
            s,
        );
        if (s == 1.) != lefty {
            self.loft(
                "White",
                &[
                    [0.765, 0.029, 0.029],
                    [0.795, 0.026, 0.026],
                    [0.802, 0.021, 0.021],
                ]
                .map(ring),
                fixed(fore),
                shoulder,
                s,
            );
            self.loft(
                "Trim",
                &[[0.764, 0.0295, 0.0295], [0.769, 0.0295, 0.0295]].map(ring),
                fixed(fore),
                shoulder,
                s,
            );
        }
        let leg = V::X * (s * 0.098);
        let foot = 15 + k;
        self.loft(
            "Slacks",
            &[
                [-0.849, 0.058, 0.070, 0.015],
                [-0.829, 0.06, 0.068, 0.01],
                [-0.818, 0.063, 0.068, 0.006],
                [-0.799, 0.060, 0.064, 0.],
                [-0.775, 0.056, 0.061, 0.],
                [-0.729, 0.054, 0.059, 0.],
                [-0.625, 0.059, 0.067, 0.],
                [-0.531, 0.065, 0.073, 0.],
                [-0.467, 0.063, 0.071, 0.],
                [-0.446, 0.064, 0.071, 0.],
                [-0.427, 0.066, 0.069, 0.],
                [-0.410, 0.064, 0.071, 0.],
                [-0.349, 0.071, 0.078, 0.],
                [-0.241, 0.082, 0.089, 0.],
                [-0.135, 0.093, 0.100, 0.],
                [-0.055, 0.089, 0.09, 0.],
                [-0.015, 0.072, 0.079, 0.],
                [0.026, 0.048, 0.063, 0.],
            ],
            blend(13 + k, 14 + k, -0.39, -0.482),
            leg,
            0.,
        );
        self.loft(
            "Rubber",
            &[[-0.94, 0.056, 0.136, 0.062], [-0.929, 0.058, 0.14, 0.062]],
            fixed(foot),
            leg,
            0.,
        );
        self.loft(
            "White",
            &[
                [-0.929, 0.059, 0.14, 0.062],
                [-0.912, 0.059, 0.141, 0.062],
                [-0.905, 0.058, 0.139, 0.061],
                [-0.884, 0.055, 0.131, 0.058],
                [-0.869, 0.048, 0.115, 0.046],
                [-0.846, 0.046, 0.084, 0.021],
                [-0.826, 0.045, 0.071, 0.005],
            ],
            fixed(foot),
            leg,
            0.,
        );
        for (y, z) in [(-0.868, 0.145), (-0.859, 0.126), (-0.850, 0.108)] {
            self.oval("Canvas", foot, [leg.x, y, z], [0.026, 0.004, 0.01]);
        }
    }
}

fn matrix(p: V) -> String {
    format!(
        "((1,0,0,0),(0,1,0,0),(0,0,1,0),({},{},{},1))",
        p.x, p.y, p.z
    )
}
pub fn make_character(path: &Path, variant: &str, lefty: bool) -> Result<()> {
    let (polo, pants) = match variant {
        "blue" => ([0.034, 0.218, 0.469], [0.205, 0.236, 0.265]),
        "coral" => ([0.650, 0.136, 0.079], [0.024, 0.048, 0.095]),
        "pine" => ([0.024, 0.205, 0.128], [0.52, 0.446, 0.334]),
        _ => return Err("unknown outfit".into()),
    };
    let paints = [
        "Polo", "Slacks", "Skin", "White", "Rubber", "Trim", "Silver", "Canvas",
    ]
    .into_iter()
    .zip([
        polo,
        pants,
        [0.52, 0.275, 0.145],
        [0.84, 0.86, 0.85],
        [0.048, 0.055, 0.07],
        polo.map(|x| x * 0.52),
        [0.38, 0.42, 0.46],
        [0.52, 0.55, 0.57],
    ])
    .map(|(key, rgb)| (key, rgb, 0.66, 0.))
    .collect::<Vec<Paint>>();
    let mut source = layer("Golfer", "SkelRoot", &paints);
    skeleton(&mut source);
    let mut body = BodyMesh::default();
    body.torso();
    body.head();
    body.limbs(0, 1., lefty);
    body.limbs(4, -1., lefty);
    emit(path, source, body, &paints)
}

pub(crate) fn skeleton(source: &mut String) {
    let mut rest = offsets();
    rest[0] = 0.94 * V::Y;
    let mut bind = rest;
    for i in 1..bind.len() {
        bind[i] += bind[PARENT[i]];
    }
    let paths = joints();
    let rest = rest.map(matrix).join(", ");
    let bind = bind.map(matrix).join(", ");
    source.push_str(&format!(
        r#"    def Skeleton "Skeleton"
    {{
        uniform matrix4d[] bindTransforms = [{bind}]
        uniform token[] joints = {paths:?}
        uniform token[] jointNames = {NAMES:?}
        uniform matrix4d[] restTransforms = [{rest}]
    }}
"#
    ));
}
fn emit(path: &Path, mut source: String, body: BodyMesh, paints: &[Paint]) -> Result<()> {
    for (name, part) in body.0 {
        let mut mesh = Mesh::new(name, part.points, part.faces, name);
        mesh.normals = vec![V::ZERO; mesh.points.len()];
        for face in &mesh.faces {
            let [a, b, c] = [face[0], face[1], face[2]].map(|i| mesh.points[i]);
            let normal = (b - a).cross(c - a);
            for &i in face {
                mesh.normals[i] += normal;
            }
        }
        for normal in &mut mesh.normals {
            *normal /= normal.length().max(1e-10);
        }
        let ids = part.ids;
        let weights = part.weights;
        let ident = matrix(V::ZERO);
        let binding = format!(
            r#"        matrix4d primvars:skel:geomBindTransform = {ident}
        int[] primvars:skel:jointIndices = {ids:?} (
            elementSize = 2
            interpolation = "vertex"
        )
        float[] primvars:skel:jointWeights = {weights:?} (
            elementSize = 2
            interpolation = "vertex"
        )
        rel skel:skeleton = </Golfer/Skeleton>
"#
        );
        mesh.emit(&mut source, "Golfer", paints, Some(&binding));
    }
    source.push_str("}\n");
    export::save(path, &source)
}
pub fn build_library(folder: &Path, grasp: &Path) -> Result<()> {
    fs::create_dir_all(folder).map_err(error)?;
    for (suffix, lefty) in [("R", false), ("L", true)] {
        for key in ["blue", "coral", "pine"] {
            make_character(&folder.join(format!("{key}_{suffix}.usdc")), key, lefty)?;
        }
        for club in ["Driver", "3W", "7i", "PW"] {
            make_equipment(
                &folder.join(format!("{club}_{suffix}.usdc")),
                club,
                lefty,
                grasp,
            )?;
        }
    }
    Ok(())
}
