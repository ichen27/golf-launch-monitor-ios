//! Check local NativeSweep bytes against the reviewed Lead source in
//! vision/omni_eval.py and vision/shared_rig.py at 2bbea15. The enrolled plan
//! binds both the scene receipt and the digest of all variant files.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

pub const PLAN_SHA256: &str = "1baf571c1da177bde83b3a702658c52c7acfa12136bc01278bd72dd191826a71";
pub fn relative(base: &Path, file: &Path) -> Result<String, String> {
    let (base, file) = (
        base.canonicalize().map_err(|e| e.to_string())?,
        file.canonicalize().map_err(|e| e.to_string())?,
    );
    let common = base
        .components()
        .zip(file.components())
        .take_while(|(a, b)| a == b)
        .count();
    let mut path = PathBuf::new();
    for _ in base.components().skip(common) {
        path.push("..")
    }
    path.extend(file.components().skip(common));
    let name = path.to_str().ok_or("invalid path")?;
    if name.contains(['@', '\n', '\r']) {
        return Err("unsupported asset path".into());
    }
    Ok(name.to_owned())
}
const VENUES: [&str; 4] = ["Fairway", "Range", "Home", "Bay"];

fn direct(path: &Path) -> Result<(), String> {
    if path.canonicalize().as_deref().ok() != Some(path) {
        return Err(format!("missing or indirect asset {}", path.display()));
    }
    Ok(())
}

fn digest(path: &Path) -> Result<Sha256, String> {
    direct(path)?;
    if !path.is_file() {
        return Err(format!("expected regular file {}", path.display()));
    }
    let mut hash = Sha256::new();
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    io::copy(&mut file, &mut hash).map_err(|e| e.to_string())?;
    Ok(hash)
}

// In the approved package, each sorted relative path plus NUL is followed
// by its raw 32-byte digest. Changing a name alone also changes the receipt.
pub(crate) fn fingerprint(base: &Path, mut files: Vec<PathBuf>) -> Result<String, String> {
    files.sort();
    let mut hash = Sha256::new();
    for path in files {
        let rel = path.strip_prefix(base).map_err(|e| e.to_string())?;
        // A literal backslash in a Unix filename must not alias a directory.
        for (i, name) in rel.iter().enumerate() {
            if i != 0 {
                hash.update(b"/");
            }
            hash.update(name.to_str().ok_or("invalid scene asset name")?.as_bytes());
        }
        hash.update([0]);
        hash.update(digest(&path)?.finalize());
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub(crate) fn files_under(dir: &Path, paths: &mut Vec<PathBuf>, venue: bool) -> Result<(), String> {
    direct(dir)?;
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_symlink() {
            return Err(format!("indirect package entry {}", path.display()));
        }
        if venue && path.is_dir() {
            files_under(&path, paths, true)?;
        } else if venue {
            if path.file_name().is_some_and(|s| s == ".DS_Store")
                || path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("md"))
            {
                continue;
            }
            paths.push(path);
        } else if !path.file_name().is_some_and(|s| s == "plan.json") {
            paths.push(path);
        }
    }
    Ok(())
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    direct(path)?;
    if !path.is_file() {
        return Err(format!("missing manifest {}", path.display()));
    }
    fs::read(path).map_err(|e| e.to_string())
}

pub(crate) fn verify_rig(root: &Path, expected: &Value) -> Result<(), String> {
    let mut files = BTreeMap::new();
    for name in [
        "assets/blue_R.usdc",
        "assets/7i_R.usdc",
        "animated/Iron.usdc",
        "shot.json",
        "Actor.usda",
    ] {
        files.insert(name, format!("{:x}", digest(&root.join(name))?.finalize()));
    }
    // The original receipt hashes the sorted JSON map with exactly these
    // spaces. Names are fixed ASCII literals and values are hexadecimal.
    let entries = files
        .iter()
        .map(|(name, sha)| format!(r#""{name}": "{sha}""#))
        .collect::<Vec<_>>()
        .join(", ");
    let id = format!("{:x}", Sha256::digest(format!("{{{entries}}}").as_bytes()));
    let manifest: Value =
        serde_json::from_slice(&read(&root.join("manifest.json"))?).map_err(|e| e.to_string())?;
    if expected != &id
        || manifest
            != json!({"id":id,"files":files,"frames":593,"fps":240,"impact":324,"ball_center_m":[0,0,0.021335]})
    {
        return Err("unrecognized golfer, equipment or animation manifest".into());
    }
    Ok(())
}

/// Verify the supplied collection's package receipt, all rig files, venue
/// components including textures and every planned motion and derivative.
pub fn verify(root: &Path, expected: &Value) -> Result<(), String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let variants = root.join("Variants");
    let raw = read(&variants.join("plan.json"))?;
    if format!("{:x}", Sha256::digest(&raw)) != PLAN_SHA256 {
        return Err("unapproved NativeSweep motion plan".into());
    }
    let plan: Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if &plan["scene"] != expected || expected["release"] != "coupled-7i-1" {
        return Err("scene receipt does not match the approved motion plan".into());
    }
    let release = root.join("Release");
    verify_rig(&release.join("Rig"), &expected["rig"])?;
    let common =
        ["venues.json", "Motion.usda", "physics.json", "level.json"].map(|p| release.join(p));
    if expected["components"]["flight and motion"] != fingerprint(&release, common.to_vec())? {
        return Err("flight or common motion assets have changed".into());
    }
    for venue in VENUES {
        let mut files = Vec::new();
        files_under(&release.join(venue), &mut files, true)?;
        if expected["components"][venue] != fingerprint(&release, files)? {
            return Err(format!("changed {venue} venue assets"));
        }
    }
    let mut files = Vec::new();
    files_under(&variants, &mut files, false)?;
    if plan["files"] != fingerprint(&variants, files)? {
        return Err("changed NativeSweep motions, equipment or derived files".into());
    }
    let shots = plan["shots"].as_array().ok_or("missing motion family")?;
    let mut ids = BTreeSet::new();
    let mut clubs = BTreeSet::new();
    for row in shots {
        ids.insert(row["id"].as_str().ok_or("missing motion id")?);
        clubs.insert(row["club"].as_str().ok_or("missing club name")?);
        if row["max_wrist_gap_mm"]
            .as_f64()
            .ok_or("missing wrist gap")?
            > 0.4
            || row["min_sole_mm"]
                .as_f64()
                .ok_or("missing sole clearance")?
                < 0.
        {
            return Err("motion outside reviewed rig tolerances".into());
        }
    }
    if shots.len() != 52 || ids.len() != 52 || clubs.len() != 13 {
        return Err("incomplete motion family".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_pins_paths_and_contents() {
        let tmp = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("lead-package-check-{}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        let a = tmp.join("A");
        let b = tmp.join("B");
        fs::write(&a, b"model").unwrap();
        fs::write(&b, b"rig").unwrap();
        let hash = fingerprint(&tmp, vec![a.clone(), b.clone()]).unwrap();
        assert_eq!(hash, fingerprint(&tmp, vec![b.clone(), a.clone()]).unwrap());
        fs::write(&b, b"edited").unwrap();
        assert_ne!(hash, fingerprint(&tmp, vec![a.clone(), b.clone()]).unwrap());
        fs::remove_file(&b).unwrap();
        assert!(fingerprint(&tmp, vec![b.clone()]).is_err());
        fs::write(&b, b"model").unwrap();
        assert_ne!(
            fingerprint(&tmp, vec![a.clone()]).unwrap(),
            fingerprint(&tmp, vec![b]).unwrap()
        );
        #[cfg(unix)]
        {
            let link = tmp.join("link");
            std::os::unix::fs::symlink(a, &link).unwrap();
            assert!(fingerprint(&tmp, vec![link]).is_err());
        }
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    #[ignore = "requires private NativeSweep and Lead pilot under LEAD_PACKAGE and LEAD_RUNS"]
    fn native_sweep() {
        let root = PathBuf::from(std::env::var_os("LEAD_PACKAGE").expect("set LEAD_PACKAGE"));
        let runs = PathBuf::from(std::env::var_os("LEAD_RUNS").expect("set LEAD_RUNS"));
        let mut book: Value = serde_json::from_slice(
            &read(
                &runs
                    .canonicalize()
                    .unwrap()
                    .join("lead-scenes-01/collection.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(book["plan_sha256"], PLAN_SHA256);
        verify(&root, &book["package"]).unwrap();
        book["package"]["components"]["Range"] = json!("modified");
        assert!(verify(&root, &book["package"]).is_err());
    }
}
