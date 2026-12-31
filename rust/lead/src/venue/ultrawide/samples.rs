//! Only the Swift bridge sees pixels. Labels are attached afterwards.
//! Held-out motions have no training cache path in this workflow.
use super::*;
pub type Input = [f32; 103];
pub type Target = [f32; 6];
#[derive(Default)]
pub struct Data {
    pub x: Vec<Input>,
    pub y: Vec<Target>,
    pub coverage: [i64; 4],
}
fn checked_row(row: &Value, index: usize) -> Result<([f64; 3], Input)> {
    let cols = list(row)?;
    if cols.len() != 107 || number(&cols[0])? != index as f64 || number(&cols[3])? <= 0. {
        return Err("unexpected component layout".into());
    }
    let mut values = [0.; 103];
    for (dst, v) in values.iter_mut().zip(&cols[4..]) {
        *dst = number(v)? as f32;
    }
    if !values.iter().all(|v| v.is_finite()) {
        return Err("non-finite detector feature".into());
    }
    Ok((
        [number(&cols[1])?, number(&cols[2])?, number(&cols[3])?],
        values,
    ))
}
fn mask_count(mask: &[bool]) -> i64 {
    mask.iter().filter(|&&b| b).count() as i64
}
pub fn label(rows: &Value, clip: &Value) -> Result<Data> {
    if split(clip)? == "test" {
        return Err("test labels are unavailable for fitting".into());
    }
    let frames = list(rows)?;
    if frames.len() != N {
        return Err("incomplete candidate sequence".into());
    }
    let labels = targets(clip)?;
    let d = labels.ball[0][2];
    let mut rng = Rng::new(clip["seed"].as_u64().ok_or("invalid seed")?);
    let mut result = Data {
        coverage: [
            0,
            mask_count(&labels.moving),
            0,
            mask_count(&labels.approach),
        ],
        ..Default::default()
    };
    for (i, frame) in frames.iter().enumerate() {
        if i == 12 {
            continue;
        }
        let mut rejected = Vec::new();
        let mut ball = false;
        let mut club = false;
        let [x, y, td] = labels.ball[i];
        let [cx, cy] = labels.club[i];
        for row in list(frame)? {
            let ([u, v, size], input) = checked_row(row, i)?;
            let ratio = td / size;
            let output = if labels.moving[i]
                && (x - u).hypot(y - v) <= 3.5f64.min(0.34 * td)
                && ratio > 0.35
                && ratio < 3.2
            {
                ball = true;
                [1., x - u, y - v, ratio, 0., 0.]
            } else if labels.approach[i] && (cx - u).hypot(cy - v) <= 1.18 * d {
                club = true;
                [2., 0., 0., 0., (cx - u) / d, (cy - v) / d]
            } else {
                rejected.push(input);
                continue;
            };
            result.x.push(input);
            result.y.push(output.map(|v| v as f32));
        }
        result.coverage[0] += ball as i64;
        result.coverage[2] += club as i64;
        for k in rng.sample(rejected.len(), rejected.len().min(18))? {
            result.x.push(rejected[k]);
            result.y.push([0.; 6]);
        }
    }
    Ok(result)
}
pub fn checked_cache(path: &Path) -> Result<Data> {
    if path.is_symlink() {
        return Err("indirect Lead feature cache".into());
    }
    let mut npz = Reader::open(path)?;
    if !npz.keys_exact(&["x", "y", "coverage", "key"])
        || path.file_stem().and_then(|v| v.to_str()) != Some(npz.string("key")?.as_str())
    {
        return Err("changed or deprecated Lead feature archive. Extract again.".into());
    }
    let x = npz
        .rows::<103>("x")?
        .into_iter()
        .map(|v| v.map(|n| n as f32))
        .collect::<Vec<_>>();
    let y = npz
        .rows::<6>("y")?
        .into_iter()
        .map(|v| v.map(|n| n as f32))
        .collect::<Vec<_>>();
    let (dims, counts) = npz.float_array("coverage")?;
    if x.len() != y.len()
        || dims != [4]
        || counts.iter().any(|v| *v < 0. || v.fract() != 0.)
        || !x
            .iter()
            .flatten()
            .chain(y.iter().flatten())
            .all(|v| v.is_finite())
    {
        return Err("invalid Lead feature layout".into());
    }
    Ok(Data {
        x,
        y,
        coverage: std::array::from_fn(|i| counts[i] as i64),
    })
}

fn key(clip: &Value, bridge: &str, salt: &str) -> Result<String> {
    let mut bytes = canonical(clip)?;
    bytes.extend(bridge.as_bytes());
    bytes.extend(salt.as_bytes());
    Ok(sha(&bytes))
}
pub fn cache_key(clip: &Value, bridge: &str) -> Result<String> {
    let mut salt = Sha256::new();
    salt.update(include_bytes!("../ultrawide.rs"));
    salt.update(include_bytes!("samples.rs"));
    key(clip, bridge, &format!("{:x}", salt.finalize()))
}

pub fn extract(root: &Path, tool: &Path, cache: &Path) -> Result<Value> {
    let inventory = training_inventory(root)?;
    fs::create_dir_all(cache)?;
    let hash = digest(tool)?;
    let mut bridge = Bridge::open(tool, None)?;
    let mut created = 0usize;
    let mut reused = 0usize;
    for entry in &inventory.entries {
        if split(&entry.clip)? == "test" {
            continue;
        }
        let token = cache_key(&entry.clip, &hash)?;
        let path = cache.join(format!("{token}.npz"));
        if path.try_exists()? || path.is_symlink() {
            checked_cache(&path)?;
            reused += 1;
            continue;
        }
        let times = ticks().map(|i| i as f64 / 240.);
        let rows = bridge.measure(
            &entry.read()?,
            &times,
            Some(rest(&entry.clip)?),
            number(&entry.clip["readout_s"])?,
        )?;
        let data = label(&rows, &entry.clip)?;
        let temp = tempfile::tempdir_in(cache)?;
        let stage = temp.path().join(format!("{token}.npz"));
        let mut file = Writer::create(&stage)?;
        file.rows_f32("x", &data.x)?;
        file.rows_f32("y", &data.y)?;
        file.integers("coverage", &data.coverage)?;
        file.string("key", &token)?;
        file.finish()?;
        fs::rename(stage, path)?;
        created += 1;
    }
    bridge.finish()?;
    if digest(tool)? != hash {
        return Err("extraction bridge changed".into());
    }
    Ok(json!({"audit":inventory.receipt,"created":created,"reused":reused}))
}

pub struct Examples {
    pub data: Data,
    pub importance: Vec<f32>,
    pub counts: [usize; 3],
}
pub fn examples(
    entries: &[Entry],
    hash: &str,
    cache: &Path,
    group: &str,
    weights: &BTreeMap<String, f32>,
) -> Result<Examples> {
    if !matches!(group, "train" | "dev") {
        return Err("only train and dev samples may be opened".into());
    }
    let mut all = Data::default();
    let mut counts = [0usize; 3];
    let mut importance = Vec::new();
    for e in entries {
        if split(&e.clip)? != group {
            continue;
        }
        let path = cache.join(format!("{}.npz", cache_key(&e.clip, hash)?));
        let data = checked_cache(&path)?;
        for y in &data.y {
            let class = y[0];
            if !matches!(class, 0. | 1. | 2.) {
                return Err("unexpected component class".into());
            }
            counts[class as usize] += 1;
        }
        let w = if group == "train" {
            weights.get(&e.token).copied().unwrap_or(1.)
        } else {
            1.
        };
        importance.extend(std::iter::repeat_n(w, data.x.len()));
        all.x.extend(data.x);
        all.y.extend(data.y);
        for (total, n) in all.coverage.iter_mut().zip(data.coverage) {
            *total += n;
        }
    }
    if counts.iter().any(|&k| k < 2) {
        return Err(format!("insufficient {group} examples").into());
    }
    Ok(Examples {
        data: all,
        importance,
        counts,
    })
}
pub fn augment_scale(data: &mut Data, seed: u64) {
    let mut rng = Rng::new(seed);
    let flags = (0..data.x.len())
        .map(|_| rng.uniform() < 0.33)
        .collect::<Vec<_>>();
    for ((x, y), active) in data.x.iter_mut().zip(&mut data.y).zip(flags) {
        let requested = (0.8 + 1.4 * rng.uniform()) as f32;
        let scale = if active { requested } else { 1. };
        for j in [0, 1, 2, 14] {
            x[j] *= scale;
        }
        for v in &mut x[18..21] {
            *v *= scale * scale;
        }
        for v in &mut y[1..3] {
            *v = (*v * scale).clamp(-4., 4.);
        }
    }
}

pub type References = (Vec<[f64; 3]>, Vec<Value>);
pub fn raw_monitor(path: &Path) -> Result<References> {
    use jiff::{tz::TimeZone, Timestamp};
    let raw = read(path)?;
    let mut shots = Vec::new();
    let mut rows = Vec::new();
    let eastern = TimeZone::get("America/New_York")?;
    for stroke in list(&raw["strokes"])? {
        let when = text(&stroke["time"])?.parse::<Timestamp>()?;
        if when.to_zoned(eastern.clone()).date().to_string() != "2026-12-15" {
            return Err("expected the December 15 training visit only".into());
        }
        let m = &stroke["measurement"];
        let p = [
            number(&m["ballSpeed"])? / 0.44704,
            number(&m["launchAngle"])?,
            number(&m["launchDirection"])?,
        ];
        if p[0] <= 0. || p[0] > 230. || p[1].abs() > 90. || p[2].abs() > 180. {
            return Err("invalid raw launch reference".into());
        }
        let hash = sha(&canonical(stroke)?);
        let token = format!("monitor-{}", &hash[..20]);
        shots.push(p);
        rows.push(json!({"event_id":token,"family_id":token,"dataset":"raw-monitor","version":"1","split":"train","modality":"monitor","day":"2026-12-15","asset_sha256":hash}));
    }
    if shots.len() != 24 || raw["strokeCount"] != 24 {
        return Err("expected 24 raw training references".into());
    }
    Ok((shots, rows))
}
pub fn relevance(entries: &[Entry], shots: &[[f64; 3]]) -> Result<BTreeMap<String, f32>> {
    let mut raw = BTreeMap::new();
    for e in entries {
        if split(&e.clip)? != "train" || e.clip["stationary"] == true {
            continue;
        }
        let l = &e.clip["launch"];
        let p = V::new(
            number(&l["speed_mph"])?,
            number(&l["elevation_deg"])?,
            number(&l["direction_deg"])?,
        );
        let sim = shots
            .iter()
            .map(|s| {
                (-0.5 * ((V::from_array(*s) - p) / V::new(18., 10., 5.)).length_squared()).exp()
            })
            .sum::<f64>()
            / shots.len() as f64;
        if !sim.is_finite() {
            return Err("invalid training launch distribution".into());
        }
        raw.insert(e.token.clone(), sim);
    }
    if raw.is_empty() {
        return Err("no moving training launches".into());
    }
    let avg = (raw.values().sum::<f64>() / raw.len() as f64).max(1e-8);
    Ok(raw
        .into_iter()
        .map(|(k, v)| (k, (0.5 + 0.5 * v / avg).clamp(0.75, 1.5) as f32))
        .collect())
}

pub struct Dataset {
    pub train: Examples,
    pub dev: Examples,
    pub rows: Vec<Value>,
    pub receipt: Value,
}
pub fn prepare(
    root: &Path,
    bridge: &Path,
    cache: &Path,
    monitor: Option<&Path>,
) -> Result<Dataset> {
    let mut data = training_inventory(root)?;
    let hash = digest(bridge)?;
    let mut factors = BTreeMap::new();
    let mut reference = Value::Null;
    if let Some(path) = monitor {
        let (shots, rows) = raw_monitor(path)?;
        data.rows.extend(rows);
        let inventory = splits::check(
            &data.rows,
            &splits::Options {
                require_hashes: true,
                ..Default::default()
            },
        )?;
        factors = relevance(&data.entries, &shots)?;
        let min = factors.values().copied().fold(f32::INFINITY, f32::min);
        let max = factors.values().copied().fold(f32::NEG_INFINITY, f32::max);
        reference = json!({"sha256":digest(path)?,"inventory":inventory,"reference_count":shots.len(),"min_weight":min,"max_weight":max});
    }
    let train = examples(&data.entries, &hash, cache, "train", &factors)?;
    let dev = examples(&data.entries, &hash, cache, "dev", &BTreeMap::new())?;
    let plans = list(&data.receipt["plans"])?
        .iter()
        .map(text)
        .collect::<Result<Vec<_>>>()?;
    let mut receipt = dimple_camera_ci::models::provenance(&plans);
    receipt["audit"] = data.receipt;
    receipt["monitor"] = reference;
    receipt["training_rows"] = json!(train.data.x.len());
    receipt["development_rows"] = json!(dev.data.x.len());
    receipt["detector"] = json!(hash);
    Ok(Dataset {
        train,
        dev,
        rows: data.rows,
        receipt,
    })
}
pub fn publish(rows: &[Value], model: &Value, mut receipt: Value, out: &Path) -> Result<Value> {
    use std::io::Write;
    if out.try_exists()? || out.is_symlink() {
        return Err("choose a new model output".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temp = tempfile::tempdir_in(parent)?;
    let mut file =
        std::io::BufWriter::new(fs::File::create_new(temp.path().join("inventory.jsonl"))?);
    for row in rows {
        file.write_all(&canonical(row)?)?;
        file.write_all(b"\n")?;
    }
    file.flush()?;
    let path = temp.path().join("LeadTemporal.json");
    write(&path, model)?;
    receipt["model"] = json!(digest(&path)?);
    write(&temp.path().join("fit.json"), &receipt)?;
    dimple_camera_ci::models::verify_model(&path, Some(dimple_camera_ci::models::LEAD))?;
    if out.try_exists()? || out.is_symlink() {
        return Err("model output appeared during training".into());
    }
    fs::rename(temp.path(), out)?;
    Ok(receipt)
}
pub fn run(args: &[String]) -> Result<()> {
    let [root, bridge, cache] = args else {
        return Err("expected lead-temporal-extract ROOT BRIDGE CACHE".into());
    };
    println!(
        "{}",
        extract(Path::new(root), Path::new(bridge), Path::new(cache))?
    );
    Ok(())
}
