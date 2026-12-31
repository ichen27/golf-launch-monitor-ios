//! Keep prediction and answer directories disjoint. Every attempted window
//! and every whiff remains in the comparison even if no path is found.
use super::{extract, identifiers, Candidate, Features, Model, Prediction, Targets, FORMATS};
use crate::{
    impact::contact::random::Rng,
    spin_evidence::{delivery::wrap, pilot, Pair, Path, Result, Value},
};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::json;
use std::{
    array::from_fn,
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader},
    path::PathBuf,
    time::Instant,
};

pub type Answers = BTreeMap<String, Value>;
pub type Predictions = BTreeMap<String, Option<Prediction>>;
pub const METRICS: [&str; 14] = [
    "speed",
    "loft",
    "direction",
    "clubSpeed",
    "dynamicLoft",
    "path",
    "face",
    "attack",
    "side",
    "height",
    "spin",
    "axis",
    "carry",
    "offline",
];

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn read<T: DeserializeOwned>(p: &Path) -> Result<T> {
    serde_json::from_reader(fs::File::open(p).map_err(err)?).map_err(err)
}

fn dump(p: &Path, value: &impl Serialize) -> Result<()> {
    serde_json::to_writer(fs::File::create_new(p).map_err(err)?, value).map_err(err)
}

fn files(folder: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut out = BTreeMap::new();
    for f in fs::read_dir(folder).map_err(err)? {
        let path = f.map_err(err)?.path();
        if path.extension().is_some_and(|s| s == "json") {
            let key = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or("invalid file name")?;
            out.insert(key.to_owned(), path);
        }
    }
    Ok(out)
}
pub(crate) fn keyed(folder: &Path) -> Result<Answers> {
    files(folder)?
        .into_iter()
        .map(|(k, p)| Ok((k, read(&p)?)))
        .collect()
}

fn valid_split(split: &str) -> Result<()> {
    if !matches!(split, "train" | "dev" | "test") {
        return Err("unexpected camera split".into());
    }
    Ok(())
}

pub fn verify_rows(source: &Path, folder: &Path, splits: &[&str]) -> Result<()> {
    pilot(source, splits)?;
    for &split in splits {
        let rows =
            BufReader::new(fs::File::open(source.join(format!("{split}.jsonl"))).map_err(err)?);
        let mut expected = BTreeMap::new();
        for (i, line) in rows.lines().enumerate() {
            let event: Value = serde_json::from_str(&line.map_err(err)?).map_err(err)?;
            for &miss in if i % 10 == 0 {
                &[true, false][..]
            } else {
                &[false][..]
            } {
                expected.insert(identifiers(&event, miss)?, (event["family"].clone(), miss));
            }
        }
        let truth = keyed(&folder.join("answers").join(split))?;
        if truth.len() != expected.len()
            || !truth.iter().all(|(key, v)| {
                expected
                    .get(key)
                    .is_some_and(|(family, miss)| &v["family"] == family && v["miss"] == *miss)
            })
        {
            return Err(format!("wrong answer set for {split}"));
        }
        if !files(&folder.join("inputs").join(split))?
            .keys()
            .eq(expected.keys())
        {
            return Err("missing or extra inputs".into());
        }
    }
    Ok(())
}

fn features(v: &Value) -> Result<Features> {
    let x: Vec<f64> = serde_json::from_value(v.clone()).map_err(err)?;
    x.try_into()
        .map_err(|_| "expected 99 camera features".into())
}

pub fn examples(folder: &Path, split: &str) -> Result<(Vec<Features>, Vec<Targets>)> {
    valid_split(split)?;
    let rows = keyed(&folder.join("features").join(split))?;
    let answers = keyed(&folder.join("answers").join(split))?;
    if rows.is_empty() || !rows.keys().eq(answers.keys()) {
        return Err("feature extraction incomplete".into());
    }
    let (mut x, mut y) = (Vec::new(), Vec::new());
    for (key, row) in rows {
        if !row["features"].is_null() && answers[&key]["miss"] == false {
            x.push(features(&row["features"])?);
            y.push(serde_json::from_value(answers[&key]["values"].clone()).map_err(err)?);
        }
    }
    Ok((x, y))
}

pub fn fit_archived(folder: &Path, source: &Path, flight: &Path) -> Result<()> {
    verify_rows(source, folder, &["train", "dev"])?;
    let mode = folder
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or("expected camera folder")?;
    let (x, y) = examples(folder, "train")?;
    let (dev, truth) = examples(folder, "dev")?;
    Model::fit_archived(&x, &y, &dev, &truth, read(flight)?)?.save(&folder.join("models"), mode)
}

pub type Detections = Vec<Vec<Candidate>>;

/// Process at most eight upright 16-frame bursts per detector call. Detector
/// checkpoints are resolved by the caller separately from the geometry.
pub fn extract_folder(
    source: &Path,
    destination: &Path,
    mut detect: impl FnMut(&[&[u8]]) -> Result<Vec<Detections>>,
) -> Result<()> {
    let files = files(source)?.into_values().collect::<Vec<_>>();
    if files.is_empty() {
        return Err("no camera windows".into());
    }
    fs::create_dir_all(destination).map_err(err)?;
    for batch in files.chunks(8) {
        let start = Instant::now();
        let windows = batch
            .iter()
            .map(|p| crate::portrait::read_window(p))
            .collect::<Result<Vec<_>>>()?;
        let frames = windows
            .iter()
            .map(|(_, f)| f.as_slice())
            .collect::<Vec<_>>();
        let detections = detect(&frames)?;
        if detections.len() != windows.len() {
            return Err("incomplete detector batch".into());
        }
        let results = windows
            .iter()
            .zip(detections)
            .map(|((meta, images), guess)| extract(meta, images, &guess))
            .collect::<Result<Vec<_>>>()?;
        let seconds = start.elapsed().as_secs_f64() / batch.len() as f64;
        for (file, row) in batch.iter().zip(results) {
            let data = json!({"seconds":seconds,"features":row.as_ref().map(|r|r.as_slice())});
            dump(
                &destination.join(file.file_name().ok_or("missing file name")?),
                &data,
            )?;
        }
    }
    Ok(())
}

pub fn predict_folder(folder: &Path, split: &str) -> Result<()> {
    valid_split(split)?;
    let mode = folder
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or("expected camera folder")?;
    let model = Model::load(&folder.join("models"), mode)?;
    let rows = keyed(&folder.join("features").join(split))?;
    if rows.is_empty() {
        return Err("missing camera features".into());
    }
    let (mut keys, mut x) = (vec![], vec![]);
    let mut out = Predictions::new();
    for (key, row) in rows {
        out.insert(key.clone(), None);
        if !row["features"].is_null() {
            keys.push(key);
            x.push(features(&row["features"])?);
        }
    }
    for (key, prediction) in keys.into_iter().zip(model.estimate(&x)?) {
        if prediction.valid() {
            out.insert(key, Some(prediction));
        }
    }
    dump(&folder.join(format!("{split}-predictions.json")), &out)
}

pub fn take(
    root: &Path,
    meta: &Value,
    frames: &[u8],
    candidates: &[Vec<Candidate>],
) -> Result<Value> {
    let mode = meta["mode"].as_str().ok_or("missing station mode")?;
    super::station(mode)?;
    let model = Model::load(&root.join(mode).join("models"), mode)?;
    let mut result = json!({"mode":mode,"club":meta["club"],"experimental":true,"prediction":null});
    if let Some(x) = extract(meta, frames, candidates)? {
        let prediction = model.estimate(&[x])?[0];
        if prediction.valid() {
            result["prediction"] = named(prediction.values);
            result["calibratedLanding"] = json!(prediction.calibrated);
        }
    }
    Ok(result)
}

fn named(row: Targets) -> Value {
    json!(METRICS.into_iter().zip(row).collect::<BTreeMap<_, _>>())
}
pub(crate) fn percentile(mut values: Vec<f64>, p: f64) -> Result<f64> {
    if values.is_empty() {
        return Err("need observations for percentile".into());
    }
    values.sort_unstable_by(f64::total_cmp);
    let k = (values.len() - 1) as f64 * p;
    let a = values[k.floor() as usize];
    let b = values[k.ceil() as usize];
    Ok(a + k.fract() * (b - a))
}
pub(crate) fn errors(a: &Targets, b: &Targets) -> Targets {
    from_fn(|j| {
        if j == 11 {
            wrap(a[j] - b[j]).abs()
        } else {
            (a[j] - b[j]).abs()
        }
    })
}
pub(crate) fn passes(e: &Targets) -> bool {
    e[0] <= 3. && e[1] <= 1.5 && e[2] <= 1.5
}

pub fn summarize(pred: &Predictions, truth: &Answers) -> Result<Value> {
    if truth.is_empty() || !pred.keys().eq(truth.keys()) {
        return Err("score every attempted shot and control".into());
    }
    let (mut hits, mut false_launches, mut passed) = (0usize, 0usize, 0usize);
    let mut diffs = vec![];
    let mut raw = [0.; 3];
    let mut spin = [0.; 2];
    let mut cal = [0.; 2];
    let mut strike = [0.; 2];
    let mut face = [0.; 2];
    for (key, t) in truth {
        if t["miss"].as_bool().ok_or("missing control label")? {
            false_launches += usize::from(pred[key].is_some());
            continue;
        }
        hits += 1;
        let Some(p) = &pred[key] else {
            continue;
        };
        let y: Targets = serde_json::from_value(t["values"].clone()).map_err(err)?;
        let e = errors(&p.values, &y);
        passed += usize::from(passes(&e));
        diffs.push(e);
        spin[0] += (p.launch_spin[0] - y[10]).abs();
        spin[1] += wrap(p.launch_spin[1] - y[11]).abs();
        for j in 0..2 {
            cal[j] += (p.calibrated[j] - y[j + 12]).abs();
            strike[j] += y[8 + j].abs();
            face[j] += (y[4 + j * 2] - p.values[1 + j]).abs();
        }
        for j in 0..3 {
            raw[j] += (p.geometry[j] - y[j]).abs();
        }
    }
    let reads = diffs.len();
    let mut report = json!({"attempts":hits,"reads":reads,"noReads":hits-reads,"whiffs":truth.len()-hits,"falseLaunches":false_launches,"passed":passed});
    if reads > 0 {
        let mean = |v: f64| v / reads as f64;
        report["mae"] = named(from_fn(|j| mean(diffs.iter().map(|d| d[j]).sum())));
        let mut p90 = [0.; 14];
        for (j, p) in p90.iter_mut().enumerate() {
            *p = percentile(diffs.iter().map(|d| d[j]).collect(), 0.90)?;
        }
        report["p90"] = named(p90);
        report["spinFromLaunch"] = json!(spin.map(mean));
        report["calibratedLanding"] = json!(cal.map(mean));
        report["rawLaunch"] = json!(raw.map(mean));
        report["centerStrike"] = json!(strike.map(mean));
        report["faceFromLaunch"] = json!(face.map(mean));
    }
    Ok(report)
}

fn subset(pred: &Predictions, truth: &Answers) -> Predictions {
    truth.keys().map(|k| (k.clone(), pred[k])).collect()
}

pub fn paired(p: &Predictions, h: &Predictions, truth: &Answers) -> Result<Value> {
    if !p.keys().eq(truth.keys()) || !h.keys().eq(truth.keys()) {
        return Err("different attempts".into());
    }
    let mut both = Answers::new();
    let mut diff = vec![];
    for (k, t) in truth {
        if t["miss"] == true {
            continue;
        }
        let y: Targets = serde_json::from_value(t["values"].clone()).map_err(err)?;
        let pass = |q: &Predictions| q[k].is_some_and(|r| passes(&errors(&r.values, &y)));
        diff.push(f64::from(pass(p)) - f64::from(pass(h)));
        if p[k].is_some() && h[k].is_some() {
            both.insert(k.clone(), t.clone());
        }
    }
    let n = diff.len();
    if n == 0 {
        return Err("need paired strikes".into());
    }
    let mut rng = Rng::new(193);
    let draws = (0..5000)
        .map(|_| (0..n).map(|_| diff[rng.index(n)]).sum::<f64>() / n as f64)
        .collect::<Vec<_>>();
    let interval: Pair = [percentile(draws.clone(), 0.025)?, percentile(draws, 0.975)?];
    let mut shared = json!({});
    if !both.is_empty() {
        for (mode, pred) in FORMATS.into_iter().zip([p, h]) {
            shared[mode] = summarize(&subset(pred, &both), &both)?["mae"].clone();
        }
    }
    Ok(
        json!({"common":both.len(),"portraitOnlyPass":diff.iter().filter(|&&d|d>0.).count(),"horizontalOnlyPass":diff.iter().filter(|&&d|d<0.).count(),"portraitMinusHorizontal":diff.iter().sum::<f64>()/n as f64,"interval":interval,"shared":shared}),
    )
}

pub fn score(root: &Path, split: &str, source: &Path) -> Result<Value> {
    let splits = match split {
        "dev" => &["train", "dev"][..],
        "test" => &["train", "dev", "test"][..],
        _ => return Err("expected dev or test".into()),
    };
    let mut first = Answers::new();
    let mut report = json!({});
    let mut results = vec![];
    for mode in FORMATS {
        let folder = root.join(mode);
        verify_rows(source, &folder, splits)?;
        let truth = keyed(&folder.join("answers").join(split))?;
        if first.is_empty() {
            first = truth.clone();
        }
        if truth.iter().any(|(k, v)| {
            first
                .get(k)
                .is_none_or(|a| v["values"] != a["values"] || v["indoor"] != a["indoor"])
        }) {
            return Err("unpaired conditions".into());
        }
        let pred: Predictions = read(&folder.join(format!("{split}-predictions.json")))?;
        report[mode] = summarize(&pred, &truth)?;
        let inputs = keyed(&folder.join("inputs").join(split))?;
        for key in ["club", "indoor", "shape"] {
            let rows = if key == "club" { &inputs } else { &truth };
            let group = |v: &Value| match &v[key] {
                Value::Bool(true) => "True".to_string(),
                Value::Bool(false) => "False".to_string(),
                v => v.as_str().unwrap_or("").to_string(),
            };
            for label in rows.values().map(group).collect::<BTreeSet<_>>() {
                let sub = truth
                    .iter()
                    .filter(|(k, _)| group(&rows[*k]) == label)
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect::<Answers>();
                report[mode]["panels"][key][&label] = summarize(&subset(&pred, &sub), &sub)?;
            }
        }
        let features = keyed(&folder.join("features").join(split))?;
        if !features.keys().eq(truth.keys()) {
            return Err("incomplete measurement times".into());
        }
        let ms = features
            .values()
            .map(|r| {
                r["seconds"]
                    .as_f64()
                    .map(|v| v * 1000.)
                    .ok_or("invalid detector time".into())
            })
            .collect::<Result<Vec<_>>>()?;
        report[mode]["batchMsPerWindow"] =
            json!([percentile(ms.clone(), 0.5)?, percentile(ms, 0.95)?]);
        results.push(pred);
    }
    report["paired"] = paired(&results[0], &results[1], &first)?;
    dump(&root.join(format!("{split}-report.json")), &report)?;
    Ok(report)
}
