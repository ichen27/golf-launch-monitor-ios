use super::*;

pub(super) fn height(x: f64, y: f64, station: Option<usize>) -> f64 {
    let rise = ((x - 2.) / 4.).clamp(0., 1.);
    let z = -0.17
        + rise
            * (0.17 * (0.28 * x + 0.11 * y).sin()
                + 0.08 * (0.40 * y - 0.09 * x).cos()
                + 0.19 * (0.1 * x + 0.08 * y).sin()
                + 0.011 * x)
        - 0.015 * (x - 105.).max(0.).powi(2);
    match station {
        Some(2) => z + 6. * (-((x - 86.) / 27.).powi(2) - ((y - 13.) / 32.).powi(2)).exp(),
        Some(3) => z + x.min(80.) * 0.023,
        _ => z,
    }
}
fn turf(s: &mut Layer, station: Option<usize>, front: f64) {
    let (nx, ny, x0, edge, scale, offset, freq) = if station.is_some() {
        (234, 222, front - 0.06, 85., 1.43, 0.045, 1.3)
    } else {
        (312, 257, 0.86, 75., 1.55, 0.05, 1.08)
    };
    let mut pts = Vec::with_capacity(nx * ny);
    for i in 0..nx {
        let x = line(i, nx, x0, 140.);
        for j in 0..ny {
            let y = line(j, ny, -edge, edge);
            pts.push(V::new(x, y, height(x, y, station)));
        }
    }
    let faces = grid(nx, ny);
    let cut = |f: &Vec<usize>| {
        let c = (pts[f[0]] + pts[f[2]]) * 0.5;
        let v = if station.is_some() {
            0.81 * c.x + 0.17 * c.y
        } else {
            (c.x + c.y * 0.44) * 0.72
        };
        usize::from(v.sin() <= 0.)
    };
    for i in 0..2 {
        let (name, rgb) = if let Some(k) = station {
            (
                format!("Cut{i}"),
                FIELD[k].map(|x| x * if i == 0 { 0.93 } else { 1. }),
            )
        } else {
            (
                format!("Mown{i}"),
                [1.45, 1.33, 0.95].map(|x| x * if i == 0 { 0.9 } else { 1. }),
            )
        };
        ground_material(s, &name, rgb);
        let mut map = vec![usize::MAX; pts.len()];
        let mut cells = Vec::new();
        for f in faces.iter().filter(|f| cut(f) == i) {
            for &j in f {
                map[j] = 0
            }
            cells.push(f.clone());
        }
        let mut p = Vec::new();
        let mut uv = Vec::new();
        for (&v, id) in pts.iter().zip(&mut map) {
            if *id == usize::MAX {
                continue;
            }
            *id = p.len();
            p.push(v);
            uv.push([
                v.x / scale + offset * (v.y * freq).sin(),
                v.y / scale + offset * (v.x * freq).sin(),
            ]);
        }
        for v in cells.iter_mut().flatten() {
            *v = map[*v]
        }
        s.mesh(&format!("Turf{i}"), &p, &cells, &name, true, Some(&uv));
    }
}

pub(super) fn outfield(s: &mut Layer, b: &mut Layer, station: Option<usize>, front: f64) {
    begin(
        s,
        if station.is_some() {
            "Field"
        } else {
            "Outfield"
        },
    );
    turf(s, station, front);
    let mut rng = Rng::new(if station.is_some() { 240 } else { 72 });
    let z = |x, y| height(x, y, station);
    let (n, x0, x1, w, lower, upper, d, grass, base) = if station.is_some() {
        (
            18000,
            front,
            front + 1.7,
            3.,
            [-0.012, -0.012, 0.035],
            [0.014, 0.014, 0.111],
            V::new(0.002, 0.004, 0.),
            [0.09, 0.164, 0.042],
            0.005,
        )
    } else {
        (
            12200,
            1.14,
            4.25,
            5.,
            [-0.009, -0.008, 0.013],
            [0.012, 0.012, 0.039],
            V::new(0.0032, 0.001, 0.),
            [0.08, 0.17, 0.024],
            0.004,
        )
    };
    let roots = (0..n)
        .map(|_| {
            let x = uniform(&mut rng, x0, x1);
            let y = uniform(&mut rng, -w, w);
            V::new(x, y, z(x, y) - base)
        })
        .collect();
    s.paint("Grass", grass, 0.76, 0.);
    s.grass("Fringe", &blades(&mut rng, roots, d, lower, upper), "Grass");
    match station {
        None => plain::targets(s, b),
        Some(2) => {
            s.paint("Orange", [0.62, 0.14, 0.023], 0.76, 0.);
            for (i, (x, y)) in [(36., -2.), (61., -17.), (88., 14.)]
                .into_iter()
                .enumerate()
            {
                b.rod(
                    &format!("Marker{i}"),
                    [x, y, z(x, y) - 0.1],
                    [x, y, z(x, y) + 1.45],
                    0.038,
                    if i == 2 { "White" } else { "Orange" },
                );
            }
        }
        Some(_) => {
            let mut points = Vec::new();
            let mut faces = Vec::new();
            for _ in 0..210 {
                let x = uniform(&mut rng, 7., 68.);
                let y = uniform(&mut rng, -23., 16.);
                let p = V::new(x, y, z(x, y) + 0.015);
                let start = points.len();
                points.extend([V::X, V::Y, V::Z, -V::X, -V::Y, -V::Z].map(|v| p + v * RADIUS));
                for tri in [
                    [0, 1, 2],
                    [1, 3, 2],
                    [3, 4, 2],
                    [4, 0, 2],
                    [0, 5, 1],
                    [1, 5, 3],
                    [3, 5, 4],
                    [4, 5, 0],
                ] {
                    faces.push(tri.map(|j| j + start).to_vec())
                }
            }
            s.mesh("Practice", &points, &faces, "White", true, None);
        }
    }
    end(s);
}

#[test]
fn grade_and_winding() {
    assert_eq!(height(1.14, 0., None), -0.17);
    assert!(height(140., 0., None) < -12.);
    let p = |i: usize| {
        let x = line(i / 50, 160, 1., 100.);
        let y = line(i % 50, 50, -20., 20.);
        V::new(x, y, height(x, y, None))
    };
    for f in grid(160, 50) {
        let a = p(f[0]);
        assert!((p(f[1]) - a).cross(p(f[3]) - a).z > 0.);
    }
}
