//! Historical portrait range controls. The reference cameras, lighting and
//! ball marks are fitted to these recordings and are not Main calibration.
use super::*;
use crate::{
    pilot::tool::usdcat,
    venue::omni_stage::{
        camera_transform,
        geometry::{transform, Layer},
    },
};
use glam::DMat4;
use render::{RADIUS, TO_STAGE};
use std::{collections::BTreeSet, path::PathBuf};

pub const DAYLIGHT: [f64; 5] = [113., 41., 1590., 5980., 5600.];
pub const STYLES: [&str; 4] = ["daylight", "overcast", "olive", "dusk"];
pub const STATIONS: [&str; 3] = ["trail", "lead", "behind"];
pub(crate) fn ground_material(s: &mut Layer, name: &str, tint: [f64; 3]) {
    s.paint(name, [0.16, 0.24, 0.067], 0.9, 0.);
    s.texture(
        name,
        "Grass001_1K-JPG_Color.jpg",
        false,
        false,
        Some((tint, [0.; 3])),
    );
    s.texture(name, "Grass001_1K-JPG_NormalGL.jpg", true, false, None);
}
pub(crate) fn basis([yaw, pitch, roll]: [f64; 3]) -> M {
    let (s, c) = yaw.sin_cos();
    let (k, h) = pitch.sin_cos();
    let (v, u) = roll.sin_cos();
    let right = V::new(-s, c, 0.);
    let up = V::new(-k * c, -k * s, h);
    M::from_cols(
        u * right + v * up,
        u * up - v * right,
        V::new(h * c, h * s, k),
    )
}
pub fn cameras() -> Value {
    let angle = 58_f64.to_radians();
    let mut result = json!({});
    for (name, eye, yaw, pitch, focal) in [
        ("trail", [-1.77, 0.57, 0.86], -22., -16., 700),
        (
            "lead",
            [0.40, 1.9 * angle.cos(), 1.9 * angle.sin()],
            -90.,
            -58.,
            740,
        ),
        ("behind", [-2.65, -0.36, 0.94], 2., -5., 689),
    ] {
        let (w, h) = if name == "behind" {
            (540, 960)
        } else {
            (960, 540)
        };
        let m = basis([yaw, pitch, 0.].map(f64::to_radians));
        result[name] =
            json!({"width":w,"height":h,"eye":eye,"matrix":m.to_cols_array_2d(),"focal":focal});
    }
    result
}
pub fn camera_pose(c: &Value, shot: &Value) -> Result<(DMat4, f64)> {
    let mut m = camera_transform(c)?;
    let home = TO_STAGE * vector(&shot["ball_m"])?;
    m.w_axis.x += home.x;
    m.w_axis.y += home.y;
    let r = M::from_mat4(m);
    let focal = 36. * number(&c["focal"])? / number(&c["width"])?;
    if !m.is_finite()
        || !focal.is_finite()
        || focal <= 0.
        || (r.determinant() - 1.).abs() > 1e-5
        || !(r.transpose() * r).abs_diff_eq(M::IDENTITY, 1e-6)
    {
        return Err("invalid camera pose".into());
    }
    Ok((m, focal))
}
pub fn define_camera(name: &str, c: &Value, (m, focal): (DMat4, f64)) -> Result<String> {
    let height = 36. * number(&c["height"])? / number(&c["width"])?;
    if !render::valid_id(name)
        || !height.is_finite()
        || height <= 0.
        || !focal.is_finite()
        || focal <= 0.
        || !m.is_finite()
    {
        return Err("invalid camera dimensions, name or pose".into());
    }
    Ok(format!(
        r#"def Camera "{name}" {{
 float horizontalAperture = 36
 float verticalAperture = {height}
 float focalLength = {focal}
 float2 clippingRange = (0.04,500)
 float fStop = 0
 {}
}}
"#,
        transform(m)
    ))
}
/// Resolve nested USD assets before copying an offline study. Canonicalize
/// every component and reject anything outside the private study root.
pub fn dependencies(path: &Path, root: &Path) -> Result<BTreeSet<PathBuf>> {
    let root = root.canonicalize().map_err(error)?;
    let mut pending = vec![path.to_owned()];
    let mut result = BTreeSet::new();
    while let Some(file) = pending.pop() {
        let file = file
            .canonicalize()
            .map_err(|e| format!("unresolved dependency {}: {e}", file.display()))?;
        let rel = file
            .strip_prefix(&root)
            .map_err(|_| "external study dependency")?;
        if !file.is_file() || rel.as_os_str().is_empty() {
            return Err("expected study asset file".into());
        }
        if !result.insert(rel.to_owned())
            || !matches!(
                file.extension().and_then(|e| e.to_str()),
                Some("usd" | "usda" | "usdc")
            )
        {
            continue;
        }
        let src = usdcat(&file, None)?;
        for row in src
            .lines()
            .filter(|s| s.contains('@') && !s.trim_start().starts_with('#'))
        {
            if !row.matches('@').count().is_multiple_of(2) {
                return Err("unsupported USD asset reference".into());
            }
            for target in row.split('@').skip(1).step_by(2) {
                if target.is_empty() || Path::new(target).is_absolute() || target.contains("://") {
                    return Err("expected relative local USD dependency".into());
                }
                pending.push(file.parent().ok_or("missing stage parent")?.join(target));
            }
        }
    }
    Ok(result)
}
pub fn schedule(shot: &Value, style: &str, probe: bool) -> Result<Vec<Value>> {
    let i = STYLES
        .iter()
        .position(|&s| s == style)
        .ok_or("unknown range scene")?;
    if number(&shot["fps"])? != 240. {
        return Err("expected 240 Hz neutral iron".into());
    }
    let hit = number(&shot["impact"])?;
    let mut rows = vec![];
    for (fps, first, last) in [(30, -40, 20), (240, -12, 12)] {
        let exposure = if fps == 30 {
            [0.8, 2.5, 1.7, 5.][i]
        } else {
            1.
        };
        for offset in first..=last {
            if probe && (fps != 30 || ![-40, -9, -2, 0, 1, 10].contains(&offset)) {
                continue;
            }
            let rel: i32 = offset * (240 / fps);
            let key = hit + rel as f64;
            let n = if fps == 240 {
                4
            } else if rel.abs() <= 24 {
                8
            } else if rel.abs() <= 80 {
                3
            } else if probe {
                1
            } else {
                2
            };
            let times = (0..n)
                .map(|j| key + 0.24 * exposure * ((j as f64 + 0.5) / n as f64 - 0.5))
                .collect::<Vec<_>>();
            if times.iter().any(|t| !(0.0..=592.).contains(t)) {
                return Err("exposure outside the authored motion".into());
            }
            let key = if key.fract() == 0. {
                json!(key as i64)
            } else {
                json!(key)
            };
            rows.push(json!({"fps":fps,"index":offset-first,"key":key,"exposure_ms":exposure,"times":times}));
        }
    }
    Ok(rows)
}
pub fn ball_label(c: &Value, shot: &Value, key: f64) -> Result<Value> {
    let pos = render::stage::ball_at(shot, key, None)?.ok_or("missing ball trajectory")?;
    let home = vector(&shot["ball_m"])?;
    let world = (TO_STAGE * (pos - home)) * V::new(1., -1., 1.) + V::Z * home.y;
    let eye = vector(&c["eye"])?;
    let basis = M::from_cols_array_2d(&parse(&c["matrix"])?);
    let d = basis.z_axis.dot(world - eye);
    if d <= RADIUS {
        return Ok(json!({"in_frame":false,"center_px":null,"diameter_px":null}));
    }
    let size = P::new(number(&c["width"])?, number(&c["height"])?);
    let f = number(&c["focal"])?;
    let q = basis.transpose() * (world - eye);
    let uv = (size - P::ONE) * 0.5 + q.truncate() * P::new(f, -f) / q.z;
    let diameter = 2. * RADIUS * f / d * (q.length() / d).sqrt();
    let inside = uv.cmpge(P::splat(-0.5)).all() && uv.cmplt(size - P::splat(0.5)).all();
    Ok(json!({"in_frame":inside,"center_px":uv.to_array(),"diameter_px":diameter}))
}
pub mod camera;
pub mod finish;
pub mod measure;
pub mod pair;
pub mod review;

pub mod labels;
pub mod stage;
pub mod venue;

pub mod range;

pub mod capture;

pub mod reference;
