//! Author the archived impact bay independently of any renderer. Dimple uses
//! +Y right. USD uses +Y left. Mirror both bases to retain proper rotations.
use super::{point, DMat4, Result, Value, RADIUS, V};
use crate::{
    impact::contact::random::Rng,
    video_club::assets::{forged, spec, Spec},
};
use glam::DMat3 as M;
use std::{
    f64::consts::{PI, TAU},
    fmt::Write,
    path::Path,
};
pub(crate) mod geometry;
use geometry::*;
pub mod capture;
mod command;
pub use command::run;
pub mod contact;
pub mod device;
mod equipment;
pub use equipment::{crown, sole, tee_height, volume_cc};
mod background;
pub use background::{stage_maps, MAPS};
pub mod lens;
pub mod library;
pub mod lie;
pub mod mocap;
pub mod motion;
mod outdoor;
pub mod phone;
pub mod pilot;
pub mod reference;
pub mod review;
pub(crate) mod rigid;
mod room;
pub mod scenes;
const FLIP: V = V::new(1., -1., 1.);
fn value(v: &Value) -> Result<f64> {
    v.as_f64()
        .ok_or_else(|| "expected numeric scene value".into())
}
fn text(v: &Value) -> Result<&str> {
    v.as_str()
        .ok_or_else(|| "expected string scene value".into())
}
fn basis(v: &Value) -> Result<M> {
    let rows: [[f64; 3]; 3] = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    Ok(M::from_cols_array_2d(&rows).transpose())
}
/// Column-vector representation in memory. The USD text uses row vectors.
pub fn camera_transform(camera: &Value) -> Result<DMat4> {
    let mut m = DMat4::from_mat3(
        M::from_diagonal(FLIP)
            * basis(&camera["matrix"])?.transpose()
            * M::from_diagonal(V::new(1., 1., -1.)),
    );
    m.w_axis = (point(&camera["eye"])? * FLIP).extend(1.);
    if !m.is_finite() || m.determinant().abs() < 1e-10 {
        return Err("singular camera".into());
    }
    Ok(m)
}
pub fn pose_transforms(pose: &Value, wood: bool) -> Result<[DMat4; 3]> {
    let head = point(&pose["head"])?;
    let face = basis(&pose["face"])?;
    let base = match pose.get("socket") {
        Some(v) => point(v)?,
        None => head - 0.011 * face.x_axis - (if wood { 0.046 } else { 0.041 }) * face.y_axis,
    };
    let shaft = point(&pose["shaft"])?;
    let side = shaft.cross(face.x_axis);
    if !side.is_finite() || side.length() < 1e-8 {
        return Err("shaft direction must be distinct from the face normal".into());
    }
    let side = side.normalize();
    let transform = |p: V, b: M| {
        let flip = M::from_diagonal(FLIP);
        let mut m = DMat4::from_mat3(flip * b * flip);
        m.w_axis = (p * FLIP).extend(1.);
        m
    };
    Ok([
        transform(point(&pose["ball"])?, basis(&pose["spin"])?),
        transform(head, face),
        transform(base, M::from_cols(side, shaft.cross(side), shaft)),
    ])
}
fn camera(name: &str, c: &Value, zone: bool, far: f64) -> Result<String> {
    let (width, height, focal) = (
        value(&c["width"])?,
        value(&c["height"])?,
        value(&c["focal"])?,
    );
    if width <= 0. || height <= 0. || focal <= 0. || zone && (width != 192. || height != 192.) {
        return Err("invalid sensor".into());
    }
    let (a, near) = if zone { (36., 0.04) } else { (0.06, 0.01) };
    Ok(format!("def Camera \"{name}\" {{\nfloat horizontalAperture = {a}\nfloat verticalAperture = {}\nfloat focalLength = {}\nfloat2 clippingRange = ({near}, {far})\nfloat fStop = 0\n{}\n}}\n",a*height/width,a*focal/width,transform(camera_transform(c)?)))
}
fn cover(name: &str, room: bool) -> Result<P> {
    Ok(match name {
        "white" => [0.86, 0.86, 0.82],
        "yellow" => [0.94, 0.92, 0.022],
        "orange" if room => [0.92, 0.055, 0.004],
        "orange" => [1., 0.22, 0.012],
        "pink" => [0.98, 0.064, 0.39],
        _ => return Err("unknown ball cover".into()),
    })
}
fn motion(samples: &[(f64, Value)], wood: bool) -> Result<[String; 3]> {
    if samples.is_empty() {
        return Ok(std::array::from_fn(|_| transform(DMat4::IDENTITY)));
    }
    let mut attrs =
        std::array::from_fn(|_| "matrix4d xformOp:transform.timeSamples = {\n".to_string());
    let mut last = f64::NEG_INFINITY;
    for (tick, pose) in samples {
        if !tick.is_finite() || *tick <= last {
            return Err("expected strictly increasing pose times".into());
        }
        last = *tick;
        for (out, m) in attrs.iter_mut().zip(pose_transforms(pose, wood)?) {
            writeln!(out, "{tick}: {},", matrix(m)).unwrap();
        }
    }
    for out in &mut attrs {
        out.push_str("}\nuniform token[] xformOpOrder = [\"xformOp:transform\"]\n");
    }
    Ok(attrs)
}
pub fn build_stage(plan: &Value) -> Result<String> {
    build_animated(plan, &[])
}
pub fn build_animated(plan: &Value, samples: &[(f64, Value)]) -> Result<String> {
    let s = build_layer(plan, samples)?;
    Ok(s.finish(
        samples.first().map_or(0., |x| x.0),
        samples.last().map_or(0., |x| x.0),
    ))
}
pub(crate) fn build_layer(plan: &Value, samples: &[(f64, Value)]) -> Result<Layer> {
    let scene = &plan["scene"];
    let room = plan["room"] == true || plan["room_only"] == true;
    let name = text(&plan["club"])?;
    let tee = value(&plan["tee"])?;
    if scene.get("tee_mm").is_some()
        && (tee != tee_height(name, scene)?
            || !plan["lie"].is_null() && value(&plan["lie"]["support_m"])? != tee)
    {
        return Err("inconsistent tee geometry".into());
    }
    let mut s = Layer::default();
    s.recess = lie::depth(plan)?;
    s.world.push_str(&camera(
        "Camera",
        &plan["camera"],
        false,
        if scene.is_null() { 40. } else { 240. },
    )?);
    for (n, paint, rough, metal) in [
        ("Rubber", [0.012, 0.017, 0.019], 0.71, 0.),
        ("Steel", [0.59, 0.64, 0.67], 0.23, 0.91),
        ("Brushed", [0.42, 0.47, 0.49], 0.41, 0.61),
        ("Graphite", [0.018, 0.034, 0.051], 0.19, 0.47),
        ("Turf", [0.043, 0.155, 0.065], 0.92, 0.),
        ("Pile", [0.067, 0.213, 0.082], 0.86, 0.),
        ("Felt", [0.036, 0.055, 0.063], 0.83, 0.),
        ("Screen", [0.36, 0.39, 0.38], 0.93, 0.),
        ("Alloy", [0.42, 0.50, 0.54], 0.26, 0.77),
    ] {
        s.paint(n, paint, rough, metal)
    }
    s.paint(
        "Cover",
        cover(scene["ball"].as_str().unwrap_or("white"), room)?,
        if room { 0.74 } else { 0.34 },
        0.,
    );
    if room {
        room::build(&mut s)
    } else {
        background::build(&mut s, plan, samples)?
    }
    if tee > 0. || s.recess > 0. {
        s.paint("Birch", [0.7, 0.49, 0.28], 0.65, 0.);
        s.cylinder(
            "Tee",
            -s.recess,
            tee,
            0.0035,
            if tee > 0. { "Birch" } else { "Foam" },
            [0.; 2],
        );
    }
    if plan["room_only"] == true {
        s.ball = trs([0., 0., RADIUS], None, None);
    } else {
        let wood = equipment::scale(name).is_some();
        [s.ball, s.head, s.shaft] = if plan["rigid_playback"] == true {
            if plan["smooth_grip"] != true {
                return Err("rigid playback requires a single smooth grip".into());
            }
            rigid::club(samples, value(&plan["length"])?, wood)?
        } else {
            motion(samples, wood)?
        };
        equipment::club(&mut s, plan)?;
    }
    s.sphere("Ball/Cover", [0.; 3], RADIUS, "Cover", None);
    s.sphere(
        "Ball/Ink",
        [0., 0., RADIUS - 0.00009],
        0.0018,
        "Graphite",
        Some([1., 1., 0.09]),
    );
    if !plan["interaction"].is_null() {
        contact::emit(&mut s, &plan["interaction"], samples)?;
    }
    Ok(s)
}

#[cfg(test)]
mod tests;
