use super::*;

fn weave(s: &mut Layer, name: &str, color: P, contrast: f64) {
    let scale = std::array::from_fn(|i| color[i] * contrast / [0.13555, 0.23977, 0.02251][i]);
    let bias = color.map(|v| v * (1. - contrast));
    s.paint(name, [0.16, 0.24, 0.067], 0.9, 0.);
    s.texture(name, COLOR, false, false, Some((scale, bias)));
    s.texture(
        name,
        NORMAL,
        true,
        false,
        Some(([0.68; 3], [-0.34, -0.34, 0.32])),
    );
}
pub(super) fn mat(s: &mut Layer, b: &mut Layer, k: usize) {
    begin(s, "Station");
    let ([lo, hi, left, right], seams) = PADS[k];
    let (x, y) = ((lo + hi) / 2., (left + right) / 2.);
    s.paint("Rubber", [0.011, 0.016, 0.018], 0.94, 0.);
    s.paint("Felt", [0.014, 0.031, 0.02], 0.93, 0.);
    b.cuboid(
        "Backing",
        [x, y, -0.032],
        [hi - lo + 0.006, right - left + 0.006, 0.03],
        "Rubber",
    );
    b.cuboid(
        "Cushion",
        [x, y, -0.009],
        [hi - lo - 0.004, right - left - 0.004, 0.016],
        "Felt",
    );
    let color = MAT[k];
    weave(s, "Weave", color, 0.48);
    weave(
        s,
        "Insert",
        std::array::from_fn(|i| color[i] * [0.87, 1.06, 0.78][i]),
        0.59,
    );
    let bounds = [&[left][..], seams, &[right]].concat();
    for (i, ab) in bounds.windows(2).enumerate() {
        let strip = matches!((k, i), (2, 1) | (0 | 3, 0));
        carpet(
            s,
            &format!("Panel{i}"),
            [lo, hi, ab[0] + 0.0028, ab[1] - 0.0028],
            0.,
            if strip { "Insert" } else { "Weave" },
            if strip { 0.78 } else { 0.63 },
        )
    }
    let [x, y, h] = TEES[k];
    b.rod("Tee", [x, y, 0.], [x, y, h], 0.009, "White");
    b.rod("Hollow", [x, y, h], [x, y, h + 0.0002], 0.006, "Rubber");
    let mut rng = Rng::new(723);
    let roots = (0..43000)
        .map(|_| {
            V::new(
                uniform(&mut rng, lo + 0.004, hi - 0.004),
                uniform(&mut rng, left + 0.006, right - 0.006),
                0.,
            )
        })
        .filter(|p| seams.iter().all(|val| (p.y - val).abs() > 0.004) && p.length() > 0.029)
        .collect();
    let tufts = blades(
        &mut rng,
        roots,
        V::new(0.0014, 0.0003, 0.),
        [-0.001, -0.0006, 0.0001],
        [0.0015, 0.0008, 0.0016],
    );
    s.paint("Fibre", color.map(|x| x * 1.16), 0.91, 0.);
    s.grass("Tufts", &tufts, "Fibre");
    if matches!(k, 1 | 2) {
        let mut wear = Vec::new();
        for _ in 0..1800 {
            let root = V::new(
                0.042 + 0.13 * rng.normal(),
                -0.018 + 0.055 * rng.normal(),
                0.00012,
            );
            if root.truncate().length() > 0.031 {
                wear.extend([
                    root,
                    root + V::new(0.009, 0.0005, 0.),
                    root + V::new(0.004, 0.0014, 0.),
                ]);
            }
        }
        s.paint(
            "Faded",
            std::array::from_fn(|i| color[i] * [1.45, 1.28, 1.39][i]),
            0.86,
            0.,
        );
        s.grass("Wear", &wear, "Faded");
    }
    end(s);
}
pub(super) fn apron(s: &mut Layer, b: &mut Layer, k: usize, front: f64) {
    begin(s, "Apron");
    let bottom = if k == 1 { -1.10 } else { -3.3 };
    weave(s, "Concrete", [0.215, 0.211, 0.196], 0.42);
    s.paint("Edge", [0.1, 0.104, 0.102], 0.93, 0.);
    b.cuboid(
        "Slab",
        [(bottom + front) / 2., 0., -0.134],
        [front - bottom, 17., 0.172],
        "Edge",
    );
    for i in -4..=4 {
        let y = 1.84 * i as f64;
        carpet(
            s,
            &format!("Seam{}", i + 4),
            [bottom, front, y - 0.52, y + 1.314],
            -0.047,
            "Concrete",
            0.447,
        );
    }
    if k == 1 {
        ground_material(s, "Bank", [2., 1.32, 1.05]);
        carpet(
            s,
            "Verge",
            [-4.2, bottom + 0.01, -4., 4.],
            -0.113,
            "Bank",
            0.77,
        );
        let mut rng = Rng::new(1671);
        let roots = (0..20000)
            .map(|_| {
                V::new(
                    uniform(&mut rng, -1.86, bottom),
                    uniform(&mut rng, -1.1, 2.1),
                    -0.115,
                )
            })
            .collect();
        let grass = blades(
            &mut rng,
            roots,
            V::new(0.002, 0.002, 0.),
            [-0.009, -0.012, 0.014],
            [0.014, 0.008, 0.052],
        );
        s.paint("VergeGreen", [0.172, 0.199, 0.058], 0.76, 0.);
        s.grass("VergeBlades", &grass, "VergeGreen");
        s.paint("Damp", [0.086, 0.081, 0.067], 0.69, 0.);
        let mut pts = Vec::new();
        let mut faces = Vec::new();
        for i in 0..60 {
            let a = i as f64 * TAU / 60.;
            let r = 1. + 0.018 * (11. * a).sin() + 0.028 * (5. * a).cos();
            let shape = |t: f64| r * t.signum() * t.abs().powf(0.32);
            pts.push(V::new(
                0.08 + 0.785 * shape(a.cos()),
                0.43 + 0.825 * shape(a.sin()),
                -0.0467,
            ));
            faces.push(vec![i, (i + 1) % 60, 60]);
        }
        pts.push(V::new(0.08, 0.43, -0.0467));
        s.mesh("DampPatch", &pts, &faces, "Damp", true, None);
    }
    end(s)
}
