//! Offline fitted velocities at observed exposures. No frame interpolation,
//! post-impact head extrapolation or replacement of a failed launch fit.
use lead::{field::Window, solve};
use serde_json::{json, Value};

type Track = [Option<[f64; 2]>];

fn samples(w: &Window, track: &Track) -> Vec<[f64; 5]> {
    // Equal weights. Neither tracker supplies measured diameters here.
    w.times
        .iter()
        .zip(track)
        .filter_map(|(&t, p)| p.map(|[x, y]| [t, x, y, 0., 1.]))
        .collect()
}

fn speeds(
    w: &Window,
    track: &Track,
    fit: &Value,
    max_mph: f64,
    after: Option<f64>,
) -> Vec<Option<f64>> {
    let scan = w.camera["readout_s"].as_f64().unwrap_or_default();
    let height = w.camera["height"].as_f64().unwrap_or(540.);
    w.times
        .iter()
        .enumerate()
        .map(|(i, t)| {
            // The solver reports sensor-row times. Match them back to the
            // original exposures, including gaps, never the nearest frame.
            let [_, y] = (*track.get(i)?)?;
            let row = t + scan * (((y + 0.5) / height).clamp(0., 1.) - 0.5);
            if after.is_some_and(|t| row <= t) {
                return None;
            }
            fit["frames"].as_array()?.iter().find_map(|f| {
                let mph = f["speed_mph"].as_f64()?;
                (f["inlier"] == true
                    && (f["row_time_s"].as_f64()? - row).abs() < 1e-8
                    && mph > 0.
                    && mph < max_mph)
                    .then_some(mph)
            })
        })
        .collect()
}

pub(super) fn measure(w: &Window, club: &Track, ball: &Track, contact_s: Option<f64>) -> Value {
    let balls = samples(w, ball);
    let flight = solve::trace(&w.camera, w.address, &balls, &[]);
    let launch = &flight["ball"];
    let fitted = flight["impact_s"].as_f64();
    let contact = contact_s.filter(|t| (-0.026..=0.026).contains(t));
    let mut post = speeds(w, ball, launch, 245., contact);
    // Require an overdetermined fit including early evidence. If the
    // apparent departure and the single-flight intercept differ by more
    // than half a frame, the later arc may follow a bounce or deflection.
    let ball_status = if fitted.is_none() {
        "no_single_flight"
    } else if fitted
        .zip(contact)
        .is_some_and(|(a, b)| (a - b).abs() > 0.5 / 240.)
    {
        "timing_conflict"
    } else if post.iter().flatten().count() < 3
        || !ball
            .iter()
            .zip(&post)
            .filter(|(p, _)| p.is_some())
            .take(2)
            .any(|(_, v)| v.is_some())
    {
        "insufficient_flight"
    } else {
        "ok"
    };
    let ok = ball_status == "ok";
    if !ok {
        post.fill(None);
    }
    // Use the same contact hypothesis as the strike and shaft overlays.
    // A discontinuous ball track need not invalidate the club approach.
    let impact = contact.or(fitted.filter(|_| ok));
    let head = impact
        .and_then(|t| solve::trace_approach(&w.camera, w.address, &samples(w, club), t))
        .unwrap_or_default();
    let mut pre = speeds(w, club, &head, 180., None);
    let supported = pre.iter().flatten().count() >= 3
        && head["speed_mph"].as_f64().is_some_and(|mph| mph < 180.);
    if !supported {
        pre.fill(None);
    }
    json!({
        "impact_s":impact,"club_series_mph":pre,"ball_series_mph":post,
        "club_mph":supported.then_some(&head["speed_mph"]),
        "attack_deg":supported.then_some(&head["attack_deg"]),
        "path_deg":supported.then_some(&head["club_path_deg"]),
        "ball_mph":ok.then_some(&launch["speed_mph"]),
        "launch_deg":ok.then_some(&launch["launch_angle_deg"]),
        "direction_deg":ok.then_some(&launch["launch_direction_deg"]),
        "ball_status":ball_status,
        "club_status":if supported {"ok"} else {"insufficient_approach"},
        "support":{
            "flight_impact_s":fitted,"contact_s":contact,
            "ball_model":launch["model"],"ball_inliers":launch["inliers"],
            "ball_centers":balls.len(),"ball_rms_px":launch["rms_px"],"ball_span_s":launch["span_s"],
            "club_model":head["model"],"club_inliers":head["inliers"],
            "club_radius_prior_m":head["radius_prior_m"],
            "series":"offline model tangents at inlier exposures"
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_contact_keeps_the_club_even_when_flight_is_unusable() {
        let w = Window {
            mode: "marked".into(),
            frames: vec![],
            times: (0..37).map(|i| (i as f64 - 12.) / 240.).collect(),
            address: [743.5, 539.5, 46.08],
            camera: json!({"matrix":[[1.,0.,0.],[0.,-0.6,0.8],[0.,-0.8,-0.6]],
                "eye":[0.2,1.,0.75],"focal":1350.,"cx":959.5,"cy":539.5,"height":1080.}),
            trigger_s: 0.,
            trigger_confidence: 1.,
        };
        let project = |x: f64, z: f64| {
            let scale = 1350. / (1.25 - 0.6 * z);
            Some([959.5 + scale * (x - 0.2), 539.5 - scale * 0.8 * z])
        };
        let mut club = vec![None; 37];
        let mut ball = vec![None; 37];
        for i in [7, 8, 9, 11, 13] {
            club[i] = project(-0.02 + 18. * w.times[i], 0.);
        }
        for i in [13, 14, 16, 17, 18] {
            ball[i] = project(32. * w.times[i], 7. * w.times[i]);
        }
        let fit = measure(&w, &club, &ball, Some(0.));
        assert_eq!(fit["club_status"], "ok");
        assert_eq!(fit["ball_status"], "ok");
        assert!(fit["club_series_mph"][10].is_null());
        assert!(fit["club_series_mph"][13].is_null());
        let post = &fit["ball_series_mph"];
        assert!(post[15].is_null());
        assert!(post[13].as_f64().unwrap() > post[18].as_f64().unwrap());
        assert!(fit["ball_mph"].as_f64().unwrap() > post[13].as_f64().unwrap());
        let conflict = measure(&w, &club, &ball, Some(-0.003));
        assert_eq!(conflict["ball_status"], "timing_conflict");
        assert!(conflict["ball_mph"].is_null() && conflict["launch_deg"].is_null());
        assert!(conflict["club_mph"].is_number());
        ball[15..].fill(None);
        let sparse = measure(&w, &club, &ball, Some(0.));
        assert_eq!(sparse["ball_series_mph"], json!(vec![Value::Null; 37]));
        assert_eq!(sparse["club_mph"], fit["club_mph"]);
    }
}
