//! Reproduce the historical portrait models with their locked synthetic
//! events. The camera residual for one event always comes from one example.
use super::*;
use crate::{
    impact::contact::{forest::Mt19937, random::Rng},
    spin_evidence::{
        boost::Params,
        dual::{self, Features, FlatForest, Heads, Model, Targets, METRICS, SEED},
    },
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    array::from_fn,
    collections::{BTreeMap, BTreeSet},
    io::BufRead,
};

type Delivery = [f64; 10];
type Event = [f64; 13];
fn hash(path: &Path) -> Result<String> {
    let mut state = Sha256::new();
    std::io::copy(&mut fs::File::open(path).map_err(err)?, &mut state).map_err(err)?;
    Ok(format!("{:x}", state.finalize()))
}
fn check_events(
    root: &Path,
    split: &str,
    mut use_row: impl FnMut(usize, &Value) -> Result<()>,
) -> Result<()> {
    let count = match split {
        "train" => 100000,
        "test" => 1000,
        _ => return Err("wrong event partition".into()),
    };
    let manifest: Value =
        serde_json::from_slice(&fs::read(root.join("manifest.json")).map_err(err)?).map_err(err)?;
    let path = root.join(format!("{split}.jsonl"));
    if manifest[split] != json!({"count":count,"sha256":hash(&path)?}) {
        return Err("event lock mismatch".into());
    }
    let mut seen = BTreeSet::new();
    for (i, line) in BufReader::new(fs::File::open(path).map_err(err)?)
        .lines()
        .enumerate()
    {
        let row: Value = serde_json::from_str(&line.map_err(err)?).map_err(err)?;
        let family = row["family"].as_str().ok_or("missing family")?;
        if row["version"] != "trail-arm-v2"
            || row["index"] != i
            || row["split"] != split
            || row["id"] != family
            || !seen.insert(family.to_owned())
            || i >= count
        {
            return Err("wrong event partition or duplicate family".into());
        }
        use_row(i, &row)?;
    }
    if seen.len() != count {
        return Err("incomplete event partition".into());
    }
    Ok(())
}
pub fn simulation(root: &Path) -> Result<Vec<Event>> {
    let clubs: BTreeMap<_, _> = clubs().into_iter().collect();
    let mut cache = BTreeMap::new();
    let mut out = vec![];
    check_events(root, "train", |_, row| {
        let mut event = [0.; 13];
        for (i, key) in METRICS[..12].iter().enumerate() {
            event[i] = row[if (3..10).contains(&i) {
                "delivery"
            } else {
                "launch"
            }][key]
                .as_f64()
                .ok_or("invalid training event")?;
        }
        let name = row["club"].as_str().ok_or("missing club")?;
        if !cache.contains_key(name) {
            let canonical = dual::capture::club_name(name)?;
            cache.insert(
                name.to_owned(),
                clubs
                    .get(&canonical)
                    .ok_or("outside the historical club matrix")?[0],
            );
        }
        event[12] = cache[name];
        out.push(event);
        Ok(())
    })?;
    Ok(out)
}

pub fn render_archive(root: &Path, out: &Path, zone: bool) -> Result<()> {
    let inputs = out.join("inputs/test");
    let answers = out.join("answers/test");
    for folder in [&inputs, &answers] {
        fs::create_dir_all(folder.parent().unwrap()).map_err(err)?;
        fs::create_dir(folder).map_err(err)?;
    }
    let renderer = dual::scene::Renderer::new(464, 192, true)?;
    let mut rng = Rng::new(39178291);
    check_events(root, "test", |i, row| {
        let offset = zone.then(|| 0.16 + (0.27 - 0.16) * rng.uniform());
        for miss in [false, true]
            .into_iter()
            .take(if i % 10 == 0 { 2 } else { 1 })
        {
            let window =
                dual::data::render_window(&renderer, row, "portrait", miss, offset, None, false)?;
            save_window(&inputs, &answers, window)?;
        }
        Ok(())
    })
}

pub(super) fn save_window(inputs: &Path, answers: &Path, window: dual::data::Window) -> Result<()> {
    let id = window.key;
    fs::write(inputs.join(format!("{id}.jpg")), window.jpeg).map_err(err)?;
    for (dir, data) in [(inputs, window.meta), (answers, window.answer)] {
        fs::write(
            dir.join(format!("{id}.json")),
            serde_json::to_vec(&data).map_err(err)?,
        )
        .map_err(err)?;
    }
    Ok(())
}

fn camera_noise(
    x: &[Features],
    y: &[Targets],
    cross: &[Delivery],
    events: &[Event],
) -> Result<Vec<Delivery>> {
    if x.len() < 4 || x.len() != y.len() || cross.len() != y.len() {
        return Err("need paired out-of-fold camera estimates".into());
    }
    const SCALE: [f64; 11] = [10., 5., 3., 9., 5., 4., 3., 4., 10., 6., 2.];
    let coords = |row: &[f64], loft: f64| {
        from_fn::<_, 11, _>(|j| {
            if j < 10 {
                row[j] / SCALE[j]
            } else {
                loft / SCALE[10]
            }
        })
    };
    let source = x
        .iter()
        .zip(y)
        .map(|(f, t)| coords(t, f[13]))
        .collect::<Vec<_>>();
    let mut rng = Rng::new(SEED.into());
    let mut out = Vec::with_capacity(events.len());
    for item in events {
        let target = coords(item, item[12]);
        let mut top = [(f64::INFINITY, 0usize); 4];
        for (k, p) in source.iter().enumerate() {
            let mut d = 0.;
            for i in 0..11 {
                d += (target[i] - p[i]).powi(2);
                if d >= top[3].0 {
                    break;
                }
            }
            if d < top[3].0 {
                let at = top.partition_point(|&(prev, _)| prev <= d);
                top[at..].rotate_right(1);
                top[at] = (d, k);
            }
        }
        let k = top[rng.index(4)].1;
        out.push(from_fn(|j| item[j] + (cross[k][j] - y[k][j])));
    }
    Ok(out)
}

fn shuffled(mut x: Vec<Features>) -> Vec<Features> {
    let order = Rng::new(SEED.into()).permutation(x.len());
    let ids = &order[..x.len() / 5];
    if let Some(&last) = ids.last() {
        let mut prev: [f64; 3] = x[last][13..16].try_into().unwrap();
        for &i in ids {
            x[i][13..16].swap_with_slice(&mut prev);
        }
    }
    x
}
fn params(iterations: usize, seed: u32) -> Params {
    Params {
        iterations,
        seed,
        rate: 0.09,
        minimum: 15,
        depth: 7,
        l2: 1.,
        leaves: 31,
        early_stopping: false,
    }
}
fn heads(x: &[Features], y: &[Targets], iterations: usize) -> Result<Heads> {
    if iterations == 0 {
        return dual::model::fit_head(x, y);
    }
    let mixed = shuffled(x.to_vec());
    let launch = mixed
        .iter()
        .map(|r| from_fn::<_, 19, _>(|i| r[i]))
        .collect::<Vec<_>>();
    let mut out = Heads::new();
    for j in 0..10 {
        let target = y.iter().map(|r| [r[j]]).collect::<Vec<_>>();
        let config = params(iterations, SEED + j as u32);
        let forest = if j < 3 {
            regression::fit(&launch, &target, config)?
        } else {
            regression::fit(&mixed, &target, config)?
        };
        out.insert(format!("target{j}"), forest);
    }
    Ok(out)
}
fn blend(mut data: Delivery, f: &Features, weights: [f64; 3]) -> Delivery {
    for i in 0..3 {
        data[i] = f[i] + weights[i] * (data[i] - f[i]);
    }
    data
}
fn cross_fit(
    x: &[Features],
    y: &[Targets],
    weights: [f64; 3],
    iterations: usize,
) -> Result<Vec<Delivery>> {
    let n = x.len();
    if n < 45 || n != y.len() {
        return Err("insufficient training strikes".into());
    }
    let mut order = (0..n).collect::<Vec<_>>();
    Mt19937::new(SEED).permute(&mut order);
    let mut start = 0;
    let mut out = vec![[0.; 10]; n];
    for fold in 0..3 {
        let end = start + n / 3 + usize::from(fold < n % 3);
        let mut keep = vec![true; n];
        for &k in &order[start..end] {
            keep[k] = false;
        }
        let (a, b): (Vec<_>, Vec<_>) = (0..n).filter(|&i| keep[i]).map(|i| (x[i], y[i])).unzip();
        let fitted = heads(&a, &b, iterations)?;
        for &i in &order[start..end] {
            out[i] = blend(dual::preliminary(&fitted, &x[i])?, &x[i], weights);
        }
        start = end;
    }
    Ok(out)
}

fn spin(
    x: &[Features],
    y: &[Targets],
    cross: &[Delivery],
    sim: &[Event],
    iterations: usize,
) -> Result<Heads> {
    let projected = camera_noise(x, y, cross, sim)?;
    let mut meta = x.to_vec();
    meta.extend(sim.iter().map(|r| {
        let mut f = [0.; 99];
        f[13] = r[12];
        f
    }));
    if iterations != 0 {
        meta = shuffled(meta);
    }
    let samples = cross
        .iter()
        .chain(&projected)
        .zip(&meta)
        .map(|(&d, f)| dual::spin_input(d, f, true).try_into().unwrap())
        .collect::<Vec<[f64; 19]>>();
    let (rate, axis): (Vec<_>, Vec<_>) = y
        .iter()
        .map(|r| [r[10], r[11]])
        .chain(sim.iter().map(|r| [r[10], r[11]]))
        .map(|[rpm, degrees]| {
            let (s, c) = degrees.to_radians().sin_cos();
            ([rpm], [s, c])
        })
        .unzip();
    let (rate, axis) = if iterations == 0 {
        (
            FlatForest::fit(&samples, &rate, SEED + 11, 32)?,
            FlatForest::fit(&samples, &axis, SEED + 12, 32)?,
        )
    } else {
        (
            regression::fit(&samples, &rate, params(iterations, SEED + 11))?,
            regression::fit(&samples, &axis, params(iterations, SEED + 12))?,
        )
    };
    Ok(BTreeMap::from([
        ("contactRate".to_owned(), rate),
        ("contactAxis".to_owned(), axis),
    ]))
}
fn zone(sim: &[Event], iterations: usize) -> Result<Heads> {
    let mut rng = Rng::new(SEED.into());
    let mut x = sim
        .iter()
        .map(|r| {
            [
                r[0] + 3. * rng.normal(),
                r[1] + 1.5 * rng.normal(),
                r[2] + 2. * rng.normal(),
                r[12],
            ]
        })
        .collect::<Vec<_>>();
    let order = rng.permutation(x.len());
    let ids = &order[..x.len() / 2];
    if let Some(&i) = ids.last() {
        let mut loft = x[i][3];
        for &k in ids {
            std::mem::swap(&mut loft, &mut x[k][3]);
        }
    }
    let mut out = Heads::new();
    for i in 3..10 {
        let y = sim.iter().map(|row| [row[i]]).collect::<Vec<_>>();
        let mut forest = regression::fit(&x, &y, params(iterations, SEED + i as u32))?;
        for node in &mut forest.nodes {
            if node[0] == 3. {
                node[0] = 13.;
            }
        }
        out.insert(format!("target{i}"), forest);
    }
    Ok(out)
}

fn copy_assets(source: &Path, dest: &Path) -> Result<()> {
    fs::create_dir(dest).map_err(err)?;
    fs::create_dir(dest.join("ball")).map_err(err)?;
    for file in fs::read_dir(source.join("ball")).map_err(err)? {
        let file = file.map_err(err)?;
        if !file.file_type().map_err(err)?.is_file() {
            return Err("expected detector file".into());
        }
        fs::copy(file.path(), dest.join("ball").join(file.file_name())).map_err(err)?;
    }
    Ok(())
}

fn spin_loss(model: &Model, dev: &[Features], truth: &[Targets]) -> Result<[f64; 2]> {
    if dev.is_empty() || dev.len() != truth.len() {
        return Err("missing paired development shots".into());
    }
    let mut loss = [0.; 2];
    for (f, t) in dev.iter().zip(truth) {
        let d = blend(dual::preliminary(&model.heads, f)?, f, model.blend);
        let [rpm, axis] = model.spin("contact", &dual::spin_input(d, f, true))?;
        loss[0] += (rpm - t[10]).abs();
        loss[1] += ((axis - t[11] + 180.).rem_euclid(360.) - 180.).abs();
    }
    Ok(loss.map(|v| v / dev.len() as f64))
}

/// Reproduce the inactive camera-only versus augmented forest comparison.
/// Development rows may choose the rate and circular heads independently.
pub fn compare_archived(folder: &Path, events: &Path, out: &Path) -> Result<Value> {
    let source = folder.join("models");
    let mut model = Model::load(&source, "portrait")?;
    let (x, y) = dual::examples(folder, "train")?;
    let (dev, truth) = dual::examples(folder, "dev")?;
    let cross = cross_fit(&x, &y, model.blend, 0)?;
    let sim = simulation(events)?;
    let baseline = spin_loss(&model, &dev, &truth)?;
    let mut old = Heads::new();
    for (name, tree) in spin(&x, &y, &cross, &sim, 0)? {
        let prior = model
            .heads
            .insert(name.clone(), tree)
            .ok_or("missing baseline")?;
        old.insert(name, prior);
    }
    let augmented = spin_loss(&model, &dev, &truth)?;
    let mut selected = vec![];
    for (i, key) in ["contactRate", "contactAxis"].into_iter().enumerate() {
        if augmented[i] < baseline[i] {
            selected.push(key);
        } else {
            model.heads.insert(key.to_owned(), old.remove(key).unwrap());
        }
    }
    copy_assets(&source, out)?;
    model.save(out, "portrait")?;
    let info = json!({"camera":x.len(),"development":dev.len(),"simulated":sim.len(),"selected":selected,"videoOnly":baseline,"augmented":augmented});
    fs::write(
        out.join("training.json"),
        serde_json::to_vec_pretty(&info).map_err(err)?,
    )
    .map_err(err)?;
    Ok(info)
}

pub fn boost_archived(folder: &Path, events: &Path, out: &Path) -> Result<Value> {
    let source = folder.join("models");
    let model = Model::load(&source, "portrait")?;
    let (x, y) = dual::examples(folder, "train")?;
    let sim = simulation(events)?;
    boosted(model, (&x, &y), &sim, (&source, events, out), 100)
}
fn row_digest(x: &[Features], y: &[Targets]) -> String {
    let mut state = Sha256::new();
    for (f, t) in x.iter().zip(y) {
        for v in f.iter().chain(t) {
            state.update(v.to_le_bytes());
        }
    }
    format!("{:x}", state.finalize())
}
fn boosted(
    mut model: Model,
    (x, y): (&[Features], &[Targets]),
    sim: &[Event],
    (source, events, out): (&Path, &Path, &Path),
    iterations: usize,
) -> Result<Value> {
    if !x
        .iter()
        .flatten()
        .chain(y.iter().flatten())
        .chain(sim.iter().flatten())
        .all(|v| v.is_finite())
        || sim.is_empty()
    {
        return Err("invalid portrait training data".into());
    }
    let cross = cross_fit(x, y, [1.; 3], iterations)?;
    let errors = from_fn::<_, 10, _>(|j| {
        cross
            .iter()
            .zip(y)
            .map(|(p, t)| (p[j] - t[j]).abs())
            .sum::<f64>()
            / x.len() as f64
    });
    model.heads.extend(heads(x, y, iterations)?);
    model.heads.extend(spin(x, y, &cross, sim, iterations)?);
    copy_assets(source, out)?;
    model.blend = [1.; 3];
    model.save(out, "portrait")?;
    let solver = out.join("PortraitSolver.bin");
    export::export(out, &solver)?;
    let zone_dir = out.join("zone");
    let zone_solver = out.join("PortraitZone.bin");
    copy_assets(source, &zone_dir)?;
    model.heads.extend(zone(sim, iterations)?);
    model.blend = [0., 0., 1.];
    model.save(&zone_dir, "portrait")?;
    export::export(&zone_dir, &zone_solver)?;
    let info = json!({
        "seed":SEED,"estimator":"HistGradientBoostingRegressor","implementation":"Rust",
        "parameters":{"max_leaf_nodes":31,"max_depth":7,"min_samples_leaf":15,"max_iter":iterations,"learning_rate":0.09,"early_stopping":false,"l2_regularization":1},
        "camera":x.len(),"simulated":sim.len(),"folds":3,"clubShuffle":0.2,"trainRowsSha256":row_digest(x,y),
        "eventsSha256":hash(&events.join("train.jsonl"))?,"sourceManifestSha256":hash(&source.join("frozen.json"))?,
        "solverSha256":hash(&solver)?,"zoneSha256":hash(&zone_solver)?,"zoneBlend":model.blend,"zoneLaunchNoiseStd":[3.,1.5,2.],
        "zoneClubShuffle":0.5,"crossFitMae":errors
    });
    fs::write(
        out.join("training.json"),
        serde_json::to_vec_pretty(&info).map_err(err)?,
    )
    .map_err(err)?;
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn augmentation_and_club_draws_preserve_whole_tuples() -> Result<()> {
        let x = (0..100)
            .map(|i| from_fn(|j| (99 * i + j) as f64))
            .collect::<Vec<Features>>();
        let mixed = shuffled(x.clone());
        assert_eq!(mixed, shuffled(x.clone()));
        assert_eq!(
            mixed.iter().zip(&x).filter(|(a, b)| a[13] != b[13]).count(),
            20
        );
        let mut seen = BTreeSet::new();
        for (a, b) in mixed.iter().zip(&x) {
            assert_eq!(a[..13], b[..13]);
            assert_eq!(a[16..], b[16..]);
            assert!(seen.insert(a[13] as usize));
            assert!(x.iter().any(|r| r[13..16] == a[13..16]));
        }
        let cross = (0..8)
            .map(|i| from_fn(|j| (i + j) as f64))
            .collect::<Vec<Delivery>>();
        let sim = [[1.; 13]; 40];
        let draw = || camera_noise(&[[0.; 99]; 8], &[[0.; 14]; 8], &cross, &sim);
        let noise = draw()?;
        assert_eq!(noise, draw()?);
        assert!(noise.iter().all(|r| cross.contains(&r.map(|v| v - 1.))));
        assert_eq!(sim, [[1.; 13]; 40]);
        Ok(())
    }

    #[test]
    fn locked_partitions_and_replayable_solver_pair() -> Result<()> {
        let tmp = tempfile::tempdir().map_err(err)?;
        let root = tmp.path();
        fs::write(root.join("train.jsonl"), "fixture").map_err(err)?;
        fs::write(
            root.join("manifest.json"),
            r#"{"train":{"count":100000,"sha256":"bad"}}"#,
        )
        .map_err(err)?;
        assert!(simulation(root).unwrap_err().contains("lock"));
        let source = root.join("models");
        fs::create_dir_all(source.join("ball")).map_err(err)?;
        for name in ["dense-15.pt", "precision.pt"] {
            fs::write(source.join("ball").join(name), "fixture").map_err(err)?;
        }
        let mut rng = Rng::new(32);
        let mut draw = || 1. + rng.uniform() * 19.;
        let x = from_fn::<_, 99, _>(|_| from_fn(|_| draw()));
        let y = from_fn::<_, 99, _>(|i| from_fn(|j| if j == 0 { x[i][0] + 90. } else { draw() }));
        let mut sim = from_fn::<_, 320, _>(|_| from_fn::<_, 13, _>(|_| draw()));
        for r in &mut sim {
            r[3] = r[12] * 2.;
        }
        let out = root.join("boost");
        let model = Model {
            heads: Heads::new(),
            blend: [0.; 3],
            flight: json!({}),
        };
        model.save(&source, "portrait")?;
        let record = boosted(model, (&x, &y), &sim, (&source, root, &out), 2)?;
        assert_eq!(record["camera"], 99);
        assert_eq!(record["simulated"], 320);
        assert_ne!(record["solverSha256"], record["zoneSha256"]);
        let (mut a, blend, _) = dual::load_frozen(&out, "portrait")?;
        let (mut b, zone, _) = dual::load_frozen(&out.join("zone"), "portrait")?;
        assert_eq!(blend, [1.; 3]);
        assert_eq!(zone, [0., 0., 1.]);
        for key in [
            "target0",
            "target1",
            "target2",
            "contactRate",
            "contactAxis",
        ] {
            let key = format!("{key}Nodes");
            assert_eq!(a.matrix(&key)?, b.matrix(&key)?);
        }
        for i in 3..10 {
            let rows = b.matrix(&format!("target{i}Nodes"))?;
            assert!(rows.iter().all(|r| [-1., 0., 1., 2., 13.].contains(&r[0])));
            if i == 3 {
                assert!(rows.iter().any(|r| r[0] == 13.));
            }
        }
        for (name, key) in [
            ("PortraitSolver.bin", "solverSha256"),
            ("PortraitZone.bin", "zoneSha256"),
        ] {
            let path = out.join(name);
            assert_eq!(record[key], hash(&path)?);
            assert_eq!(&fs::read(path).map_err(err)?[..8], MAGIC);
        }
        Ok(())
    }
    #[test]
    #[ignore = "private archived portrait features and locked events"]
    fn training_inputs_match_published_provenance() -> Result<()> {
        let root = archive_root()?.join("../../models");
        let archive = root.join("dimple-portrait-v2");
        let info: Value = serde_json::from_slice(
            &fs::read(root.join("dimple-portrait-v3/training/training.json")).map_err(err)?,
        )
        .map_err(err)?;
        let events = archive.join("events");
        assert_eq!(info["eventsSha256"], hash(&events.join("train.jsonl"))?);
        let sim = simulation(&events)?;
        assert_eq!(sim.len(), 100000);
        check_events(&events, "test", |_, _| Ok(()))?;
        let (x, y) = dual::examples(&archive.join("portrait"), "train")?;
        assert_eq!(info["camera"], x.len());
        assert_eq!(info["trainRowsSha256"], row_digest(&x, &y));
        Ok(())
    }
}
