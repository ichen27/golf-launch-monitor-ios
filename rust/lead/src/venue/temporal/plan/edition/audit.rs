use super::*;

pub(super) fn inspect(
    root: &Path,
    split: &str,
    inventory: &mut [Value],
    clubs: usize,
    count: usize,
    files: &mut Value,
) -> Result<()> {
    let folder = root.join("video").join(split);
    let stems = (0..clubs)
        .map(|i| format!("club{i:02}"))
        .collect::<BTreeSet<_>>();
    for ext in ["json", "mp4"] {
        let mut found = BTreeSet::new();
        for file in fs::read_dir(&folder)? {
            let path = file?.path();
            if path.extension().is_some_and(|s| s == ext) {
                if let Some(stem) = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| s.starts_with("club"))
                {
                    found.insert(stem.to_owned());
                }
            }
        }
        if found != stems {
            return Err("unexpected video roster".into());
        }
    }
    let mut expected = BTreeMap::new();
    for r in inventory.iter_mut().filter(|r| r["split"] == split) {
        let key = (
            text(&r["event_id"])?.to_owned(),
            text(&r["view"])?.to_owned(),
        );
        if expected.insert(key, r).is_some() {
            return Err("repeated event/view".into());
        }
    }
    if expected.len() != count * 3 {
        return Err("unexpected inventory count".into());
    }
    for name in stems {
        let path = folder.join(format!("{name}.mp4"));
        let info = video::verify(&path)?;
        files[format!("{split}/{name}")] =
            json!({"video":info["sha256"],"receipt":digest(&path.with_extension("json"))?});
        let entries = list(&info["entries"])?;
        if entries.len() * clubs != count * 3 {
            return Err("wrong camera count".into());
        }
        for (i, e) in entries.iter().enumerate() {
            let [token, view, sha] = list(e)? else {
                return Err("wrong camera record".into());
            };
            if *view != VIEWS[i % 3] || *token != entries[i - i % 3][0] {
                return Err("invalid camera order".into());
            }
            let key = (text(token)?.to_owned(), text(view)?.to_owned());
            let row = expected.remove(&key).ok_or("unknown or duplicate camera")?;
            if (split != "test" || row.get("asset_sha256").is_some()) && row["asset_sha256"] != *sha
            {
                return Err("changed input RGB".into());
            }
            row["asset_sha256"] = sha.clone();
        }
    }
    if !expected.is_empty() {
        return Err("missing video entries".into());
    }
    Ok(())
}
pub fn camera_history(old: &[Value], variants: &[Value]) -> Result<Vec<Value>> {
    let key = |row: &Value| -> Result<Vec<String>> {
        [
            "dataset",
            "version",
            "split",
            "event_id",
            "family_id",
            "view",
        ]
        .into_iter()
        .map(|k| text(&row[k]).map(str::to_owned))
        .collect()
    };
    let covered = variants.iter().map(key).collect::<Result<BTreeSet<_>>>()?;
    let mut assets = vec![];
    for row in old {
        if row["modality"] == "numeric" {
            continue;
        }
        if row.get("asset_sha256").is_some() {
            assets.push(row.clone())
        } else if !covered.contains(&key(row)?) {
            return Err("incomplete camera exposure history".into());
        }
    }
    assets.extend_from_slice(variants);
    Ok(assets)
}
pub fn audit(root: &Path, full: bool, exposed: &[PathBuf], variants: &[PathBuf]) -> Result<Value> {
    run(root, full, exposed, variants, 39, video::COUNTS)
}
pub(super) fn run(
    root: &Path,
    full: bool,
    exposed: &[PathBuf],
    variants: &[PathBuf],
    clubs: usize,
    counts: [(&str, usize); 3],
) -> Result<Value> {
    let old = history(&video::sources(root)?.0, exposed)?;
    let protocol = root.join("protocol");
    let mut inventory = rows(&protocol.join("inventory.json"))?;
    let supplement = rows(&protocol.join("supplement.json"))?;
    let saved = protocol.join("design.json");
    if design(&inventory, &supplement, old.clone())? != load(&saved)? {
        return Err("changed split design or exposure history".into());
    }
    let mut files = json!({});
    for (k, count) in counts {
        if full || k != "test" {
            inspect(root, k, &mut inventory, clubs, count, &mut files)?
        }
    }
    let mut hashes = BTreeSet::new();
    for file in map(&files)?.values() {
        if !hashes.insert(text(&file["video"])?) {
            return Err("repeated encoded video".into());
        }
    }
    let fit = protocol.join("verified-fit.json");
    if full && fit.exists() {
        let mut earlier = files.clone();
        earlier
            .as_object_mut()
            .unwrap()
            .retain(|k, _| !k.starts_with("test/"));
        if load(&fit)?["files"] != earlier {
            return Err("training or development files changed after verification".into());
        }
    }
    if !full {
        inventory.retain(|r| r["split"] != "test")
    }
    let history = if full {
        let mut assets = vec![];
        for p in variants {
            assets.extend(rows(p)?)
        }
        Some(camera_history(&old, &assets)?)
    } else {
        None
    };
    let mut opts = splits::Options {
        three_views: true,
        check_holdout: full,
        require_hashes: true,
        exposed: history,
        ..Default::default()
    };
    let main = splits::check(&inventory, &opts)?;
    opts.three_views = false;
    opts.check_holdout = false;
    let combined = splits::check(&[inventory.as_slice(), &supplement].concat(), &opts)?;
    let report =
        json!({"main":main,"combined":combined,"files":files,"design_sha256":digest(&saved)?});
    if full {
        write_new(&protocol.join("assets.json"), &json!(inventory))?
    }
    write_new(
        &if full {
            protocol.join("verified-full.json")
        } else {
            fit
        },
        &report,
    )?;
    Ok(report)
}
