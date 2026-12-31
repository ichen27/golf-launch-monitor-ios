//! Archived model fitting. Keep distinct evaluation and training identities
//! and reject unexpected fields before opening any blind input frame.
use super::*;
use crate::venue::flight_study::splits;
use detector::{Ensemble, Packs};
use image::{BASIC, FULL};
use motion::Frame;
use sha2::{Digest, Sha256};
const INPUTS: [&str; 8] = [
    "RUN.md",
    "phone.jsonl",
    "train-phone.json",
    "blind-phone.json",
    "movies.json",
    "bays/inventory.jsonl",
    "bays/train.json",
    "bays/blind.json",
];

pub(super) fn manifest(files: &[&Path]) -> Result<(Vec<Value>, Value)> {
    let mut all = Vec::new();
    for path in files {
        for line in fs::read_to_string(path)?
            .lines()
            .filter(|s| !s.trim().is_empty())
        {
            all.push(parse(line.as_bytes())?);
        }
    }
    let check = splits::check(
        &all,
        &splits::Options {
            holdouts: BTreeSet::from(["session_id"]),
            require_hashes: true,
            ..Default::default()
        },
    )?;
    Ok((all, check))
}
pub(super) fn collect(root: &Path, files: &[&str]) -> Result<Vec<Value>> {
    let mut rows = vec![];
    for k in files {
        rows.extend_from_slice(list(&load(&safe(root, k)?)?)?);
    }
    Ok(rows)
}
pub(super) fn checksums(root: &Path, files: &[&str]) -> Result<Value> {
    let mut record = json!({});
    for k in files {
        record[*k] = json!(digest(&safe(root, k)?)?)
    }
    Ok(record)
}
pub(super) fn serialize(path: &Path, v: &impl serde::Serialize) -> Result<()> {
    let mut out = std::io::BufWriter::new(fs::File::create_new(path)?);
    serde_json::to_writer(&mut out, v)?;
    Ok(out.flush()?)
}
fn freeze<const N: usize>(out: &Path, models: &Ensemble<N>) -> Result<()> {
    for (name, trees) in models {
        if N == BASIC {
            for (tree, seed) in trees.iter().zip(SEEDS) {
                serialize(&out.join(format!("{name}-{seed}.json")), tree)?;
            }
        } else {
            serialize(&out.join(format!("{name}.json")), trees)?
        }
    }
    let mut lock = json!({});
    for entry in fs::read_dir(out)? {
        let e = entry?;
        lock[e.file_name().to_str().ok_or("invalid name")?] = json!(digest(&e.path())?);
    }
    save(&out.join("freeze.json"), &lock)
}
pub(super) fn center(r: &Value) -> Result<Option<[f64; 2]>> {
    let xy = must(r, "center")?;
    if xy.is_null() {
        return Ok(None);
    }
    let p: [f64; 2] = serde_json::from_value(xy.clone())?;
    if !p.iter().all(|z| z.is_finite()) {
        return Err("invalid training center".into());
    }
    Ok(Some(p))
}
pub(super) fn stem(r: &Value) -> Result<&str> {
    let k = text(&r["stem"])?;
    if k.is_empty() || Path::new(k).file_name().and_then(|s| s.to_str()) != Some(k) {
        return Err("invalid stem".into());
    }
    Ok(k)
}
fn view(r: &Value) -> Result<&str> {
    let v = text(&r["view"])?;
    if !VIEWS.contains(&v) {
        return Err("invalid view".into());
    }
    Ok(v)
}
fn frame_path(folder: &Path, r: &Value) -> Result<PathBuf> {
    let file = safe(folder, &format!("{}.npy", stem(r)?))?;
    if file.canonicalize()?.parent() != Some(folder.canonicalize()?.as_path()) {
        return Err("frame outside dataset".into());
    }
    Ok(file)
}
pub fn raster(path: &Path, sha: &str, crop_bottom: bool) -> Result<(Frame, usize)> {
    let data = fs::read(path)?;
    if format!("{:x}", Sha256::digest(&data)) != sha {
        return Err("frame changed".into());
    }
    let np = npyz::NpyFile::new(&data[..])?;
    let &[h, w, 3] = np.shape() else {
        return Err("expected RGB frame".into());
    };
    if np.order() != npyz::Order::C
        || h == 0
        || w == 0
        || h.checked_mul(w).is_none_or(|n| n > data.len() as u64 / 3)
    {
        return Err("invalid frame dimensions".into());
    }
    let (height, width) = (h as usize, w as usize);
    let start = if crop_bottom { height / 2 } else { 0 };
    let mut bytes = np.into_vec::<u8>()?;
    bytes.drain(..start * width * 3);
    let image = Frame {
        width,
        height: height - start,
        bytes,
    };
    image.validate(3)?;
    Ok((image, start))
}
pub fn npy(frame: &Frame) -> Result<Vec<u8>> {
    frame.validate(3)?;
    let mut out = b"\x93NUMPY\x01\x00".to_vec();
    let mut header = format!(
        "{{'descr': '|u1', 'fortran_order': False, 'shape': ({}, {}, 3), }}",
        frame.height, frame.width
    );
    header.push_str(&" ".repeat(64 - (header.len() + 11) % 64));
    header.push('\n');
    out.extend((header.len() as u16).to_le_bytes());
    out.extend(header.as_bytes());
    out.extend(&frame.bytes);
    Ok(out)
}
pub fn paired_check(rows: &[Value]) -> Result<BTreeSet<&str>> {
    let mut seen = BTreeSet::new();
    let mut pairs: BTreeMap<&str, Value> = BTreeMap::new();
    for row in rows {
        let name = stem(row)?;
        if !seen.insert(name) {
            return Err("repeated training example".into());
        }
        let xy = center(row)?;
        let mode = text(&row["mode"])?;
        match (text(&row["domain"])?, mode) {
            ("phone", "real") => continue,
            (d @ ("paired" | "omni"), "raw" | "finished") => {
                let k = name
                    .strip_suffix(&format!("_{mode}"))
                    .ok_or("missing variant suffix")?;
                pairs.entry(k).or_default()[mode] = json!([d, view(row)?, must(row, "group")?, xy]);
            }
            _ => return Err("unknown training source".into()),
        }
    }
    if pairs.is_empty() || pairs.values().any(|v| v["raw"] != v["finished"]) {
        return Err("mismatched synthetic training pairs".into());
    }
    Ok(seen)
}
fn transfer_inputs(
    folder: &Path,
    inventory: &Path,
    train: &[Value],
    blind: &[Value],
) -> Result<Value> {
    let (_, report) = manifest(&[inventory])?;
    paired_check(train)?;
    if blind.is_empty() {
        return Err("empty evaluation roster".into());
    }
    let mut files = json!({});
    let mut training = BTreeSet::new();
    for (is_train, rows) in [(true, train), (false, blind)] {
        for row in rows {
            let name = stem(row)?;
            if files.get(name).is_some() {
                return Err("duplicate frame identity".into());
            }
            let sha = digest(&frame_path(folder, row)?)?;
            if is_train {
                training.insert(sha.clone());
            } else if training.contains(&sha) {
                return Err("repeated frame across splits".into());
            }
            files[name] = json!(sha);
        }
    }
    Ok(
        json!({"inventory":report,"frames":files,"training":digest(&folder.join("train.json"))?,"roster":digest(&folder.join("blind.json"))?}),
    )
}
pub fn infer(
    folder: &Path,
    rows: &[Value],
    files: &Value,
    models: &Ensemble<BASIC>,
) -> Result<Value> {
    let mut results = json!({});
    for r in rows {
        let name = stem(r)?;
        if keys(r)? != BTreeSet::from(["stem", "domain", "group", "mode", "view"])
            || results.get(name).is_some()
        {
            return Err("blind roster contains labels or duplicates".into());
        }
        let (f, dy) = raster(
            &frame_path(folder, r)?,
            text(&files[name])?,
            view(r)? == "behind",
        )?;
        results[name] = detector::detect(&f, dy, models)?;
    }
    Ok(results)
}
pub fn transfer_archived(
    folder: &Path,
    output: &Path,
    inventory: &Path,
    alternate: Option<&Path>,
) -> Result<()> {
    let train = collect(folder, &["train.json"])?;
    let blind = collect(folder, &["blind.json"])?;
    let inputs = transfer_inputs(folder, inventory, &train, &blind)?;
    let files = &inputs["frames"];
    let mut packs = Packs::new();
    for row in &train {
        let (f, dy) = raster(
            &frame_path(folder, row)?,
            text(&files[stem(row)?])?,
            view(row)? == "behind",
        )?;
        let pack = packs
            .entry(format!("{}-{}", text(&row["domain"])?, text(&row["mode"])?))
            .or_default();
        image::basic(&f)?.examples(pack, center(row)?.map(|[x, y]| [x, y - dy as f64]));
    }
    let models = detector::fit_archived(&packs, false)?;
    let predictions = infer(folder, &blind, files, &models)?;
    if let Some(other) = alternate {
        let second = collect(other, &["sensitivity-roster.json"])?;
        let expected = blind
            .iter()
            .filter(|r| r["view"] == "trail" && r["domain"] == "replay")
            .map(stem)
            .collect::<Result<BTreeSet<_>>>()?;
        if expected.is_empty()
            || second.iter().map(stem).collect::<Result<BTreeSet<_>>>()? != expected
            || second.iter().any(|r| r["view"] != "trail")
        {
            return Err("expected same Trail clips at second frame".into());
        }
        let used = train
            .iter()
            .map(|r| text(&files[stem(r)?]))
            .collect::<Result<BTreeSet<_>>>()?;
        let mut alt = json!({});
        for row in &second {
            let sha = digest(&frame_path(other, row)?)?;
            if used.contains(sha.as_str()) {
                return Err("invalid alternate input".into());
            }
            alt[stem(row)?] = json!(sha);
        }
        save(
            &other.join("sensitivity.json"),
            &infer(other, &second, &alt, &models)?,
        )?;
    }
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?
    }
    fs::create_dir(output)?;
    save(&output.join("inputs.json"), &inputs)?;
    save(&output.join("blind-predictions.json"), &predictions)?;
    freeze(output, &models)
}

pub fn paired(rows: &[Value]) -> Result<()> {
    let mut pairs = BTreeMap::<(&str, &str), BTreeMap<&str, Option<[f64; 2]>>>::new();
    for row in rows {
        let arm = text(&row["arm"])?;
        let xy = center(row)?;
        if !ARMS.contains(&arm) {
            return Err("unknown training source".into());
        }
        if arm == "real" {
            continue;
        }
        let key = (text(&row["event_id"])?, view(row)?);
        if pairs.entry(key).or_default().insert(arm, xy).is_some() {
            return Err("repeated variant".into());
        }
    }
    if pairs.is_empty() || pairs.values().any(|v| v.get("simple") != v.get("indoor")) {
        return Err("missing or mismatched training pair".into());
    }
    Ok(())
}
fn variant(r: &Value) -> &str {
    r["arm"].as_str().unwrap_or_else(|| {
        if r["panel"].as_str().is_some_and(|s| s.starts_with("sim_")) {
            "indoor"
        } else {
            "real"
        }
    })
}
fn indoor_path(root: &Path, r: &Value) -> Result<PathBuf> {
    let dir = if variant(r) == "real" {
        "frames"
    } else {
        "bays/frames"
    };
    frame_path(&safe(root, dir)?, r)
}
pub fn audit(root: &Path, training: &[Value], blind: &[Value]) -> Result<Value> {
    let (rows, report) = manifest(&[
        &root.join("phone.jsonl"),
        &root.join("bays/inventory.jsonl"),
    ])?;
    let mut sources = BTreeMap::new();
    for row in &rows {
        let arm = if row["modality"] == "rendered" {
            text(&row["variant"])?
        } else {
            "real"
        };
        if sources
            .insert((text(&row["event_id"])?, view(row)?, arm), row)
            .is_some()
        {
            return Err("ambiguous source".into());
        }
    }
    paired(training)?;
    // Several distinct address frames can come from one phone recording.
    // Require complete source coverage while binding each frame separately.
    let mut used = BTreeSet::new();
    let mut files = json!({});
    let mut train_hashes = BTreeSet::new();
    for (split, rows) in [("train", training), ("dev", blind)] {
        let mut fields = BTreeSet::from(["stem", "event_id", "view"]);
        if split == "train" {
            fields.extend(["arm", "center"])
        } else {
            fields.insert("panel");
        }
        for row in rows {
            let k = stem(row)?;
            if keys(row)? != fields || files.get(k).is_some() {
                return Err("unexpected field or duplicate stem".into());
            }
            let arm = variant(row);
            let source_id = (text(&row["event_id"])?, view(row)?, arm);
            let source = sources.get(&source_id).ok_or("unmatched source")?;
            used.insert(source_id);
            let sha = digest(&indoor_path(root, row)?)?;
            if source["split"] != split || arm != "real" && source["asset_sha256"] != sha {
                return Err("unmatched source or split".into());
            }
            if split == "train" {
                train_hashes.insert(sha.clone());
            } else if train_hashes.contains(&sha) {
                return Err("repeated frame across splits".into());
            }
            files[k] = json!({"frame":sha,"source":source["asset_sha256"]});
        }
    }
    if used.len() != sources.len() {
        return Err("inventory and frame coverage differ".into());
    }
    Ok(json!({"split":report,"frames":files,"inputs":checksums(root,&INPUTS)?}))
}
fn panels(root: &Path) -> Result<(Vec<Value>, Vec<Value>)> {
    Ok((
        collect(root, &["train-phone.json", "bays/train.json"])?,
        collect(root, &["blind-phone.json", "bays/blind.json"])?,
    ))
}
pub fn indoor_archived(root: &Path) -> Result<()> {
    let (train, blind) = panels(root)?;
    let report = audit(root, &train, &blind)?;
    let out = root.join("fits");
    fs::create_dir(&out)?;
    save(&out.join("inputs.json"), &report)?;
    let frame = |r: &Value| -> Result<Frame> {
        Ok(raster(
            &indoor_path(root, r)?,
            text(&report["frames"][stem(r)?]["frame"])?,
            false,
        )?
        .0)
    };
    let mut packs = Packs::<FULL>::new();
    for r in &train {
        image::extract(&frame(r)?, view(r)?, false)?
            .examples(packs.entry(variant(r).into()).or_default(), center(r)?);
    }
    let models = detector::fit_archived(&packs, false)?;
    let mut points = json!({});
    for r in &blind {
        points[stem(r)?] = detector::predict(&frame(r)?, view(r)?, &models)?
    }
    hashes(root, &report["inputs"], &INPUTS)?;
    save(&out.join("points.json"), &points)?;
    freeze(&out, &models)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pairing_and_blind_filters() -> Result<()> {
        let a = json!({"view":"lead","event_id":"a","center":[20,40],"arm":"simple"});
        let mut b = a.clone();
        b["arm"] = json!("indoor");
        paired(&[a.clone(), b.clone()])?;
        for (key, value) in [
            ("arm", json!("simple")),
            ("center", Value::Null),
            ("view", json!("behind")),
            ("arm", json!("other")),
        ] {
            let mut c = b.clone();
            c[key] = value;
            assert!(paired(&[a.clone(), c]).is_err());
        }
        let raw = json!({"view":"lead","stem":"a_raw","domain":"paired","group":"a","center":[20,40],"mode":"raw"});
        let mut finished = raw.clone();
        finished["mode"] = json!("finished");
        finished["stem"] = json!("a_finished");
        paired_check(&[raw.clone(), finished.clone()])?;
        finished["center"][0] = json!(21);
        assert!(paired_check(&[raw.clone(), finished]).is_err());
        assert!(
            infer(Path::new("."), &[raw], &Value::Null, &Ensemble::new())
                .unwrap_err()
                .to_string()
                .contains("labels")
        );
        assert!(stem(&json!({"stem":"../example"})).is_err());
        Ok(())
    }
    #[test]
    fn image_bytes_and_crop() -> Result<()> {
        let frame = Frame {
            width: 9,
            height: 5,
            bytes: (0..135).collect(),
        };
        let bytes = npy(&frame)?;
        assert_eq!(bytes.len(), 128 + 135);
        let path = std::env::temp_dir().join(format!("indoor-fixture-{}.npy", std::process::id()));
        fs::File::create_new(&path)?.write_all(&bytes)?;
        let (f, dy) = raster(&path, &digest(&path)?, true)?;
        assert_eq!(dy, 2);
        assert_eq!(f.bytes, frame.bytes[54..]);
        assert!(raster(&path, "", false).is_err());
        fs::remove_file(path)?;
        Ok(())
    }
    #[test]
    fn frozen_inputs() -> Result<()> {
        let Some(root) = std::env::var_os("LEAD_INDOOR_STUDIES").map(PathBuf::from) else {
            return Ok(());
        };
        let study = root.join("detection-study-20261218");
        let folder = study.join("study");
        let report = transfer_inputs(
            &folder,
            &study.join("inventory.jsonl"),
            &collect(&folder, &["train.json"])?,
            &collect(&folder, &["blind.json"])?,
        )?;
        let expected = load(&study.join("models/inputs.json"))?;
        for k in ["inventory", "training", "roster", "frames"] {
            assert!(report[k] == expected[k], "transfer {k}");
        }
        let study = root.join("indoor-flight-20261218");
        let (train, blind) = panels(&study)?;
        let mut bad = blind.clone();
        bad[0]["center"] = Value::Null;
        assert!(audit(&study, &train, &bad).is_err());
        let report = audit(&study, &train, &blind)?;
        let expected = load(&study.join("fits/inputs.json"))?;
        for k in ["split", "inputs", "frames"] {
            assert!(report[k] == expected[k], "indoor {k}");
        }
        Ok(())
    }
}
