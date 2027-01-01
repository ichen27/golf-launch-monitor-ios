//! Offline Lead face-plane diagnostic. The forecast only accepts the
//! reviewed Main recording and image tracks. Only score reads references.
mod face;
pub mod score;
mod timing;
use super::{camera_main, field, fs, json, save, sha, Path, Result, Value};
use glam::DVec2 as P;
use lead::{camera::Camera, field::Window};
use serde::Deserialize;

type Track = Vec<Option<[f64; 2]>>;
#[derive(Deserialize)]
pub(super) struct Input {
    address_px: [f64; 3],
    frame_times_s: Vec<f64>,
    pub(super) club_px: Track,
    pub(super) ball_px: Track,
    before_club_px: Track,
    before_ball_px: Track,
}
impl Input {
    pub(super) fn validate(&self, w: &Window) -> Result<()> {
        let tracks = [
            &self.club_px,
            &self.ball_px,
            &self.before_club_px,
            &self.before_ball_px,
        ];
        if self.frame_times_s != w.times
            || self.address_px != w.address
            || w.times.len() != 37
            || w.times[12] != 0.
            || w.frames.len() != 37 * super::AREA
            || w.times.windows(2).any(|v| v[1] <= v[0])
            || !(12.0..=80.).contains(&w.address[2])
            || tracks.iter().any(|track| {
                track.len() != 37
                    || track.iter().flatten().any(|[x, y]| {
                        !(0.0..camera_main::WIDTH as f64).contains(x)
                            || !(0.0..camera_main::HEIGHT as f64).contains(y)
                    })
            })
        {
            return Err("expected synchronized Main tracks in native pixels".into());
        }
        Ok(())
    }
}

fn predict(w: &Window, cam: &Camera, head: &Track, ball: &Track) -> Value {
    let Some(event) = timing::locate(w, head, ball) else {
        return json!({"estimate_mm":null,"time_ms":null,"status":"no_supported_intercept"});
    };
    let mut out = json!({"estimate_mm":null,"time_ms":event.time*1000.,"status":"no_supported_rim",
        "address_radius_px":w.address[2]/2.,"moving_ball":event.radii});
    if let Some((point, geometry)) = face::estimate(w, cam, &event, head, ball) {
        out["estimate_mm"] = json!(point.to_array());
        out["geometry"] = geometry;
        out["status"] = json!("conditional_estimate");
    }
    out
}

pub fn run(root: &Path, tracks: &Path, out: &Path) -> Result<()> {
    let bytes = fs::read(tracks)?;
    let input: Value = serde_json::from_slice(&bytes)?;
    let ids = field::main_ids(root)?;
    if input["schema"] != "lead-impact-replay-v2"
        || input["camera_profile"] != camera_main::PROFILE
        || input["marked_departure"] != true
        || input["shots"].as_object().map(|m| m.len()) != Some(ids.len())
    {
        return Err("expected complete reviewed Main impact-replay v2".into());
    }
    let mut shots = json!({});
    for id in &ids {
        let w = field::main_load(root, id)?
            .pop()
            .ok_or("missing Main window")?;
        let row: Input = serde_json::from_value(input["shots"][id].clone())?;
        row.validate(&w)?;
        let cam = Camera::new(&w.camera)?;
        let mut current = predict(&w, &cam, &row.club_px, &row.ball_px);
        let prior = predict(&w, &cam, &row.before_club_px, &row.before_ball_px);
        current["prior_track_mm"] = prior["estimate_mm"].clone();
        current["prior_track_status"] = prior["status"].clone();
        current["prior_track_time_ms"] = prior["time_ms"].clone();
        current["physical_surface"] = Value::Null;
        shots[id] = current;
    }
    let digest = save(
        out,
        &json!({
            "schema":"lead-contact-v1","tracks_sha256":sha(&bytes),"camera_profile":camera_main::PROFILE,
            "axes":["toe","high"],"marked_departure":true,"shots":shots,
            "limits":"Conditional on face contact. Estimated timing and projected template. Unknown surface and unmeasured sensor readout. Single reviewed take."
        }),
    )?;
    println!("{} swings, prediction digest {digest}", ids.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_bright_exposure_does_not_make_a_face_track() {
        let camera = json!({
            "view":"lead","lens":"main","landscape":true,"profile":camera_main::PROFILE,
            "sensor_size":[1920,1080],"width":1920,"height":1080,"clock_hz":240,
            "horizontal_fov_deg":camera_main::MAIN_FOV,"focal":camera_main::main_focal(),
            "cx":959.5,"cy":539.5,"eye":[0.25,1.0,0.75],
            "matrix":[[1.,0.,0.],[0.,-0.6,0.8],[0.,-0.8,-0.6]]
        });
        let cam = Camera::new(&camera).unwrap();
        let address = cam.project([0.; 3]);
        let mut w = Window {
            address,
            camera,
            mode: "marked".into(),
            frames: vec![125; 37 * super::super::AREA],
            times: (0..37).map(|i| (i as f64 - 12.) / 240.).collect(),
            trigger_s: 0.,
            trigger_confidence: 1.,
        };
        let club = (0..37)
            .map(|i| Some([address[0] + (i as f64 - 12.) * 40., address[1]]))
            .collect::<Track>();
        let mut ball = vec![None; 37];
        ball[12] = Some([address[0] + 30., address[1] - 6.]);
        ball[13] = Some([address[0] + 90., address[1] - 18.]);
        let mut input = Input {
            address_px: address,
            frame_times_s: w.times.clone(),
            club_px: club.clone(),
            ball_px: ball.clone(),
            before_club_px: club.clone(),
            before_ball_px: ball.clone(),
        };
        input.validate(&w).unwrap();
        input.frame_times_s[11] += 0.0001;
        assert!(input.validate(&w).is_err());
        for y in 510..570 {
            let j = (11 * 1080 + y) * 1920 + address[0] as usize - 40;
            w.frames[j - 24..j + 24].fill(235);
        }
        let p = predict(&w, &cam, &club, &ball);
        assert_eq!(p["status"], "no_supported_rim");
        assert!(p["estimate_mm"].is_null());
    }
}
