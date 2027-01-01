//! Re-express accepted fits at their actual observation rows. Never interpolate
//! a missing frame, extrapolate a full swing or treat a model point as a pixel.
use super::*;
use serde_json::json;

impl ArcFit {
    /// Differentiate Club::position in forward time. Its parameter is time
    /// *before* contact, so each derivative has the opposite sign.
    fn velocity(&self, lag: f64) -> DVec3 {
        let p = self.p;
        let (s, c) = (p.x * lag / 1.36).sin_cos();
        DVec3::new(
            p.x * (c - self.accel * s),
            p.y + 0.56 * p.x * s / 1.36,
            p.z - 1.14 * p.x * s / 1.36,
        )
    }
}

fn point(c: &Camera, s: &Sample, dt: f64, p: DVec3, v: DVec3) -> Option<Value> {
    let pos = c.rest + c.axes * p;
    if pos.z <= DIAMETER || !pos.is_finite() || !v.is_finite() {
        return None;
    }
    let err = (DVec2::new(c.focal, c.fy) * (s.ray - pos.truncate() / pos.z)).length();
    let [speed, elevation, direction] = metrics(v);
    Some(
        json!({"relative_to_impact_s":dt,"position_m":p.to_array(),"velocity_mps":v.to_array(),
        "speed_mph":speed,"vertical_angle_deg":elevation,"horizontal_angle_deg":direction,
        "reprojection_error_px":err,"detection_score":s.w}),
    )
}

/// Recover only the club approach given a separate estimate of contact time
/// relative to the trigger. A ball can change direction just after contact,
/// invalidating the single flight model even with a well observed approach.
pub fn trace_approach(
    camera: &Value,
    address: [f64; 3],
    club: &[[f64; 5]],
    impact_s: f64,
) -> Option<Value> {
    if !(-0.026..=0.026).contains(&impact_s) {
        return None;
    }
    let c = Camera::parse(camera, address)?;
    let model = Club::approach(&c, club, impact_s);
    Some(approach_rows(&c, &model.data, model.estimate()?, impact_s))
}

fn approach_rows(c: &Camera, samples: &[Sample], arc: ArcFit, impact_s: f64) -> Value {
    let frames: Vec<_> = samples
        .iter()
        .filter_map(|s| {
            let lag = -s.t;
            let p = Club::position(arc.p, lag, arc.accel);
            let mut row = point(c, s, s.t, p, arc.velocity(lag))?;
            let ray = s.ray.extend(1.).normalize();
            let residual = (c.rest + c.axes * p).cross(ray).length();
            row["row_time_s"] = json!(s.t + impact_s);
            row["ray_error_m"] = json!(residual);
            row["inlier"] = json!(residual < 0.075);
            Some(row)
        })
        .collect();
    let [speed, attack, path] = metrics(arc.velocity(0.));
    json!({"model":"regularized_downswing_arc","radius_prior_m":1.36,"inliers":arc.count,
        "velocity_at_impact_mps":arc.velocity(0.).to_array(),
        "speed_mph":speed,"attack_deg":attack,"club_path_deg":path,"frames":frames})
}

/// Independent of launch corrections. Report raw fit support and time-resolved
/// direction. The approximate club arc has no constraint on face orientation.
pub fn trace(camera: &Value, address: [f64; 3], ball: &[[f64; 5]], club: &[[f64; 5]]) -> Value {
    let Some(r) = reconstruct(camera, address, ball, club) else {
        return json!({"status":"no_geometry","ball":null,"club":null});
    };
    let c = &r.camera;
    let f = &r.flight;
    let a = acceleration(f.v);
    let post: Vec<_> = r
        .moving
        .iter()
        .filter_map(|s| {
            let dt = s.t - f.time;
            if dt < 0.0002 {
                return None;
            }
            let mut row = point(c, s, dt, dt * (f.v + 0.5 * dt * a), f.v + dt * a)?;
            row["row_time_s"] = json!(s.t);
            row["inlier"] = json!(row["reprojection_error_px"].as_f64()? < 7.5);
            Some(row)
        })
        .collect();
    let pre = r.arc.map(|arc| approach_rows(c, &r.approach, arc, f.time));
    let [mph, el, az] = metrics(f.v);
    json!({"status":"reconstructed","axes":["forward","right","up"],"origin":"resting ball center",
        "time_origin":"window trigger","impact_s":f.time,
        "ball":{"model":"short_flight_nominal_lift_drag_gravity","inliers":f.count,"span_s":f.span,
            "rms_px":f.residual,"velocity_at_launch_mps":f.v.to_array(),"speed_mph":mph,
            "launch_angle_deg":el,"launch_direction_deg":az,"frames":post},
        "club":pre})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tangent_is_in_forward_time_and_signed() {
        let arc = ArcFit {
            p: DVec4::new(42., -3., -4., 0.011),
            accel: -0.4,
            count: 5,
        };
        for t in [0., 0.005, 0.025] {
            let x = |lag| Club::position(arc.p, lag, arc.accel);
            let numerical = (x(t - 1e-6) - x(t + 1e-6)) / 2e-6;
            assert!(numerical.distance(arc.velocity(t)) < 1e-6);
        }
        let [_, attack, path] = metrics(arc.velocity(0.));
        assert!(attack < 0. && path < 0.);
    }

    #[test]
    fn empty_is_not_zero_speed() {
        let j = trace(&Value::Null, [0.; 3], &[], &[]);
        assert_eq!(j["status"], "no_geometry");
        assert!(j["ball"].is_null() && j["club"].is_null());
    }
}
