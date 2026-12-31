//! Fit a continuous glove and hand around the same joint chains as the
//! inspection skeleton. Coordinates stay in shaft-frame mm until export.
use super::*;
use crate::video_club::motion::reference::pchip;
use std::{array::from_fn, f64::consts::TAU};

mod asset;
pub mod legacy;
mod surface;
mod volume;
pub use asset::run;
const SIDES: usize = 16;
pub type Ring = [V; SIDES];
pub type Sweep = Vec<Ring>;
pub type Hand = Vec<Sweep>;

pub fn sweep(centers: &[V], radii: &[f64], reference: V, width: f64) -> Result<Sweep> {
    if centers.len() != radii.len() || centers.len() < 2 || !width.is_finite() || width <= 0. {
        return Err("invalid grip sections".into());
    }
    (0..centers.len())
        .map(|i| {
            let tangent = (centers[(i + 1).min(centers.len() - 1)] - centers[i.saturating_sub(1)])
                .normalize();
            let a = reference.cross(tangent).normalize();
            let b = tangent.cross(a);
            if !a.is_finite() || !centers[i].is_finite() || !radii[i].is_finite() || radii[i] <= 0.
            {
                return Err("degenerate grip direction".into());
            }
            Ok(from_fn(|k| {
                let (s, c) = (k as f64 * TAU / SIDES as f64).sin_cos();
                centers[i] + radii[i] * (a * c + b * width * s)
            }))
        })
        .collect()
}
fn digits(points: &[V], thumb: bool, little: bool) -> Result<Sweep> {
    let chain = &points[points.len() - 4..];
    let scale = if thumb {
        1.04
    } else if little {
        0.92
    } else {
        1.
    };
    let t = [
        0., 0.25, 0.49, 0.80, 1., 1.17, 1.37, 1.63, 1.87, 2., 2.2, 2.5, 2.73, 2.9, 3.,
    ];
    let mut path = t
        .map(|v| {
            V::from_array(from_fn(|k| {
                pchip(v, &[0., 1., 2., 3.], &from_fn::<_, 4, _>(|i| chain[i][k]))
            }))
        })
        .to_vec();
    let direction = (chain[3] - chain[2]).normalize();
    path.extend([3.1, 4.4].map(|u| chain[3] + u * direction));
    let sizes = if thumb {
        [
            17., 18., 17., 16., 15., 14., 13., 12., 11., 11., 10., 10., 9.8, 9., 7., 5., 0.6,
        ]
    } else {
        [
            12.2, 11.1, 10.5, 9.9, 10.2, 9.7, 9.2, 9.0, 9., 9.5, 9.1, 9.2, 9., 8.6, 7., 4., 0.5,
        ]
    };
    sweep(
        &path,
        &sizes.map(|x| scale * x),
        if thumb { V::Y } else { V::Z },
        1.,
    )
}
fn pads<const N: usize>(
    points: [[i32; 3]; N],
    radii: [i32; N],
    reference: V,
    width: f64,
) -> Result<Sweep> {
    sweep(
        &points.map(|v| V::from_array(v.map(f64::from))),
        &radii.map(f64::from),
        reference,
        width,
    )
}
pub fn hands() -> Result<[Hand; 2]> {
    let layout = fingers::layout();
    let mut out = [vec![], vec![]];
    for (i, hand) in out.iter_mut().enumerate() {
        let p = &layout.points[i * 25..(i + 1) * 25];
        for (k, j) in [1, 5, 10, 15, 20].into_iter().enumerate() {
            hand.push(digits(
                &p[j..j + if k == 0 { 4 } else { 5 }],
                k == 0,
                k == 4,
            )?);
        }
        for j in [5, 10, 15, 20] {
            let (wrist, base, mcp) = (p[0], p[j], p[j + 1]);
            hand.push(sweep(
                &[
                    wrist,
                    (wrist + base) * 0.5,
                    base,
                    base.lerp(mcp, 0.36),
                    base.lerp(mcp, 0.68),
                    mcp,
                ],
                &[20., 20., 17., 16., 15., 13.],
                V::Z,
                1.05,
            )?);
        }
    }
    out[0].extend([
        pads(
            [
                [46, -73, 65],
                [44, -66, 60],
                [41, -51, 49],
                [39, -35, 39],
                [39, -23, 27],
                [37, -17, 15],
                [34, -12, 4],
            ],
            [18, 23, 24, 23, 21, 18, 12],
            V::X,
            1.07,
        )?,
        pads(
            [
                [34, -39, 56],
                [27, -15, 49],
                [17, -22, 38],
                [6, -25, 26],
                [-2, -25, 12],
                [-6, -24, -7],
            ],
            [14, 15, 15, 14, 13, 10],
            V::X,
            1.02,
        )?,
        pads(
            [
                [34, -26, 61],
                [37, -18, 49],
                [37, -1, 37],
                [33, -12, 24],
                [28, -19, 12],
                [22, -23, 0],
                [19, -22, -10],
            ],
            [16, 21, 22, 23, 21, 15, 9],
            V::X,
            1.12,
        )?,
    ]);
    out[1].extend([
        pads(
            [
                [-61, -51, 9],
                [-57, -46, 1],
                [-52, -37, -12],
                [-46, -28, -23],
                [-42, -21, -35],
                [-40, -14, -50],
                [-37, -10, -63],
            ],
            [17, 23, 24, 23, 21, 17, 12],
            V::X,
            1.09,
        )?,
        pads(
            [
                [-45, -32, -5],
                [-35, -12, -9],
                [-29, -23, -15],
                [-20, -32, -21],
                [-11, -36, -25],
                [-4, -37, -29],
                [1, -34, -34],
                [4, -31, -41],
            ],
            [12, 15, 16, 17, 16, 14, 10, 3],
            V::Y,
            0.86,
        )?,
        pads(
            [
                [-44, -22, -18],
                [-40, -14, -23],
                [-40, -10, -32],
                [-35, -20, -42],
                [-28, -27, -52],
                [-23, -29, -62],
                [-19, -25, -70],
            ],
            [14, 18, 20, 21, 18, 13, 6],
            V::X,
            1.06,
        )?,
        pads(
            [
                [-29, -25, -8],
                [-24, -30, -18],
                [-18, -35, -27],
                [-13, -37, -39],
                [-8, -35, -49],
                [0, -29, -60],
                [5, -24, -67],
            ],
            [9, 13, 15, 16, 14, 12, 8],
            V::X,
            1.1,
        )?,
    ]);
    Ok(out)
}

pub struct Surface {
    pub points: Vec<V>,
    pub normals: Vec<V>,
    pub faces: Vec<[usize; 3]>,
}
pub fn sculpt() -> Result<[Surface; 2]> {
    volume::surfaces(&hands()?)
}

/// Extract a closed positive-inside scalar field on an x-major 1 mm grid.
/// The first and last voxel layer on each axis must be exterior. The extra
/// border supports central differences even at the nearest crossing.
pub(crate) fn triangulate_filled(shape: [usize; 3], values: &[f32]) -> Result<Surface> {
    if !shape.iter().all(|n| (3..=256).contains(n))
        || values.len() != shape.iter().product::<usize>()
    {
        return Err("invalid scalar volume dimensions".into());
    }
    let padded = shape.map(|n| n + 2);
    let grid = volume::Grid {
        origin: V::splat(-1.),
        shape: padded,
        stride: [padded[1] * padded[2], padded[2], 1],
        n: padded.iter().product(),
    };
    let mut data = vec![0.; grid.n];
    for x in 0..padded[0] {
        for y in 0..padded[1] {
            for z in 0..padded[2] {
                let [i, j, k] = from_fn(|d| [x, y, z][d].clamp(1, shape[d]) - 1);
                let a = values[(i * shape[1] + j) * shape[2] + k];
                if !a.is_finite()
                    || (a >= 0.
                        && (x == 0
                            || y == 0
                            || z == 0
                            || x > shape[0]
                            || y > shape[1]
                            || z > shape[2]))
                {
                    return Err("nonfinite or clipped isosurface".into());
                }
                data[grid.index([x, y, z])] = a;
            }
        }
    }
    surface::triangulate(&grid, &data)
}

#[test]
fn skeleton_landmarks_center_each_digit() {
    let layout = fingers::layout();
    for (i, hand) in hands().unwrap().iter().enumerate() {
        for (digit, path) in hand.iter().take(5).enumerate() {
            let start = i * 25 + if digit == 0 { 1 } else { 6 + (digit - 1) * 5 };
            for (j, k) in [0, 4, 9, 14].into_iter().enumerate() {
                let center = path[k].iter().sum::<V>() / SIDES as f64;
                assert!(layout.points[start + j].abs_diff_eq(center, 1e-9));
            }
        }
    }
    assert!(sweep(&[V::ZERO, V::ZERO], &[1., 1.], V::Y, 1.).is_err());
}
