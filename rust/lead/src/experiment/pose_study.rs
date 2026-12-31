//! Offline geometry study for one checked Main mount per invocation.
use super::*;
use lead::observations::pose;

pub fn run(root: &Path, projected: &Path, out: &Path) -> Result<()> {
    let bytes = fs::read(root.join("collection.json"))?;
    let book: Value = serde_json::from_slice(&bytes)?;
    let projections = fs::read(projected.join("index.json"))?;
    let index: Value = serde_json::from_slice(&projections)?;
    if book["schema"] != camera_main::SET
        || book["camera_profile"] != camera_main::PROFILE
        || book["historical"] != true
        || book["model_sha256"] != FIT
        || index["schema"] != "lead-main-projections-v1"
        || index["synthetic_only"] != true
        || index["collection_sha256"] != sha(&bytes)
    {
        return Err("incompatible Main collection or projection index".into());
    }
    let cases = book["cases"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("empty cases")?;
    check_groups(cases)?;
    let refs = index["cases"]
        .as_array()
        .filter(|v| v.len() == cases.len())
        .ok_or("incomplete index")?;
    let mut data = Vec::new();
    let mut mount = None;
    for (i, (case, entry)) in cases.iter().zip(refs).enumerate() {
        let id = string(&case["id"])?;
        let file = format!("{id}.json");
        if entry["file"] != file || &entry["case"] != case {
            return Err("case or file mismatch".into());
        }
        let dir = root.join("scenes").join(id);
        let scene: Value =
            serde_json::from_slice(&checked(&dir.join("scene.json"), &case["sha256"])?)?;
        let camera = string(&scene["camera"]["mount"])?;
        if scene["clip_id"] != id
            || scene["head"] != case["head"]
            || scene["split"] != case["split"]
            || scene["diagnostic"] != case["diagnostic"]
            || scene["motion_id"] != case["motion"]
            || !matches!(camera, "main" | "main-near")
            || mount.get_or_insert_with(|| camera.to_string()) != camera
        {
            return Err("scene or mount mismatch".into());
        }
        let stage = checked(&dir.join("scene.usda"), &scene["stage_sha256"])?;
        let reference: Value =
            serde_json::from_slice(&checked(&projected.join(file), &entry["sha256"])?)?;
        let trials = pose::trials(&scene, std::str::from_utf8(&stage)?, &reference, i as u64)
            .map_err(|e| format!("case {i}: {e}"))?;
        data.push(json!({"case":case,"surface":reference["mesh_contact"]["first_touch"]["surface"],"trials":trials}));
    }
    let mut summary = pose::summary(&mount.ok_or("no camera")?, &data);
    let chart = super::pose_chart::chart(&summary)?;
    fs::create_dir(out)?;
    summary["trials_sha256"] = json!(save(&out.join("trials.json"), &data)?);
    summary["collection_sha256"] = index["collection_sha256"].clone();
    summary["projection_sha256"] = json!(sha(&projections));
    fs::write(out.join("summary.svg"), chart)?;
    println!("Pose study {}", save(&out.join("summary.json"), &summary)?);
    Ok(())
}
