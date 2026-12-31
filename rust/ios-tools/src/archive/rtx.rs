//! Archived three-position bundle. Only the fixed inventory and the exact
//! bytes inspected against the manifest can enter a regression fixture.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const VIEWS: [&str; 3] = ["behind", "trail", "lead"];
const MANIFEST: &str = "manifest.json";
#[derive(Clone, Copy)]
enum Asset {
    Core(&'static [u8], &'static [u8]),
    Shared,
    Metrics(usize),
    Register(usize),
    Temporal(usize, u32),
}
fn assets() -> BTreeMap<String, Asset> {
    let mut a = BTreeMap::new();
    a.insert("SharedImpact.json".into(), Asset::Shared);
    a.insert(
        "joint.bin".into(),
        Asset::Core(b"pixels", b"\x01\x06\x60\x60"),
    );
    for name in horizontal::DETECTORS {
        let (key, shape) = horizontal::signature(name).unwrap();
        a.insert(format!("native/{name}"), Asset::Core(key, shape));
    }
    for (name, shape) in [
        ("PortraitDense", &b"\x01\x02\x60\xe8\x01"[..]),
        ("PortraitSetup", b"\x01\x01\x20\x20"),
        ("PortraitPrecision", b"\x01\x02\x20\x20"),
    ] {
        a.insert(format!("native/{name}.bin"), Asset::Core(b"pixels", shape));
    }
    for (i, view) in VIEWS.iter().enumerate() {
        for (name, shape) in [
            ("Setup", b"\x01\x01\x20\x20"),
            ("BallNet", b"\x01\x03\x20\x20"),
            ("DenseBall", b"\x01\x06\x60\x60"),
            ("PrecisionNet", b"\x01\x06\x20\x20"),
        ] {
            a.insert(
                format!("ball/{view}/{name}.bin"),
                Asset::Core(b"pixels", shape),
            );
        }
        a.insert(format!("metrics/{view}.bin"), Asset::Metrics(i));
        a.insert(format!("temporal/{view}-register.bin"), Asset::Register(i));
        a.insert(
            format!("temporal/{view}-single.bin"),
            Asset::Temporal(i, 33),
        );
        a.insert(
            format!("temporal/{view}-temporal.bin"),
            Asset::Temporal(i, 429),
        );
    }
    a
}
fn inspect(kind: Asset, bytes: &[u8]) -> Result<()> {
    let field = |i: usize| {
        bytes
            .get(i..i + 4)
            .map(|s| u32::from_le_bytes(s.try_into().unwrap()))
    };
    let matches = match kind {
        Asset::Shared => return schema::shared(&data::decode(bytes)?),
        Asset::Core(name, shape) => {
            let header = &bytes[..bytes.len().min(128)];
            [name, shape, b"result"]
                .iter()
                .all(|piece| contains(header, piece))
        }
        Asset::Metrics(view) => {
            let n = field(8).ok_or("invalid metrics header")? as usize;
            bytes.starts_with(b"RTXMEAS1")
                && n > 0
                && 12 + n < bytes.len()
                && data::decode(&bytes[12..12 + n])?["view"] == VIEWS[view]
        }
        Asset::Register(view) => {
            bytes.len() == 1008 && bytes.starts_with(b"RTR1") && field(4) == Some(view as u32)
        }
        Asset::Temporal(view, width) => {
            bytes.len() > 16
                && bytes.starts_with(b"RTG1")
                && field(4) == Some(view as u32)
                && field(8) == Some(width)
                && field(12) == Some(48)
        }
    };
    require(matches, "wrong position or camera model")
}
fn inventory(pack: &Path, sealed: bool) -> Result<()> {
    require(
        !pack.is_symlink() && pack.is_dir(),
        "expected an unlinked camera pack directory",
    )?;
    let mut names: BTreeSet<PathBuf> = assets().into_keys().map(PathBuf::from).collect();
    if sealed {
        names.insert(MANIFEST.into());
    }
    let mut dirs = vec![pack.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let name = path.strip_prefix(pack)?;
            let kind = entry.file_type()?;
            require(!kind.is_symlink(), "linked camera asset")?;
            if kind.is_dir() && names.iter().any(|f| f.starts_with(name) && f != name) {
                dirs.push(path);
                continue;
            }
            if !kind.is_file() || !names.remove(name) {
                return Err(format!("unexpected camera asset {}", name.display()).into());
            }
            require(
                (1..=32 * 1024 * 1024).contains(&entry.metadata()?.len()),
                "invalid camera asset size",
            )?;
        }
    }
    if let Some(name) = names.first() {
        return Err(format!("missing camera asset {}", name.display()).into());
    }
    Ok(())
}
fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub(super) fn seal(folder: &Path) -> Result<()> {
    inventory(folder, false)?;
    let mut hashes = BTreeMap::new();
    for (name, kind) in assets() {
        let data = fs::read(folder.join(&name))?;
        inspect(kind, &data).map_err(|e| format!("{name}: {e}"))?;
        hashes.insert(name, hash(&data));
    }
    data::write_new(&folder.join(MANIFEST), &json!({"version":1,"files":hashes}))
}
pub(super) fn open(folder: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    inventory(folder, true)?;
    let manifest = fs::read(folder.join(MANIFEST))?;
    let report = data::decode(&manifest)?;
    let assets = assets();
    let files = report["files"]
        .as_object()
        .ok_or("invalid manifest files")?;
    require(
        data::keys(&report, &["version", "files"])
            && report["version"].as_u64() == Some(1)
            && files.len() == assets.len()
            && assets.keys().all(|k| files.contains_key(k)),
        "expected complete v1 camera manifest",
    )?;
    let mut checked = BTreeMap::new();
    for (name, kind) in assets {
        let data = fs::read(folder.join(&name))?;
        if files[&name] != hash(&data) {
            return Err(format!("changed sealed camera file {name}").into());
        }
        inspect(kind, &data).map_err(|e| format!("{name}: {e}"))?;
        checked.insert(name, data);
    }
    checked.insert(MANIFEST.to_string(), manifest);
    Ok(checked)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{model, Temp};
    fn fixture(pack: &Path) -> Result<()> {
        for (name, kind) in assets() {
            let bytes = match kind {
                Asset::Shared => serde_json::to_vec(&model(1))?,
                Asset::Core(input, shape) => [input, shape, b"result"].concat(),
                Asset::Metrics(i) => {
                    let header = serde_json::to_vec(&json!({"view":VIEWS[i]}))?;
                    [
                        b"RTXMEAS1".as_slice(),
                        &(header.len() as u32).to_le_bytes(),
                        &header,
                        b"tree",
                    ]
                    .concat()
                }
                Asset::Register(i) => {
                    [b"RTR1".as_slice(), &(i as u32).to_le_bytes(), &[0; 1000]].concat()
                }
                Asset::Temporal(i, width) => [
                    b"RTG1".as_slice(),
                    &(i as u32).to_le_bytes(),
                    &width.to_le_bytes(),
                    &48u32.to_le_bytes(),
                    b"tree",
                ]
                .concat(),
            };
            let path = pack.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, bytes)?;
        }
        Ok(())
    }
    #[test]
    fn bundle_round_trip_and_opt_out() -> Result<()> {
        let tmp = Temp::new();
        let root = &tmp.0;
        let dir = root.join("Model Exports");
        fs::create_dir(root.join("Fixtures"))?;
        fixture(&dir)?;
        seal(&dir)?;
        assert!(seal(&dir).is_err());
        assert_eq!(assets().len(), 32);
        let mut settings = test_settings(root);
        settings.insert("DIMPLE_RTX_DIR".into(), dir.clone());
        stage(&settings)?;
        let target = root.join("App/RTX");
        for (file, bytes) in open(&dir)? {
            assert_eq!(fs::read(target.join(file))?, bytes);
        }
        fs::write(target.join("stale"), "old")?;
        stage(&settings)?;
        assert!(!target.join("stale").exists());
        settings.remove("DIMPLE_RTX_DIR");
        stage(&settings)?;
        assert!(!target.exists());
        assert!(dir.join(MANIFEST).exists());
        Ok(())
    }
    #[test]
    fn metadata_version_hash_and_inventory() -> Result<()> {
        let tmp = Temp::new();
        let pack = &tmp.0;
        fixture(pack)?;
        seal(pack)?;
        let file = pack.join(MANIFEST);
        let manifest = data::load(&file)?;
        let mut extra = manifest.clone();
        extra["files"]["../private"] = json!("000");
        let mut wrong = manifest.clone();
        wrong["version"] = json!(true);
        for broken in [extra, wrong] {
            fs::write(&file, broken.to_string())?;
            assert!(open(pack).is_err());
        }
        fs::write(&file, manifest.to_string())?;
        let joint = pack.join("joint.bin");
        fs::write(&joint, "changed")?;
        assert!(open(pack).is_err());
        fs::remove_file(joint)?;
        assert!(open(pack).is_err());
        Ok(())
    }
    #[test]
    fn reject_links_extra_assets_and_position_swaps() -> Result<()> {
        let tmp = Temp::new();
        let pack = &tmp.0;
        fixture(pack)?;
        fs::write(pack.join("run.txt"), "")?;
        assert!(seal(pack).is_err());
        fs::remove_file(pack.join("run.txt"))?;
        #[cfg(unix)]
        {
            let joint = pack.join("joint.bin");
            let bytes = fs::read(&joint)?;
            fs::remove_file(&joint)?;
            std::os::unix::fs::symlink(pack.join("ball/trail/DenseBall.bin"), &joint)?;
            assert!(seal(pack).is_err());
            fs::remove_file(&joint)?;
            fs::write(joint, bytes)?;
        }
        fs::copy(
            pack.join("temporal/lead-single.bin"),
            pack.join("temporal/trail-single.bin"),
        )?;
        assert!(seal(pack).is_err());
        assert!(!pack.join(MANIFEST).exists());
        Ok(())
    }
}
