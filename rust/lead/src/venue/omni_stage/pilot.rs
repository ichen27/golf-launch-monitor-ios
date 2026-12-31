//! Historic 16-frame, 240 Hz synthetic pilot. The transport plan is a
//! whitelist of camera and object poses. All delivery and flight labels are
//! retained separately on the local side of the render boundary.
use super::*;
use crate::{
    local::{accumulate, integrated, schedule},
    spin_evidence::dual::{
        capture::club_name,
        engine::{render::appearance, sensor, synthetic_profile},
        scene::{event_tee, Frame, Pose, Renderer, Swing},
        Camera,
    },
    venue::omni_render::{build_scene, plan_hash},
};
use serde_json::json;
pub const SEED: u32 = 17012;
pub const FPS: f64 = 240.;
pub const OFFSETS: std::ops::Range<i32> = -6..10;

#[derive(Debug, Clone, Copy)]
pub struct Settings<'a> {
    pub miss: bool,
    pub light: &'a str,
    pub exposure: f64,
    pub readout: f64,
    pub samples: usize,
}
impl Default for Settings<'_> {
    fn default() -> Self {
        Self {
            miss: false,
            light: "day",
            exposure: 0.001,
            readout: 0.0025,
            samples: 16,
        }
    }
}

pub fn pose_data(p: Pose) -> Value {
    json!({"ball":p.ball.to_array(),"spin":p.turn.transpose().to_cols_array_2d(),"head":p.head.to_array(),"face":p.face.transpose().to_cols_array_2d(),"shaft":p.shaft.to_array()})
}
pub fn pose_at(swing: &Swing, t: f64) -> Value {
    pose_data(swing.pose(t))
}
pub fn camera_data(c: &Camera) -> Value {
    json!({"width":c.width,"height":c.height,"matrix":c.matrix.transpose().to_cols_array_2d(),"eye":c.eye.to_array(),"focal":c.focal})
}
pub fn project(c: &Camera, t: f64, pose: impl Fn(f64) -> V) -> [f64; 3] {
    let mut p = c.project(pose(t));
    if c.readout != 0. {
        for _ in 0..5 {
            let row = ((p[1] + 0.5) / c.height as f64).clamp(0., 1.);
            p = c.project(pose(t + c.readout * (row - 0.5)))
        }
    }
    p
}
pub struct Pilot {
    pub plan: Value,
    pub labels: Value,
    pub camera: Camera,
    pub swing: Swing,
}
pub fn prepare(event: &Value, opt: Settings<'_>) -> Result<Pilot> {
    let Settings {
        miss,
        light,
        exposure,
        readout,
        samples,
    } = opt;
    if event["split"] != "train" || !matches!(light, "day" | "warm") {
        return Err("use a synthetic training event and day or warm light".into());
    }
    if !(exposure > 0.
        && exposure <= 1. / FPS
        && readout.abs() <= 1. / FPS
        && (1..=128).contains(&samples))
    {
        return Err("timing or sample count outside the 240 fps pilot range".into());
    }
    let club = club_name(text(&event["club"])?)?;
    let (default, length) = match club.as_str() {
        "Driver" => (0.035, 1.135),
        "7i" => (0., 1.008 - 0.013 * 7.),
        _ => return Err("pilot geometry supports Driver and 7 iron".into()),
    };
    let tee = event_tee(event)?.unwrap_or(default);
    let mut cal = synthetic_profile().calibration;
    cal["tee"] = json!(tee);
    cal["readout"] = json!(readout);
    let mut c = sensor(&cal)?;
    c.width /= 2;
    c.height /= 2;
    c.focal /= 2.;
    let swing = Swing::engine(event, SEED, tee, miss)?;
    let bins = schedule(c.height, exposure, readout, samples)?;
    if !miss && swing.last_time() < 9. / FPS + (readout.abs() + exposure) / 2. {
        return Err("engine path ends before the final exposure".into());
    }
    let mut frames = Vec::new();
    let mut labels = Vec::new();
    for frame in OFFSETS {
        let t = f64::from(frame) / FPS;
        frames.push(
            bins.iter()
                .map(|b| pose_at(&swing, t + b.offset))
                .collect::<Vec<_>>(),
        );
        let ball = project(&c, t, |at| swing.pose(at).ball);
        let club = project(&c, t, |at| swing.pose(at).head);
        labels.push(json!({"seconds":t,"ballXYDiameter":ball,"clubFaceOriginXY":&club[..2]}))
    }
    let plan = json!({"version":1,"camera":camera_data(&c),"club":club,"length":length,"tee":tee,"light":light,"fps":240,"readout":readout,"exposure":exposure,"samples":samples,"frames":frames});
    let labels = json!({"planHash":plan_hash(&plan).map_err(|e|e.to_string())?,"event":event["id"],"family":event.get("family").unwrap_or(&event["id"]),"split":"train","control":miss,"frames":labels,
        "delivery":(!miss).then_some(&event["delivery"]),"launch":(!miss).then_some(&event["launch"])});
    Ok(Pilot {
        plan,
        labels,
        camera: c,
        swing,
    })
}
fn bins(plan: &Value) -> Result<Vec<crate::local::Bin>> {
    let size = |v: &Value| {
        v.as_u64()
            .filter(|&i| i > 0 && i <= 16384)
            .map(|i| i as usize)
            .ok_or("invalid image size or sample count")
    };
    schedule(
        size(&plan["camera"]["height"])?,
        value(&plan["exposure"])?,
        value(&plan["readout"])?,
        size(&plan["samples"])?,
    )
}
/// Key the sharp samples at their actual subframe times, preserving an
/// independently specified composition range of 0..frame_count-1.
pub fn export_usd(plan: &Value, assets: &Path) -> Result<String> {
    let bins = bins(plan)?;
    let frames = plan["frames"]
        .as_array()
        .filter(|p| !p.is_empty())
        .ok_or("missing poses")?;
    let mut samples = Vec::new();
    for (i, row) in frames.iter().enumerate() {
        let poses = row
            .as_array()
            .filter(|v| v.len() == bins.len())
            .ok_or("incomplete pose samples")?;
        samples.extend(
            poses
                .iter()
                .zip(&bins)
                .map(|(p, b)| (i as f64 + b.offset * FPS, p.clone())),
        );
    }
    samples.sort_by(|a, b| a.0.total_cmp(&b.0));
    let source = build_scene(plan, assets, &samples).map_err(|e| e.to_string())?;
    Ok(source
        .replacen(
            &format!("startTimeCode = {}", samples[0].0),
            "startTimeCode = 0",
            1,
        )
        .replacen(
            &format!("endTimeCode = {}", samples.last().unwrap().0),
            &format!("endTimeCode = {}", frames.len() - 1),
            1,
        ))
}
/// Reference optical baseline only. A single sharp sample is taken by the
/// archived ray tracer. Integrate the row exposure exactly once on the CPU.
pub fn baseline(
    pilot: &Pilot,
    mut output: impl FnMut(usize, &[[u8; 3]]) -> Result<()>,
) -> Result<()> {
    let c = &pilot.camera;
    let sharp = Camera { readout: 0., ..*c };
    let renderer = Renderer::new(c.width, c.height, true)?;
    let (paint, _) = appearance(
        "white",
        text(&pilot.plan["light"])?,
        &mut Rng::new(u64::from(SEED)),
    )?;
    let frame = Frame {
        indoor: true,
        seed: SEED,
        samples: 1,
        exposure: 0.,
        marking: 4,
        shaft_length: value(&pilot.plan["length"])?,
        wood_scale: 1.,
        appearance: paint,
        ..Default::default()
    };
    let bins = bins(&pilot.plan)?;
    for (i, k) in OFFSETS.enumerate() {
        let mut total = vec![[0.; 3]; c.width * c.height];
        for b in &bins {
            let rgba = renderer.frame(&sharp, &pilot.swing, k as f64 / FPS + b.offset, frame)?;
            let rgb = rgba
                .into_iter()
                .map(|[r, g, b, _]| [r, g, b])
                .collect::<Vec<_>>();
            accumulate(&mut total, &rgb, &b.weights)?
        }
        let averaged = total.into_iter().map(integrated).collect::<Vec<_>>();
        output(i, &averaged)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn event() -> Value {
        serde_json::from_str(include_str!(
            "../../../../../examples/engine-video/event.jsonl"
        ))
        .unwrap()
    }
    #[test]
    fn local_identity_and_labels_never_enter_transport() -> Result<()> {
        let mut e = event();
        let opt = Settings {
            samples: 5,
            ..Default::default()
        };
        let a = prepare(&e, opt)?;
        e["id"] = json!("another");
        e["family"] = json!("private");
        e["notes"] = json!("never send");
        let b = prepare(&e, opt)?;
        assert_eq!(a.plan, b.plan);
        assert_eq!(a.labels["planHash"], plan_hash(&b.plan).unwrap());
        assert_eq!(b.labels["event"], "another");
        assert_eq!(b.labels["family"], "private");
        for key in ["launch", "delivery"] {
            assert_eq!(a.labels[key], e[key]);
        }
        for key in [
            "id", "event", "family", "notes", "split", "delivery", "launch", "path", "control",
        ] {
            assert!(!b.plan.to_string().contains(&format!("\"{key}\":")))
        }
        Ok(())
    }
    #[test]
    fn sensor_row_time_and_calibration() -> Result<()> {
        let p = prepare(&event(), Settings::default())?;
        let c = &p.camera;
        assert_eq!((c.width, c.height, c.focal), (960, 540, 680.));
        for panel in [&p.plan, &p.labels] {
            assert_eq!(panel["frames"].as_array().unwrap().len(), 16);
        }
        let first = &p.labels["frames"][0]["ballXYDiameter"];
        assert!((value(&first[0])? - 525.).abs() < 1e-7 && (value(&first[1])? - 333.).abs() < 1e-7);
        for (i, label) in p.labels["frames"].as_array().unwrap().iter().enumerate() {
            let t = (i as f64 - 6.) / 240.;
            assert_eq!(label["seconds"], t);
            for key in ["ballXYDiameter", "clubFaceOriginXY"] {
                let xy = &label[key];
                let dt = ((value(&xy[1])? + 0.5) / 540. - 0.5) * 0.0025;
                let pose = p.swing.pose(t + dt);
                let expected = c.project(if key == "ballXYDiameter" {
                    pose.ball
                } else {
                    pose.head
                });
                for (x, y) in xy.as_array().unwrap().iter().zip(expected) {
                    assert!((value(x)? - y).abs() < 1e-4)
                }
            }
        }
        Ok(())
    }
    #[test]
    fn both_grades_are_applied_at_shutter_samples() -> Result<()> {
        let mut e = event();
        e["path"] = json!([[0, 0, 0, 0, 50], [0.1, 5, -0.5, 0.9, 48]]);
        e["config"] = json!({"settings":{"grade":2,"crossGrade":-4}});
        let p = prepare(
            &e,
            Settings {
                readout: 0.,
                samples: 2,
                ..Default::default()
            },
        )?;
        for (i, row) in p.plan["frames"].as_array().unwrap().iter().enumerate() {
            for (j, offset) in [-0.00025, 0.00025].into_iter().enumerate() {
                let t = ((i as f64 - 6.) / FPS + offset).max(0.);
                let expected = V::Z * (0.035 + RADIUS) + V::new(5., -0.5, 1.02) * (t / 0.1);
                assert!(point(&row[j]["ball"])?.distance(expected) < 1e-9);
            }
        }
        Ok(())
    }
    #[test]
    fn practice_motion_leaves_ball_and_contact_labels_untouched() -> Result<()> {
        let mut e = event();
        e["club"] = json!("7 iron");
        let p = prepare(
            &e,
            Settings {
                miss: true,
                samples: 4,
                ..Default::default()
            },
        )?;
        assert!(
            p.labels["delivery"].is_null()
                && p.labels["launch"].is_null()
                && p.labels["control"] == true
        );
        let frames = p.plan["frames"].as_array().unwrap();
        let first = &frames[0][0];
        assert_ne!(first["head"], frames[15][3]["head"]);
        for q in frames.iter().flat_map(|r| r.as_array().unwrap()) {
            assert_eq!(q["ball"], json!([0., 0., RADIUS]));
            assert_eq!(q["spin"], first["spin"]);
        }
        Ok(())
    }
    #[test]
    fn invalid_inputs_stop_before_rendering() {
        let normal = Settings::default();
        for opt in [
            Settings {
                exposure: 0.,
                ..normal
            },
            Settings {
                readout: -0.005,
                ..normal
            },
            Settings {
                exposure: f64::NAN,
                ..normal
            },
            Settings {
                samples: 129,
                ..normal
            },
            Settings {
                samples: 2,
                ..normal
            },
            Settings {
                light: "unknown",
                ..normal
            },
        ] {
            assert!(prepare(&event(), opt).is_err());
        }
        for (key, change) in [
            ("split", json!("dev")),
            ("split", json!("test")),
            ("club", json!("5i")),
            ("path", json!(&event()["path"].as_array().unwrap()[..2])),
        ] {
            let mut e = event();
            e[key] = change;
            assert!(prepare(&e, normal).is_err());
        }
    }
}
