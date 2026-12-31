//! Portable maps and geometry for the simulator and driving range.
use super::*;
use std::{fs, io::Write as IoWrite};
pub const MAPS: [&str; 8] = [
    "limpopo_golf_course_2k.hdr",
    "sunset_fairway_2k.hdr",
    "Grass001_1K-JPG_Color.jpg",
    "Grass001_1K-JPG_NormalGL.jpg",
    "Grass005_1K-JPG_Color.jpg",
    "sand_01_diff_1k.jpg",
    "sand_01_nor_gl_1k.jpg",
    "cotton_jersey_nor_gl_1k.jpg",
];
pub fn stage_maps(folder: &Path) -> Result<()> {
    let src = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/omniverse/fidelity/maps"
    ));
    let dest = folder.join("maps");
    fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    for name in MAPS {
        let bytes = fs::read(src.join(name)).map_err(|e| e.to_string())?;
        let path = dest.join(name);
        if bytes.is_empty() {
            return Err(format!("empty texture {name}"));
        }
        if path.try_exists().map_err(|e| e.to_string())? {
            if fs::read(path).map_err(|e| e.to_string())? != bytes {
                return Err(format!("different texture {name}"));
            }
        } else {
            fs::File::create_new(path)
                .and_then(|mut f| f.write_all(&bytes))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
fn mat(s: &mut Layer, seed: u64, photographic: bool) {
    if s.recess == 0. {
        s.cuboid("Backing", [0., 0., -0.023], [1.84, 2.68, 0.033], "Rubber");
    }
    if photographic {
        s.paint("Artificial", [0.086, 0.22, 0.063], 0.93, 0.);
        let pts = [
            [-0.895, -1.31, 0.],
            [0.895, -1.31, 0.],
            [0.895, 1.31, 0.],
            [-0.895, 1.31, 0.],
        ]
        .map(V::from_array);
        if s.recess > 0. {
            lie::mat(s, s.recess)
        } else {
            s.mesh(
                "Mat",
                &pts,
                &[vec![0, 1, 2, 3]],
                "Artificial",
                false,
                Some(&pts.map(|p| [p.x / 1.45, p.y / 1.45])),
            );
        }
        s.texture("Artificial", MAPS[4], false, false, None);
        s.texture("Artificial", MAPS[3], true, false, None);
        s.paint("Foam", [0.05, 0.08, 0.05], 0.94, 0.);
        if s.recess == 0. {
            s.cuboid(
                "RubberUnderlay",
                [0., 0., -0.0045],
                [1.79, 2.62, 0.008],
                "Foam",
            );
        }
    } else {
        s.cuboid("Mat", [0., 0., -0.004], [1.79, 2.62, 0.008], "Turf");
    }
    let mut rng = Rng::new(seed);
    let lo = [-0.89, -1.30, 0.];
    let hi = [0.89, 1.30, 0.];
    let roots = (0..16000)
        .map(|_| random(&mut rng, lo, hi))
        .collect::<Vec<_>>();
    let pts = roots
        .into_iter()
        .flat_map(|p| {
            let p = lie::tuft(p, s.recess);
            [
                p,
                p + 0.004 * V::X,
                p + random(&mut rng, [-0.003, -0.002, 0.0008], [0.003, 0.002, 0.0025]),
            ]
        })
        .collect::<Vec<_>>();
    s.grass("Pile", &pts, "Pile");
    for (i, y) in [-0.45, 0.45].into_iter().enumerate() {
        s.cuboid(
            &format!("Inlay{i}"),
            [0., y, 0.0001],
            [1.56, 0.009, 0.0002],
            "Screen",
        )
    }
}
fn simulator(s: &mut Layer, scene: bool, photo: bool) {
    s.cuboid("Floor", [0., 0., -0.06], [14., 9., 0.04], "Felt");
    s.cuboid("ImpactScreen", [4.4, 0., 1.7], [0.04, 5., 3.4], "Screen");
    s.cuboid("Skirt", [4.36, 0., 0.06], [0.12, 5., 0.12], "Rubber");
    for (i, y) in [-2.55, 2.55].into_iter().enumerate() {
        for j in 0..8 {
            s.cuboid(
                &format!("Pad{i}_{j}"),
                [3.93 - 0.9 * j as f64, y, 1.7],
                [0.888, 0.13, 3.4],
                "Felt",
            )
        }
    }
    if !scene {
        return;
    }
    s.paint("Pelmet", [0.015, 0.022, 0.029], 0.79, 0.);
    s.cuboid("Return", [4.33, 0., 0.055], [0.21, 4.94, 0.16], "Pelmet");
    s.cuboid("Ceiling", [0., 0., 3.41], [9., 5., 0.04], "Pelmet");
    for (i, y) in [-2.45, 2.45].into_iter().enumerate() {
        s.cylinder(
            &format!("Corner{i}"),
            -0.04,
            3.4,
            0.079,
            "Pelmet",
            [4.31, y],
        );
        s.cuboid(
            &format!("Baseboard{i}"),
            [0., y, 0.06],
            [8.7, 0.07, 0.14],
            "Pelmet",
        );
    }
    if !photo {
        for (n, c, r) in [
            ("Projector", [0.39, 0.63, 0.81], 0.94),
            ("DisplayTurf", [0.13, 0.29, 0.068], 0.93),
            ("DisplayRidge", [0.051, 0.145, 0.13], 0.98),
            ("DisplayFairway", [0.31, 0.51, 0.15], 0.9),
        ] {
            s.paint(n, c, r, 0.)
        }
        s.cuboid(
            "Projection",
            [4.368, 0., 1.71],
            [0.009, 4.89, 3.16],
            "Projector",
        );
        s.cuboid(
            "ProjectionFloor",
            [4.355, 0., 0.76],
            [0.008, 4.86, 1.25],
            "DisplayTurf",
        );
        let ridge = (0..129)
            .flat_map(|i| {
                let y = line(i, 129, -2.43, 2.43);
                let h =
                    1.60 + 0.16 * (3.5 * y).sin() + 0.03 * (51. * y).cos() + 0.03 * (27. * y).cos();
                [V::new(4.346, y, 1.375), V::new(4.346, y, h)]
            })
            .collect::<Vec<_>>();
        s.mesh(
            "ProjectionRidge",
            &ridge,
            &grid(129, 2),
            "DisplayRidge",
            true,
            None,
        );
        let lane = (0..32)
            .flat_map(|i| {
                let z = line(i, 32, 0.14, 1.38);
                [-1., 1.].map(|k| V::new(4.338, 0.20 * (z * 4.).sin() + k * (1.73 - 1.15 * z), z))
            })
            .collect::<Vec<_>>();
        s.mesh(
            "ProjectionLane",
            &lane,
            &grid(32, 2),
            "DisplayFairway",
            true,
            None,
        );
        return;
    }
    s.paint("ScreenLight", [0.038; 3], 0.98, 0.);
    let pts = (0..151)
        .flat_map(|i| {
            let y = line(i, 151, 2.435, -2.435);
            let x = 4.335 + 0.004 * (62. * y).sin() + 0.008 * (13. * y).sin();
            [V::new(x, y, 0.133), V::new(x, y, 3.29)]
        })
        .collect::<Vec<_>>();
    let uv = pts
        .iter()
        .map(|p| [0.343 - p.y * 0.043, 0.402 + p.z * 0.085])
        .collect::<Vec<_>>();
    s.mesh(
        "Projection",
        &pts,
        &grid(151, 2),
        "ScreenLight",
        true,
        Some(&uv),
    );
    s.texture("ScreenLight", MAPS[0], false, true, None);
    s.paint("Frame", [0.023, 0.028, 0.034], 0.50, 0.32);
    s.paint("LED", [0.82, 0.91, 0.93], 0.41, 0.);
    for (i, side) in [-1., 1.].into_iter().enumerate() {
        for j in 0..7 {
            s.cuboid(
                &format!("Baffle{i}_{j}"),
                [3.53 - 0.91 * j as f64, side * 2.472, 1.745],
                [0.026, 0.035, 3.26],
                "Frame",
            )
        }
        s.cuboid(
            &format!("LightStrip{i}"),
            [1.45, side * 1.92, 3.34],
            [5.1, 0.075, 0.03],
            "LED",
        );
    }
    s.cuboid("Radar", [0.22, -1.04, 0.064], [0.105, 0.11, 0.128], "Frame");
    s.cuboid(
        "Sensor",
        [0.22, -0.984, 0.079],
        [0.074, 0.004, 0.057],
        "LED",
    );
}
fn bay(s: &mut Layer, rng: &mut Rng, photo: bool) {
    for (n, c, r, m) in [
        ("Aluminum", [0.35, 0.42, 0.46], 0.35, 0.66),
        ("Rail", [0.021, 0.054, 0.056], 0.74, 0.),
        ("Divider", [0.018, 0.18, 0.16], 0.62, 0.),
        ("SpareCover", [0.81, 0.81, 0.76], 0.45, 0.),
    ] {
        s.paint(n, c, r, m)
    }
    for (i, y) in [-1.78, 2.31].into_iter().enumerate() {
        s.cuboid(
            &format!("Divider{i}"),
            [0., y, 0.245],
            [2.38, 0.055, 0.56],
            "Divider",
        );
        s.cuboid(
            &format!("Cap{i}"),
            [0., y, 0.53],
            [2.43, 0.065, 0.045],
            "Rail",
        );
        for (j, x) in [-1.19, 1.19].into_iter().enumerate() {
            s.cylinder(
                &format!("Support{i}_{j}"),
                -0.04,
                0.55,
                0.032,
                "Aluminum",
                [x, y],
            )
        }
        if !photo {
            for (j, x) in [4., 21., 38., 55., 72.].into_iter().enumerate() {
                s.cylinder(
                    &format!("NetPost{i}_{j}"),
                    -1.,
                    10.5,
                    0.079,
                    "Aluminum",
                    [x, 12. * y],
                )
            }
            let pts = (0..97)
                .flat_map(|j| {
                    let x = line(j, 97, 4., 72.);
                    let z = 10.5 - 0.58 * ((x - 4.) * PI / 17.).sin().abs();
                    [-0.021, 0.021].map(|h| V::new(x, 12. * y, z + h))
                })
                .collect::<Vec<_>>();
            s.mesh(&format!("Cable{i}"), &pts, &grid(97, 2), "Rail", true, None);
        }
    }
    s.cuboid("Tray", [0.18, -0.80, 0.012], [0.432, 0.29, 0.024], "Rail");
    for (i, y) in [-0.669, -0.931].into_iter().enumerate() {
        s.cuboid(
            &format!("TrayLip{i}"),
            [0.18, y, 0.033],
            [0.42, 0.013, 0.046],
            "Divider",
        )
    }
    for row in 0..5 {
        for col in 0..4 + rng.index(5) {
            s.sphere(
                &format!("Spare{row}_{col}"),
                [
                    0.014 + 0.045 * col as f64 + 0.017 * (row % 2) as f64,
                    -0.89 + 0.045 * row as f64,
                    0.024 + RADIUS,
                ],
                RADIUS,
                "SpareCover",
                None,
            )
        }
    }
    if !photo {
        return;
    }
    s.paint("AluminumRail", [0.18, 0.23, 0.23], 0.38, 0.67);
    s.paint("NetCord", [0.031, 0.052, 0.047], 0.89, 0.);
    for (i, y) in [-2.65, 2.85].into_iter().enumerate() {
        s.cuboid(
            &format!("Crossbar{i}"),
            [-0.6, y, 2.93],
            [6.2, 0.055, 0.084],
            "AluminumRail",
        );
        s.cylinder(
            &format!("BayPost{i}"),
            -0.04,
            2.9,
            0.063,
            "AluminumRail",
            [1.92, y],
        );
        for j in 0..24 {
            s.cuboid(
                &format!("Guide{i}_{j}"),
                [1.85 - j as f64 * 0.151, y, 0.55],
                [0.002, 0.002, 1.1],
                "NetCord",
            )
        }
        for j in 0..9 {
            s.cuboid(
                &format!("Strand{i}_{j}"),
                [0.1, y, j as f64 * 0.13],
                [3.6, 0.002, 0.002],
                "NetCord",
            )
        }
    }
}
fn surface(s: &mut Layer, ground: &str, rng: &mut Rng) -> Result<()> {
    let sand = ground == "sand";
    let (n, m) = if sand { (260, 440) } else { (88, 173) };
    let slope = |x: f64, y: f64| {
        let r = (x - 4.).max(0.);
        let a = if ground == "mat" { -0.04 } else { 0. };
        a - r * r * 0.017
            + (1.7 * y + 0.8 * x).sin() * 0.008 * r
            + ((x - 2.) / 4.).clamp(0., 1.)
                * (0.13 * (0.72 * y + 0.63 * x).sin() + 0.07 * (1.73 * y - 0.3 * x).cos())
    };
    let mut pts = Vec::with_capacity(n * m);
    let mut patch = Vec::with_capacity(n * m);
    for i in 0..n {
        let x = line(i, n, -6., 12.);
        for j in 0..m {
            let y = line(j, m, -16., 16.);
            let p = (x / 3.05).powi(2) + ((y + 0.22 * (1.2 * x).sin()) / 3.5).powi(2);
            let rim = if sand {
                0.21 * (-((p - 1.04) * 5.).powi(2)).exp()
            } else {
                0.
            };
            pts.push(V::new(x, y, slope(x, y) + rim));
            patch.push(sand && p < 1.);
        }
    }
    for sandy in [false, true] {
        let mut faces = grid(n, m)
            .into_iter()
            .filter(|q| patch[q[0]] == sandy)
            .collect::<Vec<_>>();
        if faces.is_empty() {
            continue;
        }
        let mut mask = vec![false; pts.len()];
        for &j in faces.iter().flatten() {
            mask[j] = true
        }
        let mut index = vec![0; pts.len()];
        let mut selected = Vec::new();
        for (j, on) in mask.into_iter().enumerate() {
            if on {
                index[j] = selected.len();
                selected.push(pts[j])
            }
        }
        for j in faces.iter_mut().flatten() {
            *j = index[*j]
        }
        let (name, color, scale, k) = if sandy {
            ("Sand", [0.68, 0.53, 0.33], 2.3, 5)
        } else {
            ("Grass", [0.14, 0.31, 0.06], 1.4, 2)
        };
        let mat = &format!("Field{name}");
        s.paint(mat, color, 0.88, 0.);
        let (a, b) = (rng.uniform(), rng.uniform());
        let uv = selected
            .iter()
            .map(|p| [p.x / scale + a, p.y / scale + b])
            .collect::<Vec<_>>();
        s.mesh(
            &format!("Surface{name}"),
            &selected,
            &faces,
            mat,
            false,
            Some(&uv),
        );
        s.texture(mat, MAPS[k], false, false, None);
        s.texture(mat, MAPS[k + 1], true, false, None);
    }
    if ground != "mat" && !sand {
        let height = match ground {
            "tee-grass" => 0.006,
            "fairway" => 0.011,
            "rough" => 0.049,
            _ => return Err("unknown ground".into()),
        };
        let p = (0..22000)
            .map(|_| random(rng, [-2.4, -2.5, 0.], [3., 2.5, 0.]))
            .collect::<Vec<_>>();
        let h = (0..p.len())
            .map(|_| uniform(rng, 0.25, 1.) * height)
            .collect::<Vec<_>>();
        let blades = p
            .into_iter()
            .zip(h)
            .flat_map(|(p, h)| {
                [
                    p,
                    p + V::new(0.002, 0.002, 0.),
                    p + h * V::new(0.33, uniform(rng, -0.5, 0.5), 1.),
                ]
            })
            .collect::<Vec<_>>();
        s.paint("GrassTips", [0.086, 0.18, 0.029], 0.91, 0.);
        s.grass("TurfTips", &blades, "GrassTips");
    }
    let xs = (0..18000)
        .map(|_| uniform(rng, 5., 10.8))
        .collect::<Vec<_>>();
    let ys = (0..18000)
        .map(|_| uniform(rng, -9.8, 9.8))
        .collect::<Vec<_>>();
    let leaves = xs
        .into_iter()
        .zip(ys)
        .flat_map(|(x, y)| {
            let p = V::new(x, y, slope(x, y) - 0.016);
            let h = uniform(rng, 0.045, 0.125) * (1. + 0.38 * (y * 4.).sin());
            [p, p + V::Y * 0.016, p + V::new(0.24, -0.45, 1.) * h]
        })
        .collect::<Vec<_>>();
    s.paint("FringeGreen", [0.14, 0.235, 0.047], 0.9, 0.);
    s.grass("Fringe", &leaves, "FringeGreen");
    Ok(())
}
pub(super) fn radiance(mode: &str) -> Result<(f64, f64, &'static str)> {
    match mode {
        "low-sun" => Ok((1.08, 72., MAPS[1])),
        "sun" => Ok((1.12, -33., MAPS[0])),
        "overcast" => Ok((0.85, -63., MAPS[0])),
        _ => Err("invalid sky lighting".into()),
    }
}
fn lighting(s: &mut Layer, plan: &Value, photo: bool) -> Result<()> {
    let scene = &plan["scene"];
    let dome = |s: &mut Layer, power: f64, c: P| {
        writeln!(s.world,"def DomeLight \"Sky\" {{\nfloat inputs:intensity = {power}\ncolor3f inputs:color = {}\n}}",tuple(c)).unwrap()
    };
    if scene.is_null() {
        let warm = plan["light"] == "warm";
        dome(s, if warm { 240. } else { 420. }, [1.; 3]);
        s.panel(
            "Softbox",
            [-0.65, 0.64, 2.95],
            [1.9, 0.7],
            5400.,
            if warm { [1., 0.71, 0.45] } else { [1.; 3] },
            None,
        );
        return Ok(());
    }
    let mode = text(&scene["lighting"])?;
    if photo {
        let (power, rot, map) = radiance(mode)?;
        writeln!(s.world,"def DomeLight \"Sky\" {{\nfloat inputs:intensity = {power}\ncolor3f inputs:color = (1, 1, 1)\nasset inputs:texture:file = @./maps/{map}@\ntoken inputs:texture:format = \"latlong\"\nfloat xformOp:rotateZ = {rot}\nuniform token[] xformOpOrder = [\"xformOp:rotateZ\"]\n}}").unwrap();
    } else if matches!(mode, "warm-led" | "cool-led") {
        let warm = mode == "warm-led";
        dome(s, if warm { 220. } else { 350. }, [1.; 3]);
        for (i, x) in [-1.15, 0.65].into_iter().enumerate() {
            s.panel(
                &format!("Panel{i}"),
                [x, 0.3, 3.12],
                [0.36, 2.5],
                4400.,
                if warm {
                    [1., 0.69, 0.41]
                } else {
                    [0.78, 0.88, 1.]
                },
                None,
            )
        }
    } else {
        let (fill, direct, elevation, angle, tint) = match mode {
            "overcast" => (615, 310, 58, 18., [0.88, 0.94, 1.]),
            "sun" => (390, 1900, 51, 0.8, [1., 0.93, 0.81]),
            "low-sun" => (205, 2450, 16, 1.2, [1., 0.58, 0.28]),
            _ => return Err("unknown lighting".into()),
        };
        dome(
            s,
            fill as f64,
            if mode == "overcast" {
                [0.72, 0.82, 1.]
            } else {
                [0.52, 0.71, 1.]
            },
        );
        writeln!(s.world,"def DistantLight \"Sun\" {{\nfloat inputs:angle = {angle}\nfloat inputs:intensity = {direct}\ncolor3f inputs:color = {}\nfloat3 xformOp:rotateXYZ = ({}, 0, -31)\nuniform token[] xformOpOrder = [\"xformOp:rotateXYZ\"]\n}}",tuple(tint),90-elevation).unwrap();
    }
    Ok(())
}
pub(super) fn build(s: &mut Layer, plan: &Value, samples: &[(f64, Value)]) -> Result<()> {
    let scene = &plan["scene"];
    let seed = scene["seed"].as_u64().unwrap_or(319);
    let indoor = scene.is_null() || scene["environment"] == "simulator";
    let photo = plan.get("venue").is_some();
    let mut rng = Rng::new(seed);
    if indoor || scene["ground"] == "mat" {
        mat(s, seed, photo && scene["ground"] == "mat")
    }
    if indoor {
        simulator(s, !scene.is_null(), photo)
    } else {
        if photo {
            surface(
                s,
                text(&scene["ground"])?,
                &mut Rng::new(seed.wrapping_add(762)),
            )?
        } else {
            outdoor::build(s, scene, &mut rng, seed)?;
        }
        if scene["environment"] == "range" {
            bay(s, &mut rng, photo)
        }
    }
    if plan["interaction"].is_null() {
        if let Some(kind) = scene["disturbance"].as_str().filter(|k| *k != "none") {
            outdoor::disturbance(s, kind, &mut rng, samples)?;
        }
    }
    lighting(s, plan, photo && !indoor)
}
