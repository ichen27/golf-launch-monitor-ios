//! Archived room-only comparison. The camera metadata and retargeted body
//! samples exclude original pixels, identity and manual annotations.
use super::*;
use crate::venue::{
    omni_stage::{
        mocap, pilot,
        scenes::{self, Options, SceneSwing},
    },
    variants::grip::legacy::wrist_targets,
};
fn sample(swing: &SceneSwing, t: f64) -> Result<Value> {
    let mut pose = pilot::pose_data(swing.pose(t));
    pose["seconds"] = json!(t);
    pose["socket"] = json!((V::from_slice(&swing.motion(t)[6..]) + swing.base.lift).to_array());
    let mut body = swing.body(t).map_err(error)?;
    pose["elbows"] = json!([
        body.joints["leftElbow"].to_array(),
        body.joints["rightElbow"].to_array()
    ]);
    body.joints.remove("club");
    body.joints.remove("grip");
    pose["body"] = body.metadata();
    Ok(pose)
}
fn prescription(device: &Value) -> Result<([f64; 16], f64)> {
    let offsets: [f64; 16] = parse(&device["timing"]["times_from_impact_s"])?;
    for (i, &t) in offsets.iter().enumerate() {
        if (t - (i as f64 - 6.) / 240.).abs() > 0.0005 {
            return Err("expected 16 frames near 240 fps centered at frame six".into());
        }
    }
    let phone = &device["phone"];
    let exposure = number(&phone["exposure_s"])?;
    if index(&phone["fps"])? != 240
        || index(&phone["samples"])? != 8
        || number(&phone["readout_s"])? != 0.
        || exposure <= 0.
        || exposure >= 1. / 240.
    {
        return Err("expected a matched 240 fps device profile".into());
    }
    Ok((offsets, exposure))
}
pub fn comparison(
    events: &[Value],
    arc: &Path,
    manifest: &Path,
    device: &Value,
    timing: Option<&Value>,
) -> Result<(Value, Value)> {
    let (offsets, exposure) = prescription(device)?;
    let mut row = scenes::assignments(events)
        .map_err(error)?
        .into_iter()
        .nth(71)
        .ok_or("missing comparison row")?;
    if row["split"] != "train" || row["club"] != "7i" {
        return Err("expected the screened 7-iron pilot row".into());
    }
    for (k, v) in [
        ("environment", "simulator"),
        ("ground", "mat"),
        ("ball", "orange"),
        ("lighting", "warm"),
    ] {
        row["scene"][k] = json!(v)
    }
    let event = events
        .iter()
        .find(|e| e["id"] == row["event"])
        .ok_or("missing training event")?;
    let opt = Options {
        samples: 8,
        fidelity: true,
        review: true,
        motion_profile: Some("measured"),
        fit_arms: true,
    };
    let (mut plan, _, swing) = scenes::prepare_scene(event, &row, arc, opt).map_err(error)?;
    if plan["lie"]["variant"] != "original" || plan["interaction"]["training_ok"] != true {
        return Err("expected a clear flat impact surface".into());
    }
    let mut swing =
        mocap::retarget(swing, mocap::load_track(manifest).map_err(error)?).map_err(error)?;
    if let Some(t) = timing {
        swing = mocap::match_timing(swing, t).map_err(error)?;
    }
    let camera = &device["camera"];
    let eye = vector(&camera["eye"])?;
    let entries = plan.as_object_mut().ok_or("missing scene plan")?;
    entries.remove("tailored");
    entries.remove("venue");
    for key in ["room", "scan", "smooth_grip", "review_only"] {
        plan[key] = json!(true)
    }
    plan["light"] = json!("warm");
    plan["camera"] = camera.clone();
    plan["phone"] = device["phone"].clone();
    plan["exposure"] = json!(exposure);
    plan["readout"] = json!(0.);
    for (k, v) in [
        ("distance", -eye.x),
        ("lateral", eye.y),
        ("height", eye.z),
        ("focal", number(&camera["focal"])?),
        ("exposure", exposure),
        ("readout", 0.),
    ] {
        plan["scene"]["camera"][k] = json!(v)
    }
    plan["scene"]["golfer"]["skin"] = json!([0.52, 0.28, 0.20]);
    let bins = crate::local::schedule(index(&camera["height"])?, exposure, 0., 8)?;
    let frames = offsets
        .into_iter()
        .map(|t| {
            bins.iter()
                .map(|b| sample(&swing, t + b.offset))
                .collect::<Result<Vec<_>>>()
        })
        .collect::<Result<Vec<_>>>()?;
    plan["frames"] = json!(frames);
    let ticks: Vec<_> = pair::ticks().collect();
    let poses = ticks
        .iter()
        .map(|&t| sample(&swing, (t as f64 - 432.) / 240.))
        .collect::<Result<Vec<_>>>()?;
    Ok((plan, json!({"camera":camera,"ticks":ticks,"poses":poses})))
}
pub fn inspections(plan: &Value, action: &Value) -> Result<[Value; 3]> {
    let ticks: Vec<usize> = parse(&action["ticks"])?;
    let poses = list(&action["poses"])?;
    let at = |t| -> Result<&Value> {
        ticks
            .iter()
            .position(|&k| k == t)
            .and_then(|i| poses.get(i))
            .ok_or_else(|| format!("missing key {t}"))
    };
    let view = |keys: &[usize], eye: V, look: V, focal: f64| -> Result<Value> {
        let mut cam = plan["camera"].clone();
        let front = unit(look - eye)?;
        let right = unit(V::Z.cross(front))?;
        cam["eye"] = json!(eye.to_array());
        cam["matrix"] = json!([right, front.cross(right), front].map(|v| v.to_array()));
        cam["focal"] = json!(focal);
        let poses = keys.iter().map(|&t| at(t)).collect::<Result<Vec<_>>>()?;
        Ok(json!({"camera":cam,"ticks":keys,"poses":poses}))
    };
    let [left, right] = wrist_targets(at(104)?, number(&plan["length"])?).map_err(error)?;
    let grip = (left + right) / 2.;
    Ok([
        view(&[104], grip + V::new(-0.31, 0.49, 0.075), grip, 1230.)?,
        view(&[104, 432], grip + V::new(0.3, 0.66, 0.02), grip, 1250.)?,
        view(
            &[104, 264, 336, 424, 432, 440, 448],
            V::new(-2.45, 0.24, 1.24),
            V::new(0., -0.45, 1.05),
            595.,
        )?,
    ])
}
pub fn archive(
    events: &Path,
    arc: &Path,
    manifest: &Path,
    device: &Path,
    output: &Path,
    timing: Option<(&Path, &str)>,
) -> Result<()> {
    let timing = if let Some((file, shot)) = timing {
        let mut rows = read_csv(file)?.into_iter().filter(|r| r["shot"] == shot);
        let row = rows.next().ok_or("no matching shot")?;
        if rows.next().is_some() {
            return Err("expected one matching shot".into());
        }
        Some(row)
    } else {
        None
    };
    let events = crate::spin_evidence::dual::data::read_events(events)?;
    let (plan, action) = comparison(&events, arc, manifest, &read(device)?, timing.as_ref())?;
    let [grip, front, wide] = inspections(&plan, &action)?;
    let native = crate::venue::omni_stage::lens::native_capture(&plan).map_err(error)?;
    pair::publish(output, |folder| {
        for (name, payload) in [
            ("shot", plan),
            ("native", native),
            ("swing", action),
            ("grip", grip),
            ("front", front),
            ("wide", wide),
        ] {
            fs::write(
                folder.join(format!("{name}.json")),
                serde_json::to_vec(&payload).map_err(error)?,
            )
            .map_err(error)?;
        }
        Ok(())
    })
}
#[test]
fn only_checked_device_profiles() {
    let mut p = json!({"timing":{"times_from_impact_s":(-6..10).map(|i|i as f64/240.).collect::<Vec<_>>()},"phone":{"fps":240,"samples":8,"readout_s":0.,"exposure_s":0.0004}});
    assert!(prescription(&p).is_ok());
    p["timing"]["times_from_impact_s"][8] = json!(0.007);
    assert!(prescription(&p).is_err());
    p["timing"]["times_from_impact_s"][8] = json!(2. / 240.);
    p["phone"]["samples"] = json!(1);
    assert!(prescription(&p).is_err());
}
#[test]
#[ignore = "private matched device, Arc and screened mocap reference"]
fn archived_comparison() -> Result<()> {
    let (video, labels) = rig::pose::archive()?;
    let root = labels.with_file_name("dimple-omniverse-1217");
    let manifest = video
        .with_file_name("multisense-pilot-20261217")
        .join("manifest.csv");
    let arc = video
        .ancestors()
        .nth(3)
        .ok_or("missing Arc checkout")?
        .join("code/arc-lab");
    let events = crate::spin_evidence::dual::data::read_events(&root.join("scenes/events.jsonl"))?;
    let (plan, action) = comparison(
        &events,
        &arc,
        &manifest,
        &read(&root.join("rtx3/device/prescription.json"))?,
        None,
    )?;
    let package = root.join("rtx3/package");
    let expected = read(&package.join("swing.json"))?;
    assert_eq!(action["ticks"], expected["ticks"]);
    let views = inspections(&plan, &action)?;
    for (key, view) in ["grip", "front", "wide"].into_iter().zip(views) {
        let reference = read(&package.join(format!("{key}.json")))?;
        assert_eq!(view["ticks"], reference["ticks"]);
        assert!(
            vector(&view["camera"]["eye"])?.distance(vector(&reference["camera"]["eye"])?) < 1e-4
        );
    }
    let mut peak = 0f64;
    for (a, b) in list(&action["poses"])?
        .iter()
        .zip(list(&expected["poses"])?)
    {
        for field in ["socket", "head", "ball"] {
            peak = peak.max(vector(&a[field])?.distance(vector(&b[field])?));
        }
        for (k, p) in a["body"]["joints"].as_object().unwrap() {
            peak = peak.max(vector(p)?.distance(vector(&b["body"]["joints"][k])?));
        }
    }
    eprintln!("205 keys, max position difference {peak} m");
    assert!(peak < 0.001);
    Ok(())
}
