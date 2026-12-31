//! Reversible on-disk representation of the new Lead training captures.
//! The manifest still authenticates the original NPZ, independent of storage.
use crate::archive::npz;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Cursor, Read, Write},
    path::Path,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const FRAME: usize = 960 * 540;
const SIZE: usize = 37 * FRAME;
const MODEL: &str = "2e825c40d1094189c11da5bc564a182474e4570090f377c273577a3a54d04f70";
const ENTRY: &str = "lead-delta-v1.u8";

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn regular(path: &Path) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Ok(_) => Err(format!("expected regular file: {}", path.display())),
        Err(e) => Err(err(e)),
    }
}

fn verify(bytes: &[u8], expected: &str) -> Result<(), String> {
    if format!("{:x}", Sha256::digest(bytes)) != expected {
        return Err("original pixels.npz SHA-256 mismatch".into());
    }
    Ok(())
}

fn decode(blob: &[u8], delta: bool) -> Result<Vec<u8>, String> {
    decode_sized(
        blob,
        delta,
        FRAME,
        "{'descr': '|u1', 'fortran_order': False, 'shape': (37, 540, 960), }",
    )
}

/// Native clips are independently hashed NPZs. The old delta format is
/// deliberately restricted to its original byte stride.
pub fn read_main(dir: &Path, expected: &str) -> Result<Vec<u8>, String> {
    let path = dir.join("pixels.npz");
    if !regular(&path)? || regular(&dir.join("pixels.delta"))? {
        return Err("expected native Main NPZ".into());
    }
    let blob = fs::read(path).map_err(err)?;
    verify(&blob, expected)?;
    decode_sized(
        &blob,
        false,
        crate::camera_main::WIDTH * crate::camera_main::HEIGHT,
        "{'descr': '|u1', 'fortran_order': False, 'shape': (37, 1080, 1920), }",
    )
}
fn decode_sized(blob: &[u8], delta: bool, frame: usize, header: &str) -> Result<Vec<u8>, String> {
    let size = 37 * frame;
    let mut zip = ZipArchive::new(Cursor::new(blob)).map_err(err)?;
    if zip.len() != 1 {
        return Err("expected one pixel array".into());
    }
    let name = if delta { ENTRY } else { "frames.npy" };
    let entry = zip.by_name(name).map_err(err)?;
    let n = if delta { size } else { size + 128 };
    if entry.size() != n as u64 {
        return Err("unexpected capture length".into());
    }
    let mut pixels = Vec::with_capacity(n);
    entry
        .take((n + 1) as u64)
        .read_to_end(&mut pixels)
        .map_err(err)?;
    if pixels.len() != n {
        return Err("bad pixel stream".into());
    }
    if delta {
        for i in frame..size {
            pixels[i] = pixels[i].wrapping_add(pixels[i - frame]);
        }
    } else {
        // A byte count alone cannot distinguish transposed images or an
        // array of another dtype. Accept the pilot and current writer layout.
        if !pixels.starts_with(b"\x93NUMPY\x01\x00\x76\x00")
            || pixels[127] != b'\n'
            || std::str::from_utf8(&pixels[10..127]).map(str::trim).ok() != Some(header)
        {
            return Err("invalid Lead array header".into());
        }
        pixels.drain(..128);
    }
    Ok(pixels)
}

fn encode(mut pixels: Vec<u8>) -> Result<Vec<u8>, String> {
    if pixels.len() != SIZE {
        return Err("unexpected capture length".into());
    }
    for i in (FRAME..SIZE).rev() {
        pixels[i] = pixels[i].wrapping_sub(pixels[i - FRAME]);
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(1));
    zip.start_file(ENTRY, options).map_err(err)?;
    zip.write_all(&pixels).map_err(err)?;
    Ok(zip.finish().map_err(err)?.into_inner())
}

/// Return 37 full-range luma images, authenticated against the original
/// pixels_sha256. A corrupt delta is an error even if a redundant NPZ exists.
pub fn read(dir: &Path, expected: &str) -> Result<Vec<u8>, String> {
    let delta = dir.join("pixels.delta");
    if regular(&delta)? {
        let pixels = decode(&fs::read(delta).map_err(err)?, true)?;
        verify(&npz(&pixels)?, expected)?;
        Ok(pixels)
    } else {
        let path = dir.join("pixels.npz");
        if !regular(&path)? {
            return Err("missing pixel array".into());
        }
        let blob = fs::read(path).map_err(err)?;
        verify(&blob, expected)?;
        decode(&blob, false)
    }
}

fn pack_clip(dir: &Path, expected: &str) -> Result<(), String> {
    let path = dir.join("pixels.npz");
    let delta = dir.join("pixels.delta");
    if !regular(&path)? {
        return Ok(());
    }
    let blob = fs::read(&path).map_err(err)?;
    verify(&blob, expected)?;
    let original = decode(&blob, false)?;
    if !regular(&delta)? {
        let compressed = encode(original.clone())?;
        if compressed.len() >= blob.len() {
            return Ok(());
        }
        // Exclusive temporary file and no-clobber publication on this volume.
        let tmp = dir.join(format!(".pixels-{}.tmp", std::process::id()));
        let mut file = File::create_new(&tmp).map_err(err)?;
        let publish = || -> Result<(), String> {
            file.write_all(&compressed)
                .and_then(|_| file.sync_all())
                .map_err(err)?;
            drop(file);
            let restored = decode(&fs::read(&tmp).map_err(err)?, true)?;
            if restored != original {
                return Err("lossless readback failed".into());
            }
            verify(&npz(&restored)?, expected)?;
            fs::hard_link(&tmp, &delta).map_err(err)
        };
        let result = publish();
        fs::remove_file(&tmp).map_err(err)?;
        result?;
    } else if read(dir, expected)? != original {
        return Err("existing delta differs".into());
    }
    if !regular(&delta)? || !regular(&path)? || fs::read(&path).map_err(err)? != blob {
        return Err("capture changed while compacting".into());
    }
    File::open(dir).and_then(|d| d.sync_all()).map_err(err)?;
    fs::remove_file(path).map_err(err)
}

/// Only the historical, separately rendered four-model run may be compacted.
/// Other experiments remain self-contained NPZ baselines.
pub fn pack(root: &Path) -> Result<(), String> {
    let root = root.canonicalize().map_err(err)?;
    if !root.ends_with("lead-four-01/captures") {
        return Err("expected lead-four-01/captures".into());
    }
    let parent = root.parent().ok_or("missing run directory")?;
    let index = parent.join("scenes/collection.json");
    let clips = root.join("clips");
    if index.canonicalize().map_err(err)? != index || clips.canonicalize().map_err(err)? != clips {
        return Err("unexpected symlink in run".into());
    }
    let collection: Value = serde_json::from_slice(&fs::read(index).map_err(err)?).map_err(err)?;
    if collection["historical"] != true || collection["model_sha256"] != MODEL {
        return Err("unexpected generation model".into());
    }
    let ids: BTreeSet<_> = collection["cases"]
        .as_array()
        .ok_or("missing scene cases")?
        .iter()
        .filter_map(|c| c["id"].as_str())
        .collect();
    let mut dirs = fs::read_dir(&clips)
        .map_err(err)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    dirs.sort();
    for dir in dirs {
        if !dir.symlink_metadata().map_err(err)?.is_dir() {
            continue;
        }
        let Some(id) = dir.file_name().and_then(|v| v.to_str()) else {
            continue;
        };
        if !ids.contains(id) {
            continue;
        }
        let manifest = dir.join("manifest.json");
        if !regular(&manifest)? {
            continue;
        }
        let bytes = fs::read(&manifest).map_err(err)?;
        let m: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(e) if e.is_eof() => continue,
            Err(e) => return Err(err(e)),
        };
        if m["schema"] != "dimple-lead-physics-review-v1"
            || m["clip_id"] != id
            || m["review_only"] != true
        {
            return Err(format!("unexpected manifest for {id}"));
        }
        let sha = m["pixels_sha256"].as_str().ok_or("missing pixel hash")?;
        pack_clip(&dir, sha).map_err(|e| format!("{id}: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn verifies_before_replacing_only_completed_clips() {
        let tmp = crate::test_support::Temp::new().unwrap();
        let root = tmp.0.join("lead-four-01/captures");
        let clips = root.join("clips");
        let sample = clips.join("a");
        let incomplete = clips.join("b");
        for dir in [&sample, &incomplete] {
            fs::create_dir_all(dir).unwrap();
        }
        let scenes = root.parent().unwrap().join("scenes");
        fs::create_dir(&scenes).unwrap();
        let index = scenes.join("collection.json");
        let mut c =
            json!({"historical":false,"model_sha256":MODEL,"cases":[{"id":"a"},{"id":"b"}]});
        fs::write(&index, c.to_string()).unwrap();
        assert!(pack(&root).is_err());
        c["historical"] = json!(true);
        fs::write(index, c.to_string()).unwrap();
        let mut state = 23_u32;
        let image: Vec<_> = (0..FRAME)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 24) as u8
            })
            .collect();
        let mut pixels = image.repeat(37);
        pixels[2 * FRAME - 1] = 255;
        pixels[3 * FRAME - 1] = 0;
        let npz_file = sample.join("pixels.npz");
        let blob = npz(&pixels).unwrap();
        let hash = format!("{:x}", Sha256::digest(&blob));
        fs::write(&npz_file, &blob).unwrap();
        assert_eq!(read(&sample, &hash).unwrap().len(), SIZE);
        fs::write(incomplete.join("pixels.npz"), b"partial").unwrap();
        fs::write(incomplete.join("manifest.json"), b"{").unwrap();
        let manifest = sample.join("manifest.json");
        let mut m = json!({"schema":"dimple-lead-physics-review-v1","review_only":true,"clip_id":"a","pixels_sha256":"bad"});
        fs::write(&manifest, m.to_string()).unwrap();
        assert!(pack(&root).is_err() && npz_file.is_file());
        m["pixels_sha256"] = json!(hash);
        fs::write(&manifest, m.to_string()).unwrap();
        pack(&root).unwrap();
        pack(&root).unwrap();
        assert!(!npz_file.exists() && incomplete.join("pixels.npz").exists());
        assert!(read(&sample, &hash).unwrap() == pixels);
        assert!(read(&sample, "wrong").is_err());
        fs::write(sample.join("pixels.delta"), b"bad").unwrap();
        fs::write(&npz_file, blob).unwrap();
        assert!(pack(&root).is_err() && npz_file.exists());
    }
}
