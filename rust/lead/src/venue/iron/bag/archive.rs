use super::*;
use crate::{npz::Reader, venue::flight_study::splits};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader},
};

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn load(root: &Path, key: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(root.join(key))?)?)
}
fn fixed(root: &Path) -> Result<Vec<String>> {
    let manifest = load(root, "sha256.json")?;
    let freeze = load(root, "freeze.json")?;
    let mut required = vec![
        "inventory.json",
        "inventory.jsonl",
        "model.npz",
        "protocol.json",
    ];
    required.extend([
        "inputs/train.npz",
        "keys/train.npz",
        "inputs/dev.npz",
        "keys/dev.npz",
        "inputs/test.npz",
        "keys/test.npz",
    ]);
    let frozen = required.len();
    required.extend([
        "freeze.json",
        "dev-started.json",
        "dev-predictions.npz",
        "dev-metrics.csv",
        "dev-summary.json",
        "test-started.json",
        "test-predictions.npz",
        "test-metrics.csv",
        "test-summary.json",
    ]);
    // Only resolve hard-coded paths, never filenames taken from a manifest.
    for (i, key) in required.into_iter().enumerate() {
        let path = root.join(key);
        if !path.symlink_metadata()?.is_file()
            || manifest[key] != digest(&fs::read(path)?)
            || (i < frozen && freeze[key] != manifest[key])
        {
            return Err(format!("changed archive item {key}").into());
        }
    }
    let protocol = load(root, "protocol.json")?;
    if protocol["version"] != "bag-numeric-v1"
        || protocol["views"] != json!(VIEWS)
        || protocol["outputs"] != json!(&COLUMNS[10..])
        || protocol["penalty"] != RIDGE
        || protocol["bands"] != json!(BANDS)
        || SPLITS.iter().any(|&(s, start, repeats)| {
            protocol["rng_start_and_replicates"][s] != json!([start as usize, repeats])
        })
    {
        return Err("changed bag protocol".into());
    }
    for split in ["dev", "test"] {
        if load(root, &format!("{split}-started.json"))?["freeze"] != manifest["freeze.json"] {
            return Err("unknown inference freeze".into());
        }
    }
    let inventory = load(root, "inventory.json")?;
    let labels: Vec<String> = serde_json::from_value(inventory["labels"].clone())?;
    if inventory["columns"] != json!(COLUMNS)
        || inventory["duplicates"] != 0
        || labels.len() != CLUBS
        || labels.iter().collect::<BTreeSet<_>>().len() != CLUBS
    {
        return Err("changed picker catalog".into());
    }
    Ok(labels)
}
fn equal(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || (a.is_finite() && b.is_finite() && (a - b).abs() < 1e-7)
}
fn check<const N: usize>(a: &[[f64; N]], b: &[[f64; N]], field: &str) -> Result<()> {
    if a.len() != b.len()
        || !a
            .iter()
            .flatten()
            .zip(b.iter().flatten())
            .all(|(&x, &y)| equal(x, y))
    {
        return Err(format!("different {field}").into());
    }
    Ok(())
}
fn inputs(root: &Path, name: &str, expected: usize) -> Result<Vec<Input>> {
    let mut r = Reader::open(&root.join(format!("inputs/{name}.npz")))?;
    if !r.keys_exact(&["club", "gap", "view", "values", "quality", "sigma"]) {
        return Err("unexpected sensor fields".into());
    }
    let (club, gap, view) = (r.integers("club")?, r.integers("gap")?, r.integers("view")?);
    let (values, quality, sigma) = (
        r.rows::<7>("values")?,
        r.rows::<7>("quality")?,
        r.rows::<7>("sigma")?,
    );
    if [
        club.len(),
        gap.len(),
        view.len(),
        values.len(),
        quality.len(),
        sigma.len(),
    ] != [expected; 6]
    {
        return Err("unaligned inputs".into());
    }
    (0..expected)
        .map(|i| {
            let (c, g, v) = (i / 3 / HEIGHTS % CLUBS, i / 3 % HEIGHTS, i % 3);
            if [club[i], gap[i], view[i]] != [c as i64, g as i64, v as i64] {
                return Err("unexpected view order".into());
            }
            Ok(Input {
                club: c,
                gap: g,
                view: v,
                reading: ClubReading {
                    values: values[i],
                    quality: quality[i],
                    sigma: sigma[i],
                },
            })
        })
        .collect()
}
fn replay_rows(start: u32, events: &[Event], inputs: &[Input]) -> Result<()> {
    for (a, b) in observe(start, events).iter().zip(inputs) {
        for (x, y, key) in [
            (a.reading.values, b.reading.values, "virtual measurements"),
            (a.reading.sigma, b.reading.sigma, "uncertainty"),
            (a.reading.quality, b.reading.quality, "quality"),
        ] {
            check(&[x], &[y], key)?;
        }
    }
    Ok(())
}
fn model(root: &Path, m: &Model) -> Result<()> {
    let mut r = Reader::open(&root.join("model.npz"))?;
    check(&m.weights, &r.rows("weights")?, "weights")?;
    check(&m.prior, &r.rows("prior")?, "prior")?;
    check(&m.centers, &r.rows("centers")?, "centers")
}
fn verify_predictions(root: &Path, split: &str, rows: &[Prediction]) -> Result<()> {
    let mut r = Reader::open(&root.join(format!("{split}-predictions.npz")))?;
    let predicted: Vec<_> = rows
        .iter()
        .map(|p| p.estimate.unwrap_or([f64::NAN; 3]))
        .collect();
    check(&predicted, &r.rows("estimate")?, "predictions")?;
    let expected: Vec<_> = rows.iter().map(|p| p.baseline).collect();
    check(&expected, &r.rows("baseline")?, "baselines")
}
fn close(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| close(v, w)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| close(v, w))
        }
        (Value::Number(x), Value::Number(y)) => equal(x.as_f64().unwrap(), y.as_f64().unwrap()),
        _ => a == b,
    }
}
fn report(root: &Path, split: &str, table: &[Value], summary: &Value) -> Result<()> {
    if !close(summary, &load(root, &format!("{split}-summary.json"))?) {
        return Err("different intervals or aggregate panels".into());
    }
    let mut csv = csv::Reader::from_path(root.join(format!("{split}-metrics.csv")))?;
    let headers = csv.headers()?.clone();
    let mut rows = csv.records();
    for panel in table {
        let saved = rows.next().ok_or("missing cell")??;
        let mut expected = json!({});
        for (k, v) in headers.iter().zip(&saved) {
            expected[k] = if matches!(k, "club" | "gap_mm" | "view") {
                json!(v)
            } else if v.is_empty() {
                Value::Null
            } else {
                json!(v.parse::<f64>()?)
            };
        }
        if !close(panel, &expected) {
            return Err("different archived camera/club/gap cell".into());
        }
    }
    if rows.next().is_some() {
        return Err("extra panel".into());
    }
    Ok(())
}

/// Verify the existing, frozen study, with no new fit available to callers.
/// The two evaluation sets enter as sensor rows first. Their outcomes are
/// opened only after each complete pass matches the saved predictions.
pub fn verify(root: &Path) -> Result<Value> {
    let labels = fixed(root)?;
    let mut inventory = Vec::with_capacity(72306);
    let mut lines = BufReader::new(fs::File::open(root.join("inventory.jsonl"))?).lines();
    let mut fitted = None;
    let mut verified = json!({});
    for (split, start, repeats) in SPLITS {
        let rows = inputs(root, split, 3 * CLUBS * HEIGHTS * repeats)?;
        let predictions = if let Some(m) = &fitted {
            let predictions = rows
                .iter()
                .map(|r| Model::predict(m, r))
                .collect::<Result<Vec<_>>>()?;
            verify_predictions(root, split, &predictions)?;
            Some(predictions)
        } else {
            None
        };
        let events = Reader::open(&root.join(format!("keys/{split}.npz")))?.rows::<13>("events")?;
        schedule(&events, start, repeats)?;
        replay_rows(start, &events, &rows)?;
        for e in &events {
            let family = digest(
                &e[3..10]
                    .iter()
                    .flat_map(|x| x.to_le_bytes())
                    .collect::<Vec<_>>(),
            );
            let seed = e[0] as usize;
            for view in VIEWS {
                let line: Value = serde_json::from_str(&lines.next().ok_or("short inventory")??)?;
                if line
                    != json!({"dataset":"picker-39","version":"bag-numeric-v1","modality":"numeric",
                    "split":split,"event_id":format!("event-{seed}"),"seed":seed,"family_id":family,"variant":view})
                {
                    return Err("bad family assignment".into());
                }
                inventory.push(line)
            }
        }
        if let Some(predictions) = predictions {
            let (table, summary) = report::scores(&labels, &events, &predictions)?;
            report(root, split, &table, &summary)?;
            verified[split] = summary;
        } else {
            let targets: Vec<Target> = events
                .iter()
                .flat_map(|e| [e[10..].try_into().unwrap(); 3])
                .collect();
            let m = train(&rows, &targets)?;
            model(root, &m)?;
            fitted = Some(m);
        }
    }
    let audit = splits::check(&inventory, &splits::Options::default())?;
    if lines.next().is_some()
        || audit["families"] != 24102
        || audit["events"] != 24102
        || audit["splits"] != json!({"train":48204,"dev":12051,"test":12051})
    {
        return Err("bad three-view inventory".into());
    }
    Ok(verified)
}
