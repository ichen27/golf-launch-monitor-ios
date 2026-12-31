//! Revolved shaft sections, grip winding, cambered blade and metalwood shell.
//! All coordinates here are in metres in the rigid grip frame.
use super::*;
use crate::{
    local::geometry::{numbers, prims},
    npz::Reader,
    pilot::tool::usdcat,
};
use std::{
    f64::consts::{PI, TAU},
    fmt::Write,
};

const PAINTS: [Paint; 8] = [
    ("Glove", [0.84, 0.86, 0.85], 0.66, 0.),
    ("Skin", [0.52, 0.275, 0.145], 0.66, 0.),
    ("Rubber", [0.011, 0.015, 0.019], 0.79, 0.),
    ("Cord", [0.076, 0.083, 0.087], 0.64, 0.),
    ("Graphite", [0.020, 0.031, 0.045], 0.21, 0.32),
    ("Alloy", [0.46, 0.53, 0.57], 0.26, 0.75),
    ("Steel", [0.44, 0.48, 0.51], 0.32, 0.7),
    ("Chrome", [0.67, 0.72, 0.77], 0.18, 0.85),
];
const SIDES: usize = 48;
fn band(rows: usize, n: usize) -> Vec<Vec<usize>> {
    (0..(rows - 1) * n)
        .map(|i| {
            let next = i + 1 - usize::from((i + 1).is_multiple_of(n)) * n;
            vec![i, next, next + n, i + n]
        })
        .collect()
}
fn lathe(name: &'static str, rows: &[(f64, f64)], finish: &'static str) -> Mesh {
    let mut points = vec![];
    for &(z, r) in rows {
        for i in 0..SIDES {
            let (s, c) = (TAU * i as f64 / SIDES as f64).sin_cos();
            points.push(V::new(r * c, r * s, z));
        }
    }
    let mut faces = band(rows.len(), SIDES);
    faces.push((0..SIDES).rev().collect());
    faces.push((points.len() - SIDES..points.len()).collect());
    Mesh::new(name, points, faces, finish)
}

pub(crate) fn shaft(club: &str) -> Result<Vec<Mesh>> {
    let base = 0.100 - spec(club)?.shaft_span_m;
    let wood = matches!(club, "Driver" | "3W" | "5W");
    let mut profile = vec![(base + 0.035, 0.0046)];
    if !wood {
        for i in 0..9 {
            let z = base + 0.110 + i as f64 * 0.045;
            let r = 0.0047 + i as f64 * 0.00018;
            profile.extend([(z, r), (z + 0.001, r + 0.00015)]);
        }
    }
    profile.push((-0.141, 0.0073));
    let grip = [
        (-0.15, 0.0108),
        (-0.147, 0.0116),
        (-0.084, 0.01385),
        (-0.050, 0.014),
        (0.093, 0.014),
    ];
    let mut parts = vec![
        lathe("Tube", &profile, if wood { "Graphite" } else { "Chrome" }),
        lathe(
            "Hosel",
            &[
                (base - 0.003, 0.0085),
                (base + 0.012, 0.0084),
                (base + 0.045, 0.0075),
            ],
            "Chrome",
        ),
        lathe(
            "Ferrule",
            &[
                (base + 0.045, 0.00755),
                (base + 0.049, 0.00755),
                (base + 0.063, 0.0051),
                (base + 0.066, 0.0049),
            ],
            "Graphite",
        ),
        lathe(
            "Band",
            &[(base + 0.048, 0.0076), (base + 0.0495, 0.0076)],
            "Alloy",
        ),
        lathe("Grip", &grip, "Rubber"),
        lathe(
            "Butt",
            &[
                (0.093, 0.014),
                (0.095, 0.0149),
                (0.099, 0.0149),
                (0.1, 0.013),
            ],
            "Graphite",
        ),
        lathe("Ring", &[(0.094, 0.0149), (0.095, 0.015)], "Alloy"),
    ];
    let mut points = vec![];
    let mut faces = vec![];
    for i in 0..=1536 {
        let t = i as f64 / 1536.;
        let (s, c) = (32. * TAU * t).sin_cos();
        for (dz, dr) in [(-0.00048, -0.00008), (0., 0.000315), (0.00048, -0.00008)] {
            let z = -0.143 + (0.091 + 0.143) * t + dz;
            let k = grip.partition_point(|&(a, _)| a < z);
            let (x0, r0) = grip[k - 1];
            let (x1, r1) = grip[k];
            let r = r0 + (r1 - r0) * (z - x0) / (x1 - x0) + dr;
            points.push(V::new(r * c, r * s, z));
        }
        if i < 1536 {
            for j in [3 * i, 3 * i + 1] {
                faces.push(vec![j, j + 3, j + 4, j + 1]);
            }
        }
    }
    parts.push(Mesh::new("Winding", points, faces, "Cord"));
    Ok(parts)
}

/// Blade and rim samples in the turf solver's face frame, before loft or lie.
pub fn forged_sole(name: &str, spec: Spec) -> Vec<V> {
    forged(name, spec)
        .into_iter()
        .filter(|part| matches!(part.name, "Blade" | "Rim"))
        .flat_map(|part| part.points)
        .map(|p| V::new(p.x, -p.y, p.z))
        .collect()
}

pub(crate) fn forged(name: &str, spec: Spec) -> Vec<Mesh> {
    let wedge = !name.ends_with('i');
    let p = match name {
        "PW" => 0.,
        "GW" => 0.35,
        "SW" => 0.7,
        "LW" => 1.,
        _ if !wedge => (name.as_bytes()[0] as f64 - b'4' as f64) / 5.,
        _ if name.ends_with('°') => (spec.loft_deg - 44.) / 20.,
        _ => 0.5,
    };
    let (width, height, sole, exponent) = if wedge {
        (0.043, 0.028 + 0.003 * p, 0.022 + 0.004 * p, 0.82)
    } else {
        (
            0.044 - 0.002 * p,
            0.023 + 0.002 * p,
            0.022 - 0.005 * p,
            0.51,
        )
    };
    let (sg, cg) = (spec.loft_deg - spec.bounce_deg.unwrap_or(4.))
        .to_radians()
        .sin_cos();
    let ring = |depth_factor: f64, base: f64, scale: f64| -> Vec<V> {
        (0..40)
            .map(|i| {
                let (s, c) = (TAU * i as f64 / 40.).sin_cos();
                let [u, v] = [c, s].map(|t| t.signum() * t.abs().powf(exponent));
                let z = (height - 0.0045 * u) * (v + 1.) - 0.010 + 0.002 * u * u;
                let depth = 0.006 + (sole - 0.006) * ((1. - v) / 2.).powf(1.45);
                let x = base + depth_factor * depth;
                V::new(
                    x * cg,
                    width * u * scale,
                    height - 0.010 + scale * (z - height + 0.010) - x * sg,
                )
            })
            .collect()
    };
    let strip = |name, rows: Vec<Vec<V>>, finish, closed| {
        let mut faces = band(rows.len(), 40);
        for f in &mut faces {
            f.swap(1, 3);
        }
        if closed {
            faces.push((0..40).collect());
            faces.push(((rows.len() - 1) * 40..rows.len() * 40).rev().collect());
        }
        Mesh::new(name, rows.into_iter().flatten().collect(), faces, finish)
    };
    let inset = if wedge { 0.60 } else { 0.79 - 0.08 * p };
    let mut parts = vec![
        strip(
            "Blade",
            vec![
                ring(0., 0., 0.94),
                ring(0., -0.001, 1.),
                ring(-1., 0.0025, 1.),
                ring(-1., 0., 0.93),
            ],
            "Steel",
            true,
        ),
        strip(
            "Rim",
            vec![
                ring(-1., 0., 0.93),
                ring(-1., -0.0025, 0.87),
                ring(-1., -0.0025, inset),
                ring(-1., 0., inset - 0.03),
            ],
            "Chrome",
            false,
        ),
    ];
    if !wedge {
        let badge = ring(0., -0.014, 0.16);
        parts.push(strip(
            "Cavity",
            vec![ring(-1., -0.0002, inset - 0.04), badge.clone()],
            "Graphite",
            false,
        ));
        parts.push(Mesh::new(
            "Inset",
            badge,
            vec![(0..40).rev().collect()],
            "Chrome",
        ));
    }
    parts
}

fn crown(spec: Spec) -> Result<Vec<Mesh>> {
    let mut points = vec![];
    let first = (0.041_f64 / 0.064).acos();
    let (s, c) = spec.loft_deg.to_radians().sin_cos();
    let driver = spec.volume_cc.is_some();
    for i in 0..20 {
        let (v, u) = (first + (PI - 0.015 - first) * i as f64 / 19.).sin_cos();
        for j in 0..SIDES {
            let (sin, cos) = (TAU * j as f64 / SIDES as f64).sin_cos();
            let mut p = V::new(0.064 * u - 0.041, 0.062 * v * cos, 0.030 * v * sin);
            if !driver {
                p *= 0.79;
                p.z *= 1. - 0.16 * (-p.x / 0.083).clamp(0., 1.);
            }
            p.z -= p.x * s;
            p.x *= c;
            points.push(p);
        }
    }
    if let Some(volume) = spec.volume_cc {
        let rings: Vec<_> = points
            .as_chunks::<SIDES>()
            .0
            .iter()
            .map(|p| {
                let area = (0..SIDES)
                    .map(|k| p[k].cross(p[(k + 1) % SIDES]).x)
                    .sum::<f64>()
                    .abs()
                    / 2.;
                (p[0].x, area)
            })
            .collect();
        let actual = 1e6
            * rings
                .windows(2)
                .map(|pair| {
                    let [(x, a), (y, b)] = [pair[0], pair[1]];
                    (x - y) * (a + b + (a * b).sqrt()) / 3.
                })
                .sum::<f64>();
        if actual <= 0. {
            return Err("invalid shell volume".into());
        }
        for p in &mut points {
            *p *= (volume / actual).cbrt();
        }
    }
    let mut hull = band(20, SIDES);
    for f in &mut hull {
        f.reverse();
    }
    hull.push((points.len() - SIDES..points.len()).rev().collect());
    let face = points[..SIDES].to_vec();
    let mut strip = points[SIDES..3 * SIDES].to_vec();
    for i in 0..SIDES {
        strip[SIDES + i] = strip[i] * 0.8 + strip[SIDES + i] * 0.2;
    }
    for p in &mut strip {
        p.y *= 1.006;
        p.z *= 1.006;
    }
    let mut trim = band(2, SIDES);
    for f in &mut trim {
        f.reverse();
    }
    Ok(vec![
        Mesh::new("Crown", points, hull, "Graphite"),
        Mesh::new("Face", face, vec![(0..SIDES).collect()], "Steel"),
        Mesh::new("Trim", strip, trim, "Alloy"),
    ])
}

pub(crate) fn head(club: &str, lefty: bool) -> Result<Vec<Mesh>> {
    let (origin, basis) = face(club, lefty)?;
    let data = spec(club)?;
    let wood = matches!(club, "Driver" | "3W" | "5W");
    let (mut result, range, spacing, width) = if wood {
        (
            crown(data)?,
            -4..=4,
            0.003,
            if club == "Driver" { 0.032 } else { 0.022 },
        )
    } else {
        (
            forged(club, data),
            -2..=8,
            0.0031,
            if club.ends_with('i') { 0.029 } else { 0.026 },
        )
    };
    let mut points = vec![];
    let mut faces = vec![];
    for level in range {
        let i = points.len();
        for (y, d) in [
            (-width, -0.00024),
            (width, -0.00024),
            (width, 0.00024),
            (-width, 0.00024),
        ] {
            points.push(V::new(0.000035, y, level as f64 * spacing + d));
        }
        faces.push((i..i + 4).collect());
    }
    result.push(Mesh::new("Grooves", points, faces, "Rubber"));
    for part in &mut result {
        for p in &mut part.points {
            *p = origin + basis.transpose() * *p;
        }
        if lefty {
            for f in &mut part.faces {
                f.reverse();
            }
        }
    }
    Ok(result)
}

fn emit(source: &mut String, group: &str, meshes: &[Mesh]) {
    writeln!(source, "    def \"{group}\"\n    {{").unwrap();
    for part in meshes {
        part.emit(source, "Equipment", &PAINTS, None);
    }
    source.push_str("    }\n");
}
pub fn replace_club(tool: &Path, target: &Path, club: &str) -> Result<()> {
    if tool == target
        || target.exists()
            && tool.canonicalize().map_err(error)? == target.canonicalize().map_err(error)?
    {
        return Err("cannot replace source tool".into());
    }
    let source = usdcat(tool, None)?;
    let mut truncated = source.clone();
    for group in ["Shaft", "Head"] {
        let start = truncated
            .find(&format!("    def \"{group}\"\n    {{"))
            .ok_or("missing source club geometry")?;
        let end = start
            + truncated[start..]
                .find("\n    }")
                .ok_or("incomplete club geometry")?
            + 6;
        truncated.replace_range(start..end, "");
    }
    let mut data = truncated
        .trim_end()
        .strip_suffix('}')
        .ok_or("incomplete equipment stage")?
        .to_owned();
    let parts = shaft(club)?;
    let objects = prims(&source)?;
    for mesh in &parts {
        if !matches!(mesh.name, "Grip" | "Butt" | "Winding") {
            continue;
        }
        let id = format!("/Equipment/Shaft/{}", mesh.name);
        let old = objects
            .iter()
            .find(|item| item.path == id)
            .ok_or("missing grip geometry")?;
        let checked = numbers::<f32>(old.get("points")?)?;
        if checked.len() != mesh.points.len() * 3
            || checked
                .iter()
                .zip(mesh.points.iter().flat_map(|p| p.as_vec3().to_array()))
                .any(|(a, b)| (a - b).abs() > 1e-8)
        {
            return Err("changed grip geometry".into());
        }
    }
    emit(&mut data, "Shaft", &parts);
    emit(&mut data, "Head", &head(club, false)?);
    data.push_str("}\n");
    export::save(target, &data)
}

pub fn make_equipment(path: &Path, club: &str, lefty: bool, grasp: &Path) -> Result<()> {
    if !matches!(club, "Driver" | "3W" | "7i" | "PW") {
        return Err("unsupported club".into());
    }
    let mut archive = Reader::open(grasp)?;
    let mut source = layer("Equipment", "Xform", &PAINTS);
    let scale = V::new(1., if lefty { 1. } else { -1. }, 1.);
    let mut parts = vec![];
    for (side, paint) in [("Lead", "Glove"), ("Trail", "Skin")] {
        let mut vectors = |kind| -> Result<Vec<V>> {
            Ok(archive
                .rows::<3>(&format!("{side}{kind}"))?
                .into_iter()
                .map(|p| V::from_array(p) * scale)
                .collect())
        };
        let points = vectors("points")?;
        let normals = vectors("normals")?;
        let mut faces = vec![];
        let (shape, indices) = archive.int_array(&format!("{side}faces"))?;
        if !matches!(shape.as_slice(), [_, 3]) {
            return Err("expected triangular grasp faces".into());
        }
        for row in indices.as_chunks::<3>().0 {
            if row.iter().any(|&v| v < 0 || v as usize >= points.len()) {
                return Err("invalid hand faces".into());
            }
            let mut face = row.map(|v| v as usize).to_vec();
            if !lefty {
                face.reverse();
            }
            faces.push(face);
        }
        if points.len() != normals.len()
            || faces.is_empty()
            || points.iter().chain(&normals).any(|p| !p.is_finite())
        {
            return Err("malformed grasp".into());
        }
        let mut mesh = Mesh::new(side, points, faces, paint);
        mesh.normals = normals;
        parts.push(mesh);
    }
    emit(&mut source, "Hands", &parts);
    emit(&mut source, "Shaft", &shaft(club)?);
    emit(&mut source, "Head", &head(club, lefty)?);
    source.push_str("}\n");
    export::save(path, &source)
}
