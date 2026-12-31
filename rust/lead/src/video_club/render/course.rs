//! Metre-scale review environments. Each camera is authored in its own
//! layer, so no earlier lie can affect lighting or remain visible.
use super::*;
use crate::{
    impact::contact::random::Rng,
    venue::omni_stage::geometry::{grid, line, random, transform, uniform, Layer},
};
use glam::DMat4;
use std::fmt::Write;

pub fn contours(x: f64, y: f64) -> f64 {
    let t = ((y - 2.) / 9.).clamp(0., 1.);
    let grade = t * t * (3. - 2. * t);
    grade * (0.085 + 0.069 * (0.81 * x + 0.63 * y).sin() + 0.047 * (1.5 * y - 0.27 * x).sin())
        - 0.038 * (y - 11.).max(0.).powi(2)
}
pub(super) fn matrix((p, r): Transform) -> DMat4 {
    let mut m = DMat4::from_mat3(r);
    m.w_axis = p.extend(1.);
    m
}
pub(super) fn camera((pose, focal): (Transform, f64), far: usize) -> String {
    format!("def Camera \"Camera\" {{\nfloat horizontalAperture = 36\nfloat verticalAperture = 36\nfloat2 clippingRange = (0.1, {far})\nfloat fStop = 0\nfloat focalLength = {focal}\ndouble shutter:open = 0\ndouble shutter:close = 0\n{}\n}}\n",transform(matrix(pose)))
}
fn away(r: M) -> Result<M> {
    let direction = unit(-r.z_axis.with_z(0.))?;
    Ok(M::from_cols(direction.cross(V::Z), direction, V::Z))
}
pub fn studio(view: &Value) -> Result<String> {
    let lens = lens(view, 48.)?;
    let mut s = Layer::default();
    s.world.push_str(
        r#"def DomeLight "Fill" {
float inputs:intensity = 460
color3f inputs:color = (0.8,0.89,1)
}
def DistantLight "Sun" {
float inputs:intensity = 1120
float inputs:angle = 9
color3f inputs:color = (1,0.937,0.83)
float3 xformOp:rotateXYZ = (41,8,-35)
uniform token[] xformOpOrder = ["xformOp:rotateXYZ"]
}
"#,
    );
    s.world.push_str(&camera(lens, 120));
    for (name, at, size, rgb) in [
        (
            "Grass",
            [0., 0., -0.052],
            [48., 48., 0.10],
            [0.111, 0.215, 0.102],
        ),
        (
            "Turf",
            [0., -0.32, -0.016],
            [4.8, 3.5, 0.032],
            [0.071, 0.161, 0.073],
        ),
        ("Matte", [0., 7., 4.], [24., 0.1, 8.], [0.38, 0.46, 0.45]),
    ] {
        if name == "Matte" {
            writeln!(
                s.world,
                "def Xform \"Backdrop\" {{\n{}",
                transform(DMat4::from_mat3(away(lens.0 .1)?))
            )
            .unwrap();
        }
        s.paint(name, rgb, 0.91, 0.);
        s.cuboid(name, at, size, name);
    }
    s.world.push_str("}\n");
    Ok(s.finish(0., 0.))
}
fn pole(s: &mut Layer, name: &str, a: V, b: V, radius: f64, paint: &str) {
    let axis = b - a;
    let m = DMat4::from_rotation_translation(
        Q::from_rotation_arc(V::Z, axis.normalize()),
        a.midpoint(b),
    );
    s.shape(
        "Cylinder",
        name,
        paint,
        &format!(
            "double radius = {radius}\ndouble height = {}\n{}",
            axis.length(),
            transform(m)
        ),
    );
}
fn boundary(s: &mut Layer, setting: &str) {
    s.paint("Metal", [0.44, 0.48, 0.52], 0.22, 0.77);
    s.paint("Chalk", [0.83, 0.84, 0.8], 0.55, 0.);
    s.paint("Navy", [0.009, 0.022, 0.042], 0.76, 0.);
    s.paint("Detail", [0.31, 0.062, 0.028], 0.76, 0.);
    if setting != "green" {
        let (x, y) = if setting == "tee" {
            (-0.88, 0.18)
        } else {
            (1.18, 2.28)
        };
        s.rotated_box(
            "TeeMarker",
            [x, y, 0.084],
            [0.201, 0.19, 0.17],
            "Chalk",
            Some(("Z", -12.)),
        );
        s.rotated_box(
            "TeeSeam",
            [x, y, 0.14],
            [0.202, 0.191, 0.008],
            "Navy",
            Some(("Z", -12.)),
        );
    }
    if setting == "tee" {
        for (j, (x, y)) in [(2.31, 7.2), (-2.3, 8.8)].into_iter().enumerate() {
            pole(
                s,
                &format!("Marker{j}"),
                V::new(x, y, 0.),
                V::new(x, y, 0.63),
                0.018,
                "Detail",
            );
        }
        return;
    }
    let y = if setting == "practice" { 6.7 } else { 9.8 };
    for i in 0..5 {
        let x = -5.1 + 2.9 * i as f64;
        pole(
            s,
            &format!("Post{i}"),
            V::new(x, y, -0.13),
            V::new(x, y, 0.92),
            0.012,
            "Navy",
        );
        if i < 4 {
            let p = |j: usize| {
                let t = j as f64 / 15.;
                V::new(x + 2.9 * t, y, 0.86 - 0.26 * t * (1. - t))
            };
            for j in 0..15 {
                pole(s, &format!("Cord{i}_{j}"), p(j), p(j + 1), 0.005, "Chalk");
            }
        }
    }
    if setting != "practice" {
        return;
    }
    let foot = V::new(0.96, 4.02, 0.049 + contours(0.96, 4.02));
    let axis = V::new(0.34, -0.065, 0.766);
    let top = foot + axis;
    pole(s, "Stand", foot, top, 0.126, "Navy");
    for j in [-1, 1] {
        pole(
            s,
            &format!("Leg{}", j + 1),
            top - 0.17 * axis,
            foot + V::new(0.62, j as f64 * 0.22, -0.082),
            0.008,
            "Metal",
        );
    }
    for (i, (a, b)) in [(-0.04, 0.03), (0.12, 0.24), (0.35, 0.86), (0.94, 0.963)]
        .into_iter()
        .enumerate()
    {
        pole(
            s,
            &format!("Band{i}"),
            foot + a * axis,
            foot + b * axis,
            0.129,
            "Chalk",
        );
    }
    let p = foot - V::Y * 0.065;
    pole(s, "Pocket", p + 0.12 * axis, p + 0.70 * axis, 0.102, "Navy");
    for i in 0..8 {
        let (sn, cs) = (i as f64 * 2.4).sin_cos();
        let off = V::new(0.086 * cs, 0.08 * sn, 0.);
        let tip = top + axis * (0.14 + 0.044 * (i % 5) as f64) + off * 1.64;
        pole(
            s,
            &format!("Stick{i}"),
            top - 0.05 * axis + off,
            tip,
            0.006,
            "Metal",
        );
        s.rotated_box(
            &format!("Blade{i}"),
            tip.to_array(),
            [0.079, 0.025, 0.044],
            "Metal",
            Some(("Z", (i * 69) as f64)),
        );
    }
}
fn grass(s: &mut Layer, r: &mut Rng, tint: V) {
    let shift = P::new(uniform(r, -0.2, 0.2), uniform(r, -0.2, 0.2));
    let mut uv = vec![];
    let mut p = vec![];
    for i in 0..131 {
        let x = line(i, 131, -10., 10.);
        for j in 0..161 {
            let y = line(j, 161, -4.5, 18.);
            p.push(V::new(x, y, contours(x, y)));
            uv.push([
                x / 1.38 + shift.x + 0.065 * (2.5 * y + x).sin(),
                y / 1.38 + shift.y + 0.065 * (2.5 * x + y).sin(),
            ]);
        }
    }
    let (a, b): (Vec<_>, Vec<_>) = grid(131, 161).into_iter().partition(|face| {
        let v = p[face[0]];
        ((0.52 * v.x + v.y) * 0.8).sin() > 0.1
    });
    for (i, (faces, f)) in [(a, 1.03), (b, 0.90)].into_iter().enumerate() {
        let mat = format!("Grass{i}");
        s.paint(&mat, [0.16, 0.24, 0.067], 0.9, 0.);
        s.texture(
            &mat,
            "Grass001_1K-JPG_Color.jpg",
            false,
            false,
            Some(((tint * f).to_array(), [0.; 3])),
        );
        s.texture(&mat, "Grass001_1K-JPG_NormalGL.jpg", true, false, None);
        s.mesh(&format!("Turf{i}"), &p, &faces, &mat, true, Some(&uv));
    }
    let roots = (0..16500)
        .map(|_| random(r, [-2.2, -1.9, -0.0006], [2.4, 2.9, -0.0004]))
        .collect::<Vec<_>>();
    let h = (0..16500)
        .map(|_| uniform(r, 0.002, 0.007))
        .collect::<Vec<_>>();
    let blades = roots
        .into_iter()
        .zip(h)
        .flat_map(|(v, h)| {
            [
                v,
                v + V::new(0.0017, 0.0002, 0.),
                v + V::new(0.33, uniform(r, -0.36, 0.36), 1.) * h,
            ]
        })
        .collect::<Vec<_>>();
    s.paint("Green", [0.119, 0.234, 0.059], 0.76, 0.);
    s.grass("Tips", &blades, "Green");
    let x = (0..48000).map(|_| uniform(r, -6., 6.)).collect::<Vec<_>>();
    let roots = x
        .into_iter()
        .map(|x| {
            let y = uniform(r, 5., 11.9) + 0.44 * (x * 1.8).sin();
            V::new(x, y, contours(x, y) - 0.005)
        })
        .collect::<Vec<_>>();
    let high = roots
        .iter()
        .map(|v| {
            uniform(r, 0.008, 0.049) * (0.84 + 0.88 * (0.5 + 0.5 * (3.2 * v.x + 1.7 * v.y).sin()))
        })
        .collect::<Vec<_>>();
    let x = high
        .iter()
        .map(|h| h * uniform(r, -0.63, 0.92))
        .collect::<Vec<_>>();
    let lean = x
        .into_iter()
        .zip(high)
        .map(|(x, h)| V::new(x, h * uniform(r, -0.5, 0.55), h))
        .collect::<Vec<_>>();
    for (i, c) in [[0.143, 0.209, 0.067], [0.225, 0.278, 0.089]]
        .into_iter()
        .enumerate()
    {
        let blades = (i..roots.len())
            .step_by(2)
            .flat_map(|j| {
                [
                    roots[j],
                    roots[j] + V::new(0.014, 0.002, 0.),
                    roots[j] + lean[j],
                ]
            })
            .collect::<Vec<_>>();
        let mat = format!("Shade{i}");
        s.paint(&mat, c, 0.76, 0.);
        s.grass(&format!("Rough{i}"), &blades, &mat);
    }
}
pub fn install(view: &Value) -> Result<String> {
    let setting = text(&view["setting"])?;
    if !matches!(setting, "tee" | "practice" | "green") {
        return Err("unsupported outdoor setting".into());
    }
    let lens = course_lens(view)?;
    let axes = away(lens.0 .1)?;
    let mut s = Layer::default();
    let sky = Q::from_axis_angle(
        lens.0 .1.x_axis,
        view.get("sky_pitch").map_or(Ok(0.), number)?.to_radians(),
    ) * Q::from_rotation_z(number(&view["azimuth"])?.to_radians());
    let [x, y, z, w] = sky.to_array();
    writeln!(s.world,"def DomeLight \"Sky\" {{\nasset inputs:texture:file = @./maps/limpopo_golf_course_8k.hdr@\ntoken inputs:texture:format = \"latlong\"\nfloat inputs:intensity = {}\nquatf xformOp:orient = ({w},{x},{y},{z})\nuniform token[] xformOpOrder = [\"xformOp:orient\"]\n}}",930.*number(&view["light"])?).unwrap();
    s.world.push_str(&camera(lens, 200));
    writeln!(
        s.world,
        "def Xform \"Lie0\" {{\n{}",
        transform(DMat4::from_mat3(axes))
    )
    .unwrap();
    let mut rng = Rng::new(index(&view["seed"])? as u64);
    grass(&mut s, &mut rng, vector(&view["tint"])?);
    if setting == "tee" {
        s.world.push_str("def DistantLight \"Bounce\" {\nfloat inputs:intensity = 310\nfloat inputs:angle = 42\nfloat3 xformOp:rotateXYZ = (51,12,-12)\nuniform token[] xformOpOrder = [\"xformOp:rotateXYZ\"]\n}\n");
    }
    boundary(&mut s, setting);
    s.paint("White", [0.94, 0.94, 0.91], 0.46, 0.);
    let home = axes.transpose() * vector(&view["ball_m"])?;
    s.sphere("Ball", home.to_array(), RADIUS, "White", None);
    if home.z > RADIUS + 0.004 {
        let z = 0.5 * (home.z - RADIUS);
        s.disc(
            "Tee",
            [home.x, home.y, z],
            0.0036,
            2. * z + 0.003,
            "White",
            None,
        );
    }
    s.world.push_str("}\n");
    Ok(s.finish(0., 0.))
}
pub fn position(view: &Value, key: f64) -> Result<Option<V>> {
    let fps = number(&view["fps"])?;
    if fps <= 0. {
        return Err("invalid motion clock".into());
    }
    let t = (key - number(&view["impact"])?) / fps;
    if t > 0.18 {
        return Ok(None);
    }
    let home = vector(&view["ball_m"])?;
    let velocity = vector(&view["velocity_mps"])?;
    Ok(Some(
        away(course_lens(view)?.0 .1)?.transpose() * flight(home, t, velocity),
    ))
}
