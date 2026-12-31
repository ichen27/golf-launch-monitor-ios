//! Check the compulsory full-frame panel before returning supplemental clips.
use super::*;
use crate::npz::Reader;
use std::path::{Path, PathBuf};

pub fn verify_clip(path: &Path, split: &str, full: bool) -> Result<()> {
    let seed = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.parse().ok())
        .ok_or("expected a numerical clip seed")?;
    inspect(path, split, seed, full, None)
}
pub(crate) fn inspect(
    path: &Path,
    split: &str,
    seed: u32,
    full: bool,
    expected: Option<&Trial>,
) -> Result<()> {
    let mut file = Reader::open(path)?;
    let info: Value = serde_json::from_str(&file.string("info")?).map_err(|e| e.to_string())?;
    if let Some(trial) = expected {
        trial.verify(&info, split, seed)?;
    } else {
        verify_row(&info, split, seed)?;
    }
    if full && info["crop"] != json!([0, 0, 960, 540]) {
        return Err("expected full-frame coverage clip".into());
    }
    let (truth, _) = file.float_array("truth")?;
    let (sizes, _) = file.int_array("sizes")?;
    if truth.first().copied().unwrap_or(0) == 0 || truth.first() != sizes.first() {
        return Err("empty or truncated burst".into());
    }
    Ok(())
}
pub fn full_panel(coverage: &Path, split: &str) -> Result<Vec<PathBuf>> {
    let key = format!("field-{split}");
    let start = first(&key)?;
    let rows = block(&key, 0)?;
    let base = coverage.join(split);
    let mut panel = Vec::with_capacity(MIN_VIDEO);
    for (i, trial) in rows.iter().enumerate() {
        let seed = start + i as u32;
        let path = base.join(format!("{seed}.npz"));
        if !path.is_file() {
            return Err(format!(
                "missing coverage clip {seed}.npz, expected full-frame {key}"
            ));
        }
        inspect(&path, &key, seed, true, Some(trial))?;
        panel.push(path);
    }
    Ok(panel)
}
pub fn with_panel(folder: &Path, coverage: &Path, split: &str) -> Result<Vec<PathBuf>> {
    let panel = full_panel(coverage, split)?;
    let supplemental = folder
        .file_name()
        .and_then(|p| p.to_str())
        .ok_or("invalid supplemental split")?;
    if !matches!(
        (split, supplemental),
        ("train", "train") | ("test", "test" | "benchmark")
    ) {
        return Err("unexpected supplemental split".into());
    }
    let mut clips = std::fs::read_dir(folder)
        .map_err(|e| e.to_string())?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    clips.retain(|path| path.extension().is_some_and(|ext| ext == "npz"));
    clips.sort();
    clips.extend(panel);
    Ok(clips)
}

#[test]
fn clips_must_use_matching_split_clock_and_full_frame() -> Result<()> {
    use crate::npz::Writer;
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let key = "field-train";
    let seed = first(key)?;
    let file = temp.path().join(format!("{seed}.npz"));
    let mut row = scenario(key, seed)?;
    if row["miss"] == true {
        row["shot"] = Value::Null;
    }
    let write = |crop: Value, n: usize| -> Result<()> {
        let mut info = row.clone();
        info["crop"] = crop;
        let mut writer = Writer::create(&file)?;
        writer.string("info", &info.to_string())?;
        writer.rows("truth", &[[1., 2., 3.]])?;
        writer.integers("sizes", &vec![7; n])?;
        writer.finish()
    };
    for (crop, n, full_ok, any_ok) in [
        (json!([0, 0, 960, 540]), 1, true, true),
        (json!([0, 0, 960, 540]), 2, false, false),
        (json!([0, 0, 480, 270]), 1, false, true),
    ] {
        write(crop, n)?;
        assert_eq!(verify_clip(&file, key, true).is_ok(), full_ok);
        assert_eq!(verify_clip(&file, key, false).is_ok(), any_ok);
        assert!(verify_clip(&file, "field-test", false).is_err());
        std::fs::remove_file(&file).map_err(|e| e.to_string())?;
    }
    assert!(full_panel(temp.path(), "train").is_err());
    Ok(())
}
