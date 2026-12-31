//! The display mesh and collision proxy share the same loft, sole grind and
//! closed-shell volume correction. All lengths are in metres.
use super::*;
pub fn tee_height(name: &str, scene: &Value) -> Result<f64> {
    match scene.get("tee_mm") {
        None => Ok(if name == "Driver" { 0.035 } else { 0. }),
        Some(x) => x
            .as_u64()
            .filter(|&n| n <= 102)
            .map(|n| n as f64 / 1000.)
            .ok_or_else(|| "tee_mm must be an integer from 0 to 102".into()),
    }
}
pub(super) fn scale(name: &str) -> Option<f64> {
    match name.as_bytes() {
        b"Driver" => Some(1.),
        [b'0'..=b'9', b'W'] => Some(0.79),
        [b'0'..=b'9', b'H'] => Some(0.67),
        _ => None,
    }
}
pub fn volume_cc(points: &[V]) -> Result<f64> {
    let (rings, tail) = points.as_chunks::<40>();
    if !tail.is_empty() || rings.len() < 2 {
        return Err("expected 40-point rings".into());
    }
    let sections = rings
        .iter()
        .map(|ring| {
            let area = (0..40)
                .map(|i| ring[i].cross(ring[(i + 1) % 40]).x)
                .sum::<f64>()
                .abs()
                / 2.;
            (ring[0].x, area)
        })
        .collect::<Vec<_>>();
    let cc = 1e6
        * sections
            .windows(2)
            .map(|p| {
                let ((x, a), (y, b)) = (p[0], p[1]);
                (x - y) * (a + b + (a * b).sqrt()) / 3.
            })
            .sum::<f64>();
    if !cc.is_finite() || cc <= 0. {
        return Err("invalid shell volume".into());
    }
    Ok(cc)
}
pub fn crown(name: &str, level: bool, target: Option<f64>) -> Result<Vec<V>> {
    let scale = scale(name).ok_or("expected a metalwood or hybrid")?;
    let (s, c) = spec(name)?.loft_deg.to_radians().sin_cos();
    let mut points = Vec::with_capacity(640);
    for i in 0..16 {
        let (v, u) = line(i, 16, (0.041_f64 / 0.064).acos(), PI - 0.01).sin_cos();
        let x = scale * (0.064 * u - 0.041);
        for j in 0..40 {
            let (sb, cb) = (j as f64 * TAU / 40.).sin_cos();
            let z = scale * 0.030 * v * sb;
            let (xx, zz) = if level {
                (x * c, z * (1. - 0.16 * (-x / 0.083).clamp(0., 1.)) - x * s)
            } else {
                (x, z)
            };
            points.push(V::new(xx, scale * 0.062 * v * cb, zz));
        }
    }
    if let Some(cc) = target {
        if !cc.is_finite() || cc <= 0. {
            return Err("invalid requested volume".into());
        }
        let k = (cc / volume_cc(&points)?).cbrt();
        for p in &mut points {
            *p *= k;
        }
    }
    Ok(points)
}
fn profile(mut club: Spec, grind: bool) -> Spec {
    if !grind {
        club.bounce_deg = Some(club.loft_deg)
    }
    club
}
pub fn sole(name: &str, volume: Option<f64>, grind: bool, level_driver: bool) -> Result<Vec<V>> {
    if scale(name).is_none() {
        return Ok(crate::video_club::assets::forged_sole(
            name,
            profile(spec(name)?, grind),
        ));
    }
    let p = crown(
        name,
        grind && (name != "Driver" || level_driver),
        if name == "Driver" { volume } else { None },
    )?;
    Ok(p.as_chunks::<40>()
        .0
        .iter()
        .flat_map(|ring| (20..=40).map(|i| ring[i % 40] * FLIP))
        .collect())
}
fn hull(s: &mut Layer, pts: &[V], scale: f64, finish: &str, details: bool) {
    let mut faces = (0..600)
        .map(|a| {
            let b = a / 40 * 40 + (a + 1) % 40;
            vec![a, a + 40, b + 40, b]
        })
        .collect::<Vec<_>>();
    faces.push((600..640).rev().collect());
    s.mesh("Head/Crown", pts, &faces, "Graphite", false, None);
    s.mesh(
        "Head/Face",
        &pts[..40],
        &[(0..40).collect()],
        finish,
        false,
        None,
    );
    if details {
        let skin = |i: usize| pts[i] * 1.003 + V::X * (0.041 * scale * 0.003);
        let band = (40..80)
            .map(skin)
            .chain((40..80).map(|i| 0.84 * skin(i) + 0.16 * skin(i + 40)))
            .collect::<Vec<_>>();
        s.mesh("Head/CrownTrim", &band, &faces[..40], "Alloy", false, None);
        let plate = (4..13)
            .flat_map(|i| (25..36).map(move |j| skin(40 * i + j)))
            .collect::<Vec<_>>();
        s.mesh("Head/SolePlate", &plate, &grid(9, 11), finish, false, None);
    }
}
fn blade(s: &mut Layer, name: &str) {
    let h = if name.ends_with('i') { 0.038 } else { 0.048 };
    let ring = [
        (0.041, -0.010),
        (0.042, h - 0.013),
        (0.038, h - 0.008),
        (-0.036, h + 0.008),
        (-0.042, h + 0.003),
        (-0.042, -0.006),
        (-0.038, -0.010),
    ];
    let p = (0..2)
        .flat_map(|k| {
            ring.map(|(y, z)| {
                V::new(
                    if k == 0 {
                        0.
                    } else if z < 0. {
                        -0.02
                    } else {
                        -0.007
                    },
                    y,
                    z,
                )
            })
        })
        .collect::<Vec<_>>();
    let mut f = (0..7)
        .map(|i| vec![i, i + 7, (i + 1) % 7 + 7, (i + 1) % 7])
        .collect::<Vec<_>>();
    f.extend([(0..7).collect(), (7..14).rev().collect()]);
    s.mesh("Head/Blade", &p, &f, "Brushed", false, None);
    s.cuboid(
        "Head/Sole",
        [-0.012, 0., -0.006],
        [0.018, 0.078, 0.008],
        "Steel",
    );
    s.cuboid(
        "Head/Cavity",
        [-0.016, 0., 0.009],
        [0.004, 0.064, 0.014],
        "Graphite",
    );
}
pub(super) fn club(s: &mut Layer, plan: &Value) -> Result<()> {
    let name = text(&plan["club"])?;
    let scene = &plan["scene"];
    let n = value(&plan["length"])?;
    if n <= 0.25 {
        return Err("invalid shaft length".into());
    }
    let wood = scale(name);
    let grind = !plan["lie"].is_null();
    let level = grind && (name != "Driver" || scene.get("tee_mm").is_some());
    let finish = match scene["finish"].as_str().unwrap_or("satin") {
        "satin" => "Brushed",
        "chrome" => "Steel",
        "black" => "Graphite",
        _ => return Err("unrecognized club finish".into()),
    };
    for (part, lo, hi, r, mat) in [
        (
            "Tube",
            0.,
            n,
            0.005,
            if wood.is_some() { "Graphite" } else { "Steel" },
        ),
        ("Hosel", 0., 0.053, 0.0074, "Steel"),
        ("Ferrule", 0.053, 0.066, 0.0074, "Rubber"),
        ("Grip", n - 0.25, n, 0.014, "Rubber"),
    ] {
        s.cylinder(&format!("Shaft/{part}"), lo, hi, r, mat, [0.; 2])
    }
    if !scene.is_null() {
        s.cylinder("Shaft/Trim", 0.060, 0.062, 0.00755, "Alloy", [0.; 2]);
        s.cylinder(
            "Shaft/Butt",
            n - 0.006,
            n + 0.001,
            0.0144,
            "Graphite",
            [0.; 2],
        );
        for i in 0..7 {
            let lo = n - 0.238 + 0.011 * i as f64;
            s.cylinder(
                &format!("Shaft/Wrap{i}"),
                lo,
                lo + 0.0015,
                0.01425,
                "Graphite",
                [0.; 2],
            );
        }
    }
    let mut pts = Vec::new();
    let width = if let Some(scale) = wood {
        pts = crown(name, level, plan["equipment"]["volume_cc"].as_f64())?;
        hull(s, &pts, scale, finish, !scene.is_null());
        0.064 * scale
    } else if !scene.is_null() {
        for part in forged(name, profile(spec(name)?, grind)) {
            let mat = match part.name {
                "Blade" => finish,
                "Cavity" => "Graphite",
                _ => "Alloy",
            };
            s.mesh(
                &format!("Head/{}", part.name),
                &part.points,
                &part.faces,
                mat,
                false,
                None,
            );
        }
        0.063
    } else {
        blade(s, name);
        0.066
    };
    for j in -2..if wood.is_some() { 5 } else { 8 } {
        s.cuboid(
            &format!("Head/Groove{}", j + 2),
            [0.00002, 0., j as f64 / 310.],
            [0.00007, width, 0.00041],
            "Rubber",
        );
    }
    if !plan["equipment"].is_null() {
        details(s, plan, wood, level, &pts, n)?
    }
    Ok(())
}
fn details(
    s: &mut Layer,
    plan: &Value,
    wood: Option<f64>,
    level: bool,
    pts: &[V],
    n: f64,
) -> Result<()> {
    let model = &plan["equipment"];
    let mut rng = Rng::new(
        plan["scene"]["seed"]
            .as_u64()
            .ok_or("missing equipment seed")?
            .wrapping_add(910),
    );
    let valid = serde_json::to_value(spec(text(&plan["club"])?)?).map_err(|e| e.to_string())?;
    for (key, v) in model.as_object().ok_or("missing reference")? {
        if v.is_null() {
            continue;
        }
        if valid.get(key).is_none() {
            return Err("unsupported club reference".into());
        }
        let kind = if v.is_string() {
            "string"
        } else if v.is_number() {
            "double"
        } else {
            return Err("invalid reference".into());
        };
        writeln!(s.head, "custom {kind} reference:{key} = {v}").unwrap();
    }
    let cord = (0..1200)
        .map(|i| {
            let u = i as f64 / 1199.;
            let (sin, cos) = (u * TAU * 32.).sin_cos();
            V::new(0.014 * cos, 0.014 * sin, n - 0.241 + 0.232 * u)
        })
        .collect::<Vec<_>>();
    s.curve("Shaft/Cord", &cord, 0.00063, "Rubber", false);
    if let Some(k) = wood {
        s.disc(
            "Shaft/Sleeve",
            [0., 0., 0.038],
            0.0081,
            0.043,
            "Graphite",
            None,
        );
        s.disc("Shaft/Band", [0., 0., 0.052], 0.0083, 0.002, "Alloy", None);
        if level {
            let keel = |i: usize| pts[40 * i + 30].as_vec3().as_dvec3();
            let diff = keel(11) - keel(9);
            let axis = V::new(diff.z, 0., -diff.x).normalize();
            let tilt = Some(("Y", diff.z.atan2(-diff.x).to_degrees()));
            s.disc(
                "Head/Port",
                (keel(10) + 0.0025 * axis).to_array(),
                0.0071,
                0.006,
                "Steel",
                tilt,
            );
            s.disc(
                "Head/Weight",
                (keel(10) + 0.00005 * axis).to_array(),
                0.0047,
                0.002,
                "Rubber",
                tilt,
            );
        } else {
            s.disc(
                "Head/Port",
                [-0.073 * k, 0., -0.025 * k],
                0.009 * k,
                0.006,
                "Steel",
                None,
            );
            s.disc(
                "Head/Weight",
                [-0.073 * k, 0., -0.028 * k],
                0.006 * k,
                0.002,
                "Rubber",
                None,
            );
        }
    } else {
        for i in 0..9 {
            s.disc(
                &format!("Shaft/Step{i}"),
                [0., 0., 0.128 + i as f64 * 0.048],
                0.0051 + i as f64 * 0.00014,
                0.048,
                "Steel",
                None,
            );
        }
        if let Some(deg) = model["bounce_deg"]
            .as_f64()
            .filter(|_| plan["lie"].is_null())
        {
            s.shape(
                "Sphere",
                "Head/Bounce",
                "Steel",
                &format!(
                    "double radius = 1\n{}",
                    trs(
                        [-0.012, 0., -0.008],
                        Some(("Y", -deg)),
                        Some([0.011, 0.031, 0.003])
                    )
                ),
            );
        }
    }
    let count = 20 + rng.index(35);
    let yz = (0..count)
        .map(|_| {
            (
                uniform(&mut rng, -0.022, 0.022),
                uniform(&mut rng, -0.004, 0.010),
            )
        })
        .collect::<Vec<_>>();
    let dx = (0..count)
        .map(|_| uniform(&mut rng, -0.003, 0.003))
        .collect::<Vec<_>>();
    let mut scuffs = Vec::with_capacity(count * 4);
    let mut faces = Vec::with_capacity(count);
    for (i, ((y, z), a)) in yz.into_iter().zip(dx).enumerate() {
        let b = uniform(&mut rng, 0.001, 0.004);
        for (u, v) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
            scuffs.push(V::new(0.000065, y + u * a, z + u * b + v * 0.00009))
        }
        faces.push((4 * i..4 * i + 4).collect());
    }
    s.mesh("Head/Scuffs", &scuffs, &faces, "Alloy", true, None);
    Ok(())
}
