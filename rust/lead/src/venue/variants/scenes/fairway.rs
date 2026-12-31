//! Static geometry and textures shared by the archived iron-course studies.
//! Height and sand boundaries are evaluated by the ball contact solver.
use super::super::turf::course::{height, sand, PIN};
use super::*;
use crate::{
    impact::contact::random::Rng,
    venue::omni_stage::geometry::{grid, random, uniform, Layer},
    video_club::matched::{ground_material, DAYLIGHT},
};
use glam::DQuat;
use std::{collections::BTreeSet, path::PathBuf};
const FILES: [&str; 5] = [
    "park.hdr",
    "Grass001_1K-JPG_Color.jpg",
    "Grass001_1K-JPG_NormalGL.jpg",
    "sand_01_diff_1k.jpg",
    "sand_01_nor_gl_1k.jpg",
];
const STYLES: [(&str, [f64; 3]); 7] = [
    ("CutAway", [2.26, 2.11, 2.43]),
    ("CutToward", [2.06, 1.92, 2.14]),
    ("Collar", [1.79, 1.68, 1.85]),
    ("Rough", [1.32, 1.41, 1.22]),
    ("Fringe", [1.62, 1.71, 1.56]),
    ("Green", [2.66, 2.55, 3.10]),
    ("Bunkers", [0.63, 0.51, 0.35]),
];

fn zone(x: f64, y: f64) -> usize {
    if sand(x, y) < 0. {
        return 6;
    }
    let green = ((x - PIN[0]) / 10.7).hypot((y - PIN[1]) / 9.7);
    if green < 1. {
        return 5;
    }
    if green < 1.09 {
        return 4;
    }
    let center = 3.6 * (y * 0.067).sin() + 0.041 * y;
    let edge = (x - center).abs() - (13.5 + 1.8 * (y * 0.104).cos() + 1.2 * (y * 0.166).sin());
    if edge > 1.4 || y > 113. {
        3
    } else if edge > 0. || y > 111. {
        2
    } else {
        usize::from((0.91 * y + 0.38 * x + 1.5).sin() <= 0.)
    }
}

fn land(s: &mut Layer) {
    let axis = |a: f64, b: f64, n: usize, inclusive: bool| {
        let step = (b - a) / (n - usize::from(inclusive)) as f64;
        (0..n).map(move |i| {
            if i + 1 == n && inclusive {
                b
            } else {
                a + i as f64 * step
            }
        })
    };
    let xs = axis(-96., -22., 58, false)
        .chain(axis(-22., 26., 241, true))
        .chain(axis(27., 96., 64, true))
        .collect::<Vec<_>>();
    let ys = axis(-90., -6., 36, false)
        .chain(axis(-6., 118., 497, true))
        .chain(axis(119., 167., 23, true))
        .collect::<Vec<_>>();
    let mut points = Vec::with_capacity(xs.len() * ys.len());
    for &x in &xs {
        for &y in &ys {
            points.push(V::new(x, y, height(x, y)));
        }
    }
    let mut groups: [Vec<Vec<usize>>; 7] = std::array::from_fn(|_| Vec::new());
    for face in grid(xs.len(), ys.len()) {
        let p = face.iter().map(|&i| points[i]).sum::<V>() * 0.25;
        groups[zone(p.x, p.y)].push(face);
    }
    s.world.push_str("def Xform \"Terrain\" {\n");
    for ((name, tint), mut faces) in STYLES.into_iter().zip(groups) {
        if name == "Bunkers" {
            s.paint(name, tint, 0.94, 0.);
            s.texture(name, FILES[3], false, false, None);
            s.texture(name, FILES[4], true, false, None);
        } else {
            ground_material(s, name, tint);
        }
        let mut map = vec![usize::MAX; points.len()];
        for &index in faces.iter().flatten() {
            map[index] = 0;
        }
        let mut mesh = Vec::new();
        let mut uv = Vec::new();
        for (i, id) in map.iter_mut().enumerate() {
            if *id == usize::MAX {
                continue;
            }
            *id = mesh.len();
            let p = points[i];
            mesh.push(p);
            uv.push([
                p.x / 1.4 + 0.033 * (1.3 * p.y).sin() + 0.37,
                p.y / 1.4 + 0.033 * (1.3 * p.x).sin() + 0.59,
            ]);
        }
        for id in faces.iter_mut().flatten() {
            *id = map[*id];
        }
        s.mesh(name, &mesh, &faces, name, true, Some(&uv));
    }
    s.world.push_str("}\n");
}

pub fn blades() -> Vec<[V; 3]> {
    let mut r = Rng::new(55129);
    let mut bases = Vec::with_capacity(34400);
    for _ in 0..18000 {
        bases.push([uniform(&mut r, -2.6, 2.6), uniform(&mut r, -2., 4.5)]);
    }
    for _ in 0..16400 {
        bases.push([r.normal() * 0.72, r.normal() * 0.65]);
    }
    let mut xy = Vec::with_capacity(bases.len() * 3);
    for [a, b] in bases {
        for _ in 0..3 {
            let x = a + 0.002 * r.normal();
            let y = b + 0.002 * r.normal();
            if x.hypot(y) > RADIUS + 0.007 {
                xy.push(V::new(x, y, height(x, y) - 0.0005));
            }
        }
    }
    let mut widths = (0..xy.len())
        .map(|_| {
            let (s, c) = (r.uniform() * std::f64::consts::TAU).sin_cos();
            V::new(c, s, 0.)
        })
        .collect::<Vec<_>>();
    for v in &mut widths {
        *v *= uniform(&mut r, 0.00042, 0.0011);
    }
    xy.into_iter()
        .zip(widths)
        .map(|(base, cross)| {
            let lean = random(&mut r, [-0.0036, -0.002, 0.003], [0.0036, 0.005, 0.011]);
            [base - cross, base + cross, base + lean]
        })
        .collect()
}

fn grass(s: &mut Layer) {
    let all = blades();
    s.world.push_str("def Xform \"Turf\" {\n");
    for (i, tint) in [
        [0.106, 0.194, 0.029],
        [0.178, 0.281, 0.054],
        [0.253, 0.308, 0.091],
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("Tip{i}");
        s.paint(&name, tint, 0.86, 0.);
        let points = all
            .iter()
            .skip(i)
            .step_by(3)
            .flatten()
            .copied()
            .collect::<Vec<_>>();
        s.grass(&format!("Blades{i}"), &points, &name);
    }
    s.world.push_str("}\n");
}

fn pin(s: &mut Layer) {
    let [x, y] = PIN;
    let z = height(x, y);
    s.paint("Enamel", [0.86, 0.85, 0.82], 0.76, 0.);
    s.cylinder("Flagstick", z, z + 2.286, 0.00635, "Enamel", PIN);
    let mut points = (0..18)
        .map(|k| {
            let u = k as f64 / 17.;
            V::new(
                x + 0.00635 + u * 0.508,
                y + 0.026 * (7. * u).sin(),
                z + 2.286 - 0.054 * u,
            )
        })
        .collect::<Vec<_>>();
    for k in 0..18 {
        points.push(points[k] - V::Z * 0.3556);
    }
    let faces = (0..17)
        .map(|i| vec![i, i + 1, i + 19, i + 18])
        .collect::<Vec<_>>();
    s.paint("Cloth", [0.82, 0.018, 0.011], 0.76, 0.);
    s.mesh("Flag", &points, &faces, "Cloth", true, None);
}
fn light(s: &mut Layer) -> Result<()> {
    let [az, alt, power, dome, kelvin] = DAYLIGHT;
    let (sa, ca) = (az + 90.).to_radians().sin_cos();
    let (sb, cb) = alt.to_radians().sin_cos();
    let q = DQuat::from_rotation_arc(V::Z, V::new(ca * cb, sa * cb, sb));
    writeln!(
        s.world,
        r#"def DistantLight "Sun" {{
    quatf xformOp:orient = ({},{},{},{})
    uniform token[] xformOpOrder = ["xformOp:orient"]
    float inputs:intensity = {power}
    float inputs:angle = 0.75
    bool inputs:enableColorTemperature = true
    float inputs:colorTemperature = {kelvin}
}}
def DomeLight "Sky" {{
    token inputs:texture:format = "latlong"
    asset inputs:texture:file = @maps/park.hdr@
    float xformOp:rotateZ = 53
    uniform token[] xformOpOrder = ["xformOp:rotateZ"]
    float inputs:intensity = {dome}
    color3f inputs:color = (1.24,1.03,0.86)
}}"#,
        q.w, q.x, q.y, q.z
    )?;
    Ok(())
}

pub fn export(venue: &Path, target: &Path) -> Result<PathBuf> {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/omniverse/fidelity/maps");
    let paths = FILES.map(|f| match f {
        "park.hdr" => venue.join(f),
        name if name.starts_with("Grass") => venue.join("fairway").join(f),
        _ => source.join(f),
    });
    for file in &paths {
        if !file.is_file() {
            return Err(format!("missing map {}", file.display()).into());
        }
    }
    let maps = target.join("maps");
    fs::create_dir_all(target)?;
    fs::create_dir(&maps)?;
    for (src, name) in paths.into_iter().zip(FILES) {
        fs::copy(src, maps.join(name))?;
    }
    fs::write(
        target.join("SOURCES.md"),
        include_str!("fairway/SOURCES.md"),
    )?;
    let mut s = Layer::default();
    land(&mut s);
    grass(&mut s);
    pin(&mut s);
    light(&mut s)?;
    let mut data=String::from("#usda 1.0\n(\n    defaultPrim = \"Fairway\"\n    metersPerUnit = 1\n    upAxis = \"Z\"\n)\ndef Xform \"Fairway\" {\ndef Scope \"Looks\" {\n");
    data.push_str(&s.materials("/Fairway"));
    data.push_str("}\n");
    data.push_str(&s.world.replace("</World/Looks/", "</Fairway/Looks/"));
    data.push_str("}\n");
    let path = target.join("Set.usdc");
    save(&path, &data)?;
    drop(data);
    drop(s);
    let mut files = dependencies(&path, target)?;
    files.remove(Path::new("Set.usdc"));
    let expected = FILES
        .map(|name| PathBuf::from("maps").join(name))
        .into_iter()
        .collect::<BTreeSet<_>>();
    if files != expected {
        return Err("unexpected fairway dependencies".into());
    }
    Ok(path)
}
pub fn run(args: &[String]) -> Result<()> {
    let [venue, target] = args else {
        return Err("usage: lead omni-fairway RANGE_VENUE NEW_FOLDER".into());
    };
    println!("{}", export(Path::new(venue), Path::new(target))?.display());
    Ok(())
}
#[cfg(test)]
mod tests;
