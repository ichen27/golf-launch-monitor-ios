//! Isolated Xcode resource staging. Remove stale weights before validating a
//! new selection, then write only the bytes that passed the complete audit.
use super::*;
use std::{ffi::OsStr, io::Write};
pub(super) const DEPRECATED: [&str; 10] = [
    "DIMPLE_HORIZONTAL_DIR",
    "CLUB_MODEL_DIR",
    "PORTRAIT_MODEL_DIR",
    "DIMPLE_RTX_DIR",
    "DIMPLE_STUDY_DIR",
    "DIMPLE_SHARED_IMPACT",
    "DIMPLE_IRON_CALIBRATION",
    "TRAIL_FIT",
    "STRIKE_FIT",
    "STRIKE_NETWORK_DIR",
];
const DETECTOR: &str = "FlightDetector.json";
const TEMPORAL: &str = "LeadTemporal.json";
const PRIOR: &str = "Fixtures/SpinModels.json";
const PROFILE: &str = "Fixtures/FlightProfile.json";
fn selected<'a>(env: &'a Settings, key: &str) -> Option<&'a Path> {
    env.get(key)
        .filter(|p| !p.as_os_str().is_empty())
        .map(PathBuf::as_path)
}
fn allowed(dir: &Path, nested: bool) -> Result<()> {
    for item in fs::read_dir(dir)? {
        let entry = item?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            allowed(&entry.path(), true)?;
            continue;
        }
        let name = entry.file_name();
        let name = name.to_str().ok_or("unexpected fixture filename")?;
        if !kind.is_file()
            || !(matches!(
                name,
                "Replay.json" | "Replay.mov" | "Preview.jpg" | ".DS_Store"
            ) || !nested
                && matches!(
                    name,
                    "FlightProfile.json" | "PhysicsLab.html" | "NativePhysics.js"
                ))
        {
            return Err(format!(
                "deprecated or unexpected fixture {name}. Keep weights outside Fixtures"
            )
            .into());
        }
    }
    Ok(())
}
fn purge(target: &Path) -> Result<()> {
    for pack in ["Experimental", "Portrait", "RTX", "DimpleVoice"] {
        let path = target.join(pack);
        if path.is_symlink() {
            fs::remove_file(path)?;
        } else if path.try_exists()? {
            fs::remove_dir_all(path)?;
        }
    }
    for name in [
        DETECTOR,
        TEMPORAL,
        DETECTOR_RECEIPT,
        LEAD_RECEIPT,
        PRIOR,
        "Fixtures/BallNet.bin",
        "Fixtures/DenseBall.bin",
        "Fixtures/PrecisionNet.bin",
        "Fixtures/FoamModel.json",
        "Fixtures/FoamExtended.json",
        PROFILE,
    ] {
        let path = target.join(name);
        if path.is_symlink() || path.try_exists()? {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}
fn present(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(x) => *x,
        Value::String(x) => !x.is_empty(),
        Value::Array(x) => !x.is_empty(),
        Value::Object(x) => !x.is_empty(),
        Value::Number(x) => x.as_f64().is_some_and(|x| x != 0.),
    }
}
fn camera(path: &Path, schema: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    let (bytes, v, r) = camera_bytes(path, Some(schema))?;
    let key = if schema == LEAD {
        check_lead(&v)?;
        "model"
    } else {
        require(
            present(&v["detector"]) && present(&v["refinement"]),
            "expected a native 3D detector",
        )?;
        "detector"
    };
    let stamp: BTreeMap<_, _> = [key, "training_source", "scene", "plans"]
        .map(|k| (k, &r[k]))
        .into();
    // Preserve the exact sorted, single-line receipt bytes used by the
    // archived camera build. The checked fields are all ASCII.
    let mut stamp = serde_json::to_value(stamp)?;
    stamp.sort_all_objects();
    let mut data = Vec::new();
    serde::Serialize::serialize(
        &stamp,
        &mut serde_json::Serializer::with_formatter(&mut data, Stamp),
    )?;
    Ok((bytes, data))
}

struct Stamp;
impl serde_json::ser::Formatter for Stamp {
    fn begin_array_value<W: Write + ?Sized>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> std::io::Result<()> {
        if !first {
            w.write_all(b", ")?;
        }
        Ok(())
    }
    fn begin_object_key<W: Write + ?Sized>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> std::io::Result<()> {
        self.begin_array_value(w, first)
    }
    fn begin_object_value<W: Write + ?Sized>(&mut self, w: &mut W) -> std::io::Result<()> {
        w.write_all(b": ")
    }
}
fn voice(folder: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(s) = name.to_str() else {
            continue;
        };
        let Some((prefix, id)) = s.split_once('.') else {
            continue;
        };
        if matches!(prefix, "club" | "state" | "carry" | "left" | "right") && id.ends_with(".mp3") {
            require(
                entry.file_type()?.is_file(),
                "expected an unlinked voice prompt",
            )?;
            out.insert(Path::new("DimpleVoice").join(name), fs::read(entry.path())?);
        }
    }
    require(
        out.get(Path::new("DimpleVoice/state.ready.mp3"))
            .is_some_and(|bytes| !bytes.is_empty()),
        "missing offline Ready prompt",
    )
}
fn app_resources(resources: &Path) -> bool {
    if resources.is_symlink() {
        return false;
    }
    if resources.ends_with("Contents/Resources") {
        // Catalyst puts assets two levels below the bundle root. Validate
        // both components before removing any obsolete staged models.
        let Some(contents) = resources.parent() else {
            return false;
        };
        return !contents.is_symlink()
            && contents.parent().is_some_and(|app| {
                app.extension() == Some(OsStr::new("app")) && !app.is_symlink()
            });
    }
    resources.file_name().is_some_and(|n| {
        n == OsStr::new("App")
            || n == OsStr::new("app")
            || Path::new(n).extension() == Some(OsStr::new("app"))
    })
}

pub fn stage(root: &Path, resources: &Path, env: &Settings) -> Result<()> {
    let fixtures = root.join("Fixtures");
    let target = resources.join("Fixtures");
    require(
        app_resources(resources) && !target.is_symlink(),
        "expected separate app resources and source fixtures",
    )?;
    fs::create_dir_all(&target)?;
    let src = fixtures.canonicalize()?;
    let dst = target.canonicalize()?;
    require(
        !dst.starts_with(&src) && !src.starts_with(&dst),
        "expected separate app resources and source fixtures",
    )?;
    purge(resources)?;
    for key in DEPRECATED
        .into_iter()
        .chain(["SWINGSCOPE_EXPERIMENTS", "DIMPLE_STUDY"])
    {
        if let Some(v) = selected(env, key) {
            if DEPRECATED.contains(&key)
                || !matches!(
                    v.to_string_lossy().to_ascii_uppercase().as_str(),
                    "NO" | "FALSE" | "0"
                )
            {
                return Err(
                    format!("Deprecated model setting {key}. See docs/ENVIRONMENTS.md").into(),
                );
            }
        }
    }
    allowed(&fixtures, false)?;
    let mut out = BTreeMap::new();
    let profile = root.join(PROFILE);
    if profile.is_file() {
        let bytes = fs::read(profile)?;
        require(
            vector(&json_reader::decode(&bytes)?, 5, f64::is_finite),
            "expected five flight coefficients",
        )?;
        out.insert(PROFILE.into(), bytes);
    }
    for (key, name, receipt, schema) in [
        ("DIMPLE_FLIGHT_DETECTOR", DETECTOR, DETECTOR_RECEIPT, NATIVE),
        ("DIMPLE_LEAD_TEMPORAL", TEMPORAL, LEAD_RECEIPT, LEAD),
    ] {
        if let Some(path) = selected(env, key) {
            let (bytes, stamp) = camera(path, schema)?;
            out.insert(name.into(), bytes);
            out.insert(receipt.into(), stamp);
        }
    }
    if let Some(path) = selected(env, "DIMPLE_SPIN_MODEL") {
        out.insert(PRIOR.into(), spin::checked(path)?.0);
    }
    if let Some(path) = selected(env, "DIMPLE_VOICE_DIR") {
        voice(path, &mut out)?;
    }
    for (name, bytes) in out {
        let path = resources.join(name);
        fs::create_dir_all(path.parent().ok_or("missing resource directory")?)?;
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?
            .write_all(&bytes)?;
    }
    Ok(())
}
