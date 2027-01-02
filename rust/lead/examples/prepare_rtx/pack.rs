//! Load only the enrolled synthetic deliveries. Resolve layer references via
//! known package members rather than opening arbitrary paths from USD files.
use super::{Result, Scene};
use lead::{camera::number, camera_main, package::PLAN_SHA256};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, path::Path};

fn checked(path: &Path, hash: &Value) -> Result<Vec<u8>> {
    let bytes = fs::read(path)?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if hash.as_str() != Some(actual.as_str()) {
        return Err(format!("unexpected digest for {}", path.display()).into());
    }
    Ok(bytes)
}

fn entry<'a>(index: &'a Value, id: &str) -> Result<&'a Value> {
    let mut rows = index["cases"]
        .as_array()
        .ok_or("missing cases")?
        .iter()
        .filter(|row| row["id"] == id);
    let found = rows.next().ok_or_else(|| format!("missing {id}"))?;
    if rows.next().is_some() || found["diagnostic"] != false {
        return Err(format!("duplicate or diagnostic case {id}").into());
    }
    Ok(found)
}

pub(super) fn sources(collection: &Path, templates: &Path) -> Result<Vec<Scene>> {
    let index: Value = serde_json::from_slice(&fs::read(collection.join("collection.json"))?)?;
    if index["camera_profile"] != camera_main::PROFILE
        || index["schema"] != camera_main::SET
        || index["review_only"] != true
    {
        return Err("expected the native Main review collection".into());
    }
    let pilot: Value = serde_json::from_slice(&checked(
        &templates.join("collection.json"),
        &index["pilot_sha256"],
    )?)?;
    let mut sources = vec![];
    let mut groups = BTreeSet::new();
    for (id, template_id, split, motion, venue) in [
        (
            "dev-pro241-00004",
            "pro241-s06_2-Fairway-2940",
            "dev",
            "s06_2",
            "Fairway",
        ),
        (
            "train-pro241-00069",
            "pro241-s06_1-Range-2939",
            "train",
            "s06_1",
            "Range",
        ),
        (
            "train-pro241-00036",
            "pro241-s06_0-Fairway-2938",
            "train",
            "s06_0",
            "Fairway",
        ),
    ] {
        let row = entry(&index, id)?;
        let base = entry(&pilot, template_id)?;
        if row["split"] != split
            || base["split"] != split
            || row["motion"] != motion
            || base["motion"] != motion
        {
            return Err(format!("source split or motion changed for {id}").into());
        }
        let group = row["source_group"]
            .as_str()
            .ok_or("missing source group")?
            .to_owned();
        if group.is_empty() || !groups.insert(group.clone()) {
            return Err("expected three distinct delivery groups".into());
        }
        let dir = collection.join("scenes").join(id);
        let parent = templates.join("scenes").join(template_id);
        let source: Value =
            serde_json::from_slice(&checked(&dir.join("scene.json"), &row["sha256"])?)?;
        let template_info: Value =
            serde_json::from_slice(&checked(&parent.join("scene.json"), &base["sha256"])?)?;
        for (info, name) in [(&source, id), (&template_info, template_id)] {
            if info["clip_id"] != name
                || info["plan_sha256"] != PLAN_SHA256
                || info["head"] != "pro241"
                || info["motion_id"] != motion
                || info["venue"] != venue
                || info["split"] != split
            {
                return Err(format!("unexpected reference for {name}").into());
            }
        }
        camera_main::require(&source["camera"])?;
        if source["template_id"] != template_id
            || source["model_sha256"] != index["model_sha256"]
            || source["review_only"] != true
            || source["hit"] != true
            || source["diagnostic"] != false
            || number(&source["conditions"]["tee_m"])? != 0.
        {
            return Err(format!("expected unteed seven-iron delivery {id}").into());
        }
        let instant =
            serde_json::from_slice(&checked(&dir.join("instant.json"), &row["instant_sha256"])?)?;
        let trajectory: Value = serde_json::from_slice(&checked(
            &dir.join("trajectory.json"),
            &source["trajectory_sha256"],
        )?)?;
        if trajectory["fps"] != 240 {
            return Err(format!("invalid frame rate for {id}").into());
        }
        let layer = String::from_utf8(checked(&dir.join("scene.usda"), &source["stage_sha256"])?)?;
        let stage = relink(
            &layer,
            &[(
                &format!("scenes/{template_id}/scene.usda"),
                &format!("{id}-base.usda"),
            )],
        )?;
        let template = String::from_utf8(checked(
            &parent.join("scene.usda"),
            &template_info["stage_sha256"],
        )?)?;
        let set = format!("Release/{venue}/Views.usda");
        let rig = format!("Variants/{motion}.usdc");
        let template = relink(&template, &[(&set, &set), (&rig, &rig)])?;
        sources.push(Scene {
            id,
            motion,
            venue,
            group,
            source,
            instant,
            trajectory,
            stage,
            template,
        });
    }
    Ok(sources)
}

// The enrolled ASCII layers have simple @path@ references. Require each
// expected dependency and reject extra references before packaging a stage.
fn relink(layer: &str, files: &[(&str, &str)]) -> Result<String> {
    let mut result = String::new();
    let mut parts = layer.split('@');
    result.push_str(parts.next().unwrap_or_default());
    let mut seen = BTreeSet::new();
    while let Some(original) = parts.next() {
        let &(suffix, local) = files
            .iter()
            .find(|(suffix, _)| Path::new(original).ends_with(*suffix))
            .ok_or("unexpected USD dependency")?;
        seen.insert(suffix);
        result.push_str(&format!("@./{local}@"));
        result.push_str(parts.next().ok_or("unclosed USD reference")?);
    }
    if seen.len() != files.len() {
        return Err("incomplete USD references".into());
    }
    Ok(result)
}

fn copy(src: &Path, dst: &Path) -> Result<()> {
    if dst.try_exists()? {
        return Ok(());
    }
    let mode = src.symlink_metadata()?.file_type();
    if mode.is_dir() {
        fs::create_dir_all(dst)?;
        for file in fs::read_dir(src)? {
            let file = file?;
            let name = file.file_name();
            if name.to_string_lossy().starts_with('.')
                || file.path().extension().is_some_and(|ext| ext == "json")
            {
                continue;
            }
            copy(&file.path(), &dst.join(name))?;
        }
    } else if mode.is_file()
        && matches!(
            src.extension().and_then(|s| s.to_str()),
            Some("usda" | "usdc" | "png" | "hdr" | "jpg" | "md" | "txt")
        )
    {
        fs::create_dir_all(dst.parent().ok_or("invalid output path")?)?;
        fs::copy(src, dst)?;
    } else {
        return Err(format!("unexpected asset {}", src.display()).into());
    }
    Ok(())
}

fn indoor(source: &str, venue: &str) -> Result<String> {
    // Remove outdoor ground response and lighting overrides. Keep the actor,
    // equipment and ball time samples unchanged in the indoor reference.
    let (before, tail) = source
        .split_once("    over \"Venue\"")
        .ok_or("missing Fairway override")?;
    let (_, after) = tail
        .split_once("    over \"ShotBall\"")
        .ok_or("missing ball animation")?;
    let text = format!("{before}    over \"ShotBall\"{after}");
    let from = "Release/Fairway/Views.usda";
    if !text.contains(from) {
        return Err("expected the Fairway base".into());
    }
    Ok(text.replace(from, &format!("Release/{venue}/Views.usda")))
}

pub(super) fn bundle(package: &Path, out: &Path, shot: &Scene, venue: &str) -> Result<String> {
    let mut id = shot.id.to_owned();
    let mut base = shot.template.clone();
    if venue != shot.venue {
        if shot.venue != "Fairway" || !matches!(venue, "Bay" | "Home") {
            return Err("unsupported background".into());
        }
        id = format!("{}-{venue}", shot.id);
        base = indoor(&base, venue)?;
    }
    for name in [
        "Variants/7i_R.usdc",
        "Variants/Driver_R.usdc",
        "Release/Rig",
        "Release/Motion.usda",
        "Release/ReadMe.txt",
        "Release/Model.md",
        &format!("Release/{venue}"),
        &format!("Variants/{}.usdc", shot.motion),
    ] {
        copy(&package.join(name), &out.join(name))?;
    }
    fs::write(out.join(format!("{id}-base.usda")), base)?;
    let stage = shot.stage.replace(
        &format!("{}-base.usda", shot.id),
        &format!("{id}-base.usda"),
    );
    fs::write(out.join(format!("{id}.usda")), stage)?;
    Ok(id)
}

pub(super) fn stage(out: &Path, id: &str, base: &str, camera: &str) -> Result<()> {
    let stage = format!(
        r#"#usda 1.0
(
    startTimeCode = 312
    endTimeCode = 348
    framesPerSecond = 240
    timeCodesPerSecond = 240
    metersPerUnit = 1
    upAxis = "Z"
    subLayers = [@./fine.usda@, @./{base}.usda@]
)
over "World" {{
{camera}}}
"#
    );
    fs::write(out.join(format!("{id}.usda")), stage)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_enrolled_dependencies_can_be_packaged() {
        let files = [("Variants/s06_2.usdc", "Variants/s06_2.usdc")];
        assert_eq!(
            relink("@../../Variants/s06_2.usdc@", &files).unwrap(),
            "@./Variants/s06_2.usdc@"
        );
        for layer in [
            "",
            "@Variants/s06_2.usdc",
            "@Variants/s06_2.usdc@ @other.usda@",
        ] {
            assert!(relink(layer, &files).is_err());
        }
    }
}
