//! Earlier procedural grasp retained separately from the fitted iron grip.
//! Pose channels use the scan coordinate frame with the Y sign reversed.
use super::*;
use std::collections::BTreeMap;
pub mod audit;
mod fit;
pub use fit::{cuffs, fit_nails, placed, Band, Placed};
pub const MIRROR: V = V::new(1., -1., 1.);
pub const WRISTS: [V; 2] = [V::new(35., -34., 64.), V::new(-36., -39., -19.)];
pub const FRACTION: [f64; 5] = [0., 0.09, 0.25, 0.56, 1.];
pub const SIDES_LABEL: [&str; 2] = ["Lead", "Trail"];
pub type Parts = BTreeMap<String, (&'static str, Sweep)>;
fn unit(v: V) -> Result<V> {
    if !v.is_finite() || v.length() <= 1e-9 {
        return Err("degenerate grip direction".into());
    }
    Ok(v.normalize())
}
pub fn frame(pose: &Value, length: f64) -> Result<(V, M)> {
    let socket = point(&pose["socket"])? * MIRROR;
    let shaft = unit(point(&pose["shaft"])? * MIRROR)?;
    let normal = V::from_array([
        number(&pose["face"][0][0])?,
        number(&pose["face"][1][0])?,
        number(&pose["face"][2][0])?,
    ]) * MIRROR;
    let side = unit(shaft.cross(normal))?;
    if !socket.is_finite() || !(length > 0.25 && length < 2.) {
        return Err("invalid shaft length or socket".into());
    }
    Ok((
        socket + (length - 0.1) * shaft,
        M::from_cols(side.cross(shaft), side, shaft).transpose(),
    ))
}
pub fn wrist_targets(pose: &Value, length: f64) -> Result<[V; 2]> {
    let (center, axes) = frame(pose, length)?;
    Ok(WRISTS.map(|v| (center + 0.001 * axes.transpose() * v) * MIRROR))
}
fn arm_path(root: V, elbow: V) -> [V; 5] {
    let mut path = FRACTION.map(|u| root.lerp(elbow, u));
    for v in &mut path[1..4] {
        let fade = ((203. - v.z) / 50.).clamp(0., 1.)
            * ((128. - v.x.abs()) / 46.).clamp(0., 1.)
            * ((85. - root.x.signum() * elbow.x) / 55.).clamp(0., 1.);
        let floor = -(72. * 72. - 0.58 * v.x * v.x).max(0.).sqrt();
        v.y += fade * (floor - v.y).min(0.);
    }
    path
}
pub fn forearm_offsets(
    pose: &Value,
    length: f64,
    side: usize,
    fractions: &[f64],
) -> Result<Vec<V>> {
    let (center, axes) = frame(pose, length)?;
    let wrist = *WRISTS.get(side).ok_or("unknown wrist")?;
    let elbow = 1000. * axes * (point(&pose["elbows"][side])? * MIRROR - center);
    let correction = arm_path(wrist, elbow);
    let value = |i: usize| correction[i].y - wrist.lerp(elbow, FRACTION[i]).y;
    fractions
        .iter()
        .map(|&f| {
            if !f.is_finite() {
                return Err("invalid forearm sample".into());
            }
            let x = f.clamp(0., 1.);
            let i = FRACTION.partition_point(|&p| p < x).saturating_sub(1);
            let u = (x - FRACTION[i]) / (FRACTION[i + 1] - FRACTION[i]);
            Ok(axes.row(1) * 0.001 * (value(i) * (1. - u) + u * value(i + 1)))
        })
        .collect()
}
fn palm(sign: f64, z0: f64) -> Sweep {
    [
        [-42, 28, 1, 2, 2],
        [-39, 29, 8, 15, 1],
        [-32, 30, 13, 23, 2],
        [-20, 32, 16, 28, 0],
        [-5, 34, 18, 31, -2],
        [9, 36, 20, 34, -6],
        [21, 37, 21, 33, -10],
        [30, 37, 20, 30, -14],
        [37, 36, 16, 25, -15],
        [42, 36, 8, 14, -18],
        [44, 36, 1, 1, -18],
    ]
    .map(|row| {
        let [z, x, rx, ry, y] = row.map(f64::from);
        from_fn(|i| {
            let (s, c) = (i as f64 * TAU / SIDES as f64).sin_cos();
            V::new(sign * x + c * rx, y + c * rx * 0.12 * sign + s * ry, z + z0)
        })
    })
    .to_vec()
}
fn nail(path: &[V], width: &[f64]) -> Result<Sweep> {
    let n = path.len();
    (n - 6..n - 1)
        .map(|i| {
            let at = |k: usize| {
                let normal = path[k].with_z(0.).normalize();
                path[k] + normal * (width[k] - 0.55)
            };
            let tangent = unit(at((i + 1).min(n - 2)) - at(i.saturating_sub(1).max(n - 6)))?;
            let a = unit(path[i].with_z(0.).cross(tangent))?;
            let b = tangent.cross(a);
            let w = [1., 4.7, 5.5, 4.9, 1.][i + 6 - n];
            Ok(from_fn(|k| {
                let (s, c) = (k as f64 * TAU / SIDES as f64).sin_cos();
                at(i) + w * (a * c + b * 0.17 * s)
            }))
        })
        .collect()
}
pub fn hold() -> Result<Parts> {
    let mut parts = Parts::new();
    for (i, side) in SIDES_LABEL.into_iter().enumerate() {
        let (sign, z0, mat) = if i == 0 {
            (1., 39., "Glove")
        } else {
            (-1., -32., "Skin")
        };
        let mut add = |name: &str, data: Sweep, material| {
            parts.insert(format!("{side}{name}"), (material, data));
        };
        add("Palm", palm(sign, z0), mat);
        for (name, level, radius, arc) in [
            ("Little", 29., 8.6, 166.),
            ("Ring", 10., 9.7, 185.),
            ("Middle", -10., 10.1, 192.),
            ("Index", -30., 9.5, 187.),
        ] {
            let (points, width) = if i == 1 && name == "Little" {
                let mut hold = [
                    [-33, 11, -10],
                    [-32, 17, -9],
                    [-30, 22, -7],
                    [-26, 28, -6],
                    [-21, 33, -1],
                    [-15, 36, 4],
                    [-8, 38, 8],
                    [0, 38, 11],
                    [8, 37, 13],
                    [14, 35, 14],
                    [18, 33, 15],
                    [20, 31, 15],
                ]
                .map(|p| V::from_array(p.map(f64::from)));
                hold[7].y = 38.5;
                (
                    hold.to_vec(),
                    vec![8., 9., 9., 8.5, 8.3, 8.7, 8.5, 8.1, 7.9, 7.4, 5.7, 1.],
                )
            } else {
                let width = [
                    1.04, 1.06, 1.04, 1.01, 1., 0.98, 0.94, 0.99, 1.01, 0.98, 0.95, 0.92, 0.94,
                    0.95, 0.92, 0.89, 0.81, 0.58, 0.12,
                ]
                .map(|w| w * radius);
                let mut r = width.map(|w| w + 14.65);
                for (v, offset) in r.iter_mut().zip([14., 11.7, 8.9, 5.1, 2.4, 0.95]) {
                    *v += offset;
                }
                for (v, offset) in r.iter_mut().zip([-1.3, -1., -0.8, -0.5, -0.2]) {
                    *v += offset * level / 30.;
                }
                let tip = r[15];
                r[16..].fill(tip);
                let points = r
                    .into_iter()
                    .enumerate()
                    .map(|(k, d)| {
                        let angle = (32. + (arc - 32.) * k as f64 / 18.).to_radians();
                        let (s, c) = angle.sin_cos();
                        let mut z = z0 + level - 3. * s - 4. * angle / std::f64::consts::PI;
                        if i == 1 {
                            z += 5. + 4. * s;
                            if name == "Index" {
                                z -= 5. * s + 2.;
                            }
                        }
                        V::new(sign * d * c, d * s, z)
                    })
                    .collect::<Vec<_>>();
                (points, width.to_vec())
            };
            add(name, sweep(&points, &width, V::Z, 1.04)?, mat);
            if i == 1 {
                add(&format!("{name}Nail"), nail(&points, &width)?, "Nail");
            }
        }
        let thumb = if i == 0 {
            [
                [43., -21., 56.],
                [39., -25., 44.],
                [32., -28., 34.],
                [24., -29., 26.],
                [15., -28., 17.],
                [7., -25., 8.],
                [2., -24.4, -2.],
                [-2., -24., -14.],
                [-4., -23.5, -24.],
                [-4., -23.3, -30.],
                [-4., -23.3, -33.],
            ]
        } else {
            [
                [-48., -25., -12.],
                [-39., -35., -17.],
                [-29., -41., -23.],
                [-19., -44., -31.],
                [-10., -41., -39.],
                [-5., -33., -46.],
                [0., -28., -54.],
                [5., -23.9, -60.],
                [9., -21.9, -67.],
                [11., -21., -71.],
                [11., -21., -74.],
            ]
        };
        add(
            "Thumb",
            sweep(
                &thumb.map(V::from_array),
                &[9., 16., 18., 16., 14., 12., 10.7, 10.5, 10., 7.5, 1.],
                V::Y,
                0.90,
            )?,
            mat,
        );
        if i == 1 {
            let points = [
                [6., -31.6, -58.],
                [7., -31.3, -61.],
                [9., -30.3, -65.],
                [11., -28.7, -68.],
                [12., -26.2, -71.],
            ]
            .map(V::from_array);
            add(
                "ThumbNail",
                sweep(&points, &[1., 5.3, 6.7, 5.9, 1.], -V::Y, 0.17)?,
                "Nail",
            );
        } else {
            add(
                "Tab",
                pads(
                    [
                        [48, -15, 51],
                        [52, -12, 51],
                        [54, -7, 51],
                        [54, 0, 51],
                        [52, 6, 51],
                        [48, 12, 51],
                    ],
                    [6, 14, 15, 15, 14, 6],
                    V::X,
                    0.24,
                )?,
                "Thread",
            );
            add(
                "Patch",
                pads(
                    [
                        [52, -15, 51],
                        [55, -11, 51],
                        [56, -7, 51],
                        [56, 0, 51],
                        [54, 6, 51],
                        [50, 10, 51],
                    ],
                    [6, 12, 13, 13, 12, 6],
                    V::X,
                    0.22,
                )?,
                mat,
            );
        }
    }
    Ok(parts)
}

fn hands() -> Result<[Hand; 2]> {
    let parts = hold()?;
    let mut groups = [vec![], vec![]];
    for i in 0..2 {
        let side = SIDES_LABEL[i];
        let mat = if i == 0 { "Glove" } else { "Skin" };
        let sign = if i == 0 { 1. } else { -1. };
        let wrist = WRISTS[i];
        let mut sweeps = parts
            .iter()
            .filter(|(key, item)| key.starts_with(side) && item.0 == mat && !key.ends_with("Patch"))
            .map(|(_, (_, v))| v.clone())
            .collect::<Hand>();
        let heel = [
            V::new(sign * 34., -4., wrist.z - 37.),
            V::new(sign * 36., -10., wrist.z - 24.),
            V::new(sign * 35., -21., wrist.z - 12.),
            wrist,
            wrist + V::new(sign * 2., 0., 9.),
            wrist + V::new(sign * 3., 0., 14.),
        ];
        sweeps.push(sweep(&heel, &[12., 20., 23., 23., 22., 13.], V::X, 1.12)?);
        if i == 0 {
            sweeps.push(pads(
                [
                    [35, -17, 51],
                    [35, -18, 34],
                    [30, -17, 21],
                    [25, -13, 9],
                    [21, -9, 3],
                ],
                [17, 19, 18, 14, 8],
                V::X,
                0.92,
            )?);
            sweeps.push(pads(
                [
                    [37, -8, 65],
                    [32, -21, 48],
                    [28, -25, 36],
                    [21, -27, 24],
                    [13, -26, 16],
                ],
                [16, 19, 17, 13, 7],
                V::Y,
                0.79,
            )?);
        } else {
            sweeps.push(pads(
                [
                    [-31, -26, -3],
                    [-25, -34, -7],
                    [-16, -38, -10],
                    [-5, -38, -16],
                    [1, -35, -22],
                    [4, -30, -37],
                ],
                [19, 22, 22, 20, 14, 5],
                V::Y,
                0.75,
            )?);
            sweeps.push(pads(
                [
                    [-28, -24, -17],
                    [-17, -29, -27],
                    [-5, -29, -38],
                    [-3, -30, -51],
                ],
                [22, 20, 15, 8],
                V::Y,
                0.86,
            )?);
        }
        groups[i] = sweeps;
    }
    Ok(groups)
}
pub fn prepare(path: &Path) -> Result<()> {
    if path.exists() {
        return Err("expected new grasp archive".into());
    }
    asset::write_archive(path, &volume::surfaces(&hands()?)?)
}
pub fn run(args: &[String]) -> Result<()> {
    let [path] = args else {
        return Err("expected omni-grasp OUTPUT_NPZ".into());
    };
    prepare(Path::new(path))
}

#[cfg(test)]
mod tests;
