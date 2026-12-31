//! Historical parsing regression fixtures only. This module is absent from
//! normal binaries. The fixture feature also enforces a separate disposable
//! root, a bounded output directory and explicit opt-in outside Xcode.
use super::*;
use std::{
    collections::BTreeMap,
    path::{Component, PathBuf},
};
mod horizontal;
mod rtx;
#[cfg(test)]
mod tests;
type Settings = BTreeMap<String, PathBuf>;
type Files = BTreeMap<String, Vec<u8>>;
const STUDY: [&str; 6] = [
    "HorizontalDenseBall.bin",
    "HorizontalPrecisionNet.bin",
    "PortraitDenseBall.bin",
    "PortraitPrecisionNet.bin",
    "StudySpin.json",
    "StudyFlight.json",
];
const PORTRAIT: [&str; 6] = [
    "PortraitSetup.bin",
    "PortraitDense.bin",
    "PortraitPrecision.bin",
    "PortraitSolver.bin",
    "Optical.json",
    "Flight.json",
];

fn require(ok: bool, message: &str) -> Result<()> {
    if !ok {
        return Err(message.to_string().into());
    }
    Ok(())
}
fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|s| s == needle)
}
fn setting<'a>(env: &'a Settings, key: &str) -> Option<&'a Path> {
    env.get(key)
        .filter(|x| !x.as_os_str().is_empty())
        .map(PathBuf::as_path)
}
fn root(env: &Settings) -> Result<&Path> {
    let path =
        setting(env, "DIMPLE_PARSER_FIXTURE_ROOT").ok_or("expected isolated test fixture root")?;
    require(
        setting(env, "SRCROOT") == Some(path)
            && path.is_absolute()
            && path.parent().is_some()
            && path.join("Fixtures").is_dir()
            && !path.is_symlink()
            && !path.join("Fixtures").is_symlink()
            && !path.join("SwingScope.xcodeproj").exists()
            && setting(env, "PLATFORM_NAME").is_none()
            && setting(env, "XCODE_PRODUCT_BUILD_VERSION").is_none(),
        "deprecated model fixtures cannot be used for an app build",
    )?;
    Ok(path)
}
fn source(path: &Path, root: &Path) -> Result<Vec<u8>> {
    require(
        !path.is_symlink()
            && path.is_file()
            && path.canonicalize()?.starts_with(root.canonicalize()?),
        "expected a regular file in the isolated fixture root",
    )?;
    require(
        (1..=64 * 1024 * 1024).contains(&fs::metadata(path)?.len()),
        "missing, empty or oversized fixture",
    )?;
    Ok(fs::read(path)?)
}
fn add(files: &mut Files, root: &Path, path: &Path, dest: &str, validate: bool) -> Result<()> {
    let bytes = source(path, root).map_err(|e| format!("{dest} ({}): {e}", path.display()))?;
    if validate {
        let name = dest.rsplit('/').next().unwrap();
        horizontal::check(name, &bytes).map_err(|e| format!("{name} ({}): {e}", path.display()))?;
    }
    files.insert(dest.into(), bytes);
    Ok(())
}
fn allowed(dir: &Path, nested: bool) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            allowed(&entry.path(), true)?;
            continue;
        }
        let name = entry.file_name();
        let name = name.to_str().ok_or("unexpected fixture filename")?;
        let ok = matches!(name, "Replay.json" | "Replay.mov" | "Preview.jpg")
            || (!nested
                && matches!(
                    name,
                    "BallNet.bin"
                        | "DenseBall.bin"
                        | "PrecisionNet.bin"
                        | "FoamModel.json"
                        | "FoamExtended.json"
                        | "FlightProfile.json"
                        | "SpinModels.json"
                        | "PhysicsLab.html"
                        | "NativePhysics.js"
                        | ".DS_Store"
                ));
        if !kind.is_file() || !ok {
            return Err(format!("unexpected fixture {name}").into());
        }
    }
    Ok(())
}
fn nonempty(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
}
fn horizontal_files(env: &Settings, root: &Path, files: &mut Files) -> Result<()> {
    let fixtures = root.join("Fixtures");
    allowed(&fixtures, false)?;
    let profile = fixtures.join("FlightProfile.json");
    let foam = fixtures.join("FoamModel.json");
    if nonempty(&profile) {
        add(files, root, &profile, "Fixtures/FlightProfile.json", false)?;
    } else if nonempty(&foam) {
        let model = data::decode(&source(&foam, root)?)?;
        let v = &model["coefficients"];
        horizontal::vector(v, 5)?;
        files.insert("Fixtures/FlightProfile.json".into(), serde_json::to_vec(v)?);
    }
    let pack = setting(env, "DIMPLE_HORIZONTAL_DIR");
    let club = setting(env, "CLUB_MODEL_DIR");
    let legacy = setting(env, "SWINGSCOPE_EXPERIMENTS").map(|x| x.to_string_lossy());
    require(
        matches!(legacy.as_deref(), None | Some("YES" | "NO")),
        "SWINGSCOPE_EXPERIMENTS must be YES or NO",
    )?;
    let detectors = pack.unwrap_or(&fixtures);
    let pair = horizontal::DETECTORS[1..]
        .iter()
        .any(|name| detectors.join(name).exists());
    for name in horizontal::DETECTORS.into_iter().chain(["SpinModels.json"]) {
        let path = detectors.join(name);
        if pack.is_some() || path.exists() || (pair && horizontal::DETECTORS.contains(&name)) {
            add(files, root, &path, &format!("Fixtures/{name}"), true)?;
        }
    }
    let delivery = if let Some(pack) = pack {
        Some(club.unwrap_or(pack))
    } else if legacy.as_deref() == Some("YES") {
        Some(club.ok_or("fixture needs an explicit CLUB_MODEL_DIR for Delivery.bin")?)
    } else if legacy.as_deref() == Some("NO") {
        None
    } else {
        club
    };
    if let Some(dir) = delivery {
        add(
            files,
            root,
            &dir.join("Delivery.bin"),
            "Experimental/Delivery.bin",
            true,
        )?;
    }
    for (flag, name) in [
        ("DIMPLE_SHARED_IMPACT", "SharedImpact"),
        ("DIMPLE_IRON_CALIBRATION", "IronCalibration"),
        ("TRAIL_FIT", "TrailFit"),
        ("STRIKE_FIT", "StrikeFit"),
    ] {
        if let Some(path) = setting(env, flag) {
            add(
                files,
                root,
                path,
                &format!("Experimental/{name}.json"),
                true,
            )?;
        }
    }
    if let Some(dir) = setting(env, "STRIKE_NETWORK_DIR") {
        require(
            setting(env, "STRIKE_FIT").is_some(),
            "STRIKE_NETWORK_DIR requires STRIKE_FIT",
        )?;
        let all = dir.join("approach.json").exists();
        for name in horizontal::NETWORKS {
            let path = dir.join(format!("{name}.json"));
            if all || path.exists() || matches!(name, "ball" | "club" | "optical") {
                add(
                    files,
                    root,
                    &path,
                    &format!("Experimental/Strike/{name}.json"),
                    true,
                )?;
            }
        }
    }
    if setting(env, "DIMPLE_STUDY") == Some(Path::new("YES")) {
        require(
            legacy.as_deref() == Some("YES"),
            "DIMPLE_STUDY requires SWINGSCOPE_EXPERIMENTS=YES",
        )?;
        let dir =
            setting(env, "DIMPLE_STUDY_DIR").ok_or("expected explicit DIMPLE_STUDY_DIR fixture")?;
        for name in STUDY {
            add(
                files,
                root,
                &dir.join(name),
                &format!("Experimental/{name}"),
                false,
            )?;
        }
    }
    Ok(())
}

fn collect(env: &Settings, root: &Path, target: &Path) -> Result<Files> {
    let mut files = Files::new();
    horizontal_files(env, root, &mut files)?;
    if let Some(dir) = setting(env, "PORTRAIT_MODEL_DIR") {
        for name in PORTRAIT {
            add(
                &mut files,
                root,
                &dir.join(name),
                &format!("Portrait/{name}"),
                false,
            )?;
        }
        for name in [
            "PortraitZone.bin",
            "PortraitClub.bin",
            "ClubDelivery.json",
            "BehindVideo.json",
            "PortraitShadow.bin",
        ] {
            let path = dir.join(name);
            if !nonempty(&path) && !(name == "BehindVideo.json" && path.exists()) {
                continue;
            }
            if matches!(name, "ClubDelivery.json" | "PortraitShadow.bin")
                && !files.contains_key("Portrait/PortraitZone.bin")
            {
                continue;
            }
            add(
                &mut files,
                root,
                &path,
                &format!("Portrait/{name}"),
                name == "BehindVideo.json",
            )?;
        }
    }
    if let Some(dir) = setting(env, "DIMPLE_RTX_DIR") {
        let dir = dir.canonicalize().and_then(|p| {
            if dir.is_symlink() {
                Err(std::io::Error::other("linked camera directory"))
            } else {
                Ok(p)
            }
        })?;
        let target = root.canonicalize()?.join(target.strip_prefix(root)?);
        require(
            dir.starts_with(root.canonicalize()?)
                && !dir.starts_with(&target)
                && !target.starts_with(&dir),
            "keep the source camera pack outside staged resources",
        )?;
        for (name, bytes) in rtx::open(&dir)? {
            files.insert(format!("RTX/{name}"), bytes);
        }
    }
    Ok(files)
}
fn target(env: &Settings, root: &Path) -> Result<PathBuf> {
    let build = setting(env, "TARGET_BUILD_DIR").ok_or("missing target fixture directory")?;
    let name =
        setting(env, "UNLOCALIZED_RESOURCES_FOLDER_PATH").ok_or("missing fixture resource name")?;
    require(
        name.components().count() == 1
            && matches!(name.components().next(), Some(Component::Normal(_)))
            && name != Path::new("Fixtures"),
        "expected a local fixture resource name",
    )?;
    let path = build.join(name);
    let relative = path.strip_prefix(root)?;
    let mut folder = root.to_path_buf();
    for c in relative.components() {
        require(
            matches!(c, Component::Normal(_)),
            "invalid fixture target directory",
        )?;
        folder.push(c);
        require(!folder.is_symlink(), "linked target directory")?;
    }
    require(
        !path.starts_with(root.join("Fixtures")),
        "invalid fixture destination",
    )?;
    for sub in [
        "Experimental",
        "Experimental/Strike",
        "Fixtures",
        "Portrait",
        "RTX",
    ] {
        require(!path.join(sub).is_symlink(), "linked fixture destination")?;
    }
    Ok(path)
}

fn stage(env: &Settings) -> Result<()> {
    let root = root(env)?;
    let target = target(env, root)?;
    let files = collect(env, root, &target)?;
    // Check the full replacement before changing even one prior fixture.
    fs::create_dir_all(target.join("Fixtures"))?;
    for name in ["RTX", "Portrait"] {
        let dir = target.join(name);
        if dir.exists() {
            fs::remove_dir_all(dir)?;
        }
    }
    let mut managed = vec![
        "Fixtures/FoamModel.json".to_string(),
        "Fixtures/FoamExtended.json".into(),
        "Fixtures/FlightProfile.json".into(),
        "Fixtures/SpinModels.json".into(),
        "Experimental/Fusion.json".into(),
        "Experimental/Delivery.bin".into(),
        "Experimental/SharedImpact.json".into(),
        "Experimental/IronCalibration.json".into(),
        "Experimental/TrailFit.json".into(),
        "Experimental/StrikeFit.json".into(),
    ];
    managed.extend(horizontal::DETECTORS.map(|name| format!("Fixtures/{name}")));
    managed.extend(horizontal::NETWORKS.map(|name| format!("Experimental/Strike/{name}.json")));
    managed.extend(STUDY.map(|name| format!("Experimental/{name}")));
    for name in managed {
        let path = target.join(name);
        if path.exists() || path.is_symlink() {
            fs::remove_file(path)?;
        }
    }
    for (name, bytes) in files {
        let path = target.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        use std::io::Write;
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)?
            .write_all(&bytes)?;
    }
    Ok(())
}
#[cfg(feature = "archived-fixtures")]
pub fn command(args: &[String]) -> Result<()> {
    let settings: Settings = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, PathBuf::from(v))))
        .collect();
    let root = root(&settings)?;
    match args {
        [] => stage(&settings),
        [flag, pack] if flag == "--seal" => {
            let pack = Path::new(pack);
            require(
                pack.canonicalize()?.starts_with(root.canonicalize()?),
                "expected camera fixture in test root",
            )?;
            rtx::seal(pack)
        }
        _ => Err("expected archived-fixtures [--seal TEST_PACK]".into()),
    }
}

#[cfg(test)]
fn test_settings(root: &Path) -> Settings {
    let mut env = Settings::new();
    for key in ["DIMPLE_PARSER_FIXTURE_ROOT", "SRCROOT", "TARGET_BUILD_DIR"] {
        env.insert(key.into(), root.to_path_buf());
    }
    env.insert("UNLOCALIZED_RESOURCES_FOLDER_PATH".into(), "App".into());
    env
}
