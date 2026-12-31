//! Locked launch-v1 replay for historical comparisons only. Never use these
//! shots or predictions for a current detector fit or model selection.
use super::{
    candidates, error, estimate, heading,
    image::{islands, median3},
    json, link, parse, read, Bgr, BurstCamera, Path, Result, Value, CENTER, FLIP, M, P, RADIUS, V,
};
use crate::{npz::Reader, spin_evidence::dual::digest};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    time::Instant,
};
use zune_core::{colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;

pub fn locked(path: &Path, expected: &Value) -> Result<Value> {
    if expected != &json!(digest(path)?) {
        return Err(format!("wrong benchmark file {}", path.display()));
    }
    read(path)
}

pub fn lock(split: &str) -> Result<Value> {
    let bytes = match split {
        "dev" => include_str!("../../../../../examples/benchmark/dev-lock.json"),
        "test" => include_str!("../../../../../examples/benchmark/test-lock.json"),
        _ => return Err("expected dev or test".into()),
    };
    serde_json::from_str(bytes).map_err(error)
}

fn map(v: &Value) -> Result<&serde_json::Map<String, Value>> {
    v.as_object()
        .ok_or_else(|| "expected named clip records".into())
}
fn same_keys(a: &Value, b: &Value) -> Result<bool> {
    Ok(map(a)?.keys().eq(map(b)?.keys()))
}

pub fn inputs(directory: &Path, lock: &Value) -> Result<Value> {
    let split = lock["split"]
        .as_str()
        .filter(|v| matches!(*v, "dev" | "test"))
        .ok_or("invalid split")?;
    let inputs = locked(
        &directory.join(format!("{split}-inputs.json")),
        &lock["inputs_sha256"],
    )?;
    let mut clips = BTreeSet::new();
    for entry in fs::read_dir(directory).map_err(error)? {
        let path = entry.map_err(error)?.path();
        if path.extension().is_some_and(|v| v == "npz") {
            clips.insert(
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or("invalid clip name")?
                    .to_owned(),
            );
        }
    }
    if lock["count"] != clips.len() || !clips.iter().eq(map(&inputs)?.keys()) {
        return Err("need exactly one split in the input directory".into());
    }
    for (key, row) in map(&inputs)? {
        if digest(&directory.join(format!("{key}.npz")))? != row["sha256"] {
            return Err(format!("changed clip {key}"));
        }
    }
    Ok(inputs)
}

pub(super) struct Camera {
    pub(super) eye: V,
    pub(super) calibration: BurstCamera,
}
pub(super) fn geometry(config: &Value) -> Result<Camera> {
    let eye = V::from_array(parse(&config["eye"])?);
    let aim = V::from_array(parse(&config["aim"])?);
    let front = (aim - eye).normalize();
    let side = V::Z.cross(front).normalize();
    let rotation = M::from_cols(side, front.cross(side), front).transpose();
    let optional = |key: &str| {
        config
            .get(key)
            .map(parse::<f64>)
            .transpose()
            .map(|v| v.unwrap_or_default())
    };
    let calibration = BurstCamera::new(
        parse(&config["focal"])?,
        rotation,
        eye.z,
        optional("readout")?,
        optional("k1")?,
    )?;
    Ok(Camera { eye, calibration })
}
impl Camera {
    fn project(&self, height: f64) -> (P, f64) {
        let c = self.calibration;
        let v = c.rotation * (V::Z * height - self.eye);
        let scale = c.focal * (1. + c.k1 * v.truncate().length_squared() / v.z.powi(2)) / v.z;
        (CENTER + v.truncate() * FLIP * scale, 2. * RADIUS * scale)
    }
}

fn frames(path: &Path, count: usize) -> Result<Vec<Vec<u8>>> {
    let mut reader = Reader::open(path)?;
    let (_, bytes) = reader.bytes("images")?;
    let sizes = reader.integers("sizes")?;
    if sizes.len() < count {
        return Err("incomplete benchmark clip".into());
    }
    let options = DecoderOptions::default()
        .set_max_width(960)
        .set_max_height(540)
        .jpeg_set_out_colorspace(ColorSpace::BGR);
    let mut remaining = bytes.as_slice();
    let mut frames = vec![];
    for n in sizes.iter().take(count) {
        let (packet, tail) = remaining
            .split_at_checked(usize::try_from(*n).map_err(error)?)
            .ok_or("invalid image length")?;
        remaining = tail;
        let mut decoder = JpegDecoder::new_with_options(std::io::Cursor::new(packet), options);
        decoder.decode_headers().map_err(error)?;
        if decoder.dimensions() != Some((960, 540)) {
            return Err("expected a 960x540 analysis frame".into());
        }
        let pixels = decoder.decode().map_err(error)?;
        if pixels.len() != 960 * 540 * 3 {
            return Err("missing BGR pixels".into());
        }
        frames.push(pixels);
    }
    Ok(frames)
}

fn locate(bg: &[u8], ground: P, size: f64) -> P {
    let (x, y) = (
        ground.x.round_ties_even() as usize,
        ground.y.round_ties_even() as usize,
    );
    if !(26..935).contains(&x) || !(46..515).contains(&y) {
        return ground;
    }
    let mask = (0..62 * 43)
        .map(|i| {
            let j = ((y - 42 + i / 43) * 960 + x - 21 + i % 43) * 3;
            bg[j..j + 3].iter().all(|&v| v > 160)
        })
        .collect();
    let mut origin = ground;
    let mut best = f64::INFINITY;
    islands(mask, 43, |indices, w, h| {
        let area = indices.len() as f64;
        if !(area > 0.3 * size.powi(2) && area < 1.3 * size.powi(2)) {
            return;
        }
        let center = indices
            .iter()
            .map(|&i| P::new((i % 43) as f64, (i / 43) as f64))
            .sum::<P>()
            / area;
        let displacement = (center.x - 21.).abs();
        let score = (w as f64 - size).abs() + (h as f64 - size).abs() + displacement;
        if displacement < 9. && center.y < 45. && score < best {
            best = score;
            origin = center + P::new((x - 21) as f64, (y - 42) as f64);
        }
    });
    origin
}

fn predict(path: &Path, setup: &Value, screen: bool) -> Result<(Value, Value)> {
    let start = Instant::now();
    let scene = geometry(&setup["camera"])?;
    let (ground, size) = scene.project(RADIUS);
    let camera = scene.calibration;
    let frames = frames(path, if screen { 1 } else { 24 })?;
    if screen {
        let neutral = BurstCamera::neutral(
            camera.focal,
            camera.rotation.z_axis,
            camera.height,
            camera.readout,
            camera.k1,
        )?;
        return Ok((
            json!(heading(Bgr::frame(&frames[0])?, neutral, ground)),
            Value::Null,
        ));
    }
    let bg = median3(&frames[..3])?;
    let origin = locate(&bg, ground, size);
    let slope = scene.project(RADIUS + 0.05).0 - ground;
    let height = (0.05 * (origin.y - ground.y) / slope.y).clamp(0., 0.07);
    let calibration = BurstCamera::new(
        camera.focal,
        camera.rotation,
        scene.eye.z - height,
        camera.readout,
        camera.k1,
    )?;
    let times: Vec<_> = (0..18).map(|i| i as f64 / 240.).collect();
    let hits = frames[6..]
        .iter()
        .map(|r| candidates(Bgr::frame(r)?, Bgr::frame(&bg)?, 1, P::ZERO))
        .collect::<Result<Vec<_>>>()?;
    let track = link(&hits, &times, origin)?;
    let estimate = estimate(calibration, origin, &track, &times);
    let details = json!([
        track.len(),
        start.elapsed().as_secs_f64(),
        estimate.map(|v| v[4])
    ]);
    Ok((json!(estimate.map(|v| [v[0], v[1], v[2]])), details))
}

pub fn run_panel(directory: &Path, lock: &Value, workers: usize, screen: bool) -> Result<Value> {
    let settings = inputs(directory, lock)?;
    let jobs: Vec<_> = map(&settings)?.iter().collect();
    if workers == 0 {
        return Err("need at least one worker".into());
    }
    let mut predictions = json!({});
    let mut details = json!({});
    std::thread::scope(|scope| -> Result<()> {
        let mut tasks = vec![];
        let count = workers.min(2);
        for first in 0..count {
            let batch = jobs.iter().skip(first).step_by(count);
            tasks.push(scope.spawn(move || {
                batch
                    .map(|&(key, config)| {
                        let (reading, diagnostics) =
                            predict(&directory.join(format!("{key}.npz")), config, screen)?;
                        Ok((key, reading, diagnostics))
                    })
                    .collect::<Result<Vec<_>>>()
            }));
        }
        for task in tasks {
            for (id, p, detail) in task.join().map_err(|_| "clip decoder stopped")?? {
                predictions[id] = p;
                details[id] = detail;
            }
        }
        Ok(())
    })?;
    if screen {
        Ok(predictions)
    } else {
        Ok(
            json!({"inputs_sha256":lock["inputs_sha256"],"predictions":predictions,"details":details}),
        )
    }
}

pub fn score(predictions: &Value, settings: &Value, labels: &Value) -> Result<Value> {
    if !same_keys(predictions, settings)? || !same_keys(predictions, labels)? {
        return Err("expected the complete panel".into());
    }
    let mut groups: BTreeMap<String, (usize, Vec<f64>)> = BTreeMap::new();
    for (id, row) in map(predictions)? {
        let label = &labels[id];
        let key = format!(
            "{}_{}",
            label["environment"].as_str().ok_or("missing environment")?,
            label["group"].as_str().ok_or("missing group")?
        );
        let stats = groups.entry(key).or_default();
        stats.0 += 1;
        if row.is_null() {
            continue;
        }
        let direction = V::from_array(parse(row)?);
        if (direction.length() - 1.).abs() > 1.001e-5 {
            return Err("invalid heading".into());
        }
        let v = geometry(&settings[id]["camera"])?
            .calibration
            .rotation
            .transpose()
            * direction;
        if v.z.abs() > 1e-5 {
            return Err("heading is not level".into());
        }
        stats.1.push(v.y.atan2(v.x).to_degrees().abs());
    }
    let mut result = json!({});
    for (name, (clips, errors)) in groups {
        let reads = errors.len();
        let mean = (reads > 0).then(|| errors.iter().sum::<f64>() / reads as f64);
        let high = errors.iter().copied().reduce(f64::max);
        result[name] = json!({"clips":clips,"reads":reads,"within_1_5":errors.iter().filter(|&&v|v<=1.5).count(),"mean_deg":mean,"max_deg":high});
    }
    Ok(result)
}

pub fn combine(report: &Value, baseline: &Value, settings: &Value, policy: &str) -> Result<Value> {
    if !matches!(policy, "fallback" | "gated" | "blend") {
        return Err("unknown fusion policy".into());
    }
    if policy != "fallback" && !same_keys(&report["details"], settings)? {
        return Err("need contrast quality for every clip".into());
    }
    if !report["inputs_sha256"].is_string()
        || baseline["inputs_sha256"] != report["inputs_sha256"]
        || !same_keys(&baseline["predictions"], settings)?
        || !same_keys(&report["predictions"], settings)?
    {
        return Err("incompatible submissions".into());
    }
    let mut predictions = baseline["predictions"].clone();
    for (id, value) in map(&baseline["predictions"])? {
        let candidate = &report["predictions"][id];
        let detail = &report["details"][id];
        let supported = detail[0].as_u64().is_some_and(|n| n >= 9)
            && detail[2].as_f64().is_some_and(|v| (0.0..0.6).contains(&v));
        if candidate.is_null()
            || settings[id]["grams"].as_f64().ok_or("missing ball mass")? <= 15.
            || (policy != "fallback" && !supported)
        {
            continue;
        }
        let b: [f64; 3] = parse(candidate)?;
        if value.is_null() {
            predictions[id] = candidate.clone();
        } else if policy == "blend" {
            let a: [f64; 3] = parse(value)?;
            let d: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
            if d.iter()
                .zip([3., 1.5, 1.5])
                .all(|(v, limit)| v.abs() <= limit)
            {
                predictions[id] = json!(std::array::from_fn::<_, 3, _>(|i| a[i] + 0.25 * d[i]));
            }
        }
    }
    Ok(json!({"inputs_sha256":report["inputs_sha256"],"predictions":predictions}))
}

fn save(path: &Path, value: &Value) -> Result<()> {
    let mut file = fs::File::create_new(path).map_err(error)?;
    writeln!(file, "{value}").map_err(error)
}

pub fn run(args: &[String], screen: bool) -> Result<()> {
    let [dir, split, out, options @ ..] = args else {
        return Err("expected DIRECTORY SPLIT OUTPUT [OPTIONS]".into());
    };
    let directory = Path::new(dir);
    let output = Path::new(out);
    let lock = lock(split)?;
    let mut workers = 2;
    let (mut policy, mut baseline, mut reuse, mut answers) = ("fallback", None, None, None);
    let mut it = options.iter();
    while let Some(key) = it.next() {
        let arg = it.next().ok_or("expected option argument")?;
        match key.as_str() {
            "--score" if screen => answers = Some(Path::new(arg)),
            "--workers" if !screen => workers = arg.parse().map_err(error)?,
            "--policy" if !screen => policy = arg,
            "--baseline" if !screen => baseline = Some(Path::new(arg)),
            "--reuse" if !screen => reuse = Some(Path::new(arg)),
            _ => return Err("unsupported comparison option".into()),
        }
    }
    let settings = || {
        locked(
            &directory.join(format!("{split}-inputs.json")),
            &lock["inputs_sha256"],
        )
    };
    if let Some(path) = answers {
        let result = score(
            &read(output)?,
            &settings()?,
            &locked(path, &lock["answers_sha256"])?,
        )?;
        println!("{}", serde_json::to_string_pretty(&result).map_err(error)?);
        return Ok(());
    }
    if baseline.is_none() && (reuse.is_some() || policy != "fallback") {
        return Err("--reuse and fusion policies require --baseline".into());
    }
    let result = if let Some(path) = reuse {
        read(path)?
    } else {
        let values = run_panel(directory, &lock, workers, screen)?;
        save(output, &values)?;
        values
    };
    if let Some(path) = baseline {
        if result["inputs_sha256"] != lock["inputs_sha256"] {
            return Err("contrast results do not match requested split".into());
        }
        let combined = combine(&result, &read(path)?, &settings()?, policy)?;
        if reuse.is_some() {
            save(output, &combined)?;
        } else {
            save(&output.with_extension("combined.json"), &combined)?;
        }
    }
    Ok(())
}

pub mod launch;
pub use launch::score_launch;

mod plan;
pub use plan::{pack, plan, unpack, Trial};

#[cfg(test)]
mod tests;

pub mod native;
