//! Compare the prescribed point on the extended face plane with the first
//! touch of the actual rendered proxy. Never modify delivery or launch here.
use super::{point, stage::Stage, Camera, DVec3, SIGN};
use crate::observations::surface::{Club, Contact, RADIUS_M};
use glam::{DMat3, DQuat};
use serde_json::{json, Value};

// The unsigned distance to the union of triangles is 1-Lipschitz. A positive
// gap is a conservative step in the local ball path, even for a thin shaft
// which the ball would completely cross between consecutive camera frames.
const TOL: f64 = 0.000005;
pub(in crate::observations) fn sweep(
    club: &Club,
    a: DVec3,
    b: DVec3,
) -> Result<Option<(f64, Contact)>, String> {
    let len = a.distance(b);
    if !len.is_finite() {
        return Err("invalid sweep".into());
    }
    let mut s = 0.;
    for _ in 0..512 {
        let c = club.nearest(a.lerp(b, s))?;
        if c.separation_m <= TOL {
            return Ok(Some((s, c)));
        }
        if c.separation_m > len * (1. - s) + TOL || len == 0. {
            return Ok(None);
        }
        s = (s + c.separation_m / len).min(1.);
    }
    Err("grazing segment unresolved".into())
}

fn describe(id: &str, c: &Contact, normal: DVec3) -> Value {
    // Surface-to-center normal points down for the edge of a club striking
    // the upper half of a ball. Use sign only as geometry, not shot outcome.
    let h = -normal.z * RADIUS_M * 1000.;
    let band = 0.45 * RADIUS_M * 1000.;
    let candidate = match c.surface {
        "leading_edge" | "sole" if h > band => Some("top"),
        "leading_edge" if h.abs() <= band => Some("thin"),
        "crown" | "top_edge" if id != "pro241" && h < -band => Some("sky"),
        _ => None,
    };
    json!({"surface":c.surface,"toe_mm":c.toe_mm,"high_mm":c.high_mm,"along_shaft_mm":c.along_shaft_mm,
        "club_point_local_m":c.point_local_m.to_array(),"normal_to_ball":normal.to_array(),
        "ball_contact_height_mm":h,"geometry_candidate":candidate,
        "gap_mm":c.separation_m*1000.})
}

pub(super) fn audit(
    id: &str,
    stage: &Stage,
    cam: &Camera,
    requested: DVec3,
) -> Result<Value, String> {
    let club = Club::new(id)?;
    let ball = stage.ball(0)?;
    let stationary = stage.origin + ball * SIGN;
    let center =
        |q| -> Result<_, String> { Ok(stage.club(0, q)?.inverse().transform_point3(stationary)) };
    let gap = club.nearest(center(0)?)?.separation_m * 1000.;
    let mut audit = json!({"schema":"lead-contact-mesh-v1","status":"no_touch_before_separation",
        "at_delivery_gap_mm":gap,"first_touch":null,
        "basis":"Rigid render proxy, stationary ball up to prescribed separation, piecewise linear local center at 960 Hz. No launch recomputation."});
    // Include every approach key. Do not extrapolate after the nominal hit
    // to force a collision for a deliberately out-of-bounds delivery.
    let mut a = center(-48)?;
    if club.nearest(a)?.separation_m <= TOL {
        audit["status"] = json!("already_overlapping_at_start");
        return Ok(audit);
    }
    for q in -48..0 {
        let b = center(q + 1)?;
        let hit = match sweep(&club, a, b) {
            Ok(x) => x,
            Err(e) if e == "grazing segment unresolved" => {
                audit["status"] = json!("unresolved_graze");
                return Ok(audit);
            }
            Err(e) => return Err(e),
        };
        if let Some((s, c)) = hit {
            let rotation = |k| -> Result<_, String> {
                Ok(DQuat::from_mat3(&DMat3::from_mat4(stage.club(0, k)?)).normalize())
            };
            let axis = rotation(q)?.slerp(rotation(q + 1)?, s) * c.normal_local * SIGN;
            let world = ball - axis * RADIUS_M;
            let mut record = describe(id, &c, axis);
            record["time_s"] = json!((q as f64 + s) / 960.);
            record["contact"] = point(cam, world);
            record["requested_material_point_delta_mm"] =
                json!(c.point_local_m.distance(requested) * 1000.);
            audit["first_touch"] = record;
            audit["status"] = json!("proxy_touch");
            return Ok(audit);
        }
        a = b;
    }
    Ok(audit)
}

/// Standalone controls for contact coverage. No player footage or aerodynamic
/// predictions. Every ray must encounter the requested part first.
pub fn fixtures() -> Result<Value, String> {
    let mut rows = vec![];
    let mut guides = json!({});
    for id in ["tsi3", "stealth_plus", "pro241"] {
        let club = Club::new(id)?;
        let axes = club.face_axes();
        let (rim, shaft) = club.guide();
        guides[id] = json!({"rim_mm":rim,"shaft_mm":shaft});
        let loft = axes.x_axis.z.atan2(axes.x_axis.x.hypot(axes.x_axis.y));
        let upright = DMat3::from_rotation_y(-loft) * axes.transpose();
        for case in club.cases() {
            let (t, hit) = sweep(&club, case.start_local_m, case.end_local_m)?
                .ok_or_else(|| format!("missing contact {id} {}", case.name))?;
            if t <= 0. || hit.surface != case.expected {
                return Err(format!(
                    "unexpected contact {id} {} expected {} got {} at {t}",
                    case.name, case.expected, hit.surface
                ));
            }
            rows.push(json!({"head":id,"case":case.name,"expected":case.expected,
                "start_local_m":case.start_local_m.to_array(),"end_local_m":case.end_local_m.to_array(),
                "fraction":t,"first_touch":describe(id,&hit,upright*hit.normal_local)}));
        }
    }
    Ok(
        json!({"schema":"lead-contact-controls-v1","synthetic_only":true,"guides":guides,"cases":rows}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separates_a_miss_from_a_through_crossing() {
        let club = Club::new("pro241").unwrap();
        let c = club.face_center();
        let n = club.face_axes().x_axis;
        assert!(sweep(&club, c + 0.5 * n, c + 0.15 * n).unwrap().is_none());
        let (t, h) = sweep(&club, c + 0.15 * n, c - 0.15 * n).unwrap().unwrap();
        assert!(t > 0.35 && t < 0.5);
        assert_eq!(h.surface, "face");
        assert!(h.separation_m.abs() <= TOL);
    }
    #[test]
    fn controls_cover_the_whole_club() {
        let data = fixtures().unwrap();
        let rows = data["cases"].as_array().unwrap();
        for row in rows {
            if matches!(row["case"].as_str(), Some("thin" | "top" | "sky")) {
                assert_eq!(row["case"], row["first_touch"]["geometry_candidate"]);
            }
        }
        for name in [
            "face_center",
            "toe",
            "heel",
            "top",
            "thin",
            "sky",
            "hosel",
            "shaft",
        ] {
            assert!(rows.iter().any(|row| row["case"] == name), "{name}");
        }
    }
}
