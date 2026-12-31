//! Trail address consensus and color-aware departure tracking. The gallery
//! used to calibrate the camera is never included in detector training.
use super::*;
use detector::{Ensemble, Packs};
use image::FULL;
use sha2::{Digest, Sha256};
const INPUTS: [&str; 8] = [
    "RUN.md",
    "base/train.json",
    "base/movies.json",
    "base/frame-hashes.json",
    "base/inventory.jsonl",
    "aug/inventory.jsonl",
    "aug/train.json",
    "room/bank.json",
];

pub fn verify(manifest: &[Value], training: &[Value], movies: &[Value]) -> Result<()> {
    let mut indexed = BTreeMap::new();
    for src in manifest {
        if indexed.insert(text(&src["asset_sha256"])?, src).is_some() {
            return Err("duplicate asset".into());
        }
    }
    let mut events = BTreeSet::new();
    let mut names = BTreeSet::new();
    for row in movies {
        let src = indexed.get(text(&row["sha256"])?).ok_or("missing movie")?;
        if src["event_id"] != row["event_id"]
            || src["modality"] != "phone"
            || src["view"] != "trail"
            || !events.insert(text(&src["event_id"])?)
            || !names.insert(study::stem(row)?)
        {
            return Err("mismatched or duplicate movie".into());
        }
    }
    for row in training {
        let src = indexed
            .get(text(&row["source"])?)
            .ok_or("missing training source")?;
        let dataset = match text(&row["arm"])? {
            "real" => "range-setup",
            "indoor" => "indoor-bay",
            "room" => "room-plates",
            _ => return Err("unknown training arm".into()),
        };
        if events.contains(text(&src["event_id"])?)
            || src["view"] != row["view"]
            || src["dataset"] != dataset
            || src["split"] != "train"
            || src["event_id"] != row["event_id"]
            || src["modality"] == "rendered" && row["source"] != row["sha256"]
        {
            return Err("invalid training asset".into());
        }
    }
    Ok(())
}
fn inventory(root: &Path) -> Result<(Vec<Value>, Vec<Value>, Value)> {
    let (manifest, stats) = study::manifest(&[
        &root.join("base/inventory.jsonl"),
        &root.join("aug/inventory.jsonl"),
    ])?;
    let training = study::collect(root, &["base/train.json", "aug/train.json"])?;
    let movies = study::collect(root, &["base/movies.json"])?;
    verify(&manifest, &training, &movies)?;
    Ok((training, movies, stats))
}
fn fit(root: &Path) -> Result<(Ensemble<FULL>, Vec<Value>, Value)> {
    let (training, movies, stats) = inventory(root)?;
    let mut packs = Packs::<FULL>::new();
    let mut frames = BTreeMap::new();
    for row in training {
        let (frame, _) =
            study::raster(Path::new(text(&row["path"])?), text(&row["sha256"])?, false)?;
        let arm = text(&row["arm"])?;
        *frames.entry(arm.to_owned()).or_insert(0usize) += 1;
        image::extract(&frame, text(&row["view"])?, true)?.examples(
            packs.entry(arm.to_owned()).or_default(),
            study::center(&row)?,
        );
    }
    let mut counts = json!({});
    for (name, pack) in &packs {
        counts[name] = json!({"frames":frames[name],"positive":pack.labels.iter().filter(|&&x|x).count(),"candidates":pack.labels.len()});
    }
    Ok((
        detector::fit_archived(&packs, true)?,
        movies,
        json!({"split":stats,"counts":counts}),
    ))
}
fn offsets(refine: bool) -> [usize; 3] {
    if refine {
        [60, 88, 116]
    } else {
        [60, 116, 172]
    }
}
pub fn on_movie(
    item: &Value,
    models: &Ensemble<FULL>,
    expected: Option<&str>,
    refine: bool,
    combined: bool,
) -> Result<Value> {
    let path = Path::new(text(&item["path"])?);
    if digest(path)? != text(&item["sha256"])? {
        return Err("movie changed".into());
    }
    let refine = refine || combined;
    let mut frames = departure::Frames::open(path, "trail", true)?;
    let sample = offsets(refine);
    let skip = if refine { sample[2] - sample[0] } else { 0 };
    let len = sample[2] - sample[0] + 1;
    let start = frames.by_ref().take(len).collect::<Result<Vec<_>>>()?;
    if start.len() != len {
        return Err("insufficient address frames".into());
    }
    if let Some(sha) = expected {
        if format!("{:x}", Sha256::digest(study::npy(&start[0])?)) != sha {
            return Err("different address raster".into());
        }
    }
    let points = detector::locate(
        &sample.map(|i| &start[i - sample[0]]),
        models,
        refine,
        combined,
    )?;
    let mut targets = json!({});
    for (k, p) in object(&points)? {
        targets[k] = p["point"].clone();
    }
    let mut paths = motion::track(
        start.into_iter().skip(skip).map(Ok).chain(frames),
        "trail",
        &targets,
        true,
        combined,
    )?;
    departure::shift(&mut paths, (sample[0] + skip) as i64)?;
    Ok(json!({"points":points,"motion":paths}))
}
pub fn replay_archived(root: &Path, refine: bool, combined: bool) -> Result<()> {
    let out = root.join("replay");
    fs::create_dir(&out)?;
    let inputs = study::checksums(root, &INPUTS)?;
    let mut source = json!({});
    for (name, s) in [
        ("detector.rs", include_bytes!("detector.rs").as_slice()),
        ("motion.rs", include_bytes!("motion.rs").as_slice()),
        ("trail.rs", include_bytes!("trail.rs").as_slice()),
        ("image.rs", include_bytes!("image.rs").as_slice()),
        ("study.rs", include_bytes!("study.rs").as_slice()),
        ("departure.rs", include_bytes!("departure.rs").as_slice()),
        (
            "forest.rs",
            include_bytes!("../../impact/contact/forest.rs").as_slice(),
        ),
    ] {
        source[name] = json!(format!("{:x}", Sha256::digest(s)));
    }
    let (models, movies, mut report) = fit(root)?;
    let trees = out.join("trees.json");
    study::serialize(&trees, &models)?;
    report["inputs"] = inputs;
    report["source"] = source;
    report["trees"] = json!(digest(&trees)?);
    report["refine"] = json!(refine || combined);
    report["combined"] = json!(combined);
    save(&out.join("fit.json"), &report)?;
    let anchors = load(&root.join("base/frame-hashes.json"))?;
    let mut predictions = json!({});
    for row in movies {
        let name = study::stem(&row)?;
        let result = on_movie(&row, &models, anchors[name].as_str(), refine, combined)?;
        save(&out.join(format!("{name}.json")), &result)?;
        predictions[name] = result;
    }
    hashes(root, &report["inputs"], &INPUTS)?;
    save(&out.join("predictions.json"), &predictions)?;
    departure::freeze(
        &out,
        &["fit.json", "predictions.json", "trees.json"],
        "lock.json",
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_calibration_or_mismatched_synthetic_assets_in_training() -> Result<()> {
        let src = json!({"modality":"phone","event_id":"h","view":"trail","split":"train","dataset":"range-setup","asset_sha256":"1".repeat(64)});
        let item = json!({"event_id":"h","view":"trail","stem":"one","arm":"real","source":"1".repeat(64),"sha256":"1".repeat(64)});
        let rows = std::slice::from_ref(&item);
        let base = std::slice::from_ref(&src);
        verify(base, rows, &[])?;
        assert!(verify(base, rows, rows).is_err());
        let mut source = src.clone();
        source["modality"] = json!("rendered");
        source["dataset"] = json!("room-plates");
        let mut rendered = item.clone();
        rendered["arm"] = json!("room");
        let augmented = [source];
        verify(&augmented, std::slice::from_ref(&rendered), &[])?;
        rendered["sha256"] = json!("2".repeat(64));
        assert!(verify(&augmented, &[rendered], &[]).is_err());
        Ok(())
    }
    #[test]
    fn absolute_frame_and_shortened_window() -> Result<()> {
        let mut path = json!({"room":{"frame":120,"path":[[120,1,2],[121,8,9],[122,16,16]]}});
        departure::shift(&mut path, offsets(false)[0] as i64)?;
        assert_eq!(path["room"]["frame"], 180);
        assert_eq!(path["room"]["path"][2], json!([182, 16, 16]));
        assert_eq!(offsets(true), [60, 88, 116]);
        Ok(())
    }
    #[test]
    fn frozen_split() -> Result<()> {
        let Some(root) = std::env::var_os("LEAD_INDOOR_STUDIES").map(PathBuf::from) else {
            return Ok(());
        };
        let root = root.join("trail-orange-20261218");
        let (rows, movies, stats) = inventory(&root)?;
        let report = load(&root.join("replay/fit.json"))?;
        assert_eq!(report["split"], stats);
        assert_eq!(report["inputs"], study::checksums(&root, &INPUTS)?);
        assert_eq!(movies.len(), 216);
        for (name, v) in object(&report["counts"])? {
            assert_eq!(
                v["frames"],
                rows.iter().filter(|r| r["arm"] == *name).count()
            );
        }
        Ok(())
    }
}
