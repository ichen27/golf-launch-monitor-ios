//! Timed review of fitted clips. All metric coordinates are in the clip's
//! Y-up frame until the explicit Z-up conversion at the mounted player.
use super::*;
use crate::{
    local::geometry::prims,
    pilot::tool::{channel, usdcat},
    spin_evidence::dual::calibration::eigen,
};

pub const RADIUS: f64 = 0.04267 / 2.;
pub(crate) const TAP: f64 = 0.01123;
pub const TO_STAGE: M = M::from_cols(V::X, V::Z, V::NEG_Y);
type Transform = (V, M);

pub fn valid_id(id: &str) -> bool {
    id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && id.bytes().all(|v| v.is_ascii_alphanumeric() || v == b'_')
}
pub fn samples(
    view: &Value,
    count: usize,
    venue: &str,
    probe: bool,
) -> Result<Vec<(usize, &'static str, f64)>> {
    let hit = index(&view["impact"])?;
    let top = index(&view["top"])?;
    if !(0 < top && top < hit && hit < count) {
        return Err("out-of-range swing events".into());
    }
    let phone = venue == "phone";
    let (start, last) = if phone {
        let fps = number(&view["fps"])?;
        if !(fps > 29.8 && fps < 30.1 && hit >= 45 && count - hit > 2) {
            return Err("phone comparison requires a 30 Hz strike window".into());
        }
        (hit - 45, hit + 2)
    } else {
        (0, count - 1)
    };
    let ids = if probe {
        vec![start, top, hit, last]
    } else {
        (start..=last).collect()
    };
    let mut out = vec![];
    for k in ids {
        if phone && !probe && k >= hit - 4 {
            out.extend([(k, "before", k as f64 - TAP), (k, "after", k as f64 + TAP)]);
        }
        out.push((k, "", k as f64));
    }
    Ok(out)
}

fn flight(home: V, t: f64, v: V) -> V {
    let t = t.max(0.);
    home + v * t - V::Z * (4.905 * t * t)
}

pub(super) fn face_plane(grooves: &[V], (p, r): Transform, phone: bool) -> Result<(V, V)> {
    if grooves.len() < 3 || grooves.iter().any(|v| !v.is_finite()) {
        return Err("missing score lines".into());
    }
    let center = grooves.iter().sum::<V>() / grooves.len() as f64;
    let mut gram = M::ZERO;
    for v in grooves {
        let d = *v - center;
        gram += M::from_cols(d * d.x, d * d.y, d * d.z);
    }
    let [(min, normal), (mid, _), _] = eigen(gram.to_cols_array_2d());
    if if phone {
        mid < 1e-12 || min > 1e-6
    } else {
        mid < 1e-6
    } {
        return Err("cannot determine a face normal from the score lines".into());
    }
    let n = TO_STAGE * r * V::from_array(normal) * normal[0].signum();
    if (if phone { n.x < 0.5 } else { n.x.abs() < 0.45 }) || !n.is_finite() {
        return Err("face turned too far from target".into());
    }
    Ok((TO_STAGE * (r * center + p), n))
}
fn tangent(target: V, normal: V, height: f64) -> V {
    let xy = normal.truncate();
    (target.truncate() + xy * ((RADIUS - normal.z * (height - target.z)) / xy.length_squared()))
        .extend(height)
}
pub fn face_origin(grooves: &[V], frame: Transform) -> Result<V> {
    let (target, normal) = face_plane(grooves, frame, true)?;
    Ok(-tangent(target, normal, RADIUS).with_z(0.))
}
pub fn ball_position(t: f64, velocity: V) -> Result<V> {
    if !t.is_finite() || t > 0.071 {
        return Err("end the comparison within the first 71 ms of flight".into());
    }
    Ok(flight(V::Z * RADIUS, t, velocity))
}
fn lens(view: &Value, distance: f64) -> Result<(Transform, f64)> {
    let side = number(&view["side_px"])?;
    let scale = number(&view["scale"])?;
    if !(2.5..=80.).contains(&distance) || side <= 0. || scale <= 0. {
        return Err("invalid field of view or distance".into());
    }
    let axes = TO_STAGE
        * M::from_cols(
            vector(&view["right"])?,
            vector(&view["up"])?,
            vector(&view["toward"])?,
        );
    if !(axes.transpose() * axes).abs_diff_eq(M::IDENTITY, 1e-5) || axes.determinant() < 0. {
        return Err("camera needs a right-handed orthonormal basis".into());
    }
    let shift = (point(&view["crop_center"])? - point(&view["center"])?) / scale;
    Ok((
        (axes * V::new(shift.x, -shift.y, distance), axes),
        36. * distance * scale / side,
    ))
}
pub fn course_lens(view: &Value) -> Result<(Transform, f64)> {
    lens(view, number(&view["distance_m"])?)
}
pub fn frame_grip(view: &Value, center: V, width: f64) -> Result<(Transform, f64)> {
    if !(0.2..=1.).contains(&width) {
        return Err("grip inspection requires a 0.2 to 1 metre window".into());
    }
    let ((_, r), _) = course_lens(view)?;
    let d = number(&view["distance_m"])?;
    Ok(((TO_STAGE * center + r.z_axis * d, r), 36. * d / width))
}

pub(crate) struct Club {
    pub(crate) fps: f64,
    pub(super) track: Vec<Transform>,
    grooves: Vec<V>,
    triangles: Vec<[V; 3]>,
}
pub(super) fn clock(src: &str, key: &str) -> Result<f64> {
    src.lines()
        .find_map(|s| s.trim().strip_prefix(&format!("{key} = ")))
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("missing or invalid clock field {key}"))
}
impl Club {
    pub(crate) fn open(file: &Path) -> Result<Self> {
        let src = usdcat(file, Some("/Equipment/Head"))?;
        let fps = clock(&src, "timeCodesPerSecond")?;
        let first = clock(&src, "startTimeCode").unwrap_or(0.);
        let last = clock(&src, "endTimeCode")?;
        if first != 0. || fps <= 0. || !(1.0..1e6).contains(&last) || last.fract() != 0. {
            return Err("invalid playback clock".into());
        }
        let count = last as usize + 1;
        let mut grooves = vec![];
        let mut triangles = vec![];
        let nodes = prims(&src)?;
        let equip = nodes
            .iter()
            .find(|p| p.path == "/Equipment")
            .ok_or("missing equipment")?;
        let mut track = vec![(V::ZERO, M::IDENTITY); count];
        if equip.samples.contains_key("xformOp:translate.timeSamples") {
            let a = channel::<3>(&src, "translate")?;
            if a.len() != count {
                return Err("sparse translation samples".into());
            }
            for (i, (t, v)) in a.into_iter().enumerate() {
                if t != i as f64 {
                    return Err("translation clock mismatch".into());
                }
                track[i].0 = V::from_array(v);
            }
        }
        if equip.samples.contains_key("xformOp:orient.timeSamples") {
            let a = channel::<4>(&src, "orient")?;
            if a.len() != count {
                return Err("sparse orientation samples".into());
            }
            for (i, (t, v)) in a.into_iter().enumerate() {
                let [w, x, y, z] = v.map(|v| v as f32 as f64);
                let q = Q::from_xyzw(x, y, z, w);
                if t != i as f64 || (q.length() - 1.).abs() > 1e-4 {
                    return Err("orientation clock mismatch or invalid quaternion".into());
                }
                track[i].1 = projection::usd_orientation(q);
            }
        }
        if equip.samples.is_empty() {
            let xf = equip.transform()?;
            track.fill((xf.w_axis.truncate(), M::from_mat4(xf)));
        }
        for mesh in nodes
            .iter()
            .filter(|p| p.kind == "Mesh" && p.path.starts_with("/Equipment/Head/"))
        {
            if mesh.fields.contains_key("xformOpOrder") {
                return Err("head points must use equipment space".into());
            }
            let (v, f) = mesh.shape()?;
            let points: Vec<_> = v
                .into_iter()
                .map(|v| V::from_array(v.map(f64::from)))
                .collect();
            triangles.extend(
                f.as_chunks::<3>()
                    .0
                    .iter()
                    .map(|face| face.map(|k| points[k as usize])),
            );
            if mesh.path.ends_with("/Grooves") {
                grooves = points;
            }
        }
        Ok(Self {
            fps,
            track,
            grooves,
            triangles,
        })
    }
    fn at(&self, t: f64) -> Transform {
        let i = t.floor() as usize;
        let (p, a) = self.track[i];
        let (q, b) = self.track[(i + 1).min(self.track.len() - 1)];
        let u = t.fract();
        (
            p.lerp(q, u),
            M::from_quat(Q::from_mat3(&a).slerp(Q::from_mat3(&b), u).normalize()),
        )
    }
    fn course(&self, camera: &Value, options: &Value) -> Result<Value> {
        let mut view = camera.clone();
        let hit = index(&view["impact"])?;
        let top = index(&view["top"])?;
        if !(0 < top && top < hit && hit + 1 < self.track.len() && self.fps > 0.) {
            return Err("invalid motion clock".into());
        }
        let (target, normal) = face_plane(&self.grooves, self.track[hit], false)?;
        let home = tangent(
            target,
            normal,
            if options["setting"] == "tee" {
                0.048
            } else {
                RADIUS
            },
        );
        let speed = number(&options["speed"])?;
        let angle = number(&options["launch"])?.to_radians();
        for k in ["setting", "seed", "azimuth", "light", "tint"] {
            view[k] = options[k].clone();
        }
        view["distance_m"] = options["distance"].clone();
        view["fps"] = json!(self.fps);
        view["ball_m"] = json!(home.to_array());
        view["velocity_mps"] = json!([
            speed * angle.cos() * normal.x.signum(),
            0.,
            speed * angle.sin()
        ]);
        course_lens(&view)?;
        Ok(view)
    }
}
pub fn course_view(animation: &Path, camera: &Value, options: &Value) -> Result<Value> {
    Club::open(animation)?.course(camera, options)
}
pub mod contact;
pub mod course;
pub mod pair;
pub mod phone;

pub(super) mod batch;
pub(super) mod player;
pub use batch::run;

pub mod comparison;
pub mod film;
pub mod review;
pub mod stage;
#[cfg(test)]
mod tests;
