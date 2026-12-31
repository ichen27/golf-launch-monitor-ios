use super::*;
use crate::npz::{Reader, Writer};

/// OpenCV's half-pixel cubic kernel at a twofold enlargement. The two
/// fractional offsets are 1/4 and 3/4, with edge replication.
fn double(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    fn taps(k: usize, n: usize) -> [(usize, i32); 4] {
        let phase = (k % 2) as isize;
        let start = k as isize / 2 - 2 + phase;
        let weights = if phase == 0 {
            [-9, 67, 225, -27]
        } else {
            [-27, 225, 67, -9]
        };
        from_fn(|j| {
            (
                (start + j as isize).clamp(0, n as isize - 1) as usize,
                weights[j],
            )
        })
    }
    let mut rows = vec![0_i32; 6 * w * h];
    let mut out = vec![0; 12 * w * h];
    for y in 0..h {
        for x in 0..2 * w {
            for (i, weight) in taps(x, w) {
                for c in 0..3 {
                    rows[y * 6 * w + x * 3 + c] += weight * src[(y * w + i) * 3 + c] as i32;
                }
            }
        }
    }
    for y in 0..2 * h {
        let t = taps(y, h);
        for i in 0..6 * w {
            let sum = t.iter().map(|&(j, c)| rows[j * 6 * w + i] * c).sum::<i32>();
            out[6 * w * y + i] = (sum as f32 / 65536.).round_ties_even() as u8;
        }
    }
    out
}
fn infer(row: &Record, model: &Path, mode: &str, ids: &[usize]) -> Result<Vec<Observation>> {
    let mut detector = native::Detector::open(model, mode == "track")?;
    let [x, y, right, bottom] = row.crop;
    let [w, _] = row.size;
    let (width, height) = (right - x, bottom - y);
    let enlarge = width.min(height) < 260;
    let scale = if enlarge { 2 } else { 1 };
    let mut poses = vec![];
    let mut frame = ids[0];
    color::frames(
        &row.path,
        frame,
        ids.last().ok_or("empty movie")? - frame + 1,
        row.size,
        |img| {
            if ids.get(poses.len()) == Some(&frame) {
                let mut rgb = Vec::with_capacity(width * height * 3);
                for i in y..bottom {
                    for &[b, g, r] in img[(i * w + x) * 3..(i * w + right) * 3].as_chunks::<3>().0 {
                        rgb.extend([r, g, b]);
                    }
                }
                if enlarge {
                    rgb = double(&rgb, width, height);
                }
                let time = (frame as f64 * 1000. / row.fps).round_ties_even() as i64;
                poses.push(detector.detect(&rgb, scale * width, scale * height, time, row.crop)?);
            }
            frame += 1;
            Ok(())
        },
    )?;
    if poses.len() != ids.len() {
        return Err("incomplete landmark sequence".into());
    }
    Ok(poses)
}

pub fn observe(row: &Record, dest: &Path, model: &Path, mode: &str) -> Result<f64> {
    if !matches!(mode, "track" | "image") {
        return Err("expected image or track mode".into());
    }
    let out = dest.join(format!("{}.npz", row.id));
    let model_hash = digest(model)?;
    if out.exists() {
        let mut reader = Reader::open(&out)?;
        row.check(&mut reader)?;
        if reader.contains("estimator")
            && reader.contains("source_sha")
            && reader.contains("model_sha")
            && reader.contains("mode")
            && reader.string("model_sha")? == model_hash
            && reader.string("mode")? == mode
        {
            observations(&mut reader, row.frames().len())?;
            return Ok(-1.);
        }
        return Err(format!(
            "changed settings for {}, choose a fresh output folder",
            row.id
        ));
    }
    let source_hash = digest(&row.path)?;
    let ids = row.frames();
    let raw = infer(row, model, mode, &ids)?;
    let tmp = tempfile::tempdir_in(dest).map_err(error)?;
    let pending = tmp.path().join("landmarks.npz");
    let mut writer = Writer::create(&pending)?;
    writer.integers("frame", &ids.iter().map(|i| *i as i64).collect::<Vec<_>>())?;
    writer.array_f32(
        "obs",
        &[ids.len(), 33, 7],
        &raw.as_flattened()
            .as_flattened()
            .iter()
            .map(|v| *v as f32)
            .collect::<Vec<_>>(),
    )?;
    writer.integers("crop", &row.crop.map(|v| v as i64))?;
    writer.scalar("fps", row.fps)?;
    for (k, v) in [
        ("estimator", row.estimator.as_str()),
        ("mode", mode),
        ("source_sha", source_hash.as_str()),
        ("model_sha", model_hash.as_str()),
    ] {
        writer.string(k, v)?;
    }
    writer.finish()?;
    fs::hard_link(pending, &out).map_err(error)?;
    let good = raw.iter().filter(|p| p[0][0].is_finite()).count();
    Ok((good as f64 / ids.len() as f64 * 1000.).round_ties_even() / 1000.)
}

pub fn run(args: &[String]) -> Result<()> {
    let [source, dest, model, kind, rest @ ..] = args else {
        return Err("video-swing-pose SOURCE DEST MODEL KIND [--annotations CSV] [--heavy TASK] [--ids ID ...] [--mode image|track] [--workers 1|2]".into());
    };
    let mut rest = rest;
    let mut ids = BTreeSet::new();
    let mut opts = BTreeMap::new();
    while let Some((key, tail)) = rest.split_first() {
        if key == "--ids" {
            let n = tail.iter().take_while(|k| !k.starts_with("--")).count();
            if n == 0 || !ids.is_empty() {
                return Err("expected one list of ids".into());
            }
            ids.extend(tail[..n].iter().map(String::as_str));
            rest = &tail[n..];
        } else {
            let Some((value, more)) = tail.split_first() else {
                return Err(format!("missing {key} value"));
            };
            if !matches!(
                key.as_str(),
                "--annotations" | "--heavy" | "--mode" | "--workers"
            ) || opts.insert(key.as_str(), value.as_str()).is_some()
            {
                return Err(format!("invalid or repeated option {key}"));
            }
            rest = more;
        }
    }
    let mode = opts.get("--mode").copied().unwrap_or("track");
    let workers = match opts.get("--workers").copied().unwrap_or("2") {
        "1" => 1,
        "2" => 2,
        _ => return Err("expected one or two workers".into()),
    };
    let dest = Path::new(dest);
    let mut jobs = vec![];
    for row in records(
        Path::new(source),
        kind,
        opts.get("--annotations").map(Path::new),
    )? {
        if !ids.is_empty() && !ids.contains(row.id.as_str()) {
            continue;
        }
        let path = if row.estimator == "heavy" {
            *opts.get("--heavy").ok_or("selection requires --heavy")?
        } else {
            model.as_str()
        };
        jobs.push((row, Path::new(path)));
    }
    if jobs.is_empty() || (!ids.is_empty() && jobs.len() != ids.len()) {
        return Err("unknown clip or empty selection".into());
    }
    fs::create_dir_all(dest).map_err(error)?;
    for batch in jobs.chunks(workers) {
        std::thread::scope(|scope| -> Result<()> {
            let handles: Vec<_> = batch
                .iter()
                .map(|(r, p)| scope.spawn(move || observe(r, dest, p, mode)))
                .collect();
            for ((r, _), handle) in batch.iter().zip(handles) {
                let coverage = handle.join().map_err(|_| "observation worker stopped")??;
                println!("coverage {} {coverage}", r.id);
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replicated_edges_and_channels() {
        assert_eq!(double(&[1, 4, 7], 1, 1), [1, 4, 7].repeat(4));
        let row = double(&[0, 100, 255, 255, 100, 0], 2, 1);
        assert_eq!(
            &row[..12],
            &[0, 100, 255, 58, 100, 197, 197, 100, 58, 255, 100, 0]
        );
    }
    #[test]
    #[ignore = "requires native MediaPipe Tasks 1.4 and private motion archive"]
    fn native_landmarker_and_cache() -> Result<()> {
        let (root, labels) = archive()?;
        let tmp = tempfile::tempdir().map_err(error)?;
        let mut good = 0;
        for (kind, file, key) in [
            ("hd", "hd.csv", "H064"),
            ("comparison", "comparisons.csv", "C001"),
            ("golfdb", "golfdb.csv", "G0995"),
            ("golfdb", "golfdb.csv", "G0665"),
        ] {
            let r = records(&root.join("source"), kind, Some(&labels.join(file)))?
                .into_iter()
                .find(|r| r.id == key)
                .ok_or("missing test motion")?;
            let model = labels.join(format!("{}.task", r.estimator));
            let coverage = observe(&r, tmp.path(), &model, "track")?;
            assert_eq!(observe(&r, tmp.path(), &model, "track")?, -1.);
            assert!(observe(&r, tmp.path(), &model, "image").is_err());
            let mut current = Reader::open(&tmp.path().join(format!("{key}.npz")))?;
            let mut expected = Reader::open(&labels.join(format!("checkpose/{key}.npz")))?;
            let a = observations(&mut current, r.frames().len())?;
            let b = observations(&mut expected, r.frames().len())?;
            let mut delta = vec![];
            let mut missed = 0;
            for (x, y) in a.iter().zip(&b) {
                if x[0][0].is_finite() != y[0][0].is_finite() {
                    missed += 1;
                    continue;
                }
                if !x[0][0].is_finite() {
                    continue;
                }
                for (u, v) in x.iter().zip(y) {
                    delta.push(V::from_slice(u).distance(V::from_slice(v)));
                }
            }
            let med = percentile(delta.clone(), 0.5)?;
            let hi = percentile(delta.clone(), 0.95)?;
            let peak = percentile(delta, 1.)?;
            eprintln!("{key} coverage {coverage} mismatched presence {missed}/{} world error {med}/{hi}/{peak} m (median/p95/max)",a.len());
            if med < 0.02 && hi < 0.08 && missed <= 2 {
                good += 1;
            }
        }
        assert_eq!(good, 4);
        Ok(())
    }
}
