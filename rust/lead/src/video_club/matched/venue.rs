//! Editable, metre-scale USD range geometry. The synthetic station styles
//! use only surveyed dimensions and procedural assets, never phone pixels.
use super::*;
use crate::{
    impact::contact::random::Rng,
    venue::omni_stage::geometry::{grid, line, random, trs, tuple, uniform, P},
};
use std::f64::consts::TAU;

mod equipment;
mod field;
mod hdr;
mod plain;
mod station;
pub use hdr::prepare;

const COLOR: &str = "Grass001_1K-JPG_Color.jpg";
const NORMAL: &str = "Grass001_1K-JPG_NormalGL.jpg";
const WHITE: P = [0.89, 0.9, 0.88];
const YELLOW: P = [0.94, 0.82, 0.032];
pub const BALL_COLORS: [P; 4] = [WHITE, YELLOW, YELLOW, WHITE];
pub const LIGHTS: [[f64; 5]; 4] = [
    DAYLIGHT,
    [230., 56., 112., 365., 5850.],
    [281., 52., 68., 333., 6200.],
    [130., 14., 18., 595., 4100.],
];
pub const PADS: [([f64; 4], &[f64]); 4] = [
    ([-0.62, 0.73, -0.49, 1.19], &[-0.162]),
    ([-0.60, 0.82, -0.37, 1.23], &[]),
    ([-0.52, 0.69, -0.48, 1.53], &[-0.17, 0.18]),
    ([-0.58, 0.39, -0.4, 1.19], &[-0.075]),
];
pub const TEES: [P; 4] = [
    [-0.024, -0.399, 0.044],
    [0.126, -0.205, 0.047],
    [0.193, -0.078, 0.041],
    [0.077, -0.165, 0.046],
];
const MAT: [P; 4] = [
    [0.154, 0.262, 0.148],
    [0.247, 0.252, 0.094],
    [0.166, 0.172, 0.080],
    [0.058, 0.189, 0.084],
];
const FIELD: [P; 4] = [
    [2.65, 2.38, 2.95],
    [4.63, 2.80, 3.04],
    [2.18, 1.56, 1.34],
    [1.93, 1.57, 1.22],
];
const SKY: [&str; 4] = [
    "park.hdr",
    "lythwood_field_2k.hdr",
    "lythwood_field_2k.hdr",
    "sunset_fairway_2k.hdr",
];
const TINT: [P; 4] = [
    [1.24, 1.03, 0.86],
    [1.04, 1.05, 1.],
    [0.94, 1.01, 0.97],
    [1.20, 1.09, 0.90],
];

fn begin(s: &mut Layer, name: &str) {
    s.world.push_str(&format!("def Xform \"{name}\" {{\n"));
}
fn end(s: &mut Layer) {
    s.world.push_str("}\n");
}
fn carpet(s: &mut Layer, name: &str, [x0, x1, y0, y1]: [f64; 4], z: f64, paint: &str, width: f64) {
    let p = [[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]].map(V::from_array);
    s.mesh(
        name,
        &p,
        &[vec![0, 1, 2, 3]],
        paint,
        true,
        Some(&p.map(|v| [v.x / width, v.y / width])),
    );
}
fn blades(rng: &mut Rng, roots: Vec<V>, d: V, lo: P, hi: P) -> Vec<V> {
    roots
        .into_iter()
        .flat_map(|v| [v, v + d, v + random(rng, lo, hi)])
        .collect()
}
pub(super) fn index(style: &str) -> Result<usize> {
    STYLES
        .iter()
        .position(|x| *x == style)
        .ok_or_else(|| "unknown matched range style".into())
}
fn aim(params: [f64; 5]) -> Result<Q> {
    let [az, alt, power, ambient, k] = params;
    if !params.iter().all(|x| x.is_finite())
        || alt <= 0.
        || alt > 90.
        || power.min(ambient) < 0.
        || !(1000.0..=10000.0).contains(&k)
    {
        return Err("invalid daylight parameters".into());
    }
    let (a, b) = (az.to_radians(), alt.to_radians());
    let direction = V::new(a.cos() * b.cos(), a.sin() * b.cos(), b.sin());
    Ok(Q::from_rotation_arc(V::Z, direction))
}
pub(super) fn light(style: Option<usize>, params: [f64; 5]) -> Result<String> {
    let [_, _, power, ambient, k] = params;
    let [x, y, z, w] = aim(params)?.to_array();
    let angle = if power < 300. { 8. } else { 0.75 };
    let warmth = ((k - 5550.) / 2000.).clamp(-1., 1.);
    let tint = tuple(style.map_or([1. - 0.09 * warmth, 1., 1. + 0.12 * warmth], |i| TINT[i]));
    let path = style.map_or("range.hdr", |i| SKY[i]);
    let rotation = style.map_or(84, |i| [93, 303, 37, 99][i]);
    Ok(format!(
        r#"def DomeLight "Sky" {{
 asset inputs:texture:file = @./venue/{path}@
 token inputs:texture:format = "latlong"
 float inputs:intensity = {ambient}
 color3f inputs:color = {tint}
 float xformOp:rotateZ = {rotation}
 uniform token[] xformOpOrder = ["xformOp:rotateZ"]
}}
def DistantLight "Sun" {{
 bool inputs:enableColorTemperature = true
 float inputs:colorTemperature = {k}
 float inputs:angle = {angle}
 float inputs:intensity = {power}
 quatf xformOp:orient = ({w}, {x}, {y}, {z})
 uniform token[] xformOpOrder = ["xformOp:orient"]
}}
"#
    ))
}
fn materials(s: &Layer) -> String {
    let mut output = String::new();
    for node in s
        .materials("/World/Range")
        .split("def Material ")
        .filter(|v| !v.is_empty())
    {
        let kind = if ["Weave", "Strip", "Insert", "Concrete"]
            .iter()
            .any(|k| node.starts_with(&format!("\"{k}\"")))
        {
            "carpet"
        } else {
            "fairway"
        };
        output.push_str("def Material ");
        output.push_str(&node.replace("@./maps/", &format!("@./venue/{kind}/")));
    }
    output
}
/// Return a Range prim for a Z-up World. Input ball and eye stay in the
/// Y-up actor coordinates. Only the matched stations translate their origin.
pub fn install(
    root: &Path,
    ball: V,
    eye: V,
    style: Option<&str>,
    params: Option<[f64; 5]>,
) -> Result<String> {
    let station = style.map(index).transpose()?;
    let lights = light(
        station,
        params.unwrap_or_else(|| station.map_or([292., 56., 1300., 640., 5550.], |i| LIGHTS[i])),
    )?;
    geometry(root, ball, eye, style, &lights)
}
pub(super) fn geometry(
    root: &Path,
    ball: V,
    eye: V,
    style: Option<&str>,
    lights: &str,
) -> Result<String> {
    let home = TO_STAGE * ball;
    let station = style.map(index).transpose()?;
    if !home.is_finite() || !eye.is_finite() || (home.z - RADIUS).abs() > 1e-5 || eye.y < 0.1 {
        return Err("expected a grounded ball and raised Y-up camera".into());
    }
    let maps = root.join("venue");
    for file in [
        maps.join(station.map_or("range.hdr", |i| SKY[i])),
        maps.join("carpet").join(COLOR),
        maps.join("carpet").join(NORMAL),
        maps.join("fairway").join(COLOR),
        maps.join("fairway").join(NORMAL),
    ] {
        if !file.is_file() {
            return Err(format!("missing range texture {}", file.display()));
        }
    }
    let mut s = Layer::default();
    let mut b = Layer::default();
    let transform = if let Some(k) = station {
        let front = PADS[k].0[1] + [0.55, 0.17, 0.018, 0.36][k];
        s.paint("White", [0.78, 0.756, 0.722], 0.72, 0.);
        field::outfield(&mut s, &mut b, Some(k), front);
        station::apron(&mut s, &mut b, k, front);
        station::mat(&mut s, &mut b, k);
        equipment::props(&mut s, &mut b, k);
        trs([home.x, home.y, 0.], None, None)
    } else {
        s.paint("Steel", [0.21, 0.25, 0.26], 0.31, 0.81);
        s.paint("White", [0.76, 0.75, 0.66], 0.65, 0.);
        field::outfield(&mut s, &mut b, None, 0.);
        plain::bay(&mut s, &mut b, home);
        String::new()
    };
    let looks = materials(&s);
    let geom = s.world.replace("/World/Looks/", "/World/Range/Looks/");
    let structure = b.world.replace("/World/Looks/", "/World/Range/Looks/");
    Ok(format!("def Xform \"Range\" {{\n{transform}\ndef Scope \"Looks\" {{\n{looks}\n}}\ndef Xform \"Structure\" {{\n{structure}\n}}\n{geom}\n{lights}\n}}\n"))
}

#[cfg(test)]
mod tests;
