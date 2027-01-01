//! Assisted replay only. Estimates use the complete image window, including
//! frames after impact. There is no TrackMan input or real-time phone path.
mod kinematics;
mod paint;
mod render;
mod shaft;

use super::{camera_main, contact::Input, field, fs, json, save, sha, Path, Result, Value};
use ab_glyph::FontRef;
use glam::DVec2 as P;
use lead::camera::Camera;
use serde::Deserialize;

type Segment = [[f64; 2]; 2];
#[derive(Deserialize)]
struct Contact {
    time_ms: Option<f64>,
    estimate_mm: Option<[f64; 2]>,
}

fn check_pair(tracks: &Value, contact: &Value, digest: &str, ids: &[String]) -> Result<()> {
    if tracks["schema"] != "lead-impact-replay-v2"
        || contact["schema"] != "lead-contact-v1"
        || contact["tracks_sha256"] != digest
        || contact["axes"] != json!(["toe", "high"])
        || [tracks, contact].iter().any(|v| {
            v["camera_profile"] != camera_main::PROFILE
                || v["marked_departure"] != true
                || v["shots"].as_object().map(|m| m.len()) != Some(ids.len())
                || ids.iter().any(|id| !v["shots"][id].is_object())
        })
    {
        return Err("expected matching reviewed Main tracks and contact predictions".into());
    }
    Ok(())
}

// Signed screen rotation, counterclockwise from the projected forward line.
// Retain angles beyond vertical. This is not a 3-D lie or lean angle.
fn shaft_angle(forward: P, [lower, upper]: Segment) -> Option<f64> {
    let v = P::from_array(upper) - P::from_array(lower);
    (v.y < 0. && forward.x > 0.).then(|| (-forward.perp_dot(v)).atan2(forward.dot(v)).to_degrees())
}
fn near_contact(times: &[f64], angles: &[Option<f64>], t: f64) -> Option<usize> {
    let dt = |i: usize| (times[i] - t).abs();
    (0..times.len())
        .filter(|&i| angles[i].is_some() && dt(i) <= 0.0042)
        .min_by(|&i, &j| dt(i).total_cmp(&dt(j)))
}

fn measure(w: &field::Window, cam: &Camera, tracks: &Input, row: &Value) -> Result<Value> {
    tracks.validate(w)?;
    let c: Contact = serde_json::from_value(row.clone())?;
    let time = c.time_ms.map(|x| x / 1000.);
    let face = row["geometry"]["face_yaw_hypothesis_deg"].as_f64();
    if time.is_some_and(|t| !(w.times[9]..=w.times[13]).contains(&t))
        || face.is_some_and(|angle| ![-16., -8., 0., 8., 16.].contains(&angle))
        || face.is_some() != c.estimate_mm.is_some()
        || (face.is_some() && time.is_none())
    {
        return Err("inconsistent contact estimate".into());
    }
    let head = &tracks.club_px;
    let ball = &tracks.ball_px;
    let mut out = kinematics::measure(w, head, ball, time);
    let shaft = shaft::follow(w, head, ball, row);
    let project = |x| {
        let [u, v, _] = cam.project([x, 0., -0.021335]);
        P::new(u, v)
    };
    let forward = project(0.1) - project(0.);
    let angles: Vec<_> = shaft
        .iter()
        .map(|s| s.and_then(|l| shaft_angle(forward, l)))
        .collect();
    let nearest = time.and_then(|t| near_contact(&w.times, &angles, t));
    out["shaft_px"] = json!(shaft);
    out["shaft_series_deg"] = json!(angles);
    out["shaft_frame"] = json!(nearest);
    out["shaft_deg"] = json!(nearest.and_then(|i| angles[i]));
    out["shaft_time_ms"] = json!(nearest.map(|i| w.times[i] * 1000.));
    out["frame_times_s"] = json!(w.times);
    out["time_ms"] = json!(c.time_ms);
    out["estimate_mm"] = json!(c.estimate_mm);
    out["face_deg"] = json!(face);
    Ok(out)
}

pub fn run(root: &Path, tracks: &Path, contact: &Path, font: &Path, out: &Path) -> Result<()> {
    let track_bytes = fs::read(tracks)?;
    let contact_bytes = fs::read(contact)?;
    let tracks: Value = serde_json::from_slice(&track_bytes)?;
    let contact: Value = serde_json::from_slice(&contact_bytes)?;
    let digest = sha(&track_bytes);
    let ids = field::main_ids(root)?;
    check_pair(&tracks, &contact, &digest, &ids)?;
    let bytes = fs::read(font)?;
    let font = FontRef::try_from_slice(&bytes)?;
    fs::create_dir(out)?;
    let mut shots = json!({});
    for id in &ids {
        let w = field::main_load(root, id)?
            .pop()
            .ok_or("missing Main window")?;
        let cam = Camera::new(&w.camera)?;
        let input: Input = serde_json::from_value(tracks["shots"][id].clone())?;
        let mut m = measure(&w, &cam, &input, &contact["shots"][id])?;
        let file = format!("swing-{id}.mp4");
        render::video(&out.join(&file), &font, id, &w, &input, &cam, &m)?;
        m["file"] = json!(file);
        shots[id] = m;
        println!("rendered swing {id}");
    }
    save(
        &out.join("metrics.json"),
        &json!({
            "schema":"lead-swing-overlay-v1","tracks_sha256":digest,
            "contact_sha256":sha(&contact_bytes),"camera_profile":camera_main::PROFILE,
            "marked_departure":true,"shots":shots,"strike_axes_mm":["toe","high"],
            "reference":"Time relative to marked departure. Replay clock relative to estimated contact when available. Positive right and up. Ground assumes a resting ball. Shaft is projected counterclockwise from straight. Face is a coarse template yaw.",
            "limits":"Retrospective estimates from a reviewed single mount, using future frames. No independent 3D face, strike surface, readout or target survey."
        }),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projected_angle_keeps_lean_direction_and_camera_roll() {
        let forward = P::new(2., 1.);
        let angle = |end| shaft_angle(forward, [[0., 0.], end]).unwrap();
        assert!((angle([1., -2.]) - 90.).abs() < 1e-8);
        assert!(angle([-1., -2.]) > 90.);
        assert!(angle([2., -2.]) < 90.);
        assert!(shaft_angle(forward, [[1., 1.]; 2]).is_none());
    }
    #[test]
    fn no_distant_substitution_for_missing_shaft() {
        let ts = [-0.009, -0.005, 0., 0.004];
        let a = [Some(1.), None, Some(2.), Some(3.)];
        assert_eq!(near_contact(&ts, &a, -0.0046), None);
        assert_eq!(near_contact(&ts, &a, 0.003), Some(3));
    }
    #[test]
    fn checks_shot_set_and_contact_provenance() {
        let ids = ["20".to_owned()];
        let t = json!({"schema":"lead-impact-replay-v2","camera_profile":camera_main::PROFILE,
          "marked_departure":true,"shots":{"20":{}}});
        let mut c = t.clone();
        c["schema"] = json!("lead-contact-v1");
        c["tracks_sha256"] = json!("current");
        c["axes"] = json!(["toe", "high"]);
        assert!(check_pair(&t, &c, "current", &ids).is_ok());
        assert!(check_pair(&t, &c, "old", &ids).is_err());
        c["shots"] = json!({"21":{}});
        assert!(check_pair(&t, &c, "current", &ids).is_err());
    }
}
