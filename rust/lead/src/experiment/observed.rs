//! Score projections after tracking with recorded camera and resting-ball setup.
//! Reopen the checked stage instead of trusting edits to an exported label.
use super::*;
use lead::score::Metric;

pub fn controls_report(out: &Path) -> Result<()> {
    let rows = lead::observations::truth::fixtures()?;
    println!("Strike controls {}", save(out, &rows)?);
    Ok(())
}

fn labels(root: &Path, case: &Value) -> Result<Value> {
    let dir = root.join("scenes").join(string(&case["id"])?);
    let scene: Value = serde_json::from_slice(&checked(&dir.join("scene.json"), &case["sha256"])?)?;
    let instant: Value = serde_json::from_slice(&checked(
        &dir.join("instant.json"),
        &case["instant_sha256"],
    )?)?;
    let stage = checked(&dir.join("scene.usda"), &scene["stage_sha256"])?;
    if scene["clip_id"] != case["id"]
        || scene["motion_id"] != case["motion"]
        || scene["diagnostic"] != case["diagnostic"]
        || scene["split"] != case["split"]
        || scene["head"] != case["head"]
    {
        return Err("scene identity or partition mismatch".into());
    }
    camera_main::require(&scene["camera"])?;
    Ok(lead::observations::truth::labels(
        &scene,
        &instant,
        std::str::from_utf8(&stage)?,
    )?)
}

pub fn export(root: &Path, out: &Path) -> Result<()> {
    let bytes = fs::read(root.join("collection.json"))?;
    let book: Value = serde_json::from_slice(&bytes)?;
    if book["schema"] != camera_main::SET
        || book["camera_profile"] != camera_main::PROFILE
        || book["historical"] != true
        || book["model_sha256"] != FIT
    {
        return Err("expected a historical Main set".into());
    }
    let cases = book["cases"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("empty set")?;
    check_groups(cases)?;
    fs::create_dir(out)?;
    let mut index = Vec::new();
    for case in cases {
        let data = labels(root, case)?;
        let file = format!("{}.json", string(&case["id"])?);
        let digest = save(&out.join(&file), &data)?;
        index.push(json!({"file":file,"sha256":digest,"case":case}));
    }
    let digest = save(
        &out.join("index.json"),
        &json!({"schema":"lead-main-projections-v1",
        "collection_sha256":sha(&bytes),"synthetic_only":true,
        "coordinates":"instantaneous stage camera before any sensor warp",
        "cases":index}),
    )?;
    println!("{} projected clips {digest}", cases.len());
    Ok(())
}

// Image shaft direction is an unoriented line. Truth is clockwise from
// image +x. The observed lean is clockwise from up.
fn shaft_error(lean: f64, angle: f64) -> f64 {
    (lean - angle).rem_euclid(180.) - 90.
}

#[derive(Default)]
struct Frames {
    center: Metric,
    diameter: Metric,
    shaft: Metric,
}
fn at(rows: &Value, i: usize) -> Option<&Value> {
    rows["frames"]
        .as_array()?
        .iter()
        .find(|r| r["frame_index"] == i)
}
impl Frames {
    fn update(&mut self, target: &Value, truth: &Value, image: &Value, i: usize) -> Result<()> {
        let tick = target["tick"]
            .as_i64()
            .filter(|t| (-12..=24).contains(t))
            .ok_or("invalid clock")?;
        let pose = &truth["frames"][(tick + 12) as usize];
        if pose["tick"] != tick
            || pose["ball_px"] != target["ball_px"]
            || pose["club_px"] != target["club_px"]
        {
            return Err("incompatible target projection".into());
        }
        if target["ball_target"] == true {
            let hit = at(&image["ball"], i).filter(|r| r["accepted"] == true);
            let [x, y, d]: [f64; 3] = serde_json::from_value(pose["ball_px"].clone())?;
            let err = hit.and_then(|r| {
                Some((r["center_px"][0].as_f64()? - x).hypot(r["center_px"][1].as_f64()? - y))
            });
            self.center.add(err, Some(0.));
            self.diameter
                .add(hit.and_then(|r| r["minor_px"].as_f64()), Some(d));
        }
        if target["club_target"] == true {
            let a = pose["shaft_angle_deg"].as_f64();
            let lean =
                at(&image["club"], i).and_then(|r| r["shaft"]["lean_from_image_up_deg"].as_f64());
            self.shaft
                .add(lean.zip(a).map(|(l, v)| shaft_error(l, v)), a.map(|_| 0.));
        }
        Ok(())
    }
}

// Counterfactual diagnostic after predictions have been saved in memory.
// Only replace the club pixels. Keep the same selected rows, confidence,
// ball detections, time base, calibration, solver and priors.
#[derive(Default)]
struct Control {
    attack: Metric,
    path: Metric,
    speed: Metric,
}
impl Control {
    fn add(&mut self, motion: Option<[f64; 3]>, goal: Delivery) {
        self.attack.add(motion.map(|x| x[1]), Some(goal.attack_deg));
        self.path.add(motion.map(|x| x[2]), Some(goal.path_deg));
        self.speed.add(motion.map(|x| x[0]), Some(goal.club_mph));
    }
    fn report(&self) -> Value {
        json!({"attack_deg":self.attack.report(None),"path_deg":self.path.report(None),"club_mph":self.speed.report(None)})
    }
}

fn controls(
    w: &field::Window,
    targets: &[Value],
    truth: &Value,
    p: &Value,
    stats: &mut [Control; 3],
) -> Result<()> {
    let ball: Vec<[f64; 5]> = serde_json::from_value(p["ball_track"].clone())?;
    let club: Vec<[f64; 5]> = serde_json::from_value(p["club_track"].clone())?;
    let mut tracks: [Vec<[f64; 5]>; 3] = Default::default();
    for row in club {
        let i = w
            .times
            .iter()
            .position(|&t| t == row[0])
            .ok_or("club time missing")?;
        if targets[i]["club_target"] != true {
            continue;
        }
        let tick = targets[i]["tick"]
            .as_i64()
            .filter(|t| (-12..=24).contains(t))
            .ok_or("unknown tick")?;
        let marks = &truth["frames"][(tick + 12) as usize]["landmarks"];
        if marks["reference"]["in_frame"] != true
            || marks["strike_material_point"]["in_frame"] != true
        {
            continue;
        }
        tracks[0].push(row);
        for (track, key) in tracks[1..]
            .iter_mut()
            .zip(["reference", "strike_material_point"])
        {
            let [x, y]: [f64; 2] = serde_json::from_value(marks[key]["px"].clone())?;
            track.push([row[0], x, y, row[3], row[4]]);
        }
    }
    let fitted = tracks.map(|c| lead::solve::solve(&w.camera, w.address, &ball, &c).delivery);
    // Compare the intersection. One failed solve removes this clip from all
    // three paired metrics, while the label count still includes every clip.
    let pass = fitted.iter().all(Option::is_some);
    for (s, v) in stats.iter_mut().zip(fitted) {
        s.add(
            v.filter(|_| pass),
            serde_json::from_value(truth["impact"]["delivery"].clone())?,
        );
    }
    Ok(())
}

pub fn dev(model: &Path, root: &Path, out: &Path) -> Result<()> {
    let (weights, digest) = load_main(model)?;
    let receipt = json_file(&model.join("training.json"))?;
    let run = Collection::load(root, None)?;
    check_groups(run.cases())?;
    if !matches!(
        run.book["mount"].as_str().unwrap_or("main"),
        "main" | "main-near"
    ) || (weights.collection != run.hash
        && !receipt["inputs"]
            .as_array()
            .is_some_and(|r| r.iter().any(|x| x["collection"] == run.hash)))
    {
        return Err("require unwarped Main input to this freeze".into());
    }
    let limit = run.audit["per_group_limit"]
        .as_u64()
        .ok_or("missing capture limit")?;
    let selected = crate::capture::selected(&run.scenes, &run.book, limit.try_into()?)?;
    let listed = run.audit["clips"].as_array().unwrap();
    if selected.len() != listed.len()
        || !selected
            .iter()
            .zip(listed)
            .all(|(c, item)| c["id"] == item["id"] && c["split"] == item["split"])
    {
        return Err("incomplete or reordered capture audit".into());
    }
    let mut stats = Frames::default();
    let mut control: [Control; 3] = Default::default();
    let mut records = BTreeMap::new();
    let mut impact = BTreeMap::<&str, Metric>::new();
    for (n, c) in selected.into_iter().enumerate() {
        let id = string(&c["id"])?;
        if c["split"] != "dev" {
            continue;
        }
        let dir = run.captures.join("clips").join(id);
        checked(&dir.join("manifest.json"), &receipt["manifest_hashes"][id])?;
        let clip = run.clip(&dir, c, n, 0.)?;
        let w = field::Window {
            mode: "synthetic".into(),
            frames: clip.pixels,
            times: clip.times,
            address: clip.address,
            camera: clip.cam,
            trigger_s: 0.,
            trigger_confidence: 1.,
        };
        let p = predict(&weights, &w)?;
        let data = labels(&run.scenes, c)?;
        let obs = &p["observations"];
        for (i, t) in clip.labels.iter().enumerate() {
            stats.update(t, &data, &obs["image"], i)?;
        }
        for key in ["attack_deg", "path_deg", "club_mph"] {
            impact.entry(key).or_default().add(
                obs["estimates"][key].as_f64(),
                data["impact"]["delivery"][key].as_f64(),
            );
        }
        for (key, target) in [
            ("launch_deg", "launch_deg"),
            ("direction_deg", "direction_deg"),
            ("ball_mph", "speed_mph"),
        ] {
            impact.entry(key).or_default().add(
                obs["estimates"][key].as_f64(),
                data["impact"]["simulated_separation"][target].as_f64(),
            );
        }
        controls(&w, &clip.labels, &data, &p, &mut control)?;
        records.insert(id, p);
    }
    let dev_count = run
        .cases()
        .iter()
        .filter(|c| {
            c["split"] == "dev" && receipt["manifest_hashes"][c["id"].as_str().unwrap()].is_string()
        })
        .count();
    if records.is_empty() || records.len() != dev_count {
        return Err("incomplete dev".into());
    }
    let outputs = impact
        .into_iter()
        .map(|(k, m)| (k, m.report(None)))
        .collect::<BTreeMap<_, _>>();
    let report = json!({"schema":"lead-main-observation-dev-v1","collection_sha256":run.hash,"weights_sha256":digest,
        "scope":"Storm model-selection dev set with known camera and resting ball. Ball and club targets define eligibility. Shaft visibility unknown.",
        "ball_center_distance_px":stats.center.report(None),"minor_minus_diameter_px":stats.diameter.report(None),
        "shaft_line_deg":stats.shaft.report(None),"motion":outputs,
        "geometry_control":{"scope":"Paired geometry only. Same club detections on eligible frames with both landmarks in frame. Preserve ball detections. Exact projections are diagnostic substitutions only.",
            "detected":control[0].report(),"projected_reference":control[1].report(),"projected_strike":control[2].report()},"predictions":records});
    println!(
        "{} development clips {}",
        records.len(),
        save(out, &report)?
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cropped_frame_matches_tick_and_includes_missing_contours() {
        let mut s = Frames::default();
        let target =
            json!({"tick":-11,"ball_px":[5.,10.,22.],"ball_target":true,"club_target":true});
        let truth =
            json!({"frames":[null,{"tick":-11,"ball_px":[5.,10.,22.],"shaft_angle_deg":-70.}]});
        let image = json!({"ball":{"frames":[{"frame_index":0,"accepted":true,"center_px":[8.,14.],"minor_px":20.}]},"club":{"frames":[{"frame_index":0,"shaft":{"lean_from_image_up_deg":19.}}]}});
        s.update(&target, &truth, &image, 0).unwrap();
        s.update(&target, &truth, &Value::Null, 0).unwrap();
        assert_eq!(s.center.report(None)["mae"], 5.);
        assert_eq!(s.center.report(None)["labels"], 2);
        assert_eq!(s.center.report(None)["n"], 1);
        assert_eq!(s.diameter.report(None)["bias"], -2.);
        assert_eq!(s.shaft.report(None)["bias"], -1.);
        assert!(s.update(&target, &Value::Null, &image, 0).is_err());
    }
    #[test]
    fn shaft_conventions() {
        assert_eq!(shaft_error(0., -90.), 0.);
        assert_eq!(shaft_error(15., 105.), 0.);
        assert_eq!(shaft_error(-89., -1.), 2.);
        assert_eq!(shaft_error(89., -179.), -2.);
    }
}
