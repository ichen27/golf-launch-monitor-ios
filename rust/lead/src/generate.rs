//! Build stronger layers over immutable camera/venue templates. No new fit is performed.
use super::Result;
use glam::DVec3;
use lead::{
    camera::{self, number, xyz, SIGN},
    camera_main, flight, impact,
    motion::Motion,
    package,
    source::{self, Shot},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn checked(file: &Path, hash: &Value) -> Result<Vec<u8>> {
    let bytes = fs::read(file)?;
    if hash != &sha(&bytes) {
        return Err(format!("unexpected digest for {}", file.display()).into());
    }
    Ok(bytes)
}
pub fn string(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| "missing string".into())
}
fn write_json(file: PathBuf, data: &Value) -> Result<String> {
    let bytes = serde_json::to_vec(data)?;
    fs::write(file, &bytes)?;
    Ok(sha(&bytes))
}
struct Template {
    root: PathBuf,
    scene: Value,
    rig: String,
}
fn templates(
    pilot: &Path,
    package_dir: &Path,
    fit_hash: &Value,
) -> Result<BTreeMap<(String, String), Vec<Template>>> {
    let collection: Value = serde_json::from_slice(&fs::read(pilot.join("collection.json"))?)?;
    if collection["plan_sha256"] != package::PLAN_SHA256
        || collection["review_only"] != true
        || collection["model_sha256"] != *fit_hash
        || collection["package"]["release"] != "coupled-7i-1"
    {
        return Err("incompatible camera pilot".into());
    }
    package::verify(package_dir, &collection["package"])?;
    let mut out = BTreeMap::<_, Vec<Template>>::new();
    for item in collection["cases"].as_array().ok_or("missing scenes")? {
        let id = string(&item["id"])?;
        if !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err("bad template ID".into());
        }
        let root = pilot.join("scenes").join(id);
        let scene: Value =
            serde_json::from_slice(&checked(&root.join("scene.json"), &item["sha256"])?)?;
        if scene["hit"] != true || !matches!(scene["venue"].as_str(), Some("Range" | "Fairway")) {
            continue;
        }
        let head = string(&scene["head"])?;
        let motion = string(&scene["motion_id"])?;
        let split = string(&scene["split"])?;
        let family = if head == "pro241" { "s06_" } else { "s00_" };
        let suffix = motion.strip_prefix(family).ok_or("bad motion family")?;
        if scene["diagnostic"] != false
            || scene["clip_id"] != id
            || scene["model_sha256"] != *fit_hash
            || item["motion"] != motion
            || item["split"] != split
            || !matches!(
                (suffix, split),
                ("0" | "1", "train") | ("2", "dev") | ("3", "test")
            )
        {
            return Err("unexpected template group or fit".into());
        }
        let layer = String::from_utf8(checked(&root.join("scene.usda"), &scene["stage_sha256"])?)?;
        let variant = package_dir.join("Variants").join(format!("{motion}.usdc"));
        let path = package::relative(&root, &variant)?;
        if !layer.contains(&format!("@{path}@</Equipment>"))
            || !layer.contains(&format!("@{path}@</Golfer>"))
        {
            return Err("motion package is not the one referenced by pilot".into());
        }
        let usd = Command::new("usdcat").arg(variant).output()?;
        if !usd.status.success() {
            return Err(String::from_utf8_lossy(&usd.stderr).into_owned().into());
        }
        out.entry((head.to_owned(), split.to_owned()))
            .or_default()
            .push(Template {
                root,
                scene,
                rig: String::from_utf8(usd.stdout)?,
            });
    }
    Ok(out)
}

fn layer(path: &str, scene: &Value, motion: &Motion, trace: &Value, body: &str) -> Result<String> {
    let origin = xyz(&scene["club"]["tool_origin_usd_m"])?;
    let tee = number(&scene["conditions"]["tee_m"])?;
    let mut out = format!(
        r#"#usda 1.0
(
    startTimeCode = 310
    endTimeCode = 350
    framesPerSecond = 240
    timeCodesPerSecond = 240
    metersPerUnit = 1
    upAxis = "Z"
    subLayers = [@{path}@]
)
over "World" {{
"#
    );
    out.push_str(&camera_main::usd(&scene["camera"], origin)?);
    if tee > 0. {
        let tee_def = if scene["head"] == "pro241" {
            r#"def Cylinder "Tee""#
        } else {
            r#"over "Tee""#
        };
        let attrs = if scene["head"] == "pro241" {
            "\n            double radius = 0.003\n            uniform token[] xformOpOrder = [\"xformOp:translate\"]"
        } else {
            ""
        };
        writeln!(
            out,
            r#"    over "PropsClip" {{
        {tee_def} {{{attrs}
            double height = {tee}
            double3 xformOp:translate = ({}, {}, {})
        }}
    }}"#,
            origin.x,
            origin.y,
            origin.z + tee / 2.
        )?;
    }
    out.push_str("    over \"ShotBall\" {\n        double3 xformOp:translate.timeSamples = {\n");
    let mut ticks: Vec<_> = (-14..=26).map(f64::from).collect();
    for event in trace["events"].as_array().ok_or("missing events")? {
        let key = number(&event["time_s"])? * 240.;
        if key > 0. && key < 26. {
            ticks.push(key)
        }
    }
    ticks.sort_by(f64::total_cmp);
    ticks.dedup_by(|a, b| (*a - *b).abs() < 1e-10);
    for tick in ticks {
        let s = tick.max(0.) / 240.;
        let p = origin + SIGN * DVec3::from_array(flight::position(trace, s)?);
        writeln!(
            out,
            "            {}: ({}, {}, {}),",
            324. + tick,
            p.x,
            p.y,
            p.z
        )?;
    }
    writeln!(
        out,
        r#"        }}
    }}
    over "PlayerClip" {{
        {body}
        over "Equipment" {{
            uniform token[] xformOpOrder = ["xformOp:transform"]
            matrix4d xformOp:transform.timeSamples = {{"#
    )?;
    // Include the rolling row knots exactly as well as substeps and the t=0 pose.
    let mut times: Vec<_> = (-56..=104).map(|k| k as f64 / 4.).collect();
    for frame in scene["frames"].as_array().ok_or("missing labels")? {
        times.push(240. * number(&frame["club_row_s"])?);
    }
    times.sort_by(f64::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-10);
    for key in times {
        write!(out, "                {}: (", 324. + key)?;
        for (i, [x, y, z, w]) in motion.matrix(key / 240.).into_iter().enumerate() {
            // Remove the parent Rx(+90) from the world row-vector matrix.
            if i > 0 {
                out.push_str(", ")
            }
            write!(out, "({x}, {z}, {}, {w})", -y)?;
        }
        out.push_str("),\n");
    }
    out.push_str("            }\n        }\n    }\n}\n");
    Ok(out)
}

fn generate(
    template: &Template,
    shot: &Shot,
    fit: &Value,
    root: &Path,
    id: &str,
    raised: bool,
    variant: Variant<'_>,
) -> Result<Value> {
    let mut scene = template.scene.clone();
    let source = &template.scene["camera"];
    scene["camera"] = match variant {
        Variant::Setup(cam) => {
            scene["readout_s"] = cam["readout_s"].clone();
            scene["exposure_s"] = cam["exposure_s"].clone();
            cam.clone()
        }
        Variant::Near => camera_main::near(source)?,
        _ => camera_main::configure(source)?,
    };
    let head = string(&template.scene["head"])?;
    let d = shot.delivery.values();
    let launch = impact::predict(fit, head, d)?;
    if raised {
        scene["conditions"]["tee_m"] = json!(if head == "pro241" { 0.006 } else { 0.050 });
    } else if head != "pro241" {
        scene["conditions"]["tee_m"] = json!(0.04)
    }
    let trace = flight::simulate(fit, &scene, launch)?;
    let motion = Motion::new(&scene, d)?;
    let (body, gap) = motion.golfer_layer(&template.rig)?;
    let mut audit = motion.audit();
    audit["wrist_residual_max_m"] = json!(gap);
    let recovered: [f64; 7] = serde_json::from_value(audit["recovered_delivery"].clone())?;
    if recovered
        .into_iter()
        .zip(d)
        .any(|(a, b)| (a - b).abs() > 0.001)
        || number(&audit["contact_residual_mm"])? > 0.001
        || number(&audit["one_tick_velocity_error_mps"])? > 0.001
    {
        return Err("pose failed delivery reconstruction".into());
    }
    let flags = lead::motion::diagnostics(&audit, launch[1], gap)?;
    scene["schema"] = json!("dimple-lead-main-delivery-v1");
    scene["template_id"] = template.scene["clip_id"].clone();
    scene["clip_id"] = json!(id);
    scene["diagnostic"] = json!(!flags.is_empty());
    scene["audit"] = audit.clone();
    scene["diagnostic_reasons"] = json!(flags);
    scene["club"]["delivery"] = json!(shot.delivery);
    scene["club"]["separation_mph_deg_deg_rpm_deg"] = json!(launch);
    for k in ["contact_m", "face_normal_at_contact"] {
        scene["club"][k] = audit[k].clone()
    }
    camera::label(&mut scene, &motion, &trace)?;
    let dir = root.join("scenes").join(id);
    fs::create_dir(&dir)?;
    let base = package::relative(&dir, &template.root.join("scene.usda"))?;
    let usd = layer(&base, &scene, &motion, &trace, &body)?;
    fs::write(dir.join("scene.usda"), &usd)?;
    scene["stage_sha256"] = json!(sha(usd.as_bytes()));
    scene["trajectory_sha256"] = json!(write_json(dir.join("trajectory.json"), &trace)?);
    let scene_hash = write_json(dir.join("scene.json"), &scene)?;
    // Storm's instantaneous global shutter has a different clock from the rolling template.
    for k in ["phase", "readout_s", "exposure_s"] {
        scene[k] = json!(0.0)
    }
    camera::label(&mut scene, &motion, &trace)?;
    let global_hash = write_json(dir.join("instant.json"), &json!({"frames":scene["frames"]}))?;
    Ok(
        json!({"id":id,"split":shot.split,"head":head,"motion":scene["motion_id"],"source_group":shot.group,
       "fold":shot.fold,"sha256":scene_hash,"instant_sha256":global_hash,"diagnostic":!flags.is_empty(),"flags":flags}),
    )
}

#[derive(Clone, Copy, PartialEq)]
pub enum Variant<'a> {
    Setup(&'a Value),
    Standard,
    Raised,
    Near,
}

pub fn run(
    shots: &Path,
    folds: &Path,
    fit_dir: &Path,
    pilot: &Path,
    package_dir: &Path,
    root: &Path,
    variant: Variant<'_>,
) -> Result<()> {
    let receipt: Value = serde_json::from_slice(&fs::read(fit_dir.join("receipt.json"))?)?;
    let bytes = checked(&fit_dir.join("fit.json"), &receipt["fit_sha256"])?;
    let fit: Value = serde_json::from_slice(&bytes)?;
    if fit["schema"] != "dimple-lead-fit-v1" || fit["generation_only"] != true {
        return Err("expected a frozen generation fit".into());
    }
    let text = String::from_utf8(checked(shots, &receipt["shots_sha256"])?)?;
    let fold_bytes = fs::read(folds)?;
    let (shots, counts) = source::read(&text, &serde_json::from_slice(&fold_bytes)?)?;
    let historical = receipt["historical"] == true;
    // The pilot is a source of camera poses and swing rigs. For a native
    // refit pin those original assets separately from the new coefficients.
    let native = receipt["trainer"] == "lead-rust-v1";
    if native
        && (historical
            || fit["through"] != receipt["through"]
            || fit["choices"] != receipt["choices"])
    {
        return Err("inconsistent native training receipt".into());
    }
    let mut template_hash = receipt["fit_sha256"].clone();
    let original = sha(&fs::read(pilot.join("collection.json"))?) == lead::pilot::ORIGINAL;
    if historical && !original {
        return Err("historical replay requires the frozen pilot".into());
    }
    if original {
        template_hash = json!("c7372396aaf13ec0f7622cd799fed558d9b4f966d2d7320146a5a6d7ab51f802");
    } else {
        lead::pilot::Pilot::load(package_dir, fit_dir)?.verify_collection(pilot)?;
    }
    if historical {
        checked(
            folds,
            &json!("f352eeb42b5652b591315c6a088305d08e4aec9f93557c87c006aec21229489c"),
        )?;
    }
    let mut bank = templates(pilot, package_dir, &template_hash)?;
    if original && (historical || native) {
        for template in bank.values_mut().flatten() {
            template.scene["model_sha256"] = receipt["fit_sha256"].clone();
        }
    }
    fs::create_dir(root)?;
    fs::create_dir(root.join("scenes"))?;
    let mut cases = vec![];
    let mut rejects = vec![];
    for (n, shot) in shots.iter().enumerate() {
        if historical && shot.fold == -1 {
            continue;
        }
        let raised = variant == Variant::Raised || (historical && n % 4 >= 2);
        let mount = match variant {
            Variant::Setup(_) => "-setup",
            Variant::Near => "-near",
            _ => "",
        };
        for &head in shot.heads {
            let options = bank
                .get(&(head.to_owned(), shot.split.to_owned()))
                .ok_or("missing head/split camera")?;
            let template = &options[n % options.len()];
            let suffix = if raised { "-raised" } else { "" };
            let id = format!("{}-{head}-{n:05}{suffix}{mount}", shot.split);
            match generate(template, shot, &fit, root, &id, raised, variant) {
                Ok(row) => cases.push(row),
                Err(e) if e.downcast_ref::<std::io::Error>().is_some() => return Err(e),
                Err(e) => {
                    rejects.push(json!({"id":id,"head":head,"source_group":shot.group,
                        "split":shot.split,"reason":e.to_string()}));
                }
            }
        }
    }
    let mut summary = json!({"schema":camera_main::SET,"camera_profile":camera_main::PROFILE,"review_only":true,
        "historical":historical,"split_scope":if historical {"vision development only, physics through Dec 15, omit transfer dates"} else if native {"synthetic vision only, check the training receipt for the inclusive cutoff"} else {"synthetic vision only; the frozen generation model includes all historical dates"},
        "model_sha256":receipt["fit_sha256"],"shots_sha256":receipt["shots_sha256"],
        "folds_sha256":sha(&fold_bytes),"pilot_sha256":sha(&fs::read(pilot.join("collection.json"))?),
        "counts":counts,"cases":cases,"rejections":rejects});
    println!(
        "{} input rows selected, {} scenes, {} rejections",
        counts.selected,
        cases.len(),
        rejects.len()
    );
    if let Variant::Setup(cam) = variant {
        summary["mount"] = json!("main-setup");
        summary["setup_sha256"] = json!(sha(&serde_json::to_vec(cam)?));
    }
    if variant == Variant::Near {
        summary["mount"] = json!("main-near");
    }
    write_json(root.join("collection.json"), &summary)?;
    if cases.is_empty() {
        return Err("no generated scenes, inspect rejections".into());
    }
    Ok(())
}

// Assemble the same parameter layouts from the historical transfer freeze.
// The existing camera pilot supplies only USD assets and camera placements.
pub fn early(runs: &Path, fit_dir: &Path) -> Result<()> {
    let read = |file: &str, hash: &str| -> Result<Value> {
        Ok(serde_json::from_slice(&checked(
            &runs.join(file),
            &json!(hash),
        )?)?)
    };
    let response = read(
        "response-01/frozen.json",
        "5508ec1c11ec5f1bc5d83cb900269ecbf967afbec5916ca4b12007f605d8a288",
    )?;
    let models = read(
        "dec29-04/frozen.json",
        "0edf1806add5cdd45b191928de0d8aea3ed1ef4ad31fba399dfa14ee2c0e771f",
    )?;
    let mut fit = json!({"schema":"dimple-lead-fit-v1","generation_only":true,"flight":{"air":models["models"]["air"],"ground":models["models"]["ground"],"through":models["last_date"]}});
    for head in ["tsi3", "stealth_plus", "pro241"] {
        let r = &response[head];
        let iron = head == "pro241";
        let variant = if iron { "residual_load" } else { "combined" };
        fit["choices"][head] = json!(variant);
        fit["heads"][head] = json!({"variant":variant,"base":r["base"],"parameters":r["maps"][if iron {"load"} else {"combined"}]});
        if iron {
            fit["heads"][head]["spin"] = r["spin"].clone();
        }
    }
    fs::create_dir(fit_dir)?;
    let digest = write_json(fit_dir.join("fit.json"), &fit)?;
    write_json(
        fit_dir.join("receipt.json"),
        &json!({"fit_sha256":digest,"historical":true,
        "shots_sha256":"a51fa8723083877ae52fffaccd8d398e080110b0eb2cc2c054d0096b2ba0fa4a"}),
    )?;
    Ok(())
}
