//! Procedural head, footwear, knee and sleeve sections in the posed frame.
use super::{golfer::*, *};
use std::array::from_fn;
fn unit(v: V) -> Result<V> {
    if v.length() < 1e-8 || !v.is_finite() {
        return Err("cannot orient degenerate golfer section".into());
    }
    Ok(v.normalize())
}
fn basis(section: &[Ring]) -> Result<M> {
    Ok(M::from_cols(
        unit(section[5][0] - section[5][10])?,
        unit(section[5][5] - section[5][15])?,
        unit(center(&section[section.len() - 1]) - center(&section[0]))?,
    ))
}
fn rounded(v: f64, power: f64) -> f64 {
    v.signum() * v.abs().powf(power)
}
fn latitude(j: usize) -> f64 {
    -1.565 + 3.13 * j as f64 / 11.
}
fn loft(rows: [[i32; 4]; 12], power: f64) -> Vec<Ring> {
    rows.into_iter()
        .map(|row| {
            let [z, w, front, back] = row.map(f64::from);
            from_fn(|i| {
                let (s, c) = angle(i).sin_cos();
                V::new(
                    w * rounded(c, power),
                    (front + back + (front - back) * rounded(s, power)) / 2.,
                    z,
                )
            })
        })
        .collect()
}
fn oval(w: f64, d: f64, h: f64) -> Vec<Ring> {
    (0..12)
        .map(|j| {
            let (a, b) = latitude(j).sin_cos();
            from_fn(|i| {
                let (s, c) = angle(i).sin_cos();
                V::new(w * b * c, d * b * s, h * a)
            })
        })
        .collect()
}
fn head(parts: &mut Strips, mm: f64) -> Result<()> {
    let origin = mean(&parts[5]);
    let axes = basis(&parts[5])? * mm;
    let mut place = |k: usize, mut rows: Vec<Ring>, offset: V| {
        for p in rows.iter_mut().flatten() {
            *p = origin + axes * (*p + offset);
        }
        parts[k] = rows;
    };
    let mut face = loft(
        [
            [-117, 1, 50, 47],
            [-111, 38, 80, 1],
            [-93, 65, 87, -55],
            [-72, 77, 90, -82],
            [-48, 85, 95, -96],
            [5, 88, 93, -102],
            [24, 86, 96, -103],
            [44, 85, 95, -102],
            [73, 82, 90, -97],
            [98, 67, 78, -84],
            [116, 42, 48, -59],
            [125, 1, 1, -1],
        ],
        0.91,
    );
    for (row, w) in face[2..6].iter_mut().zip([6., 7., 4., -2.]) {
        for (j, v) in row.iter_mut().enumerate() {
            v.y += w * angle(j).sin().max(0.).powi(2);
        }
    }
    place(5, face, V::ZERO);
    let nose = loft(
        [
            [-31, 1, 96, 94],
            [-29, 9, 104, 91],
            [-26, 15, 109, 88],
            [-22, 17, 114, 88],
            [-18, 15, 117, 88],
            [-13, 12, 116, 88],
            [-7, 10, 113, 87],
            [1, 9, 109, 88],
            [9, 9, 105, 88],
            [15, 10, 101, 86],
            [20, 8, 97, 87],
            [24, 1, 93, 91],
        ],
        1.,
    );
    place(6, nose, V::ZERO);
    let mut hair = oval(90., 79., 91.);
    for row in &mut hair {
        for (i, v) in row.iter_mut().enumerate() {
            v.z += 18. * angle(i).sin().max(0.);
        }
    }
    place(7, hair, V::new(0., -36., 20.));
    for (side, sign) in [(11, 1.), (26, -1.)] {
        let mut ear = oval(13., 17., 30.);
        for p in ear.iter_mut().flatten() {
            p.y -= p.z * 0.22;
        }
        place(side, ear, V::new(sign * 85., -10., -5.));
        let mut eye = oval(12., 4.5, 3.7);
        for p in eye.iter_mut().flatten() {
            p.y -= sign * p.x * 0.34;
        }
        place(side + 1, eye, V::new(sign * 33., 88., 8.));
    }
    let mut cap = loft(
        [
            [33, 82, 89, -98],
            [34, 95, 110, -115],
            [36, 98, 112, -117],
            [38, 99, 112, -118],
            [41, 99, 112, -118],
            [48, 99, 112, -118],
            [66, 98, 111, -116],
            [95, 94, 105, -109],
            [116, 83, 96, -98],
            [134, 64, 79, -82],
            [146, 40, 53, -57],
            [151, 2, 3, -3],
        ],
        1.,
    );
    for (j, row) in cap.iter_mut().enumerate() {
        for (i, v) in row.iter_mut().enumerate() {
            v.z += 7. * angle(i).sin() * latitude(j).cos();
        }
    }
    place(8, cap, V::ZERO);
    let mut brim = oval(96., 66., 4.3);
    for p in brim.iter_mut().flatten() {
        p.z -= 22. * (p.x / 96.).powi(2) + 0.095 * p.y;
    }
    place(9, brim, V::new(0., 121., 52.));
    place(10, oval(11., 11., 5.), V::new(0., 0., 152.));
    Ok(())
}
fn shoes(parts: &mut Strips, side: usize, mm: f64) -> Result<()> {
    let base = side + 4;
    let axes = basis(&parts[base])?;
    let origin = mean(&parts[base]);
    let mut sole = loft(
        [
            [0, 1, 2, -2],
            [0, 46, 132, -134],
            [1, 52, 141, -141],
            [3, 56, 145, -145],
            [6, 58, 147, -147],
            [9, 59, 148, -148],
            [13, 60, 149, -149],
            [16, 60, 149, -149],
            [19, 59, 148, -148],
            [21, 57, 146, -146],
            [22, 50, 139, -139],
            [23, 1, 1, -1],
        ],
        0.68,
    );
    let mut upper = loft(
        [
            [14, 4, 3, -3],
            [15, 54, 142, -142],
            [17, 59, 148, -148],
            [20, 60, 149, -149],
            [26, 60, 149, -149],
            [29, 59, 147, -147],
            [36, 58, 144, -146],
            [47, 57, 136, -142],
            [56, 54, 98, -140],
            [69, 52, 59, -136],
            [88, 43, 7, -129],
            [96, 2, -60, -64],
        ],
        0.68,
    );
    for p in sole.iter_mut().chain(&mut upper).flatten() {
        p.x *= 1. - 0.14 * (-((p.y + 50.) / 50.).powi(2)).exp() + 0.062 * (p.y / 45.).tanh();
        p.z += 10. * ((p.y - 82.) / 67.).max(0.).powi(2);
    }
    let mut collar = loft(
        [
            [25, 1, -69, -71],
            [30, 44, -9, -139],
            [41, 51, -4, -143],
            [52, 54, 0, -143],
            [63, 55, 3, -143],
            [77, 56, 4, -143],
            [89, 55, 0, -142],
            [95, 55, -1, -141],
            [101, 54, -3, -140],
            [104, 51, -5, -136],
            [103, 43, -15, -129],
            [89, 1, -69, -71],
        ],
        0.85,
    );
    for row in &mut collar {
        for (j, v) in row.iter_mut().enumerate() {
            v.z -= 10. * angle(j).sin().max(0.);
        }
    }
    let mut surfaces = vec![sole, upper, collar];
    for i in 0..3 {
        let mut lace = oval(36., 4., 3.5);
        for p in lace.iter_mut().flatten() {
            p.z += 88. - 7. * i as f64 - 11. * (p.x / 36.).powi(2);
            p.y += 11. + 18. * i as f64 + if i == 1 { -0.22 * p.x } else { 0.22 * p.x };
        }
        surfaces.push(lace);
    }
    for row in surfaces.iter_mut().flatten().flatten() {
        row.z += (-axes.y_axis.z).max(0.) * (row.y - 77.).max(0.) * 0.62;
        *row = origin + mm * axes * *row;
    }
    let floor = surfaces[0]
        .iter()
        .flatten()
        .map(|v| v.z)
        .fold(f64::INFINITY, f64::min);
    for (k, mut part) in surfaces.into_iter().enumerate() {
        for p in part.iter_mut().flatten() {
            p.z -= floor;
        }
        parts[base + k] = part;
    }
    Ok(())
}

pub fn width(rows: &mut [Ring], weights: &[f64]) {
    for (ring, &weight) in rows.iter_mut().zip(weights) {
        let origin = center(ring);
        for point in ring {
            *point = origin + (*point - origin) * weight;
        }
    }
}
fn shift(ring: &mut Ring, amount: V) {
    for v in ring {
        *v += amount;
    }
}
fn join(parts: &mut Strips, side: usize, mm: f64) -> Result<()> {
    let (thigh, calf) = (side + 2, side + 3);
    let upper = unit(center(&parts[thigh][4]) - center(&parts[thigh][2]))?;
    let lower = unit(center(&parts[calf][4]) - center(&parts[calf][1]))?;
    let knee = center(&parts[calf][1]).lerp(center(&parts[calf][2]), 0.25);
    let axis = unit(upper + lower)?;
    for (section, first, length, width) in [
        (thigh, 4, [-29., 11., 38.], [81., 80., 55.]),
        (calf, 0, [-30., 6., 50.], [53., 80., 78.]),
    ] {
        let lateral = parts[section][3][0] - parts[section][3][10];
        let lateral = unit(lateral - axis * lateral.dot(axis))?;
        let front = lateral.cross(axis);
        for i in 0..3 {
            parts[section][first + i] = from_fn(|j| {
                let (s, c) = angle(j).sin_cos();
                knee + mm * (axis * length[i] + width[i] * (c * lateral + 1.08 * s * front))
            });
        }
    }
    let delta = center(&parts[0][2]) - center(&parts[thigh][1]);
    shift(&mut parts[thigh][0], 0.36 * delta);
    shift(&mut parts[thigh][1], 0.12 * delta);
    width(&mut parts[thigh][..4], &[1., 0.86, 0.98, 0.99]);
    width(&mut parts[calf][3..], &[0.97, 0.96, 0.95, 0.97, 1.]);
    let correction = center(&parts[side + 6][6]) - center(&parts[calf][7]);
    shift(&mut parts[calf][7], correction);
    let (arm, shirt, forearm) = (side + 10, side + 11, side + 12);
    let shoulder = center(&parts[arm][2]);
    let end = center(&parts[arm][4]);
    let chest = center(&parts[2][6]);
    for (row, weight) in parts[arm].iter_mut().zip([0.14, 0.23, 0.42, 0.74]) {
        shift(row, shoulder.lerp(end, weight) - center(row));
    }
    for (row, weight) in parts[shirt].iter_mut().zip([0.26, 0.14, 0.03]) {
        shift(row, weight * (chest - shoulder));
    }
    width(&mut parts[shirt], &[1.2, 1.18, 1.04, 1., 0.96, 0.96, 1.]);
    width(&mut parts[forearm], &[1., 1.04, 0.97, 0.95, 1.06, 1., 1.]);
    Ok(())
}
fn grip(parts: &mut Strips, mm: f64) -> Result<()> {
    let lead = mean(&parts[24]);
    let trail = mean(&parts[39]);
    let shaft = unit(lead - trail)?;
    for (k, origin, sign) in [(24, lead, 1.), (39, trail, -1.)] {
        let front = origin - center(&parts[k - 1][3]);
        let front = unit(front - shaft * front.dot(shaft))?;
        let basis = M::from_cols(shaft.cross(front), front, shaft);
        let z = [
            -45., -43., -36., -28., -20., -10., 10., 20., 28., 36., 43., 45.,
        ];
        let widths = [3., 24., 37., 40., 43., 44., 44., 43., 40., 37., 24., 3.];
        for (row, (height, w)) in parts[k].iter_mut().zip(z.into_iter().zip(widths)) {
            *row = from_fn(|j| {
                let (s, c) = angle(j).sin_cos();
                let bias = sign
                    * 9.
                    * (sign * c).max(0.).powi(4)
                    * (-((height + 9.) / 29f64).powi(2)).exp();
                V::new(
                    w * rounded(c, 0.79) + bias,
                    0.91 * w * rounded(s, 0.85),
                    height,
                )
            });
        }
        let offset = mean(&parts[k]);
        for v in parts[k].iter_mut().flatten() {
            *v = origin + basis * (*v - offset) * mm;
        }
    }
    Ok(())
}
pub fn reshape(parts: &mut Strips) -> Result<()> {
    validate(parts)?;
    let mm = parts[1][0][0].distance(parts[1][0][10]) / 334.;
    head(parts, mm)?;
    width(&mut parts[4], &[1., 1., 1., 0.94, 0.89, 0.96, 1., 1.]);
    width(
        &mut parts[2],
        &[1.03, 1.01, 1.01, 1.04, 1.04, 1.03, 1.02, 1., 1., 1.],
    );
    parts[2][0] = from_fn(|i| parts[1][0][i].lerp(parts[1][1][i], 0.72));
    width(&mut parts[2][..1], &[0.976]);
    width(&mut parts[0], &[1., 1.03, 1.02, 1.]);
    parts[0][3] = from_fn(|i| parts[1][0][i].lerp(parts[1][1][i], 0.45));
    width(&mut parts[0][3..], &[0.97]);
    for side in [11, 26] {
        shoes(parts, side, mm)?;
        join(parts, side, mm)?;
    }
    grip(parts, mm)
}
