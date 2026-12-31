//! Surface-following panels. Ring interpolation wraps at the strip seam.
use super::{golfer::*, tailor::width, *};
pub struct Panels {
    pub points: Vec<V>,
    pub uv: Vec<[f64; 2]>,
    pub faces: Vec<Vec<usize>>,
    pub materials: Vec<&'static str>,
}
fn crease(strips: &mut Strips, k: usize, strength: &[f64], offset: f64, scale: f64) {
    for (j, (row, &depth)) in strips[k].iter_mut().zip(strength).enumerate() {
        let origin = center(row);
        for (i, p) in row.iter_mut().enumerate() {
            let folds = (6. * angle(i) + j as f64 * 1.6 + offset).sin()
                + 0.57 * (3. * angle(i) - j as f64 * 2.3 + offset).sin();
            let radial = *p - origin;
            *p += radial / radial.length().max(1e-9) * (depth * folds * scale * 0.001);
        }
    }
}
pub fn tailor(parts: &mut Strips) -> Result<f64> {
    validate(parts)?;
    let scale = parts[1][0][0].distance(parts[1][0][10]) / 0.334;
    crease(
        parts,
        2,
        &[0., 5., 9., 7., 5., 3., 2., 1., 0., 0.],
        0.,
        scale,
    );
    for side in [11, 26] {
        crease(
            parts,
            side + 2,
            &[0., 3., 3., 4., 5., 2., 0.],
            side as f64,
            scale,
        );
        crease(
            parts,
            side + 3,
            &[0., 5., 7., 4., 3., 5., 1., 0.],
            side as f64,
            scale,
        );
        crease(
            parts,
            side + 11,
            &[0., 1., 2., 4., 4., 1., 0.],
            side as f64,
            scale,
        );
    }
    width(&mut parts[5][..5], &[0.81, 0.84, 0.89, 0.95, 0.99]);
    Ok(scale)
}
pub fn details(strips: &Strips, scale: f64, replace_hands: bool) -> Result<Panels> {
    validate(strips)?;
    let mut out = Panels {
        points: vec![],
        uv: vec![],
        faces: vec![],
        materials: vec![],
    };
    let mut panel = |part: usize,
                     material: &'static str,
                     levels: &[f64],
                     centerline: &[f64],
                     widths: &[f64],
                     lift: &[f64],
                     count: usize| {
        let rows = &strips[part];
        let start = out.points.len();
        for (i, &level) in levels.iter().enumerate() {
            let j = (level as usize).min(rows.len() - 2);
            let section: Ring =
                std::array::from_fn(|k| rows[j][k].lerp(rows[j + 1][k], level - j as f64));
            let mid = center(&section);
            for k in 0..count {
                let u = centerline[i % centerline.len()]
                    + widths[i % widths.len()] * (2. * k as f64 / (count - 1) as f64 - 1.);
                let a = u.floor().rem_euclid(20.) as usize;
                let p = section[a].lerp(section[(a + 1) % 20], u - u.floor());
                let d = p - mid;
                out.points
                    .push(p + d / d.length().max(1e-9) * (scale * 0.001 * lift[i % lift.len()]));
                out.uv.push([k as f64 / 10., i as f64 / 10.]);
                if i + 1 < levels.len()
                    && k + 1 < count
                    && !(replace_hands && matches!(material, "Skin" | "Glove"))
                {
                    let id = start + i * count + k;
                    out.faces.push(vec![id, id + count, id + count + 1, id + 1]);
                    out.materials.push(material);
                }
            }
        }
    };
    panel(
        2,
        "Collar",
        &[4.65, 5., 6., 7., 7.8],
        &[5.],
        &[0.19, 0.18, 0.18, 0.26, 0.39],
        &[3.],
        5,
    );
    for t in [4.85, 5.44, 6.32] {
        panel(
            2,
            "Cap",
            &[t - 0.05, t, t + 0.05],
            &[5.],
            &[0.04, 0.08, 0.04],
            &[4., 6., 4.],
            5,
        );
    }
    for s in [-1., 1.] {
        panel(
            2,
            "Collar",
            &[5.55, 6., 7., 7.9],
            &[0.88, 0.76, 0.84, 1.34].map(|v| 5. + s * v),
            &[0.025, 0.32, 0.63, 0.92],
            &[6., 8., 12., 15.],
            5,
        );
        for d in [2., 6.] {
            panel(
                1,
                "Trousers",
                &[0., 0.5, 1.],
                &[5. + s * d],
                &[0.14],
                &[1., 4., 1.],
                5,
            );
        }
        panel(
            5,
            "Hair",
            &[6.04, 6.15],
            &[5. + s * 1.26],
            &[0.65],
            &[5.],
            5,
        );
    }
    panel(1, "ShoeTrim", &[0.08, 0.92], &[5.], &[0.59], &[5.], 5);
    panel(1, "Belt", &[0.22, 0.78], &[5.], &[0.41], &[6.], 5);
    panel(
        5,
        "Lip",
        &[3.92, 4., 4.08],
        &[5.],
        &[0.48, 0.85, 0.44],
        &[1., 3., 1.],
        5,
    );
    panel(8, "Trim", &[4.51, 4.78], &[10.], &[10.], &[1.6], 21);
    for side in [11, 26] {
        panel(
            side + 3,
            "Trousers",
            &[4.84, 5., 5.27, 5.52],
            &[10.],
            &[10.],
            &[1., 4., 5., 1.],
            21,
        );
        panel(
            side + 11,
            "Collar",
            &[3.90, 4., 4.32],
            &[10.],
            &[10.],
            &[1., 4., 1.],
            21,
        );
        panel(
            side + 5,
            "ShoeTrim",
            &[3.76, 4., 4.74],
            &[10.],
            &[10.],
            &[1., 2., 2.],
            21,
        );
        for s in [-1., 1.] {
            panel(
                side + 5,
                "Trim",
                &[4.74, 5., 6., 7., 7.84],
                &[4., 4.14, 4.64, 5.12, 5.45].map(|v| 5. + s * v),
                &[0.1, 0.29, 0.36, 0.33, 0.05],
                &[2.],
                5,
            );
        }
        for i in 0..4 {
            let t = 3.28 + 1.12 * i as f64;
            panel(
                side + 13,
                if side == 11 { "Glove" } else { "Skin" },
                &[t, t + 0.5, t + 1.],
                &[5.],
                &[1.4, 2.1, 1.4],
                &[0.6, 5., 0.6],
                9,
            );
        }
    }
    Ok(out)
}
