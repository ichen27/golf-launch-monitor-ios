//! The original procedural range and course. Keep independent generators
//! for foliage and ground response so added canopy detail cannot move spray.
use super::*;
type Elevation<'a> = &'a dyn Fn(f64, f64) -> f64;
fn flag(s: &mut Layer, z: f64) {
    s.paint("Pin", [0.92, 0.89, 0.79], 0.33, 0.);
    s.paint("FlagRed", [0.74, 0.034, 0.022], 0.74, 0.);
    s.cylinder("Flagstick", z, z + 2.286, 0.00635, "Pin", [35., 0.]);
    let pts = [0., 0.3556]
        .into_iter()
        .flat_map(|h| {
            (0..20).map(move |i| {
                let v = i as f64 / 19.;
                let w = (TAU * v * 1.25).sin();
                V::new(
                    35. + 0.040 * w,
                    0.508 * v,
                    z + 2.286 - h - 0.051 * v + 0.012 * v * w,
                )
            })
        })
        .collect::<Vec<_>>();
    s.mesh("Flag", &pts, &grid(2, 20), "FlagRed", true, None);
}
fn targets(s: &mut Layer, z: Elevation) {
    s.paint("Ring", [0.84, 0.85, 0.76], 0.70, 0.);
    for (i, (x, y, c)) in [
        (19., -4., [0.97, 0.30, 0.04]),
        (37., 6., [0.07, 0.31, 0.54]),
        (61., -1., [0.62, 0.08, 0.06]),
    ]
    .into_iter()
    .enumerate()
    {
        let name = &format!("Bullseye{i}");
        s.paint(name, c, 0.72, 0.);
        for (j, radii) in [[0.001, 1.45], [1.45, 1.94], [1.94, 2.86]]
            .into_iter()
            .enumerate()
        {
            let p = radii
                .into_iter()
                .flat_map(|r| {
                    (0..49).map(move |k| {
                        let (sin, cos) = line(k, 49, 0., TAU).sin_cos();
                        let (u, v) = (x + r * cos, y + r * sin);
                        V::new(u, v, z(u, v) + 0.066)
                    })
                })
                .collect::<Vec<_>>();
            s.mesh(
                &format!("Target{i}_{j}"),
                &p,
                &grid(2, 49),
                if j == 1 { "Ring" } else { name },
                false,
                None,
            );
        }
    }
}
fn trees(s: &mut Layer, mut rng: Rng, z: Elevation) -> Result<()> {
    s.paint("Bark", [0.113, 0.071, 0.041], 0.89, 0.);
    let mut trunks = vec![];
    for i in 0..101 {
        let (x, y) = if i < 67 {
            (
                uniform(&mut rng, 5., 100.),
                [-1., 1.][rng.index(2)] * uniform(&mut rng, 20., 41.),
            )
        } else {
            (uniform(&mut rng, 71., 102.), uniform(&mut rng, -28., 28.))
        };
        let h = uniform(&mut rng, 4., 10.);
        let base = z(x, y);
        s.cylinder(
            &format!("Trunk{i}"),
            base - 0.54,
            base + 0.75 * h,
            0.031 * h,
            "Bark",
            [x, y],
        );
        trunks.push((V::new(x, y, base), h));
    }
    let unit: [V; 70] = std::array::from_fn(|i| {
        let (sy, cy) = line(i / 7, 10, 0., TAU).sin_cos();
        let (sp, cp) = line(i % 7, 7, -1.53, 1.53).sin_cos();
        V::new(cy * cp, sy * cp, sp)
    });
    let quad = grid(10, 7);
    let faces = (0..101 * 9)
        .flat_map(|k| {
            quad.iter()
                .map(move |q| q.iter().map(|&n| 70 * k + n).collect())
        })
        .collect::<Vec<_>>();
    for (j, c) in [
        [0.023, 0.076, 0.021],
        [0.062, 0.154, 0.036],
        [0.147, 0.231, 0.053],
    ]
    .into_iter()
    .enumerate()
    {
        let mut points = Vec::with_capacity(70 * 101 * 9);
        for (i, &(p, h)) in trunks.iter().enumerate() {
            let t = j as f64;
            let mut shift = V::new(
                uniform(&mut rng, -0.14, 0.14),
                uniform(&mut rng, -0.14, 0.14),
                0.70 + 0.103 * t,
            );
            let scale = V::new(0.37 - 0.06 * t, 0.36 - 0.05 * t, 0.32 - 0.05 * t);
            let mut lobe = unit.map(|v| v * uniform(&mut rng, 0.77, 1.19) * scale);
            if i % 4 == 1 {
                for q in &mut lobe {
                    let k = 0.49 - 1.12 * q.z;
                    q.x *= k;
                    q.y *= k
                }
                shift = V::Z * (0.47 + t * 0.19);
            }
            lobe.copy_within(0..7, 63);
            points.extend(lobe.map(|q| p + h * (q + shift)));
            for idx in rng.sample(70, 8)? {
                let mut sprig = unit.map(|v| v * uniform(&mut rng, 0.56, 1.36));
                let mut size = random(&mut rng, [0.055; 3], [0.13; 3]);
                if i % 4 == 1 {
                    size *= V::new(0.54, 0.54, 1.)
                }
                sprig.copy_within(0..7, 63);
                points.extend(sprig.map(|q| p + h * (q * size + lobe[idx] + shift)));
            }
        }
        let name = &format!("Leaf{j}");
        s.paint(name, c, 0.89, 0.);
        s.mesh(&format!("Canopy{j}"), &points, &faces, name, false, None);
    }
    Ok(())
}
fn axis(ranges: &[(f64, f64, f64)]) -> Vec<f64> {
    ranges
        .iter()
        .flat_map(|&(a, b, step)| {
            let n = ((b - a) / step).ceil() as usize;
            let increment = (a + step) - a;
            (0..n).map(move |i| a + i as f64 * increment)
        })
        .collect()
}
fn terrain(s: &mut Layer, ground: &str, range: bool, z: Elevation) {
    let step = if ground == "sand" { 0.055 } else { 0.2 };
    let xs = axis(&[
        (-24., -5., 2.),
        (-5., 6., step),
        (6., 15., 1.),
        (15., 30., 0.25),
        (30., 167., 2.),
    ]);
    let ys = axis(&[(-85., -10., 2.), (-10., 6., step), (6., 86., 2.)]);
    let bunker = |x: f64, y: f64| {
        ((x - 22.) / 5.5).powi(2) + ((y + 6. - 0.8 * (x * 0.7).sin()) / 2.3).powi(2)
    };
    let lie = |x: f64, y: f64| (x / 4.).powi(2) + ((y + 0.39 * (x * 1.7).sin()) / 3.).powi(2);
    let mut pts = Vec::new();
    for &x in &xs {
        for &y in &ys {
            let mut h = z(x, y);
            if !range {
                let p = bunker(x, y);
                h += 0.19 * (-((p - 1.24) * 3.).powi(2)).exp() - 0.33 * (1. - p).max(0.);
            }
            if ground == "sand" {
                h += 0.19 * (-((lie(x, y) - 1.08) * 5.).powi(2)).exp()
            }
            pts.push(V::new(x, y, h))
        }
    }
    let mut patches: [Vec<Vec<usize>>; 5] = std::array::from_fn(|_| Vec::new());
    for q in grid(xs.len(), ys.len()) {
        let center = q.iter().map(|&i| pts[i]).sum::<V>() / 4.;
        let (x, y) = (center.x, center.y);
        let ix = if !range && bunker(x, y) < 1. || ground == "sand" && lie(x, y) < 1. {
            4
        } else if ground == "rough" && x.hypot(y) < 6. {
            2
        } else if ((x - 35.) / 10.).powi(2) + (y / 9.).powi(2) < 1. {
            3
        } else if (y - 3. * (x * 0.06).sin()).abs() < 15. {
            (x / 5.).floor().rem_euclid(2.) as usize
        } else {
            2
        };
        patches[ix].push(q);
    }
    for (i, (name, c, r)) in [
        ("Apron", [0.15, 0.31, 0.062], 0.88),
        ("Mowing", [0.125, 0.271, 0.054], 0.90),
        ("Rough", [0.064, 0.161, 0.028], 0.96),
        ("Green", [0.23, 0.405, 0.10], 0.82),
        ("Bunker", [0.66, 0.51, 0.28], 0.90),
    ]
    .into_iter()
    .enumerate()
    {
        s.paint(name, c, r, 0.);
        let faces = &mut patches[i];
        if faces.is_empty() {
            continue;
        }
        let mut lookup = vec![usize::MAX; pts.len()];
        for &k in faces.iter().flatten() {
            lookup[k] = 0
        }
        let mut used = Vec::new();
        for (j, k) in lookup.iter_mut().enumerate() {
            if *k == 0 {
                *k = used.len();
                used.push(pts[j]);
            }
        }
        for k in faces.iter_mut().flatten() {
            *k = lookup[*k];
        }
        s.mesh(&format!("Land{i}"), &used, faces, name, false, None);
    }
}
pub(super) fn build(s: &mut Layer, scene: &Value, rng: &mut Rng, seed: u64) -> Result<()> {
    let ground = text(&scene["ground"])?;
    let practice = scene["environment"] == "range";
    let phase = uniform(rng, 0., TAU);
    let elevation = |x: f64, y: f64| {
        let a = ((x.hypot(y) - 5.) / 14.).clamp(0., 1.);
        let hills = 0.58 * (x * 0.11 + phase).sin() + 0.35 * (0.25 * y + x * 0.18).cos();
        let rims = (y.abs() - 22.).max(0.) * 0.12 + (x - 78.).max(0.) * 0.19;
        a * (hills + rims * (1. + 0.32 * (0.25 * y + 0.12 * x).cos()))
            - if ground == "mat" { 0.04 } else { 0. }
    };
    terrain(s, ground, practice, &elevation);
    if practice {
        targets(s, &elevation)
    } else {
        flag(s, elevation(35., 0.))
    }
    if ground == "tee-grass" {
        for (i, y) in [-1.74, 1.74].into_iter().enumerate() {
            s.cylinder(
                &format!("TeeMarker{i}"),
                0.,
                0.080,
                0.0635,
                "Green",
                [0.2, y],
            )
        }
    }
    if ground != "mat" {
        let height = match ground {
            "sand" => 0.002,
            "rough" => 0.055,
            "fairway" => 0.012,
            "tee-grass" => 0.006,
            _ => return Err("unknown playing surface".into()),
        };
        for (i, k) in [0.72, 1.18].into_iter().enumerate() {
            let base = if ground == "sand" {
                [0.67, 0.54, 0.33]
            } else {
                [0.10, 0.27, 0.042]
            };
            let mat = &format!("Blade{i}");
            s.paint(mat, base.map(|c| k * c), 0.94, 0.);
            let roots = (0..10500)
                .map(|j| {
                    random(rng, [-2., -2., 0.], [2., 2., 0.]) * if j < 3500 { 0.32 } else { 1. }
                })
                .collect::<Vec<_>>();
            let h = (0..roots.len())
                .map(|_| height * uniform(rng, 0.45, 1.14))
                .collect::<Vec<_>>();
            let tips = roots
                .iter()
                .zip(h)
                .map(|(&p, h)| p + h * V::new(0.31, uniform(rng, -0.5, 0.5), 1.))
                .collect::<Vec<_>>();
            let blades = roots
                .into_iter()
                .zip(tips)
                .flat_map(|(p, q)| {
                    [
                        p,
                        p + random(rng, [-0.004, 0.002, 0.], [0.004, 0.006, 0.]),
                        q,
                    ]
                })
                .collect::<Vec<_>>();
            s.grass(&format!("Blades{i}"), &blades, mat);
        }
    }
    trees(s, Rng::new(seed.wrapping_add(371)), &elevation)
}
pub(super) fn disturbance(
    s: &mut Layer,
    kind: &str,
    rng: &mut Rng,
    samples: &[(f64, Value)],
) -> Result<()> {
    let sand = kind == "sand-splash";
    let n = if sand { 182 } else { 52 };
    s.paint(
        "Ejecta",
        if sand {
            [0.79, 0.64, 0.41]
        } else {
            [0.125, 0.084, 0.029]
        },
        0.95,
        0.,
    );
    s.paint(
        "Cut",
        if sand {
            [0.48, 0.36, 0.18]
        } else {
            [0.081, 0.041, 0.015]
        },
        0.95,
        0.,
    );
    let origins = (0..n)
        .map(|_| random(rng, [-0.02, -0.036, 0.], [0.111, 0.036, 0.002]))
        .collect::<Vec<_>>();
    let velocities = (0..n)
        .map(|_| random(rng, [1.7, -1.3, 0.45], [9., 1.3, 4.3]))
        .collect::<Vec<_>>();
    let radii = (0..n)
        .map(|_| {
            if sand {
                uniform(rng, 0.001, 0.0035)
            } else {
                uniform(rng, 0.002, 0.009)
            }
        })
        .collect::<Vec<_>>();
    let faces = (0..n)
        .flat_map(|i| {
            [[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]].map(|tri| tri.map(|j| 4 * i + j).to_vec())
        })
        .collect::<Vec<_>>();
    let scar = (0..40)
        .map(|i| {
            let (a, b) = (i as f64 * TAU / 40.).sin_cos();
            V::new(0.071 + 0.084 * b, 0.035 * a * uniform(rng, 0.9, 1.1), 0.001)
        })
        .collect::<Vec<_>>();
    let spin = (0..n).map(|_| uniform(rng, 29., 112.)).collect::<Vec<_>>();
    let shape = [V::X, V::new(-0.8, 0.6, 0.), V::new(-0.6, -0.72, 0.2), V::Z];
    let initial = radii
        .iter()
        .flat_map(|&r| shape.map(|p| p * r))
        .collect::<Vec<_>>();
    contact::animated(s, "Spray", "Ejecta", &initial, &faces, samples, |t| {
        if t <= 0. || t >= 0.90 {
            return None;
        }
        Some(
            (0..n)
                .flat_map(|i| {
                    let age = t.min(2. * velocities[i].z / 9.81);
                    let q = origins[i] + velocities[i] * age - 4.905 * age * age * V::Z;
                    let rot = M::from_rotation_y(-spin[i] * age);
                    shape.map(|p| q + rot * p * radii[i])
                })
                .collect(),
        )
    })?;
    contact::animated(
        s,
        "StrikeMark",
        "Cut",
        &scar,
        &[(0..40).collect()],
        samples,
        |t| {
            (t > 0.).then(|| {
                scar.iter()
                    .map(|&p| p * V::new((t / 0.005).min(1.), 1., 1.))
                    .collect()
            })
        },
    )
}
