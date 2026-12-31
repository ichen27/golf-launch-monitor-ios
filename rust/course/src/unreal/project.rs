//! Only validated, named project files are staged. The editor never executes
//! scripts from an old package or extracts archive paths.
use super::*;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read, Write};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};
const PROJECT: &[&str] = &[
    "Cove.uproject",
    "README.md",
    "Config/DefaultEngine.ini",
    "Plugins/CoveCapture/CoveCapture.uplugin",
    "Plugins/CoveCapture/Shaders/TURF.ush",
    "Plugins/CoveCapture/Shaders/WATER.ush",
    "Plugins/CoveCapture/Shaders/SKY.ush",
    "Plugins/CoveCapture/Source/CoveCapture/CoveCapture.Build.cs",
    "Plugins/CoveCapture/Source/CoveCapture/Private/CoveCapture.cpp",
    "Plugins/CoveCapture/Source/CoveCapture/Private/CoveMaterials.h",
    "Plugins/CoveCapture/Source/CoveCapture/Private/CoveGeometry.h",
];
const STATIC: &[&str] = &[
    "Ground.jpg",
    "Sky.jpg",
    "Ryegrass.png",
    "frames.json",
    "Details.json",
    "Components.usdc",
    "Cove.usda",
    "CoveMeshes.zip",
];
fn template() -> PathBuf {
    repo().join("studies/cove/unreal")
}
pub fn install(root: &Path) -> Result<()> {
    fs::create_dir_all(root.join("Content"))?;
    for name in PROJECT {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        let mut out = fs::File::create_new(path)?;
        out.write_all(&fs::read(template().join(name))?)?;
    }
    Ok(())
}
fn member<R: Read + std::io::Seek>(
    src: &mut ZipArchive<R>,
    name: &str,
    limit: u64,
) -> Result<Vec<u8>> {
    let mut f = src.by_name(name)?;
    if !f.is_file() || f.size() > limit || f.is_symlink() {
        return Err(format!("unexpected member {name}").into());
    }
    let mut bytes = Vec::new();
    (&mut f).take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != f.size() {
        return Err(format!("invalid size for {name}").into());
    }
    Ok(bytes)
}
fn safe(s: &str) -> bool {
    !s.is_empty() && s.len() <= 80 && s.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric())
}
fn vector(p: &Value) -> Result<V> {
    let a = V::from_array(serde_json::from_value::<[f64; 3]>(p.clone())?);
    if !a.is_finite() {
        return Err("non-finite pose".into());
    }
    Ok(a)
}
fn check_poses(value: &Value) -> Result<()> {
    let rows = value
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= 100_000)
        .ok_or("invalid pose count")?;
    for row in rows {
        if row.as_array().map(Vec::len) != Some(3)
            || vector(&row[0])?.abs().max_element() > 1e8
            || row[1].as_f64().is_none_or(|v| v.abs() > 360.)
            || vector(&row[2])?.min_element() <= 0.
        {
            return Err("invalid component placement".into());
        }
    }
    Ok(())
}
fn buffers(bytes: &[u8], output: Option<&Path>) -> Result<Value> {
    let mut cache = ZipArchive::new(Cursor::new(bytes))?;
    let data = member(&mut cache, "manifest.json", 8 << 20)?;
    let rows: Vec<Value> = serde_json::from_slice(&data)?;
    if rows.is_empty() || rows.len() > 256 || cache.len() != 1 + 2 * rows.len() {
        return Err("unrecognized native cache".into());
    }
    let mut names = BTreeSet::new();
    let mut size = 0;
    for row in &rows {
        let name = row["name"].as_str().ok_or("missing component name")?;
        if !safe(name)
            || !names.insert(name)
            || !matches!(row["surface"].as_str(), Some("ground" | "water" | "color"))
        {
            return Err("invalid or duplicate component".into());
        }
        check_poses(&row["poses"])?;
        let verts = member(&mut cache, &format!("{name}.vertices"), 128 << 20)?;
        let indices = member(&mut cache, &format!("{name}.indices"), 128 << 20)?;
        size += verts.len() + indices.len();
        if size > 512 << 20
            || verts.is_empty()
            || indices.is_empty()
            || !verts.len().is_multiple_of(44)
            || !indices.len().is_multiple_of(12)
            || indices
                .as_chunks::<4>()
                .0
                .iter()
                .any(|b| u32::from_le_bytes(*b) as usize >= verts.len() / 44)
            || verts
                .as_chunks::<4>()
                .0
                .iter()
                .any(|b| !f32::from_le_bytes(*b).is_finite())
        {
            return Err(format!("invalid native buffers for {name}").into());
        }
        if let Some(folder) = output {
            fs::write(folder.join(format!("{name}.vertices")), verts)?;
            fs::write(folder.join(format!("{name}.indices")), indices)?;
        }
    }
    Ok(Value::Array(rows))
}
fn lens(p: &Value) -> Result<Value> {
    let (_, f) = camera(p)?;
    let eye = point(&p["eye"])?;
    let target = point(&p["aim"])?;
    let order = |v: V| [v.y, v.x, v.z];
    Ok(json!({"eye":order(eye),"aim":order(target),"fov":2.*(18./f).atan().to_degrees()}))
}
fn capture_plan(root: &Path, pieces: Value) -> Result<Value> {
    let frames: Vec<Value> = serde_json::from_slice(&fs::read(root.join("frames.json"))?)?;
    let details: Views = serde_json::from_slice(&fs::read(root.join("Details.json"))?)?;
    if frames.len() != 264 || details.len() != 4 || pieces.as_array().unwrap().len() != 33 {
        return Err("expected 33 groups, 264 drive poses and 4 inspection views".into());
    }
    let frames = frames.iter().map(lens).collect::<Result<Vec<_>>>()?;
    let mut views = serde_json::Map::new();
    for name in ["tee", "bunker", "green", "water"] {
        views.insert(
            name.into(),
            lens(details.get(name).ok_or("missing inspection camera")?)?,
        );
    }
    Ok(json!({"parts":pieces,"frames":frames,"details":views}))
}
fn import_plan(mut pieces: Value, only: &[String], mesh_root: Option<&str>) -> Result<Value> {
    if let Some(path) = mesh_root {
        let Some(suffix) = path.strip_prefix("/Game/") else {
            return Err("expected a /Game/ mesh directory".into());
        };
        if !suffix.split('/').all(safe) {
            return Err("invalid mesh directory".into());
        }
    }
    if !only.is_empty() {
        let selected = BTreeSet::from_iter(only.iter().map(String::as_str));
        let parts = pieces.as_array_mut().ok_or("expected component list")?;
        parts.retain(|p| p["name"].as_str().is_some_and(|n| selected.contains(n)));
        if parts.len() != selected.len() {
            return Err("requested component does not exist".into());
        }
    }
    Ok(json!({"parts":pieces,"meshRoot":mesh_root.unwrap_or_default()}))
}
pub fn prepare(root: &Path) -> Result<PathBuf> {
    stage(root, |pieces| capture_plan(root, pieces))
}
/// Import selected components into a fresh editable level, without a camera pass.
/// By default each occurrence is separately editable. A content folder opts in
/// to shared static meshes for repeated elements.
pub fn prepare_import(root: &Path, only: &[String], mesh_root: Option<&str>) -> Result<PathBuf> {
    stage(root, |pieces| import_plan(pieces, only, mesh_root))
}
fn stage(root: &Path, plan: impl FnOnce(Value) -> Result<Value>) -> Result<PathBuf> {
    let dest = root.join("CoveNative");
    if dest.symlink_metadata().is_ok() {
        return Err("move the previous CoveNative directory before preparing".into());
    }
    let tmp = tempfile::tempdir_in(root)?;
    let pieces = buffers(&fs::read(root.join("CoveMeshes.zip"))?, Some(tmp.path()))?;
    let config = plan(pieces)?;
    for name in ["Ground.jpg", "Sky.jpg", "Ryegrass.png"] {
        if !root.join(name).is_file() {
            return Err(format!("missing {name}").into());
        }
    }
    fs::write(tmp.path().join("scene.json"), serde_json::to_vec(&config)?)?;
    fs::rename(tmp.path(), &dest)?;
    Ok(dest)
}
/// Build a clean portable archive from the specified authored project or a
/// previous distribution. Check every retained member by its original hash.
pub fn package(input: &Path, target: &Path) -> Result<()> {
    let mut source = if input.is_file() {
        Some(ZipArchive::new(fs::File::open(input)?)?)
    } else {
        None
    };
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    let mut dest = ZipWriter::new(file.as_file_mut());
    let mut hashes = BTreeMap::new();
    for name in STATIC.iter().chain(PROJECT) {
        let path = format!("Cove/{name}");
        let data = if STATIC.contains(name) {
            match &mut source {
                Some(src) => member(src, &path, 512 << 20)?,
                None => fs::read(input.join(name))?,
            }
        } else {
            fs::read(template().join(name))?
        };
        if *name == "CoveMeshes.zip" {
            buffers(&data, None)?;
        }
        hashes.insert(path.clone(), Sha256::digest(&data));
        dest.start_file(
            path,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
        )?;
        dest.write_all(&data)?;
    }
    dest.finish()?;
    let mut saved = ZipArchive::new(file.reopen()?)?;
    if saved.len() != hashes.len() {
        return Err("incomplete archive".into());
    }
    for (key, expected) in hashes {
        if Sha256::digest(member(&mut saved, &key, 512 << 20)?) != expected {
            return Err("archived data changed".into());
        }
    }
    file.persist_noclobber(target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_import_checks_names_roots_and_keeps_all_poses() -> Result<()> {
        let rows = json!([{"name":"Green_02","poses":[1]},{"name":"cypress","poses":[2,3,4]}]);
        let cypress = import_plan(rows.clone(), &["cypress".into()], None)?;
        assert_eq!(cypress["parts"], json!([rows[1]]));
        assert_eq!(cypress["meshRoot"], "");
        assert!(cypress.get("frames").is_none());
        let all = import_plan(rows.clone(), &[], Some("/Game/Study/Tree_01"))?;
        assert_eq!(all["parts"], rows);
        assert_eq!(all["meshRoot"], "/Game/Study/Tree_01");
        assert!(import_plan(rows.clone(), &["unknown".into()], None).is_err());
        for path in [
            "/Game",
            "/Game/",
            "/Game/../escape",
            "/Game/a//b",
            "Cove",
            "/Engine/x",
        ] {
            assert!(import_plan(rows.clone(), &[], Some(path)).is_err());
        }
        Ok(())
    }
    #[test]
    fn safe_cove_package_has_immutable_stage_assets_and_matched_tracks() -> Result<()> {
        let root = repo().join("studies/cove/media");
        let published = root.join("Cove.zip");
        let checksum = fs::read_to_string(root.join("Cove.zip.sha256"))?;
        assert_eq!(
            checksum.trim(),
            format!("{:x}  Cove.zip", Sha256::digest(fs::read(&published)?))
        );
        let mut archived = ZipArchive::new(fs::File::open(published)?)?;
        assert_eq!(archived.len(), STATIC.len() + PROJECT.len());
        // These assets were distributed in studies/cove/media/Cove.zip at
        // cec19469. Updating the project source and zip digest must not change
        // an original texture, geometry buffer, camera pose or engine setting.
        let baseline = include_str!("retained.sha256")
            .lines()
            .map(|line| line.split_once("  ").unwrap())
            .map(|(digest, name)| (name, digest))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(baseline.len(), STATIC.len() + 1);
        for name in STATIC.iter().copied().chain(["Config/DefaultEngine.ini"]) {
            let mut entry = archived.by_name(&format!("Cove/{name}"))?;
            let mut hash = Sha256::new();
            std::io::copy(&mut entry, &mut hash)?;
            assert_eq!(
                format!("{:x}", hash.finalize()),
                baseline[name],
                "changed {name}"
            );
        }
        for name in PROJECT {
            let bytes = member(&mut archived, &format!("Cove/{name}"), 2 << 20)?;
            assert!(
                bytes == fs::read(template().join(name))?,
                "archived source differs: {name}"
            );
        }
        let d = tempfile::tempdir()?;
        let file = d.path().join("Cove.zip");
        package(&root.join("Cove.zip"), &file)?;
        let mut z = ZipArchive::new(fs::File::open(file)?)?;
        assert_eq!(z.len(), STATIC.len() + PROJECT.len());
        for n in 0..z.len() {
            let mut src = z.by_index(n)?;
            assert!(src.enclosed_name().is_some());
            let key = src
                .name()
                .strip_prefix("Cove/")
                .ok_or("bad prefix")?
                .to_owned();
            assert!(!key.ends_with(".py"));
            let mut bytes = vec![];
            src.read_to_end(&mut bytes)?;
            if PROJECT.contains(&key.as_str()) {
                assert!(
                    bytes == fs::read(template().join(&key))?,
                    "template mismatch: {key}"
                );
            }
            match key.as_str() {
                "Config/DefaultEngine.ini" => {
                    assert!(!std::str::from_utf8(&bytes)?.contains("SecurityToken"))
                }
                "Cove.usda" => {
                    let scene = std::str::from_utf8(&bytes)?;
                    for v in [
                        "endTimeCode = 263",
                        "timeCodesPerSecond = 24",
                        "metersPerUnit = 0.01",
                    ] {
                        assert!(scene.contains(v))
                    }
                    assert!(!scene.contains("/Volumes/") && !scene.contains("/Users/"));
                }
                "frames.json" => assert_eq!(
                    serde_json::from_slice::<Value>(&bytes)?,
                    serde_json::from_slice::<Value>(&fs::read(root.join("frames.json"))?)?
                ),
                "Details.json" => {
                    let details: Value = serde_json::from_slice(&bytes)?;
                    let views: Vec<Value> =
                        serde_json::from_slice(&fs::read(root.join("stills.json"))?)?;
                    for (k, v) in ["tee", "bunker", "green", "water"].into_iter().zip(views) {
                        assert_eq!(details[k], v);
                    }
                }
                "CoveMeshes.zip" => {
                    let parts = buffers(&bytes, None)?;
                    let rows = parts.as_array().unwrap();
                    assert_eq!(rows.len(), 33);
                    assert_eq!(
                        rows.iter()
                            .map(|p| p["poses"].as_array().unwrap().len())
                            .sum::<usize>(),
                        1849
                    );
                    assert_eq!(rows.iter().filter(|p| p["surface"] == "ground").count(), 19);
                }
                _ => assert!(bytes.len() > 100),
            }
        }
        Ok(())
    }
    #[test]
    fn staging_rejects_corrupt_indices_and_unsafe_paths() -> Result<()> {
        for (name, idx) in [("../target", 0_u32), ("valid", 1)] {
            let mut file = ZipWriter::new(Cursor::new(Vec::<u8>::new()));
            let opts = SimpleFileOptions::default();
            file.start_file("manifest.json", opts)?;
            serde_json::to_writer(
                &mut file,
                &json!([{"name":name,"surface":"color","poses":[[[0,0,0],0,[1,1,1]]]}]),
            )?;
            file.start_file(format!("{name}.indices"), opts)?;
            file.write_all(&idx.to_le_bytes().repeat(3))?;
            file.start_file(format!("{name}.vertices"), opts)?;
            file.write_all(&[0; 44])?;
            assert!(buffers(file.finish()?.get_ref(), None).is_err());
        }
        Ok(())
    }
}
