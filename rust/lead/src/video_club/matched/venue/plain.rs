//! Original three-camera range with wind flags and a five-bay deck.
use super::*;
pub(super) fn targets(s: &mut Layer, b: &mut Layer) {
    let z = |x, y| field::height(x, y, None);
    s.paint("Yellow", [0.95, 0.58, 0.025], 0.76, 0.);
    s.paint("Red", [0.82, 0.037, 0.014], 0.76, 0.);
    let quads = |n: usize| {
        (0..n - 1)
            .map(|i| vec![i, i + 1, i + n + 1, i + n])
            .collect::<Vec<_>>()
    };
    for (j, (yards, y, paint)) in [
        (26., -6.8, "Red"),
        (46., 6.5, "Yellow"),
        (72., -1.8, "White"),
        (88., 18., "Red"),
        (102., -21., "Yellow"),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 0.9144 * yards;
        let top = z(x, y) + 2.35;
        b.rod(
            &format!("FlagPole{j}"),
            [x, y, z(x, y) - 0.08],
            [x, y, top],
            0.021,
            "White",
        );
        let mut flag = Vec::new();
        for level in [0., -0.52] {
            for i in 0..15 {
                let u = i as f64 / 14.;
                flag.push(V::new(
                    x + 0.08 * (8. * u).sin(),
                    y + 0.92 * u + 0.015,
                    top - 0.13 * u + level,
                ));
            }
        }
        s.mesh(&format!("Flag{j}"), &flag, &quads(15), paint, true, None);
        let mut ring = Vec::new();
        for r in [2.6, 2.78] {
            for i in 0..90 {
                let a = line(i, 90, 0., TAU);
                let x = x + r * a.cos();
                let y = y + r * a.sin();
                ring.push(V::new(x, y, z(x, y) + 0.024));
            }
        }
        s.mesh(&format!("Ring{j}"), &ring, &quads(90), paint, true, None);
    }
    for (j, y) in [-32., 32.].into_iter().enumerate() {
        for i in 0..8 {
            let x = (10 + 13 * i) as f64;
            b.rod(
                &format!("Post{j}_{i}"),
                [x, y, -1.],
                [x, y, 9.],
                0.073,
                "Steel",
            );
            if i == 0 {
                continue;
            }
            let cable = |k: usize| {
                let u = k as f64 / 7.;
                [x - 13. + 13. * u, y, 9. - 1.9 * u * (1. - u)]
            };
            for k in 0..7 {
                b.rod(
                    &format!("Cable{j}_{i}_{k}"),
                    cable(k),
                    cable(k + 1),
                    0.013,
                    "Steel",
                );
            }
        }
    }
}

pub(super) fn bay(s: &mut Layer, b: &mut Layer, home: V) {
    begin(s, "Bay");
    for (name, rgb, r, m) in [
        ("Rubber", [0.013, 0.02, 0.019], 0.89, 0.),
        ("Felt", [0.024, 0.078, 0.044], 0.97, 0.),
        ("Trim", [0.025, 0.051, 0.058], 0.42, 0.27),
        ("Deck", [0.102, 0.114, 0.101], 0.94, 0.),
        ("Nonslip", [0.16, 0.17, 0.15], 0.81, 0.),
        ("Canvas", [0.019, 0.094, 0.072], 0.86, 0.),
        ("Practice", [0.78, 0.78, 0.70], 0.29, 0.),
        ("Nylon", [0.065, 0.154, 0.038], 0.64, 0.),
    ] {
        s.paint(name, rgb, r, m);
    }
    ground_material(s, "Weave", [0.38, 0.74, 1.17]);
    ground_material(s, "Strip", [0.55, 0.94, 1.29]);
    let (cx, cy) = (home.x, home.y);
    let mid = cy + 0.385;
    b.cuboid("Apron", [-1.45, mid, -0.129], [5.2, 20., 0.141], "Deck");
    for j in -8..=8 {
        b.cuboid(
            &format!("Tile{}", j + 8),
            [-1.45, mid + 1.15 * j as f64, -0.049],
            [5.18, 1.146, 0.018],
            if j % 3 != 0 { "Nonslip" } else { "Deck" },
        );
    }
    b.cuboid("Lip", [1.15, mid, -0.104], [0.022, 20., 0.119], "Trim");
    for j in -2..=2 {
        let y = mid + j as f64 * 3.55;
        let part = format!("Station{}", j + 2);
        b.cuboid(
            &format!("{part}Pad"),
            [cx, y, -0.026],
            [1.57, 1.57, 0.028],
            "Rubber",
        );
        b.cuboid(
            &format!("{part}Inset"),
            [cx, y, -0.0065],
            [1.544, 1.544, 0.011],
            "Felt",
        );
        for (i, (lo, hi)) in [(-0.771, -0.565), (-0.561, -0.209), (-0.205, 0.771)]
            .into_iter()
            .enumerate()
        {
            carpet(
                s,
                &format!("{part}Cover{i}"),
                [cx - 0.771, cx + 0.771, y + lo, y + hi],
                0.,
                if i == 1 { "Strip" } else { "Weave" },
                if i == 1 { 0.695 } else { 0.91 },
            );
        }
        let rail = y - 1.775;
        b.cuboid(
            &format!("{part}Partition"),
            [-0.35, rail, 0.258],
            [1.93, 0.033, 0.54],
            "Canvas",
        );
        for (k, x) in [-1.325, 0.625].into_iter().enumerate() {
            b.rod(
                &format!("{part}Leg{k}"),
                [x, rail, -0.04],
                [x, rail, 0.565],
                0.025,
                "Trim",
            );
            b.cuboid(
                &format!("{part}Shoe{k}"),
                [x, rail, -0.029],
                [0.12, 0.215, 0.022],
                "Steel",
            );
        }
        for (name, z, r) in [("Top", 0.547, 0.022), ("Foot", -0.013, 0.017)] {
            b.rod(
                &format!("{part}{name}"),
                [-1.325, rail, z],
                [0.625, rail, z],
                r,
                "Trim",
            );
        }
        b.cuboid(
            &format!("{part}Binding"),
            [-0.35, rail, 0.506],
            [1.935, 0.034, 0.016],
            "White",
        );
    }
    let (tx, ty) = (cx - 0.17, cy - 0.57);
    b.cuboid("Tray", [tx, ty, -0.032], [0.52, 0.235, 0.016], "Rubber");
    for (i, d) in [-1., 1.].into_iter().enumerate() {
        b.cuboid(
            &format!("Side{i}"),
            [tx + 0.253 * d, ty, -0.005],
            [0.014, 0.235, 0.043],
            "Trim",
        );
        b.cuboid(
            &format!("Rim{i}"),
            [tx, ty + 0.11 * d, -0.005],
            [0.5, 0.014, 0.043],
            "Trim",
        );
    }
    let mut rng = Rng::new(315);
    for j in 0..4 {
        for i in 0..10 {
            if rng.uniform() < 0.29 {
                continue;
            }
            let x = tx + (i as f64 - 4.5) * 0.047 + uniform(&mut rng, -0.0017, 0.0017);
            let y = ty + (j as f64 - 1.5) * 0.048 + uniform(&mut rng, -0.002, 0.002);
            s.sphere(
                &format!("Ball{j}_{i}"),
                [x, y, RADIUS - 0.024],
                RADIUS,
                "Practice",
                None,
            );
        }
    }
    let roots = (0..34000)
        .map(|_| random(&mut rng, [-0.77, -0.771, 0.], [0.77, 0.771, 0.]) + V::new(cx, mid, 0.))
        .filter(|p| (p.y - cy).abs() > 0.034 && p.y < cy + 0.29)
        .collect();
    let pile = blades(
        &mut rng,
        roots,
        V::new(0.00095, 0.0002, 0.),
        [-0.0014, -0.0009, 0.00025],
        [0.0012, 0.001, 0.00125],
    );
    s.grass("Pile", &pile, "Nylon");
    end(s);
}
