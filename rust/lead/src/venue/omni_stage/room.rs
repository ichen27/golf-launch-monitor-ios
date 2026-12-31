//! Dated home capture set. Geometry is metric and self-contained, except
//! the three public assets referenced through the portable maps directory.
use super::*;
fn cloth(s: &mut Layer, name: &str, n: usize, m: usize, p: impl Fn(f64, f64) -> V, mat: &str) {
    let mut pts = Vec::with_capacity(n * m);
    for i in 0..n {
        for j in 0..m {
            pts.push(p(line(i, n, 0., 1.), line(j, m, 0., 1.)));
        }
    }
    let faces = grid(n, m)
        .into_iter()
        .flat_map(|r| [vec![r[0], r[1], r[2]], vec![r[0], r[2], r[3]]])
        .collect::<Vec<_>>();
    s.mesh(name, &pts, &faces, mat, true, None);
}
fn bundle(s: &mut Layer, name: &str, [x, y, z]: P, [w, d, h]: P, t: f64, mat: &str) {
    cloth(
        s,
        name,
        82,
        23,
        |u, v| {
            let a = u * TAU;
            let r = 0.001 + v * 0.999;
            let f = 4. * a + 0.83 * (3. * a + t).sin() + 2.7 * r + t;
            let ripple = 1. + 0.09 * f.sin() + 0.06 * (7. * a - 3. * r + t).sin();
            let lift = (1. - r * r).powf(0.65);
            V::new(
                x + r * w * a.cos() * ripple,
                y + r * d * a.sin() * ripple,
                z + h
                    * lift
                    * (0.82 + 0.26 * r * f.sin() + 0.23 * r * (11. * a + 6. * r + t).cos()),
            )
        },
        mat,
    );
}
fn floor(s: &mut Layer) {
    let p = [
        [-3.1, -3.54, -0.006],
        [4.4, -3.54, -0.006],
        [4.4, 2.38, -0.006],
        [-3.1, 2.38, -0.006],
    ]
    .map(V::from_array);
    s.paint("Oak", [0.22, 0.195, 0.17], 0.6, 0.);
    s.mesh(
        "Floor",
        &p,
        &[vec![0, 1, 2, 3]],
        "Oak",
        false,
        Some(&p.map(|q| [q.y / 1.95, q.x / 1.80])),
    );
    s.texture(
        "Oak",
        "wood.jpg",
        false,
        false,
        Some(([0.357, 0.469, 0.658], [0.0154, 0.0203, 0.0259])),
    );
    let c = [
        [0.433, 0.296, 0.],
        [-0.383, 0.249, 0.],
        [-0.370, -0.258, 0.],
        [0.432, -0.212, 0.],
    ]
    .map(V::from_array);
    s.paint("PracticeTurf", [0.006, 0.029, 0.025], 0.93, 0.);
    s.mesh(
        "Mat",
        &c,
        &[vec![0, 1, 2, 3]],
        "PracticeTurf",
        false,
        Some(&[[0.85, 0.54], [0., 0.54], [0., 0.], [0.85, 0.]]),
    );
    s.texture(
        "PracticeTurf",
        MAPS[4],
        false,
        false,
        Some(([0.031, 0.124, 0.76], [0.001, 0.0018, 0.007])),
    );
    s.texture("PracticeTurf", MAPS[3], true, false, None);
    let border = [c, c.map(|v| v - V::Z * 0.006)];
    let faces = (0..4)
        .map(|i| vec![i, i + 4, 4 + (i + 1) % 4, (i + 1) % 4])
        .collect::<Vec<_>>();
    s.mesh(
        "MatSkirt",
        border.as_flattened(),
        &faces,
        "Vinyl",
        false,
        None,
    );
    let mut rng = Rng::new(764);
    let u = (0..15400)
        .map(|_| uniform(&mut rng, 0.004, 0.996))
        .collect::<Vec<_>>();
    let roots = u
        .iter()
        .map(|&a| {
            let b = uniform(&mut rng, 0.004, 0.996);
            (1. - a) * ((1. - b) * c[0] + b * c[3]) + a * ((1. - b) * c[1] + b * c[2])
        })
        .collect::<Vec<_>>();
    let pts = roots
        .into_iter()
        .flat_map(|p| {
            [
                p,
                p + 0.0019 * V::X,
                p + random(&mut rng, [-0.002, -0.002, 0.0005], [0.002, 0.002, 0.0023]),
            ]
        })
        .collect::<Vec<_>>();
    s.paint("Filament", [0.003, 0.019, 0.016], 0.94, 0.);
    s.grass("Pile", &pts, "Filament");
    s.cuboid(
        "WovenTab",
        [0.09, -0.195, 0.0012],
        [0.080, 0.051, 0.001],
        "Enamel",
    );
    s.cuboid(
        "WovenStripe",
        [0.09, -0.195, 0.0018],
        [0.018, 0.051, 0.0004],
        "Denim",
    );
}
pub(super) fn build(s: &mut Layer) {
    let (ivory, white, linen, iron, grey, walnut, maple, alloy, brass, blue, pink) = (
        "Plaster",
        "Enamel",
        "Linen",
        "PaintedSteel",
        "Vinyl",
        "Timber",
        "Maple",
        "Aluminium",
        "Brass",
        "Denim",
        "Cotton",
    );
    for (name, rgb, r, m) in [
        (ivory, [0.775, 0.753, 0.695], 0.88, 0.),
        (white, [0.82, 0.8, 0.74], 0.33, 0.),
        (linen, [0.69, 0.67, 0.59], 0.72, 0.),
        (iron, [0.016, 0.018, 0.021], 0.35, 0.38),
        (grey, [0.019, 0.021, 0.028], 0.59, 0.),
        (walnut, [0.22, 0.108, 0.056], 0.49, 0.),
        (maple, [0.62, 0.442, 0.269], 0.36, 0.),
        (alloy, [0.51, 0.51, 0.53], 0.27, 0.65),
        (brass, [0.49, 0.33, 0.14], 0.32, 0.68),
        (blue, [0.016, 0.044, 0.073], 0.9, 0.),
        (pink, [0.73, 318. / 1000., 0.385], 0.93, 0.),
        ("FlaskOrange", [0.82, 0.096, 0.009], 0.32, 0.16),
        ("SatinSilver", [0.43, 0.455, 0.515], 0.38, 0.39),
    ] {
        s.paint(name, rgb, r, m)
    }
    floor(s);
    for (n, p, size, mat) in [
        ("Ceiling", [0.65, -0.57, 3.03], [7.6, 6., 0.08], white),
        ("Door", [4.275, 1.31, 1.04], [0.05, 0.906, 2.08], linen),
        ("Header", [4.251, 1.31, 2.12], [0.063, 0.99, 0.075], white),
        (
            "WindowFrame",
            [2.58, 2.272, 1.35],
            [1.025, 0.064, 1.5],
            iron,
        ),
        (
            "WindowSill",
            [2.58, 2.21, 0.585],
            [1.095, 0.21, 0.048],
            maple,
        ),
        ("Desk", [0.74, 1.85, 0.659], [1.96, 0.606, 0.039], maple),
        ("Apron", [0.74, 1.85, 0.612], [1.936, 0.595, 0.057], iron),
        (
            "Notebook",
            [0.45, 1.875, 0.688],
            [0.292, 0.389, 0.016],
            alloy,
        ),
        ("Keys", [0.508, 1.875, 0.697], [0.13, 0.317, 0.004], iron),
        (
            "GamesTable",
            [2.98, -0.145, 0.605],
            [1.45, 2.24, 0.177],
            grey,
        ),
        ("Cloth", [2.98, -0.145, 0.701], [1.51, 2.33, 0.045], blue),
        ("Storage", [2.57, -0.16, 0.136], [0.56, 0.668, 0.28], linen),
        (
            "CartonTape",
            [2.286, -0.16, 0.136],
            [0.012, 0.048, 0.28],
            walnut,
        ),
    ] {
        s.cuboid(n, p, size, mat)
    }
    for (side, x, y, w, d) in [
        ("Left", 0.65, 2.36, 7.6, 0.06),
        ("Right", 0.65, -3.5, 7.6, 0.06),
        ("Back", 4.34, -0.57, 0.06, 5.8),
        ("Near", -3.06, -0.57, 0.06, 5.8),
    ] {
        s.cuboid(&format!("{side}Wall"), [x, y, 1.49], [w, d, 3.], ivory);
        s.cuboid(
            &format!("{side}Base"),
            [x, y, 0.041],
            [w + 0.036, d + 0.036, 0.094],
            white,
        );
    }
    for (i, x) in [0.81, 1.54].into_iter().enumerate() {
        s.cuboid(
            &format!("Closet{i}"),
            [x, 2.30, 1.04],
            [0.724, 0.05, 2.08],
            white,
        );
        for j in 0..43 {
            let z = 0.15 + 0.041 * j as f64 + if j >= 21 { 0.064 } else { 0. };
            s.rotated_box(
                &format!("Louver{i}_{j}"),
                [x, 2.265, z],
                [0.578, 0.025, 0.036],
                linen,
                Some(("X", 18.)),
            );
        }
        s.rod(
            &format!("Pull{i}"),
            [x + 0.26, 2.279, 0.935],
            [x + 0.26, 2.214, 0.935],
            0.023,
            brass,
        );
        s.cuboid(
            &format!("Jamb{i}"),
            [4.251, [0.832, 1.79][i], 1.073],
            [0.063, 0.061, 2.152],
            white,
        );
        let z = [0.49, 1.485][i];
        s.cuboid(
            &format!("PanelField{i}"),
            [4.244, 1.31, z],
            [0.015, 0.732, 0.812],
            ivory,
        );
        s.cuboid(
            &format!("PanelFace{i}"),
            [4.237, 1.31, z],
            [0.017, 0.687, 0.766],
            white,
        );
        let y = [0.42, -1.75][i];
        s.cuboid(
            &format!("WallPlate{i}"),
            [4.295, y, 0.285],
            [0.036, 0.084, 0.13],
            white,
        );
        for j in 0..2 {
            for k in 0..2 {
                s.cuboid(
                    &format!("Outlet{i}_{j}_{k}"),
                    [4.275, y - 0.008 + 0.016 * k as f64, 0.26 + 0.05 * j as f64],
                    [0.004, 0.004, 0.012],
                    iron,
                )
            }
        }
        let y = [-2.87, -2.14][i];
        s.cuboid(
            &format!("Cabinet{i}"),
            [4.273, y, 1.085],
            [0.061, 0.719, 2.18],
            white,
        );
        s.cuboid(
            &format!("Inset{i}"),
            [4.241, y, 1.07],
            [0.013, 0.622, 1.96],
            ivory,
        );
        let knob = y + 0.292 * (1. - 2. * i as f64);
        s.rod(
            &format!("Knob{i}"),
            [4.23, knob, 0.88],
            [4.18, knob, 0.88],
            0.018,
            brass,
        );
        let x = [0.02, 1.48][i];
        s.cuboid(
            &format!("DeskPost{i}"),
            [x, 1.77, 0.299],
            [0.055, 0.075, 0.61],
            iron,
        );
        s.cuboid(
            &format!("DeskFoot{i}"),
            [x, 1.82, 0.011],
            [0.058, 0.58, 0.034],
            iron,
        );
    }
    s.rod(
        "LeverBase",
        [4.24, 0.975, 0.955],
        [4.17, 0.975, 0.955],
        0.024,
        brass,
    );
    s.rod(
        "Lever",
        [4.17, 0.975, 0.955],
        [4.17, 1.09, 0.955],
        0.014,
        brass,
    );
    for i in 0..28 {
        s.cuboid(
            &format!("Blind{i}"),
            [2.58, 2.23, 0.65 + 0.052 * i as f64],
            [0.95, 0.03, 0.049],
            linen,
        )
    }
    s.rotated_box(
        "Lid",
        [0.619, 1.875, 0.836],
        [0.011, 0.389, 0.282],
        "SatinSilver",
        Some(("Y", 10.)),
    );
    s.rod(
        "Hinge",
        [0.594, 1.694, 0.699],
        [0.594, 2.055, 0.699],
        0.011,
        iron,
    );
    for (name, lo, hi, r, mat, xy) in [
        ("Bottle", 0.68, 0.937, 0.046, "FlaskOrange", [0.904, 1.674]),
        ("Collar", 0.937, 0.952, 0.039, "FlaskOrange", [0.904, 1.674]),
        ("Cap", 0.952, 0.982, 0.031, alloy, [0.904, 1.674]),
        ("BottleBase", 0.679, 0.693, 0.0442, alloy, [0.904, 1.674]),
        ("Can", 0.679, 0.846, 0.035, pink, [0.61, 1.61]),
        ("Rim", 0.845, 0.851, 0.036, alloy, [0.61, 1.61]),
        ("Coaster", 0.679, 0.685, 0.081, iron, [0.61, 1.64]),
        ("WaterBottle", 0.68, 0.918, 0.034, white, [0.121, 1.616]),
        ("WaterLabel", 0.744, 0.858, 0.0344, blue, [0.121, 1.616]),
        ("WaterCap", 0.918, 0.942, 0.019, alloy, [0.121, 1.616]),
    ] {
        s.cylinder(name, lo, hi, r, mat, xy)
    }
    let wire = [
        [0.64, 2.04, 0.69],
        [0.64, 2.158, 0.682],
        [0.63, 2.182, 0.593],
        [0.78, 2.19, 0.15],
        [0.93, 2.03, -0.002],
        [0.94, 1.71, -0.002],
        [0.82, 1.62, -0.002],
        [0.71, 1.85, -0.002],
        [0.85, 1.79, -0.002],
        [1.23, 1.72, -0.002],
        [1.68, 2.09, -0.002],
        [1.78, 2.33, 0.22],
    ]
    .map(V::from_array);
    s.curve("PowerLead", &wire, 0.006, iron, true);
    for (i, (x, y)) in [(-0.16, 1.331), (1.11, 1.345)].into_iter().enumerate() {
        s.cuboid(
            &format!("Seat{i}"),
            [x, y, 0.402],
            [0.40, 0.37, 0.033],
            grey,
        );
        s.cuboid(
            &format!("Rest{i}"),
            [x, y + 0.162, 0.684],
            [0.41, 0.041, 0.20],
            grey,
        );
        for (side, sign) in [-1., 1.].into_iter().enumerate() {
            let k = x + 0.167 * sign;
            let p = [
                [k, y + 0.168, 0.74],
                [k, y + 0.162, 0.425],
                [k, y - 0.16, 0.008],
                [k, y + 0.16, 0.008],
                [k, y - 0.135, 0.39],
            ];
            for (j, w) in p.windows(2).enumerate() {
                s.rod(&format!("Frame{i}_{side}_{j}"), w[0], w[1], 0.0082, iron)
            }
        }
    }
    for (k, x) in [2.245, 3.71].into_iter().enumerate() {
        s.cuboid(
            &format!("Cushion{k}"),
            [x, -0.145, 0.713],
            [0.127, 2.4, 0.082],
            iron,
        );
        for (j, y) in [-0.96, 0.689].into_iter().enumerate() {
            s.cuboid(
                &format!("Pedestal{k}_{j}"),
                [x + 0.095 * (1. - 2. * k as f64), y, 0.253],
                [0.18, 0.205, 0.52],
                grey,
            );
        }
        s.cuboid(
            &format!("EndRail{k}"),
            [2.98, [-1.295, 1.005][k], 0.711],
            [1.38, 0.122, 0.08],
            iron,
        );
    }
    bundle(
        s,
        "Sweatshirt",
        [0.155, 1.892, 0.68],
        [0.14, 0.213, 0.124],
        2.15,
        grey,
    );
    bundle(
        s,
        "CanvasBag",
        [2.568, 0.766, 0.724],
        [0.205, 0.148, 0.218],
        0.52,
        walnut,
    );
    bundle(
        s,
        "Sweater",
        [2.63, 0.439, 0.724],
        [0.253, 0.194, 0.189],
        1.91,
        blue,
    );
    bundle(
        s,
        "Shirt",
        [2.378, 0.257, 0.754],
        [0.15, 0.244, 0.102],
        3.26,
        pink,
    );
    cloth(
        s,
        "Towel",
        55,
        42,
        |a, v| {
            let b = 2. * v - 1.;
            let bend = ((a - 0.30) / 0.24).clamp(0., 1.);
            let hang = ((a - 0.54) / 0.46).max(0.);
            let crease = b * 7.8 + 1.6 * (4.1 * a + b).sin() + 2. * b * b;
            let width = 0.106 + 0.086 * (1. - bend) - 0.035 * hang;
            let length = 0.245 + 0.033 * (3. * b + 0.7).sin() + 0.036 * b;
            let x = 2.205 + 0.57 * (0.3 - a).max(0.) - 0.053 * (1.57 * bend).sin()
                + 0.011 * bend * crease.cos()
                + 0.008 * hang * b;
            let y = 0.285 + width * b + 0.043 * a - 0.023 * (a * 6.1 + b).sin();
            let z = 0.824
                - 0.018 * crease.sin()
                - 0.024 * b * b
                - 0.065 * (1. - (1.57 * bend).cos())
                - hang * length
                + 0.016 * (4. * a + 11. * b).sin() * (1. - bend);
            V::new(x, y, z)
        },
        pink,
    );
    s.world.push_str("def DomeLight \"Sky\" {\nfloat inputs:intensity = 105\ncolor3f inputs:color = (1, 0.87, 0.73)\n}\n");
    s.panel(
        "Panel0",
        [-0.44, -0.87, 2.945],
        [0.88, 1.35],
        5100.,
        [1., 0.89, 0.76],
        None,
    );
    s.panel(
        "Panel1",
        [2.06, 0.48, 2.945],
        [0.88, 1.35],
        3900.,
        [1., 0.89, 0.76],
        None,
    );
    s.panel(
        "SideFill",
        [1.24, -3.38, 1.77],
        [1.80, 1.34],
        2650.,
        [0.76, 0.86, 1.],
        Some(78.),
    );
}
