//! Evidence for each Lead Main attempt. Pixel measurements never see targets,
//! estimates or synthetic pose. The frozen predictor is not changed here.
mod ball;
mod club;
mod intersection;
pub mod pose;
mod surface;
pub mod truth;
use crate::{field::Window, fusion::Prediction, solve};
use serde_json::{json, Value};

pub const SCHEMA: &str = "lead-main-observations-v1";

/// Signed degrees in the target frame. A positive horizontal angle is right
/// of the target and positive vertical is upward. Only the last two fields
/// are arithmetic combinations, so there is no independent face-to-path fit.
pub fn outputs(pred: &Prediction) -> Value {
    let mut value = json!({
        "impact_relative_to_trigger_s":pred.impact_s,
        "ball_mph":pred.launch.map(|x|x[0]),
        "launch_deg":pred.launch.map(|x|x[1]),
        "direction_deg":pred.launch.map(|x|x[2]),
        "club_mph":pred.club.map(|x|x[0]),
        "attack_deg":pred.club.map(|x|x[1]),
        "path_deg":pred.club.map(|x|x[2]),
        "face_deg":pred.club.map(|x|x[3]),
        "dynamic_loft_deg":pred.club.map(|x|x[4]),
        "toe_mm":pred.club.map(|x|x[5]),
        "high_mm":pred.club.map(|x|x[6]),
        "spin_rpm":pred.spin.map(|x|x[0]),
        "spin_axis_deg":pred.spin.map(|x|x[1]),
        "face_to_path_deg":pred.club.map(|x|x[3]-x[2]),
        "smash_factor":null
    });
    if let (Some(ball), Some(club)) = (pred.launch, pred.club) {
        if club[0] > 0. {
            value["smash_factor"] = json!(ball[0] / club[0]);
        }
    }
    value
}

fn scores(actual: Option<[f64; 3]>, omitted: &[Option<[f64; 3]>], units: [&str; 3]) -> Value {
    let Some(reference) = actual else {
        return Value::Null;
    };
    let mut delta = [0_f64; 3];
    let mut count = 0;
    for sample in omitted.iter().flatten() {
        count += 1;
        for i in 0..3 {
            delta[i] = delta[i].max((sample[i] - reference[i]).abs());
        }
    }
    let mut worst = json!({});
    for (name, e) in units.into_iter().zip(delta) {
        worst[name] = json!((count > 0).then_some(e));
    }
    json!({"omissions":omitted.len(),"surviving_fits":count,"max_abs_change_when_fit_survives":worst})
}

/// Delete a frame, not a detection. If both objects use one exposure, both
/// observations must go. These are sensitivity checks, not confidence intervals.
fn sensitivity(w: &Window, b: &[[f64; 5]], c: &[[f64; 5]], base: &solve::Estimate) -> Value {
    if base.launch.is_none() {
        return Value::Null;
    }
    let mut launches = vec![];
    let mut deliveries = vec![];
    let without = |track: &[[f64; 5]], t: f64| {
        track
            .iter()
            .copied()
            .filter(|s| s[0] != t)
            .collect::<Vec<_>>()
    };
    for &t in &w.times {
        let ball = without(b, t);
        let club = without(c, t);
        let affects_ball = ball.len() != b.len();
        if !affects_ball && club.len() == c.len() {
            continue;
        }
        let fit = solve::solve(&w.camera, w.address, &ball, &club);
        if affects_ball {
            launches.push(fit.launch);
        }
        // The arc depends on the ball-derived instant of contact as well.
        deliveries.push(fit.delivery);
    }
    json!({"launch":scores(base.launch,&launches,["ball_mph","launch_deg","direction_deg"]),
        "delivery":scores(base.delivery,&deliveries,["club_mph","attack_deg","path_deg"])})
}

/// Raw displacement remains observable when the metric reconstruction fails.
/// The sign convention here is **image** x right, y down.
fn image_motion(times: &[f64], track: &[[f64; 5]], clock: impl Fn(&[f64; 5]) -> f64) -> Vec<Value> {
    track.windows(2).filter_map(|pair|{
        let (a,b)=(&pair[0],&pair[1]);
        let i=times.iter().position(|&t|t==a[0])?;
        let dt=clock(b)-clock(a);
        if times.get(i+1)!=Some(&b[0]) || !(0.003..=0.0054).contains(&(b[0]-a[0])) || !(0.0005..=0.010).contains(&dt){
            return None
        }
        let delta=[b[1]-a[1],b[2]-a[2]];
        Some(json!({"frames":[i,i+1],"row_times_s":[clock(a),clock(b)],
            "delta_px":delta,"velocity_px_s":delta.map(|v|v/dt),"min_detection_score":a[4].min(b[4])}))
    }).collect()
}

fn location(prediction: &Prediction) -> Option<Value> {
    let c = prediction.club?;
    let (x, y) = (c[5], c[6]);
    (x.is_finite() && y.is_finite()).then(||json!({"toe_mm":x,"high_mm":y,"radius_mm":x.hypot(y),"source":"frozen_delivery_regression"}))
}

pub fn inspect(
    w: &Window,
    ball: &[[f64; 5]],
    club: &[[f64; 5]],
    fit: &solve::Estimate,
    prediction: &Prediction,
) -> Value {
    let mut head = club::inspect(w, club);
    let surface = ball::inspect(w, ball);
    shaft_motion(&mut head);
    let strike = json!({"schema":"lead-wide-strike-v1",
        "learned_location":location(prediction),
        "confirmed_surface":null,
        "wide_search":club::wide::inspect(w),
        "projection":intersection::inspect(w,&head,ball,prediction.impact_s),
        "limits":"Learned offsets extend the face plane in mm, positive toe and high. A projected overlap cannot identify the physical surface."});
    let timing = |r: &[f64; 5]| {
        r[0] + w.camera["readout_s"].as_f64().unwrap_or_default()
            * (((r[2] + 0.5) / 1080.).clamp(0., 1.) - 0.5)
    };
    let last = prediction.impact_s.and_then(|t| {
        club.iter()
            .map(timing)
            .filter(|v| *v < t)
            .max_by(f64::total_cmp)
    });
    let first = prediction.impact_s.and_then(|t| {
        ball.iter()
            .map(timing)
            .filter(|v| *v > t)
            .min_by(f64::total_cmp)
    });
    json!({
        "schema":SCHEMA,
        "strike":strike,
        "setup":{"address_px":w.address,"camera":w.camera,"frame_times_s":w.times,"mode":w.mode,
            "time_origin":"trigger","clock":"seconds at frame midpoint before row correction"},
        "image":{"ball":surface,"club":head,
            "motion":{"axes":["image_right","image_down"],"ball":image_motion(&w.times,ball,timing),
                "club":image_motion(&w.times,club,timing)}},
        "contact_window":{"last_approach_s":last,"first_departure_s":first,
            "gap_ms":last.zip(first).map(|(a,b)|1000.*(b-a)),
            "meaning":"nearest detections bracketing inferred impact, not contact duration"},
        "geometry":solve::trace(&w.camera,w.address,ball,club),
        "geometry_leave_one_frame_out":sensitivity(w,ball,club,fit),
        "estimates":outputs(prediction),
        "sources":{
            "geometry":"single camera, short ball flight and regularized approach arc",
            "corrected_geometry":["ball_mph","launch_deg","direction_deg","impact_relative_to_trigger_s","club_mph","attack_deg","path_deg"],
            "learned_only":["face_deg","dynamic_loft_deg","toe_mm","high_mm","spin_rpm","spin_axis_deg"],
            "derived":["face_to_path_deg","smash_factor"],
            "unresolved_from_video":["absolute_face_pose","heel_and_toe_identity","groove_orientation","shaft_flex_mm","ball_compression","contact_duration","physical_spin_axis"]
        }
    })
}

/// Adjacent supported shaft observations give a projected angular rate only.
/// Never bridge a missing frame or call apparent shaft lean the angle of attack.
fn shaft_motion(head: &mut Value) {
    let Some(rows) = head["frames"].as_array_mut() else {
        return;
    };
    let mut prev: Option<(u64, f64, f64)> = None;
    for row in rows {
        let curr = row["frame_index"]
            .as_u64()
            .zip(row["time_s"].as_f64())
            .zip(row["shaft"]["lean_from_image_up_deg"].as_f64())
            .map(|((i, t), a)| (i, t, a));
        let rate = prev.zip(curr).and_then(|((i, t, a), (j, u, b))| {
            let dt = u - t;
            (j == i + 1 && (0.003..=0.0054).contains(&dt))
                .then(|| ((b - a + 90.).rem_euclid(180.) - 90.) / dt)
        });
        row["projected_shaft_rate_deg_s"] = json!(rate);
        prev = curr;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_clipping_or_center_default_on_unusual_estimates() {
        let mut p = Prediction::default();
        assert!(location(&p).is_none());
        p.club = Some([70., 0., 0., 0., 0., -181.6, 252.2]);
        let l = location(&p).unwrap();
        assert_eq!(l["toe_mm"], -181.6);
        assert_eq!(l["high_mm"], 252.2);
    }

    #[test]
    fn image_velocity_keeps_row_clock_and_does_not_cross_missing_frames() {
        let track = [
            [0., 20., 70., 38., 0.92],
            [0.004, 40., 55., 39., 0.9],
            [0.012, 61., 44., 32., 0.7],
        ];
        let v = image_motion(&[0., 0.004, 0.008, 0.012], &track, |r| {
            r[0] + r[2] * 0.00001
        });
        assert_eq!(v.len(), 1);
        assert_eq!(v[0]["delta_px"], json!([20., -15.]));
        assert!((v[0]["velocity_px_s"][0].as_f64().unwrap() - 20. / 0.00385).abs() < 1e-6);
        assert!(image_motion(&[0.004, 0.012], &track[1..], |r| r[0]).is_empty());
    }

    #[test]
    fn no_unsupported_angle_or_smash_and_signed_quantities() {
        let mut p = Prediction::default();
        assert!(outputs(&p)["attack_deg"].is_null());
        assert!(outputs(&p)["smash_factor"].is_null());
        p.club = Some([80., -4., 2., -1., 17., -3., 2.]);
        p.launch = Some([120., 11., 3.]);
        let out = outputs(&p);
        assert_eq!(out["path_deg"], 2.);
        assert_eq!(out["attack_deg"], -4.);
        assert_eq!(out["face_to_path_deg"], -3.);
        assert_eq!(out["smash_factor"], 1.5);
        assert!(out["spin_rpm"].is_null());
        assert!(out["spin_axis_deg"].is_null());
    }
    #[test]
    fn shaft_rate_requires_adjacent_frames_and_wraps_an_axis() {
        let rows:Vec<_>=[(1,89.),(2,-89.),(4,1.)].into_iter().map(|(i,a)|json!({"frame_index":i,"time_s":i as f64/240.,"shaft":{"lean_from_image_up_deg":a}})).collect();
        let mut head = json!({"frames":rows});
        shaft_motion(&mut head);
        assert!(head["frames"][0]["projected_shaft_rate_deg_s"].is_null());
        assert!(
            (head["frames"][1]["projected_shaft_rate_deg_s"]
                .as_f64()
                .unwrap()
                - 480.)
                .abs()
                < 1e-8
        );
        assert!(head["frames"][2]["projected_shaft_rate_deg_s"].is_null());
    }
    #[test]
    fn losing_all_fits_is_not_zero_sensitivity() {
        let x = scores(
            Some([0.; 3]),
            &[None, None],
            ["mph", "attack_deg", "path_deg"],
        );
        assert_eq!(x["surviving_fits"], 0);
        assert!(x["max_abs_change_when_fit_survives"]["attack_deg"].is_null());
    }
}
