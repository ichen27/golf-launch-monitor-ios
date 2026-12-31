//! Detached material overlays. The original Arc Lab engine owns collision,
//! flight and settling. The scene and every source recording remain read-only.
use super::{at, Room, BAY, FPS, HOME, HOME_WALL_CENTER, HOME_WALL_SIZE, IMPACT, R, SIGN, V};
use crate::{
    impact::evidence::parse,
    local::geometry::{numbers, prims, vector},
    pilot::tool::usdcat,
    venue::{
        check::preflight, flight_study::write, omni_stage::reference::linear,
        variants::turf::course, Stage, VENUES,
    },
    video_club::export::{relative, vec3},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
type Result<T> = dimple_ios_tools::Result<T>;
pub mod equipment;
mod scene;
pub mod session;
mod terrain;
#[cfg(test)]
mod tests;
pub mod trackman;
pub use scene::keys;
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| "expected finite scalar".into())
}
fn point(v: &Value) -> Result<V> {
    let p = V::from_array(serde_json::from_value(v.clone())?);
    if !p.is_finite() {
        return Err("expected finite point".into());
    }
    Ok(p)
}
fn read(path: &Path) -> Result<Value> {
    Ok(parse(&fs::read(path)?)?)
}
fn positions(shot: &Value) -> Result<Vec<V>> {
    shot["positions_m"]
        .as_array()
        .ok_or("missing trajectory")?
        .iter()
        .map(point)
        .collect()
}
fn event<'a>(shot: &'a Value, kind: &str) -> Result<&'a Value> {
    shot["events"]
        .as_array()
        .and_then(|a| a.iter().find(|e| e["kind"] == kind))
        .ok_or_else(|| format!("missing {kind} contact").into())
}
fn request(level: &Value, ball: &str) -> Result<Value> {
    let d = &level["delivery"];
    let field = |key: &str| number(&d[key]);
    Ok(
        json!({"fps":240,"ball":ball,"surface":"fairway","delivery":{"club":"7 Iron",
        "clubSpeed":field("club_speed_mps")?/0.44704,"attack":field("attack_deg")?,"path":field("path_deg")?,
        "face":field("face_deg")?,"dynamicLoft":field("dynamic_loft_deg")?,"side":field("toe_mm")?,"height":field("high_mm")?}}),
    )
}

pub fn read_calibration(path: &Path) -> Result<(Value, String)> {
    let raw = fs::read(path)?;
    Ok((parse(&raw)?, hash(&raw)))
}
fn calibration(request: &mut Value, aero: Option<&Path>, study: Option<&Path>) -> Result<Value> {
    let (key, kind, path) = match (aero, study) {
        (None, None) => return Ok(json!({"kind":"engine-default"})),
        (Some(p), None) => ("golfAero", "private-golf", p),
        (None, Some(p)) => ("golfStudy", "private-golf-study", p),
        _ => return Err("choose a golf study or a separate aerodynamic calibration".into()),
    };
    if request["ball"] != "golf" {
        return Err("a golf calibration cannot be used for foam".into());
    }
    let (profile, digest) = read_calibration(path)?;
    request[key] = profile;
    Ok(json!({"kind":kind,"sha256":digest}))
}
fn provenance(
    request: &Value,
    mut source: Value,
    properties: &Value,
    setup: &Value,
) -> Result<Value> {
    let Some(mut study) = request.get("golfStudy").cloned() else {
        return Ok(json!({"aero_source":source}));
    };
    if let Some(setups) = equipment::registry(&study)? {
        let selected = setup
            .as_str()
            .and_then(|id| setups.get(id))
            .ok_or("engine returned an unknown setup")?;
        if request.get("setupId").is_some_and(|id| id != setup)
            || selected["club"] != request["delivery"]["club"]
        {
            return Err("engine selected different equipment".into());
        }
        source["equipment"] = equipment::metadata(selected)?;
        study = selected.clone();
        study["impact"] = selected["head"].clone();
        study["ballProperties"] = selected["ball"].clone();
    }
    if let Some(ball) = study.get("ballProperties") {
        let active = &properties["ball"];
        for (name, wanted) in ball.as_object().ok_or("invalid ball properties")? {
            let observed = active["material"].get(name).or_else(|| active.get(name));
            if observed != Some(wanted)
                && !wanted
                    .as_f64()
                    .is_some_and(|x| observed.and_then(Value::as_f64) == Some(x))
            {
                return Err("engine ball differs from requested study properties".into());
            }
        }
    }
    let applied = [
        ("impact", properties["club"].get("rotation").is_some()),
        ("aero", study.get("aero").is_some()),
        (
            "tee",
            properties["ground"]["material"]
                .get("teeResponse")
                .is_some(),
        ),
        ("ballProperties", study.get("ballProperties").is_some()),
    ];
    let aero = if applied[1].1 {
        source.clone()
    } else {
        json!({"kind":"engine-default"})
    };
    source["requested_stages"] = json!(applied
        .iter()
        .filter_map(|(k, _)| study.get(k).map(|_| k))
        .collect::<Vec<_>>());
    source["stages"] = json!(applied
        .iter()
        .filter_map(|(k, v)| v.then_some(k))
        .collect::<Vec<_>>());
    source["tee_substitution"] = json!(applied[2].1);
    source["review_only"] = json!(true);
    Ok(json!({"aero_source":aero,"study_source":source}))
}

/// Keep private profiles off the command line. The two checked-in JS
/// entry points pin the engine's source digest and validate its response.
fn engine(arc: &Path, script: &str, payload: &Value, seconds: u64) -> Result<Value> {
    engine_request(arc, script, &serde_json::to_vec(payload)?, seconds)
}
fn engine_request(arc: &Path, script: &str, request: &[u8], seconds: u64) -> Result<Value> {
    let entry = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../vision")
        .join(script);
    let mut child = Command::new("node")
        .arg(entry)
        .arg(arc)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().ok_or("missing engine input")?;
    let mut output = child.stdout.take().ok_or("missing engine output")?;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    std::thread::scope(|scope| -> Result<Value> {
        let sender = scope.spawn(move || input.write_all(request));
        let reader = scope.spawn(move || {
            let mut bytes = Vec::new();
            output.read_to_end(&mut bytes).map(|_| bytes)
        });
        loop {
            if let Some(status) = child.try_wait()? {
                sender.join().map_err(|_| "engine input failed")??;
                let bytes = reader.join().map_err(|_| "engine reader failed")??;
                if !status.success() {
                    return Err("Arc Lab simulation failed".into());
                }
                return Ok(serde_json::from_slice(&bytes)?);
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Arc Lab simulation timed out".into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    })
}
fn simulate(arc: &Path, request: &Value) -> Result<Value> {
    let shot = engine(arc, "material_replay.mjs", request, 30)?;
    if shot["fps"] != 240 || shot["review_only"] != true {
        return Err("expected 240 Hz review output from Arc Lab".into());
    }
    Ok(shot)
}
/// Stage beside the requested directory so relative USD paths survive
/// publication. A failed readback must never look like a complete review.
fn publish<T>(dest: &Path, author: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    if fs::symlink_metadata(dest).is_ok() {
        return Err("expected a new review directory".into());
    }
    let parent = dest.parent().ok_or("missing output parent")?;
    let temp = tempfile::Builder::new()
        .prefix(".review-")
        .tempdir_in(parent)?;
    let report = author(temp.path())?;
    if fs::symlink_metadata(dest).is_ok() {
        return Err("review directory appeared while writing".into());
    }
    fs::rename(temp.path(), dest)?;
    Ok(report)
}
pub struct Profile<'a> {
    pub ball: &'a str,
    pub aero: Option<&'a Path>,
    pub study: Option<&'a Path>,
    pub setup_id: Option<&'a str>,
}
impl Default for Profile<'_> {
    fn default() -> Self {
        Self {
            ball: "golf",
            aero: None,
            study: None,
            setup_id: None,
        }
    }
}
pub fn export(release: &Path, arc: &Path, dest: &Path, profile: &Profile<'_>) -> Result<Value> {
    let release = release.canonicalize()?;
    let dest = destination(dest, &release)?;
    let receipt = preflight(&release)?;
    let mut req = request(&read(&release.join("level.json"))?, profile.ball)?;
    let calibration = calibration(&mut req, profile.aero, profile.study)?;
    if let Some(id) = profile.setup_id {
        if profile.study.is_none() {
            return Err("--setup-id requires --golf-study".into());
        }
        req["setupId"] = json!(id);
    }
    let level = simulate(arc, &req)?;
    let provenance = provenance(&req, calibration, &level["properties"], &level["setupId"])?;
    let radius = number(&level["properties"]["ball"]["radiusM"])?;
    let mut report = json!({"review_only":true,"source":receipt,"engine":level["engine"],"source_sha256":level["source_sha256"],
        "ball":profile.ball,"fps":240,"impact":IMPACT,"delivery":req["delivery"],"venues":{}});
    report
        .as_object_mut()
        .unwrap()
        .extend(provenance.as_object().unwrap().clone());
    publish(&dest, |out| {
        for venue in VENUES {
            let indoor = matches!(venue, "Home" | "Bay");
            if indoor && profile.study.is_some() {
                continue;
            }
            let source = release.join(venue).join("Views.usda");
            let stage = Stage::open(&release, venue)?;
            let origin = stage.origin + V::Z * (radius - R);
            let shot = if indoor {
                terrain::indoor(&source, venue, origin, radius, &level, &req, arc)?
            } else {
                terrain::outdoor(&stage, origin, &level, &req, arc)?
            };
            let verified = scene::overlay(
                &source,
                &out.join(format!("{venue}.usda")),
                origin,
                &shot,
                venue == "Home",
                &provenance,
            )?;
            report["venues"][venue] = json!({"launch":shot["launch"],"events":shot["events"],"summary":shot["summary"],"verified_keys":verified});
        }
        write(&out.join("review.json"), &report)?;
        Ok(report)
    })
}
fn destination(dest: &Path, release: &Path) -> Result<PathBuf> {
    let root = release.canonicalize()?;
    let path = std::path::absolute(dest)?;
    let mut anchor = path.as_path();
    while !anchor.exists() {
        anchor = anchor.parent().ok_or("missing parent")?
    }
    if anchor.canonicalize()?.starts_with(&root) || fs::symlink_metadata(&path).is_ok() {
        return Err("choose a new review directory outside the release".into());
    }
    let parent = path.parent().ok_or("missing parent")?;
    fs::create_dir_all(parent)?;
    if parent.canonicalize()?.starts_with(&root) {
        return Err("destination inside release".into());
    }
    Ok(path)
}
pub fn run(args: &[String]) -> Result<()> {
    const USAGE:&str="expected material-review SCENES ARC NEW_DIR [--ball golf|foam] [--golf-aero JSON | --golf-study JSON [--setup-id ID]]";
    let [scenes, arc, out, flags @ ..] = args else {
        return Err(USAGE.into());
    };
    let mut profile = Profile::default();
    for flag in flags.chunks(2) {
        match flag {
            [key, v] if key == "--ball" && matches!(v.as_str(), "golf" | "foam") => {
                profile.ball = v
            }
            [key, v] if key == "--golf-aero" && profile.aero.is_none() => {
                profile.aero = Some(Path::new(v))
            }
            [key, v] if key == "--golf-study" && profile.study.is_none() => {
                profile.study = Some(Path::new(v))
            }
            [key, v] if key == "--setup-id" && profile.setup_id.is_none() => {
                profile.setup_id = Some(v)
            }
            _ => return Err(USAGE.into()),
        }
    }
    let report = export(Path::new(scenes), Path::new(arc), Path::new(out), &profile)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
