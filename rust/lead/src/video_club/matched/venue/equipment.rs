use super::*;

fn quads(s: &mut Layer, name: &str, vertices: &[V], paint: &str) {
    let faces: Vec<_> = (0..vertices.len())
        .step_by(4)
        .map(|i| vec![i, i + 1, i + 2, i + 3])
        .collect();
    s.mesh(name, vertices, &faces, paint, true, None);
}
fn divider(s: &mut Layer, b: &mut Layer, k: usize) {
    let y = if k == 0 { 1.58 } else { 1.54 };
    let (x0, x1) = (-1.04, 0.34);
    let (z0, z1) = (-0.003, 0.657);
    for (i, x) in [x0, x1].into_iter().enumerate() {
        b.rod(
            &format!("Upright{i}"),
            [x, y, -0.047],
            [x, y, z1],
            0.012,
            "MeshFence",
        );
        b.cuboid(
            &format!("Foot{i}"),
            [x, y, -0.043],
            [0.076, 0.294, 0.011],
            "MeshFence",
        );
    }
    for (i, z) in [z0, z1].into_iter().enumerate() {
        b.rod(
            &format!("Handrail{i}"),
            [x0, y, z],
            [x1, y, z],
            0.013,
            "MeshFence",
        );
    }
    let mut segments = Vec::new();
    for sign in [-1_f64, 1.] {
        let rate = 0.53 * sign;
        for i in 0..74 {
            let intercept = -0.64 + i as f64 * 0.027;
            let u = (z0 - intercept) / rate;
            let v = (z1 - intercept) / rate;
            let a = u.min(v).max(x0);
            let b = u.max(v).min(x1);
            if b <= a {
                continue;
            }
            let point = |x| V::new(x, y + 0.0008 * sign, intercept + rate * x);
            let d = V::Z * 0.005;
            segments.extend([point(a), point(b), point(b) + d, point(a) + d]);
        }
    }
    begin(s, "Divider");
    quads(s, "Screen", &segments, "MeshFence");
    end(s);
}
fn basket(s: &mut Layer, b: &mut Layer, center: V, k: usize) {
    let point = |a: f64, r: f64, h: f64| (center + V::new(a.cos() * r, a.sin() * r, h)).to_array();
    for i in 0..16 {
        let a = i as f64 * TAU / 16.;
        b.rod(
            &format!("Wire{i}"),
            point(a, 0.078, 0.),
            point(a, 0.125, 0.217),
            0.0035,
            "Coating",
        );
    }
    for (i, h) in [0., 0.04, 0.087, 0.137, 0.183, 0.217]
        .into_iter()
        .enumerate()
    {
        let p = |j: usize| point(j as f64 * TAU / 32., 0.078 + 0.047 * h / 0.217, h);
        for j in 0..32 {
            b.rod(
                &format!("Rim{i}_{j}"),
                p(j),
                p(j + 1),
                if i < 5 { 0.003 } else { 0.006 },
                "Coating",
            );
        }
    }
    if k == 2 {
        let p = |x, h| (center + V::new(x, 0., h)).to_array();
        b.rod(
            "HandleA",
            p(0.108, 0.216),
            p(0.108, 0.335),
            0.003,
            "Coating",
        );
        b.rod(
            "HandleB",
            p(-0.108, 0.216),
            p(-0.108, 0.335),
            0.003,
            "Coating",
        );
        b.rod(
            "Handle",
            p(0.108, 0.335),
            p(-0.108, 0.335),
            0.008,
            "Coating",
        );
    }
    begin(s, "Basket");
    let counts: &[usize] = if k == 3 { &[3] } else { &[6, 7, 8, 9] };
    let mut count = 0;
    for (i, &n) in counts.iter().enumerate() {
        let i = i as f64;
        for j in 0..n {
            let p = point(
                j as f64 * TAU / n as f64 + i * 0.275,
                0.048 + 0.01 * i,
                RADIUS + 0.043 * i,
            );
            s.sphere(
                &format!("Ball{count}"),
                p,
                RADIUS,
                if k == 2 { "PracticeYellow" } else { "White" },
                None,
            );
            count += 1;
        }
    }
    end(s);
}
fn canopy(s: &mut Layer) {
    let (az, alt) = (DAYLIGHT[0].to_radians(), DAYLIGHT[1].to_radians());
    let offset = V::new(az.cos(), az.sin(), 0.) * (7. / alt.tan());
    let mut rng = Rng::new(81);
    let mut centers: Vec<_> = (0..1250)
        .map(|_| V::new(2.4 + 3.9 * rng.normal(), 2.4 * rng.normal(), 0.) + offset)
        .collect();
    for p in &mut centers {
        p.z = uniform(&mut rng, 6.8, 7.2);
    }
    let mut pts = Vec::new();
    for c in centers {
        let size = uniform(&mut rng, 0.09, 0.68);
        let leaves = [
            [-1., -0.3, 0.],
            [1., -0.45, 0.19],
            [0.5, 0.37, 0.],
            [-1., 0.52, -0.2],
        ]
        .map(|d| c + V::from_array(d) * size);
        if leaves.iter().all(|p| p.x + 0.49 * p.y < 2.6) || leaves.iter().all(|p| p.x - p.y < -2.8)
        {
            pts.extend(leaves);
        }
    }
    quads(s, "Canopy", &pts, "Rubber");
}
pub(super) fn props(s: &mut Layer, b: &mut Layer, k: usize) {
    s.paint("MeshFence", [0.027, 0.034, 0.033], 0.61, 0.22);
    s.paint("Coating", [0.031, 0.212, 0.098], 0.38, 0.);
    s.paint("PracticeYellow", YELLOW, 0.61, 0.);
    if matches!(k, 0 | 3) {
        divider(s, b, k)
    }
    if matches!(k, 1 | 3) {
        let (x, y, paint) = if k == 1 {
            (0.20, -0.57, "MeshFence")
        } else {
            (-0.31, -0.556, "White")
        };
        b.cuboid("Tray", [x, y, -0.034], [0.66, 0.315, 0.026], paint);
        for (i, d) in [-1., 1.].into_iter().enumerate() {
            b.cuboid(
                &format!("Lip{i}"),
                [x + d * 0.32, y, -0.003],
                [0.022, 0.314, 0.066],
                paint,
            );
            b.cuboid(
                &format!("Rim{i}"),
                [x, y + d * 0.151, -0.003],
                [0.65, 0.013, 0.048],
                paint,
            );
        }
        if k == 3 {
            basket(s, b, V::new(x + 0.003, y, -0.021), k)
        }
    }
    if k == 2 {
        basket(s, b, V::new(-0.225, -0.348, 0.), k)
    }
    if k == 0 {
        canopy(s)
    }
}
