//! Stage an impact window and keep its labels outside the rendering request.
use super::super::{contact, equipment::tee_height, lens, lie, motion, pilot, spec, M, V};
use super::{club_name, event_tee, json, text, value, Result, Value};
use crate::{
    local::schedule,
    spin_evidence::dual::{scene::Pose, Camera},
    venue::omni_render::{
        plan_hash,
        whole::{self, ease, Body, Motion, WholeSwing},
    },
};
use std::{collections::BTreeMap, path::Path};
pub struct SceneSwing {
    pub base: WholeSwing,
    pub events: BTreeMap<String, f64>,
    pub miss: bool,
    pub club: String,
    pub equipped: bool,
    pub delay: f64,
    pub drop: f64,
    address_z: f64,
    driver: Option<motion::Driver>,
    fit_arms: bool,
    pub(crate) transfer: Option<Box<super::super::mocap::Transfer>>,
    pub(crate) clock: Option<super::super::mocap::Clock>,
}
impl SceneSwing {
    pub fn source_time(&self, t: f64) -> f64 {
        if let Some(d) = &self.driver {
            return d.source_time(t);
        }
        t + self.delay * ease(-t, 0.045, 0.21 + self.delay)
    }
    pub fn motion(&self, t: f64) -> Motion {
        let t = self.clock.map_or(t, |clock| clock.at(t));
        if let Some(transfer) = &self.transfer {
            return transfer.motion(self, t);
        }
        self.source_motion(t)
    }
    pub(crate) fn source_motion(&self, t: f64) -> Motion {
        let u = self.source_time(t);
        let mut m = self.base.motion(u);
        if self.drop != 0. && u < -0.045 {
            let delta = self.drop * ease(m[2] - self.address_z, 0.05, 0.83) * ease(-u, 0.045, 0.19);
            for j in [2, 5, 8] {
                m[j] -= delta
            }
        }
        if self.equipped {
            let mut socket = V::from_slice(&m[6..]);
            if self.club.ends_with('H') {
                socket += V::from_slice(&m[15..]).cross(V::from_slice(&m[12..])) * 0.011;
                m[6..9].copy_from_slice(&socket.to_array())
            }
            let grip = socket + (self.base.grip_length - 0.1) * V::from_slice(&m[9..]);
            m[..3].copy_from_slice(&grip.to_array());
        }
        if self.miss {
            for j in [1, 4, 7] {
                m[j] -= 0.16
            }
        }
        if let Some(d) = &self.driver {
            d.adjust(t, &mut m, self.base.scale, self.base.lift)
        }
        m
    }
    pub fn pose(&self, t: f64) -> Pose {
        self.base
            .pose_from_motion(if self.miss { 0. } else { t }, self.motion(t))
    }
    pub fn body(&self, t: f64) -> Result<Body> {
        let t = self.clock.map_or(t, |clock| clock.at(t));
        if let Some(transfer) = &self.transfer {
            return transfer.body(self, t);
        }
        let s = &self.base;
        let mut b = whole::body(t, &self.source_motion(t), s.scale, s.chip, s.wood, s.lift);
        if let Some(d) = &self.driver {
            d.body(t, &mut b, s.scale)
        }
        if self.fit_arms {
            motion::fit_reach(&mut b, t, s.scale, s.chip)?
        }
        Ok(b)
    }
    pub fn sample(&self, t: f64, style: &Value) -> Result<Value> {
        let mut p = pilot::pose_data(self.pose(t));
        p["seconds"] = json!(t);
        p["golfer"] = whole::player::sample(&self.body(t)?, self.base.scale, style)?;
        if self.equipped {
            p["socket"] = json!((V::from_slice(&self.motion(t)[6..]) + self.base.lift).to_array())
        }
        Ok(p)
    }
    pub fn equip(&mut self) -> Result<Value> {
        let specification = spec(&self.club)?;
        self.base.grip_length = specification.shaft_span_m;
        self.equipped = true;
        Ok(serde_json::to_value(specification)?)
    }
    pub fn drive(&mut self, profile: &str) -> Result<()> {
        if self.club != "7i" || !self.equipped || self.driver.is_some() {
            return Err("body profiles require an equipped 7 iron".into());
        }
        self.delay = 0.;
        self.drop = 0.;
        let driver = motion::Driver::new(profile, |t| self.motion(t))?;
        for t in self.events.values_mut() {
            *t = motion::invert(*t, |q| driver.source_time(q))?
        }
        self.driver = Some(driver);
        Ok(())
    }
}
fn aim(eye: V, height: f64) -> M {
    let z = (V::new(0., -0.46, height) - eye).normalize();
    let x = V::Z.cross(z).normalize();
    M::from_cols(x, z.cross(x), z).transpose()
}
pub fn setup(event: &Value, row: &Value, arc: &Path) -> Result<(SceneSwing, Camera)> {
    let spec = &row["scene"];
    let club = club_name(text(&event["club"])?)?;
    if row["event"] != event["id"]
        || row["split"] != event["split"]
        || row["club"] != club
        || &row["family"] != event.get("family").unwrap_or(&event["id"])
    {
        return Err("scene and engine event mismatch".into());
    }
    let mut event = event.clone();
    if let Some(height) = event_tee(&event)? {
        if spec.get("tee_mm").is_none() || height != tee_height(&club, spec)? {
            return Err("scene and engine tee height mismatch".into());
        }
    } else if let Some(tee) = spec.get("tee_mm") {
        event["teeMM"] = tee.clone()
    }
    if let Some(item) = event["delivery"].get("club") {
        if club_name(text(item)?)? != club {
            return Err("scene and delivery club mismatch".into());
        }
    }
    let style = &spec["golfer"];
    let delay = value(&style["transition_delay"])?;
    let drop = value(&style["grip_drop"])?;
    if !(0.0..=0.22).contains(&delay)
        || !(0.0..=0.24).contains(&drop)
        || (club != "7i" && (delay != 0. || drop != 0.))
    {
        return Err("motion outside 7-iron experiment".into());
    }
    let lens = &spec["camera"];
    let eye = V::new(
        -value(&lens["distance"])?,
        value(&lens["lateral"])?,
        value(&lens["height"])?,
    );
    let cam = Camera {
        eye,
        matrix: aim(eye, 0.91),
        height: 540,
        width: 960,
        focal: value(&lens["focal"])?,
        readout: value(&lens["readout"])?,
    };
    let seed = u32::try_from(spec["seed"].as_u64().ok_or("missing seed")?)?;
    let miss = row["control"]
        .as_bool()
        .ok_or("control flag must be boolean")?;
    let base = WholeSwing::new(
        &event,
        arc,
        seed,
        value(&style["stature"])?,
        value(&style["tempo"])?,
    )?;
    let swing = SceneSwing {
        events: base.events.clone(),
        address_z: base.motion(-1.8)[2],
        base,
        miss,
        club,
        equipped: false,
        delay,
        drop,
        driver: None,
        clock: None,
        transfer: None,
        fit_arms: false,
    };
    Ok((swing, cam))
}
#[derive(Clone, Copy)]
pub struct Options<'a> {
    pub samples: usize,
    pub fidelity: bool,
    pub review: bool,
    pub motion_profile: Option<&'a str>,
    pub fit_arms: bool,
}
impl Default for Options<'_> {
    fn default() -> Self {
        Self {
            samples: 16,
            fidelity: false,
            review: false,
            motion_profile: None,
            fit_arms: false,
        }
    }
}
pub fn prepare_scene(
    event: &Value,
    row: &Value,
    arc: &Path,
    opt: Options<'_>,
) -> Result<(Value, Value, SceneSwing)> {
    let Options {
        samples,
        fidelity,
        review,
        motion_profile,
        fit_arms,
    } = opt;
    if !(1..=128).contains(&samples) {
        return Err("expected 1–128 subframes per frame".into());
    }
    if (review || motion_profile.is_some()) && !fidelity {
        return Err("review and motion profiles require fidelity".into());
    }
    if fit_arms && motion_profile.is_none() && !review {
        return Err("reach fit requires a 7-iron motion profile".into());
    }
    let mut row = row.clone();
    let profile = if review {
        lens::matched_profile(samples)
    } else {
        lens::fidelity_profile(samples)
    };
    if fidelity {
        let camera = row["scene"]["camera"]
            .as_object_mut()
            .ok_or("missing scene camera")?;
        for (key, name) in [
            ("focal", "focal_px"),
            ("exposure", "exposure_s"),
            ("readout", "readout_s"),
        ] {
            camera.insert(key.into(), profile[name].clone());
        }
    }
    let (mut swing, cam) = setup(event, &row, arc)?;
    let scene = &row["scene"];
    let exposure = value(&scene["camera"]["exposure"])?;
    let bins = schedule(cam.height, exposure, cam.readout, samples)?;
    let warm = matches!(text(&scene["lighting"])?, "low-sun" | "warm-led");
    let mut plan = json!({"version":1,"scene":scene,"club":row["club"],"length":swing.base.grip_length,"tee":swing.base.tee,
        "camera":pilot::camera_data(&cam),"light":if warm{"warm"}else{"day"},"fps":240,"readout":cam.readout,
        "exposure":exposure,"samples":samples});
    if fidelity {
        plan["equipment"] = swing.equip()?;
        plan["length"] = json!(swing.base.grip_length);
        if let Some(key) = motion_profile {
            swing.drive(key)?
        }
        let volume = plan["equipment"]["volume_cc"].as_f64();
        let pose = |t| {
            let p = swing.pose(t);
            (p.head, p.face)
        };
        if review {
            let (support, interaction) = lie::fit(&row, volume, pose)?;
            plan["lie"] = support;
            plan["interaction"] = interaction;
            plan["tailored"] = json!(true)
        } else {
            plan["interaction"] = contact::interaction(&row, volume, false, pose)?;
        }
        if fit_arms {
            plan["fit_reach"] = json!(true);
            swing.fit_arms = true
        }
        plan["motion_profile"] = json!(motion_profile);
        plan["scene"]["disturbance"] = plan["interaction"]["kind"].clone();
        plan["venue"] = json!("photographic-v1");
        plan["phone"] = profile;
    }
    let mut frames = Vec::new();
    let mut labels = Vec::new();
    for k in pilot::OFFSETS {
        let t = k as f64 / pilot::FPS;
        frames.push(
            bins.iter()
                .map(|b| swing.sample(t + b.offset, &scene["golfer"]))
                .collect::<Result<Vec<_>>>()?,
        );
        let ball = pilot::project(&cam, t, |q| swing.pose(q).ball);
        let face = pilot::project(&cam, t, |q| swing.pose(q).head);
        labels.push(json!({"seconds":t,"ballXYDiameter":ball,"clubFaceOriginXY":&face[..2]}));
    }
    plan["frames"] = Value::Array(frames.into_iter().map(Value::Array).collect());
    let answers = json!({"planHash":plan_hash(&plan)?,"event":row["event"],"family":row["family"],"split":row["split"],
        "control":swing.miss,"frames":labels,"delivery":if swing.miss{None}else{Some(&event["delivery"])},
        "launch":if swing.miss{None}else{Some(&event["launch"])}});
    Ok((plan, answers, swing))
}
fn wide_camera(plan: &Value) -> Result<Value> {
    let mut camera = plan["camera"].clone();
    let eye = V::from_array(serde_json::from_value(camera["eye"].clone())?);
    camera["matrix"] = json!(aim(eye, 1.10).transpose().to_cols_array_2d());
    Ok(camera)
}
/// Three seconds for visual inspection. Use the wider lens direction
/// independently of the labeled impact camera.
pub fn export_motion(plan: &Value, swing: &SceneSwing, path: &Path) -> Result<()> {
    let mut playback = plan.clone();
    playback["camera"] = wide_camera(plan)?;
    playback["rigid_playback"] = json!(plan["smooth_grip"] == true);
    let samples = (0..=720)
        .filter(|k| k % 4 == 0 || (420..=444).contains(k))
        .map(|k| {
            Ok((
                k as f64,
                swing.sample((k - 432) as f64 / pilot::FPS, &plan["scene"]["golfer"])?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let assets = path.parent().ok_or("missing motion directory")?;
    if path.exists() {
        return Err("expected new motion output".into());
    }
    let layer = crate::venue::omni_render::build_scene(&playback, assets, &samples)?;
    Ok(crate::video_club::export::save(path, &layer)?)
}
pub fn inspection_motion(plan: &Value, swing: &SceneSwing) -> Result<Value> {
    let camera = wide_camera(plan)?;
    let ticks = (80..416)
        .step_by(8)
        .chain(416..449)
        .chain((456..681).step_by(8))
        .collect::<Vec<_>>();
    let poses = ticks
        .iter()
        .map(|&k| swing.sample((k - 432) as f64 / pilot::FPS, &plan["scene"]["golfer"]))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"camera":camera,"ticks":ticks,"poses":poses}))
}
