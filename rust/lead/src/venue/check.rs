//! Pin the authored scene, render receipt and frame clocks before review.
use super::{fs, positions, read, Path, Result, Value, IMPACT, VENUES, VIEWS};
use crate::package::{files_under, fingerprint, verify_rig};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::PathBuf};
pub(super) const RIG: &str = "8f37e108c64502a3a7b2257b759304e6a1f930b2b9ba7742aa4eed592002a92b";
pub const EXPANSION_PLAN: &str = "b55931bb24fc6ef9c3e26e07db3161f679e4eff9ea5a8a2e866884cc207be01e";
pub const LEAD_FACE_HASH: &str = "26f4b21fce783d10f6b16d49ee580546fce2ff671f650a06e35869a48fb1d7d7";
pub const BAG_OFFSETS: [(&str, u32); 4] = [
    (crate::package::PLAN_SHA256, 0),
    (
        "2a074dd3864b46d23ea988eea179a9de63e2c712d9e089dc494d2ff819144454",
        10000,
    ),
    (
        "91dd1d32213417039c3ae2cd35aeaf5f9a6ee2a41005d8b97a8f32c0e19ad51f",
        20000,
    ),
    (
        "91c4b97503b1a5c3ff0c26cbb7ac8bbcec4d11822513abd3fe6a82c4d76c8a04",
        30000,
    ),
];

#[derive(Clone, Copy)]
pub enum Collection {
    Expansion,
    Sweep,
    Lead,
}
impl Collection {
    pub fn offset(self, signature: &str) -> Option<u32> {
        match self {
            Self::Expansion => (signature == EXPANSION_PLAN).then_some(0),
            Self::Sweep => (signature == crate::package::PLAN_SHA256).then_some(0),
            Self::Lead => BAG_OFFSETS
                .iter()
                .find(|(pin, _)| *pin == signature)
                .map(|(_, offset)| *offset),
        }
    }
}

/// Check the manifest against an enrolled family before using its own asset
/// list. Recomputing a manifest cannot make a replacement scene eligible.
pub fn checked_plan(root: &Path, collection: Collection) -> Result<(String, Value)> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let variants = root.join("Variants");
    let manifest = variants.join("plan.json");
    if root.join("Release").is_symlink()
        || manifest.canonicalize().as_deref().ok() != Some(&manifest)
    {
        return Err("expected local scene and motion assets".into());
    }
    let raw = fs::read(&manifest).map_err(|e| e.to_string())?;
    let hash = format!("{:x}", Sha256::digest(&raw));
    if collection.offset(&hash).is_none() {
        return Err("unapproved motion plan".into());
    }
    let plan: Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    let receipt = preflight(&root.join("Release"))?;
    let mut files = Vec::new();
    files_under(&variants, &mut files, false)?;
    if plan["scene"] != receipt || plan["files"] != fingerprint(&variants, files)? {
        return Err("mixed scene, motion or physics assets".into());
    }
    Ok((hash, plan))
}

pub fn run(args: &[String]) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let [root] = args else {
        return Err("usage: lead omni-eval RELEASE".into());
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&preflight(Path::new(root))?)?
    );
    Ok(())
}
const RELEASE: [(&str, &str); 5] = [
    (
        "flight and motion",
        "3da0d2d614897febd98a78e30dfe2e3c102c88a02d4f124ae294f1546b756d7c",
    ),
    (
        "Fairway",
        "56540c8c50d148e16acf78296fd97f1c5ee7b38168e2ffa206de5e36f8c9cdb7",
    ),
    (
        "Range",
        "76701c3118b2f4d200353f4e7b9dbb3b2eb8211277ceed1aff9441c1d76051d8",
    ),
    (
        "Home",
        "551c52e6c4231bb4f02ebdbd754ce75795792848bdda91f0635d379a6f326deb",
    ),
    (
        "Bay",
        "39d91e9fffa05b284cf1d2b18b80e94986ccce3a59ebb840958085be942a559d",
    ),
];
const FRAMES: [(&str, &str); 3] = [
    (
        "divot",
        "8baa27378e42127a87f3a6d038aa8234d0acca5ca862d18d64cc05f533ff96a6",
    ),
    (
        "mats",
        "a46ec93f9f70dd1555f08775dba30ef84bf8f7ccc2b203d399c9ea9e3d3656b2",
    ),
    (
        "flight",
        "68a50b54d58291546524db806844f0678450345242f475496a55d716bf6abf62",
    ),
];

fn same_list(items: &Value, names: &[&str]) -> bool {
    items.as_array().is_some_and(|a| {
        a.len() == names.len() && names.iter().all(|name| a.iter().any(|v| v == name))
    })
}

pub fn require_receipt(value: &Value) -> Result<()> {
    let mut components = json!({});
    for (name, hash) in RELEASE {
        components[name] = json!(hash);
    }
    if value != &json!({"release":"coupled-7i-1","rig":RIG,"components":components}) {
        return Err("expected the coupled seven-iron scene receipt".into());
    }
    Ok(())
}

pub fn preflight(root: &Path) -> Result<Value> {
    let root = &root.canonicalize().map_err(|e| e.to_string())?;
    verify_rig(&root.join("Rig"), &json!(RIG))?;
    let info = read(&root.join("venues.json"))?;
    if info["rig_id"] != RIG || !same_list(&info["venues"], &VENUES) {
        return Err("wrong actor or venue set".into());
    }
    let mut components = json!({});
    for (key, expected) in RELEASE {
        let mut files = Vec::new();
        if key == "flight and motion" {
            files.extend(
                ["venues.json", "Motion.usda", "physics.json", "level.json"].map(|n| root.join(n)),
            );
        } else {
            files_under(&root.join(key), &mut files, true)?;
        }
        let actual = fingerprint(root, files)?;
        if actual != expected {
            return Err(format!("changed coupled release: {key}"));
        }
        components[key] = json!(actual);
    }
    Ok(json!({"release":"coupled-7i-1","rig":RIG,"components":components}))
}

pub fn ticks(detail: bool) -> Vec<f64> {
    let mut keys = (4..593).step_by(8).map(|t| t * 8).collect::<BTreeSet<_>>();
    if detail {
        keys.extend(322 * 8..329 * 8);
        keys.extend((329..357).map(|t| t * 8));
    }
    keys.into_iter().map(|k| k as f64 / 8.).collect()
}
pub fn frame_name(t: f64) -> String {
    if t.fract() == 0. {
        format!("{:03}.png", t as usize)
    } else {
        format!("{t:07.3}.png")
    }
}
pub fn flight_keys(arc: &Value) -> Result<Vec<f64>> {
    let end = arc["positions_m"]
        .as_array()
        .and_then(|a| a.len().checked_sub(1))
        .ok_or("missing flight")?;
    if arc["impact"] != IMPACT || end < IMPACT {
        return Err("invalid flight clock".into());
    }
    Ok((IMPACT..end)
        .step_by(8)
        .chain([end])
        .map(|k| k as f64)
        .collect())
}

pub fn validate(
    folder: &Path,
    rig: &str,
    venues: &[&str],
    views: &[&str],
    keys: &[f64],
) -> Result<()> {
    let data = read(&folder.join("complete.json"))?;
    let scenes = data["scenes"].as_array().ok_or("missing capture receipt")?;
    if data["rig_id"] != rig
        || data["renderer"] != "PathTracing"
        || data["probe"] != false
        || data["fps"] != 30
        || data["spp"] != 12
        || scenes.len() != venues.len()
    {
        return Err("unexpected renderer, scene or rig".into());
    }
    let expected = keys
        .iter()
        .copied()
        .map(frame_name)
        .collect::<BTreeSet<_>>();
    for &venue in venues {
        let s = scenes
            .iter()
            .find(|s| s["venue"] == venue)
            .ok_or("missing named venue")?;
        let ticks: serde_json::Result<Vec<f64>> = serde_json::from_value(s["ticks"].clone());
        if !same_list(&s["views"], views) || ticks.as_deref().ok() != Some(keys) {
            return Err("missing frames or views".into());
        }
        for view in views {
            let dir = folder.join(format!("{venue}-{view}"));
            let mut present = BTreeSet::new();
            for f in fs::read_dir(&dir).map_err(|e| e.to_string())? {
                let f = f.map_err(|e| e.to_string())?;
                let name = f.file_name().to_string_lossy().into_owned();
                if name.ends_with(".png") && f.file_type().is_ok_and(|k| k.is_file()) {
                    present.insert(name);
                }
            }
            if present != expected {
                return Err(format!("incomplete sequence in {}", dir.display()));
            }
        }
    }
    Ok(())
}

pub(super) fn clock(source: &Path, group: &str, arc: &Value, rig: &str) -> Result<()> {
    let folder = source.join(group);
    match group {
        "divot" => validate(
            &folder,
            rig,
            &["Fairway"],
            &["Behind", "Lead", "Trail", "Detail"],
            &ticks(true),
        )?,
        "mats" => validate(
            &folder,
            rig,
            &["Home", "Bay", "Range"],
            &VIEWS,
            &ticks(false),
        )?,
        "flight" => validate(&folder, rig, &["Fairway"], &["Follow"], &flight_keys(arc)?)?,
        _ => return Err("unknown render group".into()),
    }
    Ok(())
}

pub(super) fn capture(source: &Path, group: &str, arc: &Value) -> Result<()> {
    clock(source, group, arc, RIG)?;
    let mut images = Vec::<PathBuf>::new();
    files_under(&source.join(group), &mut images, true)?;
    images.retain(|p| p.extension().is_some_and(|e| e == "png"));
    let actual = fingerprint(source, images)?;
    if !FRAMES.contains(&(group, actual.as_str())) {
        return Err(format!("wrong reference frames in {group}"));
    }
    Ok(())
}

pub(super) fn verify_flight(arc: &Value, level: &Value) -> Result<()> {
    let summary = &arc["summary"];
    let first = arc["ground"]["contacts"][0]["t"]
        .as_f64()
        .ok_or("missing first landing")?;
    let rest = summary["rest_s"].as_f64().ok_or("missing rest time")?;
    let end = positions(arc)?.len() - 1;
    let last = IMPACT + (first * 240.) as usize;
    if arc["fps"] != 240
        || level["fps"] != 240
        || arc["impact"] != IMPACT
        || level["impact"] != IMPACT
        || first <= 0.
        || first >= rest
        || first != summary["hang_s"].as_f64().ok_or("missing flight time")?
        || last >= end
        || summary["rest_tick"] != end
        || positions(arc)?[..=last]
            != *positions(level)?.get(..=last).ok_or("short level flight")?
    {
        return Err("mismatched launch, landing or rest".into());
    }
    Ok(())
}
pub(super) fn study_receipt(mut receipt: Value, arc: &Value) -> Value {
    for (key, hash) in FRAMES {
        receipt["frames"][key] = json!(hash);
    }
    receipt["flight"] = arc["summary"].clone();
    receipt
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_lead_accepts_supplemental_tees() {
        for (pin, offset) in BAG_OFFSETS {
            assert_eq!(Collection::Lead.offset(pin), Some(offset));
            assert_eq!(Collection::Sweep.offset(pin), (offset == 0).then_some(0));
            assert_eq!(Collection::Expansion.offset(pin), None);
        }
        assert_eq!(Collection::Expansion.offset(EXPANSION_PLAN), Some(0));
        assert_eq!(Collection::Lead.offset(EXPANSION_PLAN), None);
    }
    #[test]
    fn changed_or_truncated_continuation_fails() -> Result<()> {
        let mut arc = json!({"fps":240,"impact":IMPACT,"summary":{"rest_tick":699,"hang_s":1,"rest_s":375./240.},
            "ground":{"contacts":[{"t":1}]},"positions_m":vec![[0;3];700]});
        let mut level = arc.clone();
        verify_flight(&arc, &level)?;
        level["positions_m"][525] = json!([0, 1, 2]);
        assert!(verify_flight(&arc, &level).is_err());
        arc["positions_m"].as_array_mut().unwrap().pop();
        assert!(verify_flight(&arc, &arc).is_err());
        Ok(())
    }
    #[test]
    fn follow_ends_at_the_actual_stop() {
        for (n, expected) in [
            (342, vec![324., 332., 340., 341.]),
            (341, vec![324., 332., 340.]),
        ] {
            assert_eq!(
                flight_keys(&json!({"positions_m":vec![Value::Null;n],"impact":324})).unwrap(),
                expected
            );
        }
    }
    #[test]
    fn reject_missing_subframe_and_other_rig() -> std::io::Result<()> {
        let root = std::env::temp_dir().join(format!("room-cycle-{}", std::process::id()));
        fs::create_dir(&root)?;
        let dir = root.join("Fairway-Detail");
        fs::create_dir(&dir)?;
        let keys = [324., 324.5, 325.];
        let data = json!({"rig_id":"iron","renderer":"PathTracing","probe":false,"spp":12,"fps":30,
            "scenes":[{"venue":"Fairway","views":["Detail"],"ticks":keys}]});
        fs::write(root.join("complete.json"), data.to_string())?;
        for t in [324., 325.] {
            fs::write(dir.join(frame_name(t)), [])?;
        }
        let check = |id| validate(&root, id, &["Fairway"], &["Detail"], &keys);
        assert!(check("iron").is_err());
        fs::write(dir.join("324.500.png"), [])?;
        assert!(check("iron").is_ok());
        assert!(check("other").is_err());
        fs::remove_dir_all(root)
    }

    #[test]
    #[ignore = "requires LEAD_PACKAGE, LEAD_ROOM_FRAMES, LEAD_FULL_SHOT and original RTX passes"]
    fn frozen_passes() -> Result<()> {
        let root = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap()).join("Release");
        let archive = PathBuf::from(std::env::var_os("LEAD_FULL_SHOT").unwrap());
        let source = PathBuf::from(std::env::var_os("LEAD_ROOM_FRAMES").unwrap())
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let receipt = preflight(&root)?;
        let arc = read(&root.join("physics.json"))?;
        verify_flight(&arc, &read(&root.join("level.json"))?)?;
        for group in ["divot", "mats", "flight"] {
            capture(&source, group, &arc)?;
        }
        assert_eq!(
            study_receipt(receipt, &arc),
            read(&archive.join("scene.json"))?
        );
        Ok(())
    }
}
