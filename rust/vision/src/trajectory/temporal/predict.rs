//! Pin the complete method before replay and accept each observation once.
use super::*;
use std::path::PathBuf;
pub type Heads = BTreeMap<String, Option<Head>>;

pub fn solve(r: &Value, delta: Option<&[[f64; 3]]>, foam: bool) -> Result<Option<[f64; 3]>> {
    let rows: Vec<Vec<f64>> = serde_json::from_value(r["track"].clone())?;
    if rows.is_empty() {
        return Ok(None);
    }
    if delta.is_some_and(|v| v.len() != rows.len()) {
        return Err("correction count mismatch".into());
    }
    let camera = Lens::parse(&r["setup"]["camera"])?;
    let origin: Vec<f64> = serde_json::from_value(r["origin"].clone())?;
    if origin.len() < 3 {
        return Err("missing origin".into());
    }
    let mut points = vec![];
    for (i, row) in rows.iter().enumerate() {
        let frame = row
            .first()
            .filter(|f| f.fract() == 0. && (0.0..=1e6).contains(*f))
            .ok_or("bad frame index")?;
        let mut p = Point::from_row(*frame as usize, &row[1..])?;
        if let Some(d) = delta {
            p.image += V::from_array(d[i]);
        }
        points.push(p);
    }
    let mass = if foam {
        Some(r["setup"]["grams"].as_f64().ok_or("missing ball mass")?).filter(|m| *m < 15.)
    } else {
        None
    };
    Ok(
        trajectory::fit(&camera, V::from_slice(&origin), &points, mass)?
            .map(|[s, u, h, _, _]| [s, u, h]),
    )
}

// Hash the inputs used to compile this executable. Reading a working tree
// here could attest a different revision or fail for a relocated binary.
fn sources() -> Value {
    macro_rules! digests {
        ($($path:literal),+ $(,)?) => {{
            let mut files = json!({});
            $(
                let bytes = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path));
                files[$path] = json!(format!("{:x}", Sha256::digest(bytes)));
            )+
            files
        }};
    }
    digests!(
        "Cargo.lock",
        "src/trajectory/temporal.rs",
        "src/trajectory/temporal/data.rs",
        "src/trajectory/temporal/frontend.rs",
        "src/trajectory/temporal/predict.rs",
        "src/trajectory/temporal/training.rs",
        "src/trajectory.rs",
        "src/trajectory/replay.rs",
        "src/model.rs",
        "src/detector.rs",
        "src/weights.rs",
        "src/weights/ordered.rs",
        "../lead/src/spin_evidence/simulation/trajectory.rs",
        "../lead/src/spin_evidence/simulation/images.rs",
        "../lead/src/spin_evidence/delivery.rs",
        "../lead/src/launch.rs",
        "../lead/src/impact/kernel.rs",
        "../lead/src/impact/trust.rs",
    )
}
pub fn freeze(root: &Path, seeds: &[u32]) -> Result<Value> {
    if seeds.is_empty() {
        return Err("missing training seeds".into());
    }
    let mut models = json!({});
    for seed in seeds {
        for (name, n) in RUNS {
            let key = format!("{name}-{n}-{seed}");
            if models.get(&key).is_some() {
                return Err("duplicate training seed".into());
            }
            models[&key] = json!(sha(&root.join(format!("{key}.pt")))?);
        }
    }
    Ok(json!({"models":models,"sources":sources()}))
}
pub fn load_models(root: &Path, manifest: &Value) -> Result<Heads> {
    let mut heads = Heads::from([("original".into(), None), ("baseline".into(), None)]);
    for (name, expected) in manifest["models"].as_object().ok_or("missing heads")? {
        let [kind, count, seed] = name
            .split('-')
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| "bad model name")?;
        if !RUNS.contains(&(kind, count.parse()?)) || seed.parse::<u32>().is_err() {
            return Err("bad run or seed".into());
        }
        let path = root.join(format!("{name}.pt"));
        if sha(&path)? != *expected {
            return Err(format!("changed checkpoint {name}").into());
        }
        heads.insert(name.clone(), Some(Head::load(&path, kind)?));
    }
    Ok(heads)
}

pub struct Records {
    paths: std::vec::IntoIter<PathBuf>,
    manifest: String,
    stream: bool,
}
pub fn records(root: &Path, split: &str, lock: &Value, stream: Option<&Path>) -> Result<Records> {
    if !matches!(split, "dev" | "test") {
        return Err("bad split".into());
    }
    let dir = root.join(split);
    let mut paths = vec![];
    if let Some(source) = stream {
        let ids = benchmark::locked(source, &lock["inputs_sha256"])?;
        for id in ids.as_object().ok_or("invalid manifest")?.keys() {
            if id.is_empty() || id.contains(['/', '\\']) {
                return Err("invalid clip ID".into());
            }
            paths.push(dir.join(format!("{id}.json")));
        }
    } else {
        for file in fs::read_dir(dir)? {
            let path = file?.path();
            if path.extension().is_some_and(|e| e == "json") {
                paths.push(path)
            }
        }
    }
    if paths.len() != lock["count"] {
        return Err("incomplete front end".into());
    }
    paths.sort();
    Ok(Records {
        paths: paths.into_iter(),
        manifest: lock["inputs_sha256"]
            .as_str()
            .ok_or("missing digest")?
            .into(),
        stream: stream.is_some(),
    })
}
impl Iterator for Records {
    type Item = Result<Value>;
    fn next(&mut self) -> Option<Self::Item> {
        let path = self.paths.next()?;
        Some((|| {
            if self.stream {
                let start = Instant::now();
                while !path.exists() {
                    if start.elapsed() > Duration::from_secs(180) {
                        return Err(format!("timed out reading {}", path.display()).into());
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
            let r: Value = serde_json::from_slice(&fs::read(&path)?)?;
            if r["manifest"] != self.manifest
                || r["uid"].as_str() != path.file_stem().and_then(|f| f.to_str())
            {
                return Err("wrong observation or split".into());
            }
            Ok(r)
        })())
    }
}
pub fn group(heads: &Heads, rows: &[Value], workers: usize) -> Result<Value> {
    if workers == 0 {
        return Err("need at least one worker".into());
    }
    let mut estimates = json!({});
    for (key, net) in heads {
        let delta = match net {
            Some(net) => net.corrections(rows)?,
            None => vec![None; rows.len()],
        };
        let values = std::thread::scope(|scope| -> Result<Vec<Option<[f64; 3]>>> {
            let mut jobs = vec![];
            let chunk = rows.len().div_ceil(workers.min(16)).max(1);
            for (group, ds) in rows.chunks(chunk).zip(delta.chunks(chunk)) {
                jobs.push(scope.spawn(move || {
                    group
                        .iter()
                        .zip(ds)
                        .map(|(r, d)| {
                            solve(r, d.as_deref(), key != "original").map_err(|e| e.to_string())
                        })
                        .collect::<std::result::Result<Vec<_>, _>>()
                }));
            }
            let mut out = vec![];
            for job in jobs {
                out.extend(job.join().map_err(|_| "fit thread stopped")??);
            }
            Ok(out)
        })?;
        for (r, v) in rows.iter().zip(values) {
            estimates[key][r["uid"].as_str().ok_or("missing ID")?] = json!(v);
        }
    }
    Ok(estimates)
}
pub fn predict(
    root: &Path,
    split: &str,
    frozen: &Path,
    out: &Path,
    workers: usize,
    stream: Option<&Path>,
) -> Result<()> {
    let raw = fs::read(frozen)?;
    let manifest: Value = serde_json::from_slice(&raw)?;
    // The historical publication names the original source files. Permit
    // that one complete signed-off byte sequence only. A new freeze must
    // match the installed Rust implementation.
    let published =
        raw == include_bytes!("../../../../../examples/temporal/frozen.json").as_slice();
    let compiled = sources();
    if !published && compiled != manifest["sources"] {
        return Err("changed temporal sources, create a new freeze".into());
    }
    let heads = load_models(root, &manifest)?;
    let lock = benchmark::lock(split)?;
    let mut rows = records(root, split, &lock, stream)?;
    let mut predictions = json!({});
    while rows.paths.len() > 0 {
        let next = rows.by_ref().take(40).collect::<Result<Vec<_>>>()?;
        let current = group(&heads, &next, workers)?;
        for key in heads.keys() {
            if predictions.get(key).is_none() {
                predictions[key] = json!({})
            }
            predictions[key]
                .as_object_mut()
                .unwrap()
                .extend(current[key].as_object().unwrap().clone());
        }
    }
    fs::create_dir(out)?;
    for key in heads.keys() {
        let report = json!({
            "inputs_sha256":lock["inputs_sha256"],
            "freeze_sha256":format!("{:x}",Sha256::digest(&raw)),
            "replay":{"engine":"dimple-vision","published_checkpoints":published,"sources":compiled},
            "model":key,
            "predictions":predictions[key]
        });
        serde_json::to_writer(
            fs::File::create_new(out.join(format!("{key}.json")))?,
            &report,
        )?;
    }
    Ok(())
}
