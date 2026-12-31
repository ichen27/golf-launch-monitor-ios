//! Matched camera placement experiments. Recorded scores use the same
//! attempt ledger as their archived input, including every control.
use super::*;
use crate::{
    impact::contact::random::Rng,
    launch::RADIUS,
    spin_evidence::{
        dual::{scene::Swing, Camera},
        simulation::{direction, launch_values},
    },
};
use glam::{DMat3 as M, DVec3 as V};
use serde_json::json;
use std::array::from_fn;
pub const VIEWS: [&str; 9] = [
    "range", "raised", "wide", "middle", "guide", "narrow", "far", "far25", "shutter",
];
pub const REPEAT: [&str; 3] = ["range", "narrow", "shutter"];
pub const MOUNTS: [&str; 6] = ["range", "mild", "close", "across", "trail", "guide"];
const MASS: f64 = 0.04593;
pub fn mount(name: &str) -> Result<[f64; 3]> {
    let near = 1.45_f64.hypot(0.7);
    Ok(match name {
        "range" | "shutter" => [1.86, 18., 0.89],
        "raised" => [1.86, 25., 1.1],
        "wide" => [1.86, 45., 0.89],
        "middle" => [1.86, 25., 0.89],
        "guide" => [2.5, 45., 0.9],
        "narrow" => [1.86, 12., 0.89],
        "far" => [2.5, 18., 0.9],
        "far25" => [2.5, 25., 0.9],
        "mild" => [1.65_f64.hypot(0.6), 0.6_f64.atan2(1.65).to_degrees(), 0.89],
        "close" => [near, 18., 0.89],
        "across" => [near, 0.7_f64.atan2(1.45).to_degrees(), 0.89],
        "trail" => [near, 12., 0.89],
        _ => return Err("unknown placement".into()),
    })
}

/// Resolve the contact point impulse for a freely rotating head. Inertia
/// components follow the original world-aligned principal-axis convention.
pub fn offset_strike(
    v: V,
    n: V,
    head_mass: f64,
    moments: V,
    arm: V,
    cor: f64,
    friction: f64,
) -> Result<[V; 4]> {
    if ![v, n, moments, arm].into_iter().all(|x| x.is_finite())
        || (n.length_squared() - 1.).abs() > 1.001e-5
        || v.dot(n) <= 0.
        || moments.min_element() <= 0.
        || !head_mass.is_finite()
        || head_mass <= 0.
        || !(0.0..=1.).contains(&cor)
        || friction < 0.
        || !friction.is_finite()
    {
        return Err("invalid strike geometry or mass".into());
    }
    let skew = M::from_cols(arm.cross(V::X), arm.cross(V::Y), arm.cross(V::Z));
    let tangent = M::IDENTITY - M::from_cols(n * n.x, n * n.y, n * n.z);
    let k = (1. / MASS + 1. / head_mass) * M::IDENTITY + 2.5 / MASS * tangent
        - skew * M::from_diagonal(moments.recip()) * skew;
    let target = v + cor * v.dot(n) * n;
    let mut j = k.inverse() * target;
    if !j.is_finite() || n.dot(j) <= 0. {
        return Err("separating contact".into());
    }
    if (tangent * j).length() > friction * n.dot(j) {
        let slide = n + friction * (tangent * j).normalize();
        let d = n.dot(k * slide);
        if d <= 0. {
            return Err("invalid sliding impulse".into());
        }
        j = slide * (n.dot(target) / d);
    }
    Ok([
        j / MASS,
        (-n).cross(j) * (2.5 / (RADIUS * MASS)),
        v - j / head_mass,
        -arm.cross(j) / moments,
    ])
}
pub fn trial(i: u32) -> Result<(Swing, Value)> {
    let seed = 14_261_000u32.checked_add(i).ok_or("bad trial index")?;
    let mut rng = Rng::new(seed.into());
    let mut u = |a: f64, b: f64| a + (b - a) * rng.uniform();
    let wood = i.is_multiple_of(2);
    let club = if wood { "Driver" } else { "7i" };
    let miss = i % 26 >= 24;
    let speed = if wood { u(82., 110.) } else { u(63., 90.) };
    let attack = if wood { u(-2., 5.) } else { u(-7., -1.) };
    let path = u(-6., 6.);
    let loft = if wood { u(10., 18.) } else { u(20., 32.) };
    let face = path + u(-5., 5.);
    let side = u(-18., 18.);
    let height = if wood { u(-10., 10.) } else { u(-6., 5.) };
    let normal = direction(face, loft);
    let toe = direction(face + 90., 0.);
    let vertical = normal.cross(toe);
    let arm = normal * if wood { 0.04 } else { 0.008 }
        + side * 0.001 * toe
        + (height * 0.001 - if wood { 0. } else { 0.013 }) * vertical;
    let moments = if wood {
        V::new(0.0003, 0.0003, 0.00045)
    } else {
        V::new(0.00025, 0.00009, 0.00024)
    };
    let [_, _, length, mass] = clubs().into_iter().find(|(c, _)| c == club).unwrap().1;
    let [v, w, _, twist] = offset_strike(
        direction(path, attack) * speed * 0.44704,
        normal,
        mass,
        moments,
        arm,
        u(0.72, 0.82),
        u(0.14, 0.28),
    )?;
    let spec = json!({"seed":seed,"club":club,"miss":miss,"shot":launch_values(v,w),"speed":speed,"loft":loft,"face":face,"path":path,
        "attack":attack,"side":side,"height":height,"loss":1.,"length":length,"tee":if wood{0.04}else{0.002},"wind":0.,"foam":false,"grams":45.93});
    let mut swing = Swing::matrix(&spec)?;
    if !miss {
        swing.twist = twist;
    }
    Ok((swing, spec))
}

pub fn setup(
    [distance, azimuth, height]: [f64; 3],
    swing: &Swing,
    rng: &mut Rng,
) -> Result<(Camera, Value)> {
    let a = azimuth.to_radians();
    let eye = V::new(-distance * a.cos(), distance * a.sin(), height);
    let aim = V::new(0.72 * a.sin(), 0., 0.37);
    let forward = (aim - eye).try_normalize().ok_or("invalid mount")?;
    let right = V::Z
        .cross(forward)
        .try_normalize()
        .ok_or("vertical mount")?;
    let matrix = M::from_cols(right, forward.cross(right), forward).transpose();
    let focal = 665. + 25. * rng.uniform();
    let readout = 0.003 + 0.00115 * rng.uniform();
    let mut cam = Camera {
        eye,
        matrix,
        focal,
        width: 960,
        height: 540,
        readout,
    };
    let pixel = |p| {
        let [x, y, _] = cam.project(p);
        json!({"x":x,"y":y})
    };
    let config = json!({"up":matrix.z_axis.to_array(),"focal":focal,"height":height,"tee":swing.origin.z-swing.radius,
        "k1":0.,"readout":readout,"ball":pixel(swing.origin),"target":pixel(V::X*1.7)});
    cam.width *= 2;
    cam.height *= 2;
    cam.focal *= 2.;
    Ok((cam, config))
}
fn num(value: &Value) -> Result<f64> {
    value.as_f64().ok_or("expected finite number".into())
}
pub fn rotation_setup(setup: &Value, row: &Value) -> Result<Value> {
    let c = &setup["calibration"];
    let up = V::from_array(serde_json::from_value(c["up"].clone()).map_err(err)?);
    let focal = num(&c["focal"])?;
    let height = num(&c["height"])?;
    let tee = num(&c["tee"])?;
    let floor = |point: &Value, h: f64| -> Result<V> {
        let ray = V::new(num(&point["x"])? - 479.5, 269.5 - num(&point["y"])?, focal);
        let p = -h * ray / ray.dot(up);
        p.is_finite().then_some(p).ok_or("parallel ray".into())
    };
    let center = floor(&c["ball"], height - tee - RADIUS)?;
    let f = (floor(&c["target"], height)? - center + (tee + RADIUS) * up)
        .try_normalize()
        .ok_or("invalid target")?;
    let wood = setup["club"] == "Driver";
    let mph = num(&row["launch"]["mph"])?;
    let speed = row["club"]["speed"]
        .as_f64()
        .unwrap_or((mph / if wood { 1.43 } else { 1.30 }).clamp(25., 120.));
    Ok(
        json!({"ball":[c["ball"]["x"],c["ball"]["y"]],"focal":focal,"rotation":[f.to_array(),up.cross(f).to_array(),up.to_array()],
        "readout":num(&c["readout"])?,"height_above_tee":height-tee,"impact_seconds":num(&row["launch"]["impactSeconds"])?,
        "times":row["times"],"wood":wood,"club_mph":speed}),
    )
}
pub mod render;
pub mod score;

pub mod horizontal;

pub mod demo;
#[cfg(test)]
mod tests;
pub mod trail;
