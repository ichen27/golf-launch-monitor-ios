//! Assemble the replacement three-view holdout. Authoring may use delivery
//! keys. The independent audit reads only protocol records and videos.
use super::*;
use crate::venue::flight_study::movie::rtx as video;
use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
};
mod audit;
pub use audit::{audit, camera_history};
#[cfg(test)]
mod tests;
fn rows(file: &Path) -> Result<Vec<Value>> {
    if file.extension().is_some_and(|x| x == "json") {
        return Ok(list(&load(file)?)?.to_owned());
    }
    BufReader::new(fs::File::open(file)?)
        .lines()
        .map(|line| Ok(serde_json::from_str(&line?)?))
        .collect()
}
fn history(previous: &Path, prior: &[PathBuf]) -> Result<Vec<Value>> {
    let mut old = rows(&previous.join("protocol/assets.json"))?;
    for file in prior {
        old.extend(rows(file)?)
    }
    Ok(old)
}
fn design(base: &[Value], supplement: &[Value], old: Vec<Value>) -> Result<Value> {
    let mut opts = splits::Options {
        three_views: true,
        check_holdout: true,
        exposed: Some(old),
        ..Default::default()
    };
    let main = splits::check(base, &opts)?;
    if main["test_fraction"] != 0.15 {
        return Err("incorrect test fraction".into());
    }
    opts.three_views = false;
    opts.check_holdout = false;
    let combined = splits::check(&[base, supplement].concat(), &opts)?;
    Ok(json!({"main":main,"combined":combined}))
}
fn proofs(root: &Path) -> Result<Value> {
    let mut values = json!({});
    for path in fs::read_dir(root.join("keys"))? {
        let path = path?.path();
        if path.extension().is_some_and(|x| x == "json") {
            let key = path
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("invalid key filename")?;
            values[key] = json!(digest(&path)?)
        }
    }
    Ok(values)
}
fn assignments(root: &Path, source: &Path, split: &str, inventory: &[Value]) -> Result<()> {
    let mut files = fs::read_dir(source.join("keys").join(split))?
        .map(|v| v.map(|e| e.path()))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    files.sort();
    let mut expected = inventory
        .iter()
        .filter(|v| v["split"] == split)
        .map(|v| text(&v["event_id"]))
        .collect::<Result<BTreeSet<_>>>()?;
    let mut settings = json!({});
    let mut timeline = json!({});
    let mut labels = vec![];
    for path in files {
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        for action in rows(&path)? {
            let k = text(&action["id"])?;
            if action["split"] != split || !expected.remove(k) {
                return Err("duplicate or mixed delivery keys".into());
            }
            settings[k] = json!({"club":action["club"],"teeMM":action["teeMM"]});
            timeline[k] = action["ticks"].clone();
            labels.push(action);
        }
    }
    if !expected.is_empty() {
        return Err("unpaired deliveries".into());
    }
    save(root, &format!("settings/{split}.json"), &settings)?;
    save(root, &format!("timeline/{split}.json"), &timeline)?;
    save(root, &format!("keys/{split}.json"), &json!(labels))
}
pub fn assemble(
    root: &Path,
    previous: &Path,
    fresh: &Path,
    phone: &Path,
    prior: &[PathBuf],
) -> Result<Value> {
    let old = history(previous, prior)?;
    let mut base = rows(&previous.join("protocol/assets.json"))?;
    base.retain(|v| v["split"] != "test");
    let mut pending = rows(&fresh.join("keys/inventory.json"))?;
    pending.retain(|v| v["split"] == "test");
    if base.len() != 3978 || pending.len() != 702 {
        return Err("expected full replacement cohorts".into());
    }
    let mut newids = pending
        .iter()
        .map(|v| text(&v["event_id"]).map(str::to_owned))
        .collect::<Result<BTreeSet<_>>>()?;
    base.extend(pending);
    for item in &mut base {
        item["version"] = json!("refit")
    }
    let mut supplement = vec![];
    for view in VIEWS {
        let path = phone.join(view).join(if view == "lead" {
            "frames.gray"
        } else {
            "recorded.npz"
        });
        supplement.push(json!({"dataset":"phone-capture","version":"1","event_id":"indoor-shared-7i","family_id":"indoor-shared-7i","view":view,"seed":4060000000u64,"modality":"rendered","split":"train","asset_sha256":digest(&path)?}))
    }
    let replay = previous.join("provenance/real");
    for name in ["source.jsonl", "inventory.jsonl"] {
        supplement.extend(rows(&replay.join(name))?)
    }
    let report = design(&base, &supplement, old)?;
    save(
        root,
        "protocol/sources.json",
        &json!({"previous":previous.canonicalize()?,"phone":phone.canonicalize()?}),
    )?;
    save(root, "protocol/inventory.json", &json!(base))?;
    save(root, "protocol/supplement.json", &json!(supplement))?;
    save(root, "protocol/design.json", &report)?;
    for i in 0..39 {
        let name = format!("plans/club{i:02}.json");
        let mut plan = load(&fresh.join(&name))?;
        let shots = plan["shots"].as_array_mut().ok_or("missing shot plan")?;
        shots.retain(|r| r["id"].as_str().is_some_and(|s| newids.remove(s)));
        if shots.len() != 6
            || shots
                .iter()
                .any(|v| v["frames"].as_array().is_none_or(|f| f.len() != 27))
        {
            return Err("incomplete new club".into());
        }
        save(root, &name, &plan)?
    }
    if !newids.is_empty() {
        return Err("missing replacement shots".into());
    }
    let mut src = fs::File::open(fresh.join("keys/salt.json"))?;
    let mut dest = fs::File::create_new(root.join("protocol/salt.json"))?;
    std::io::copy(&mut src, &mut dest)?;
    for (split, _) in video::COUNTS {
        assignments(
            root,
            if split == "test" { fresh } else { previous },
            split,
            &base,
        )?
    }
    save(root, "protocol/keys.json", &proofs(root)?)?;
    Ok(report)
}
/// Produce signed engineering quantities only during authoring. Check the
/// exact little-endian delivery vector before retaining any new label.
pub fn targets(root: &Path) -> Result<Value> {
    let mut seen = BTreeSet::new();
    let hashes = load(&root.join("protocol/keys.json"))?;
    for (role, n) in video::COUNTS {
        let name = format!("{role}.json");
        let path = root.join("keys").join(&name);
        if hashes[&name] != digest(&path)? {
            return Err("changed delivery keys".into());
        }
        let labels = rows(&path)?;
        if labels.len() != n {
            return Err("incomplete physical cohort".into());
        }
        let mut out = json!({});
        for batch in labels.chunks(150) {
            let events = engine(Some(batch))?;
            for (row, e) in batch.iter().zip(list(&events)?) {
                let key = delivery_key(e)?;
                let id = text(&row["id"])?;
                if e["id"] != *id
                    || row["delivery_sha256"] != key
                    || !seen.insert(key)
                    || out.get(id).is_some()
                {
                    return Err("repeated or stale physical delivery".into());
                }
                for field in ["delivery", "launch", "carry", "offline", "total"] {
                    out[id][field] = e.get(field).ok_or("incomplete engineering labels")?.clone();
                }
            }
        }
        save(root, &format!("keys/{role}-metrics.json"), &out)?;
    }
    let proof = proofs(root)?;
    save(root, "protocol/targets.json", &proof)?;
    Ok(proof)
}
