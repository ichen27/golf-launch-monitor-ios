//! Archive model of the shared iron striking a raised fairway. The lie,
//! compliance, cutting resistance and ejection fractions are modeling
//! assumptions and are independent of the prescribed swing.
use super::*;
use crate::impact::contact::random::Rng;
use std::f64::consts::PI;
pub mod course;
pub mod cut;
pub mod debris;
pub mod sole;
pub mod surface;
pub mod validation;

#[cfg(test)]
mod tests;

pub mod stage;

struct Options {
    rise: f64,
    kg: f64,
    reference: Option<[f64; 2]>,
    contact: Option<std::path::PathBuf>,
}

fn solve(checkout: &Path, scenes: &Path, args: &[String]) -> Result<Value> {
    let tmp = tempfile::tempdir()?;
    let out = tmp.path().join("arc.json");
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vision/arc_trajectory.mjs");
    let mut job = Command::new("node")
        .arg(engine)
        .arg(checkout)
        .arg(scenes.join("Rig/shot.json"))
        .args(args)
        .arg(&out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()?;
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        if let Some(status) = job.try_wait()? {
            if !status.success() {
                return Err("Arc Lab shot solver failed".into());
            }
            return Ok(read(&out)?);
        }
        if std::time::Instant::now() >= limit {
            let _ = job.kill();
            let _ = job.wait();
            return Err("Arc Lab shot solver timed out".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
fn shot(scenes: &Path, checkout: &Path, out: &Path, opt: Options) -> Result<Value> {
    if out.exists() {
        return Err("Choose a new export directory".into());
    }
    let source = rig::verify(&scenes.join("Rig"))?;
    if source["id"] != read(&scenes.join("venues.json"))?["rig_id"] {
        return Err("Source venues do not match the rig".into());
    }
    let delivery = delivery::read_delivery(scenes)?;
    let temp = tempfile::tempdir()?;
    let request = temp.path().join("delivery.json");
    write(&request, &delivery)?;
    let mut params = vec![
        "--delivery".to_string(),
        request.to_str().ok_or("invalid request path")?.to_owned(),
    ];
    if let Some(contact) = opt.contact {
        params.extend([
            "--contact".to_owned(),
            contact.to_str().ok_or("invalid contact path")?.to_owned(),
        ]);
    }
    let mut level = solve(checkout, scenes, &params)?;
    let arc = course::on_course(&level, checkout)?;
    let mut report = stage::build(scenes, &arc, out, opt.rise, opt.kg)?;
    let mut manifest = read(&out.join("venues.json"))?;
    let mut mat = json!({});
    for name in ["Range", "Bay", "Home"] {
        let src = scenes.join(name);
        if !src.join("Views.usda").is_file() {
            continue;
        }
        let site = out.join(name);
        rig::copy_tree(&src, &site)?;
        mat[name] = response::write_swing(
            &out.join("Rig/animated/Iron.usdc"),
            &site.join("Swing.usdc"),
            &level,
            opt.kg,
            0.,
            0.004,
            None,
        )?;
        stage::Trajectory::from_layer(&site, &level)?.bake(&site, false)?;
        manifest["venues"]
            .as_array_mut()
            .ok_or("missing venue list")?
            .push(json!(name));
    }
    manifest["course_only_cameras"] = json!(["detail", "follow"]);
    manifest["level_reference"] = json!("level.json");
    level["mat_response"] = mat;
    write(&out.join("level.json"), &level)?;
    if let Some(reference) = opt.reference {
        let control = solve(checkout, scenes, &reference.map(|x| x.to_string()))?;
        let on_course = course::on_course(&control, checkout)?;
        write(
            &out.join("reference.json"),
            &json!({"level":control,"course":on_course}),
        )?;
        manifest["supplied_launch_control"] = json!("reference.json");
    }
    fs::write(
        out.join("venues.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    report["launch"] = arc["launch"].clone();
    report["level"] = level["summary"].clone();
    report["course"] = arc["summary"].clone();
    Ok(report)
}
pub fn run(command: &str, args: &[String]) -> Result<()> {
    let [scenes, source, out, flags @ ..] = args else {
        return Err(format!(
            "usage: lead {command} SCENES {} OUT [--rise-mm MM] [--body-kg KG]",
            if command == "shot-physics" {
                "ARC_LAB"
            } else {
                "ARC_JSON"
            }
        )
        .into());
    };
    let mut opt = Options {
        rise: 0.010,
        kg: 78.,
        reference: None,
        contact: None,
    };
    let mut args = flags.iter();
    while let Some(key) = args.next() {
        let mut next = || {
            args.next()
                .ok_or_else(|| format!("missing value for {key}"))
        };
        match key.as_str() {
            "--rise-mm" => opt.rise = next()?.parse::<f64>()? / 1000.,
            "--body-kg" => opt.kg = next()?.parse()?,
            "--reference-spin" if command == "shot-physics" => {
                opt.reference = Some([next()?.parse()?, next()?.parse()?])
            }
            "--contact" if command == "shot-physics" => {
                opt.contact = Some(Path::new(next()?).canonicalize()?)
            }
            _ => return Err(format!("unrecognized flag {key}").into()),
        }
    }
    let scenes = Path::new(scenes).canonicalize()?;
    let source = Path::new(source).canonicalize()?;
    let out = std::env::current_dir()?.join(out);
    if out.exists() || out.starts_with(&scenes) {
        return Err("Choose a new export directory outside the source scenes".into());
    }
    let report = match command {
        "divot-stage" => stage::build(&scenes, &read(&source)?, &out, opt.rise, opt.kg)?,
        "shot-physics" => shot(&scenes, &source, &out, opt)?,
        _ => return Err("unknown physics command".into()),
    };
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
