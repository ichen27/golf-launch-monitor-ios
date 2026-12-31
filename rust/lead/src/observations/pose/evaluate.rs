//! Simulator-side projection, perturbation and scoring. The fit consumes
//! only relative model points and one 240 Hz track of normalized pixels.
use super::*;
use crate::{
    camera::{xyz, Camera},
    camera_main,
    observations::truth::{self, Stage, NAMES},
};
use glam::DMat3;
use serde_json::{json, Value};
use std::f64::consts::TAU;

struct Scene {
    stage: Stage,
    cam: Camera,
    axes: DMat3,
    eye: V,
    focal: f64,
    local: [V; K],
    model: [V; K],
    club: Club,
    ball: V,
}

fn ray(p: [f64; 3], focal: f64) -> P {
    P::new(p[0] - 959.5, 539.5 - p[1]) / focal
}

impl Scene {
    fn load(scene: &Value, stage: &str) -> Result<Self, String> {
        let cfg = &scene["camera"];
        camera_main::require(cfg)?;
        let cam = Camera::new(cfg)?;
        let id = scene["head"].as_str().ok_or("missing head")?;
        let club = Club::new(id)?;
        let stage = Stage::parse(stage, xyz(&scene["club"]["tool_origin_usd_m"])?)?;
        let focal = crate::camera::number(&cfg["focal"])?;
        let m = &cfg["matrix"];
        let axes = DMat3::from_cols(xyz(&m[0])?, xyz(&m[1])?, xyz(&m[2])?).transpose();
        if axes.determinant() < 0. {
            return Err("improper camera rotation".into());
        }
        let local = extend(truth::shape(id)?);
        let model = local.map(|v| (v - club.face_center()) * SIGN);
        // The known ball diameter and one perfect 2D address observation
        // give scale and range. No stage depth goes to the contact solver.
        let p = cam.project(stage.ball(-1)?.to_array());
        if !inside(p) || p[2] <= 0. {
            return Err("missing address".into());
        }
        let ball = ray(p, focal).extend(1.) * (0.04267 * focal / p[2]);
        Ok(Self {
            stage,
            cam,
            axes,
            eye: xyz(&cfg["eye"])?,
            focal,
            local,
            model,
            club,
            ball,
        })
    }

    fn image(&self, q: i32) -> Result<Frame, String> {
        let pose = self.stage.club(0, q)?;
        Ok(self.local.map(|v| {
            let p = self
                .cam
                .project(((pose.transform_point3(v) - self.stage.origin) * SIGN).to_array());
            inside(p).then(|| ray(p, self.focal))
        }))
    }

    // Check identity, transform handedness and calibration against the
    // separately exported t=0 projection before scoring shifted phases.
    fn verify(&self, labels: &Value) -> Result<(), String> {
        let mut checked = 0;
        for t in [-2, -1, 0] {
            let frame = &labels["frames"][(12 + t) as usize];
            for (name, point) in NAMES.into_iter().zip(self.image(4 * t)?) {
                let p = &frame["landmarks"][name];
                if p["in_frame"] != point.is_some() {
                    return Err("landmark bounds mismatch".into());
                }
                if let Some(xy) = point {
                    let [u, v]: [f64; 2] =
                        serde_json::from_value(p["px"].clone()).map_err(|e| e.to_string())?;
                    if ray([u, v, 0.], self.focal).distance(xy) > 1e-10 {
                        return Err("pixel mismatch".into());
                    }
                    checked += 1;
                }
            }
        }
        if checked == 0 {
            return Err("no comparable projections".into());
        }
        Ok(())
    }

    fn target(&self, q: i32) -> Result<Pose, String> {
        let m = self.stage.club(0, q)?;
        let flip = DMat3::from_diagonal(SIGN);
        let r = self.axes * flip * DMat3::from_mat4(m) * flip;
        let world = (m.transform_point3(self.club.face_center()) - self.stage.origin) * SIGN;
        Ok(Pose {
            t: self.axes * (world - self.eye),
            q: Q::from_mat3(&r).normalize(),
        })
    }
}

fn inside(p: [f64; 3]) -> bool {
    (-0.5..1919.5).contains(&p[0]) && (-0.5..1079.5).contains(&p[1])
}

// Paired, reproducible independent Gaussian perturbations in image axes.
// Use the same standard normal draws for both noise scales and mounts.
fn perturb(mut x: Track, mut seed: u64, sigma: f64) -> Track {
    let mut uniform = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 12) as f64 + 0.5) / (1u64 << 52) as f64
    };
    // Draw the original six first, so the added marks cannot change them.
    for range in [0..6, 6..K] {
        for p in x.iter_mut().flat_map(|f| f[range.clone()].iter_mut()) {
            let delta = P::from_angle(TAU * uniform()) * ((-2. * uniform().ln()).sqrt() * sigma);
            if let Some(v) = p {
                *v += delta
            }
        }
    }
    x
}

fn limit(mut frame: Frame, n: usize) -> Frame {
    frame[n..].fill(None);
    frame
}

fn position_components(p: Pose, truth: Pose) -> (f64, f64) {
    let axis = truth.t.normalize();
    let error = (p.t - truth.t) * 1000.;
    (error.dot(axis).abs(), error.cross(axis).length())
}

fn pose_error(p: Pose, truth: Pose) -> (f64, f64) {
    let r = delta(truth.q, p.q).length().to_degrees();
    (p.t.distance(truth.t) * 1000., r)
}

fn score(
    name: &str,
    lag: i32,
    fit: Option<Pose>,
    hit: Option<(f64, Contact)>,
    s: &Scene,
    first: &Value,
) -> Result<Value, String> {
    let mut row = json!({"name":name,"lag":lag,"has_reference":!first.is_null(),
        "position_mm":null,"rotation_deg":null,"error_mm":null,"predicted":null});
    if let Some((u, c)) = hit {
        row["predicted"] =
            json!({"surface":c.surface,"toe_mm":c.toe_mm,"high_mm":c.high_mm,"frames_from_last":u});
    }
    // A scene with no reference touch by the prescribed stop time is
    // censored. An extrapolated later touch is not a confirmed false positive.
    if first.is_null() {
        return Ok(row);
    }
    let sec = crate::camera::number(&first["time_s"])?;
    if !(-1. / 960. ..=0.).contains(&sec) {
        return Err("reference outside final segment".into());
    }
    if let Some(p) = fit {
        let a = s.target(-1)?;
        let b = s.target(0)?;
        let u = 1. + sec * 960.;
        let truth = Pose {
            t: a.t.lerp(b.t, u),
            q: a.q.slerp(b.q, u),
        };
        let (position, rotation) = pose_error(p, truth);
        let (depth, cross) = position_components(p, truth);
        row["depth_mm"] = json!(depth);
        row["transverse_mm"] = json!(cross);
        row["position_mm"] = json!(position);
        row["rotation_deg"] = json!(rotation);
    }
    let reference = P::new(
        crate::camera::number(&first["toe_mm"])?,
        crate::camera::number(&first["high_mm"])?,
    );
    if let Some((u, c)) = hit {
        row["error_mm"] = json!(reference.distance(P::new(c.toe_mm, c.high_mm)));
        row["timing_error_ms"] = json!(((u - f64::from(lag) * 0.25) / 240. - sec) * 1000.);
        row["surface_match"] = json!(first["surface"] == c.surface);
    } else if name == "center" {
        row["error_mm"] = json!(reference.length());
    }
    Ok(row)
}

/// One approved Main scene and its checked #214 projection. The scene time
/// offset is an evaluation variable, never a feature of the motion fit.
pub fn trials(scene: &Value, stage: &str, labels: &Value, seed: u64) -> Result<Vec<Value>, String> {
    if labels["schema"] != "dimple-lead-main-synthetic-observations-v1"
        || labels["head"] != scene["head"]
        || labels["clip_id"] != scene["clip_id"]
        || labels["synthetic_only"] != true
        || labels["review_only"] != true
        || labels["mesh_contact"]["schema"] != "lead-contact-mesh-v1"
    {
        return Err("incompatible projection".into());
    }
    let s = Scene::load(scene, stage)?;
    s.verify(labels)?;
    let first = &labels["mesh_contact"]["first_touch"];
    match labels["mesh_contact"]["status"].as_str() {
        Some("no_touch_before_separation") if first.is_null() => {}
        Some("proxy_touch") if first.is_object() => {}
        _ => return Err("unresolved reference".into()),
    }
    // Static, synchronized upper bound. This control gets the instant
    // of nominal delivery. Only the forecast tests hide the contact time.
    let pose = Pose::fit(&s.model, &limit(s.image(0)?, 6));
    let aligned = pose
        .map(|p| s.club.nearest(p.ball_local(s.club.face_center(), s.ball)))
        .transpose()?
        .filter(|c| c.separation_m.abs() <= 0.000005)
        .map(|c| (0., c));
    let mut rows = vec![score("aligned", 0, pose, aligned, &s, first)?];
    for lag in 1..=4 {
        let extended = [s.image(-lag)?, s.image(-lag - 4)?, s.image(-lag - 8)?];
        let exact = extended.map(|f| limit(f, 6));
        let rim = extended.map(|f| limit(f, 4));
        let key = seed * 4 + lag as u64;
        for (name, input) in [
            ("forecast", exact),
            ("rim_only", rim),
            ("quarter_pixel", perturb(exact, key, 0.25 / s.focal)),
            ("one_pixel", perturb(exact, key, 1. / s.focal)),
            ("shaft_bands", perturb(extended, key, 0.25 / s.focal)),
        ] {
            let fit = Motion::estimate(&s.model, &input);
            let hit = match &fit {
                Some(m) => m.first_touch(&s.club, s.ball)?,
                None => None,
            };
            // Evaluate the already frozen curve at the reference time.
            // This query never controls when or where a strike is returned.
            let at = fit
                .as_ref()
                .map(|m| m.at(lag as f64 / 4. + 240. * first["time_s"].as_f64().unwrap_or(0.)));
            let mut row = score(name, lag, at, hit, &s, first)?;
            row["frames_fit"] =
                json!(fit
                    .as_ref()
                    .map_or(0, |f| if f.older.is_some() { 3 } else { 2 }));
            row["points_last"] = json!(input[0].iter().flatten().count());
            if let Some(m) = fit {
                let target = s.target(-lag)?;
                let (pos, angle) = pose_error(m.last, target);
                let (depth, cross) = position_components(m.last, target);
                row["sample_depth_mm"] = json!(depth);
                row["sample_transverse_mm"] = json!(cross);
                row["sample_mm"] = json!(pos);
                row["sample_deg"] = json!(angle);
            }
            rows.push(row)
        }
        rows.push(score("center", lag, None, None, &s, first)?);
    }
    Ok(rows)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn noise_preserves_missing_and_pairs_scales() {
        let mut x = [[Some(P::ZERO); K]; 3];
        x[1][2] = None;
        let a = perturb(x, 63, 0.25);
        assert_eq!(a[1][2], None);
        assert_eq!(a[0][0].unwrap() * 4., perturb(x, 63, 1.)[0][0].unwrap());
        assert_ne!(a, perturb(x, 62, 0.25));
        let mask = |f| limit(f, 6);
        assert_eq!(a.map(mask), perturb(x.map(mask), 63, 0.25));
    }
}
