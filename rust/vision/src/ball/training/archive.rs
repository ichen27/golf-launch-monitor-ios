//! Export a verified set of numeric training arrays, or a paired viewer
//! with no frames, calibration files or model parameters embedded.
use super::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};
pub mod release;

struct Block {
    input: Examples,
    positives: Vec<i64>,
}
impl Block {
    fn read(path: &Path, expected: &[u32]) -> Result<Self> {
        let mut file = Reader::open(path)?;
        if !file.keys_exact(&["x", "y", "positive", "seeds"]) {
            return Err("unexpected crop keys".into());
        }
        if !file
            .integers("seeds")?
            .into_iter()
            .eq(expected.iter().copied().map(i64::from))
        {
            return Err("unexpected training split or order".into());
        }
        let (shape, pairs) = file.bytes("x")?;
        let labels = file.rows_f32("y")?;
        let positives = file.integers("positive")?;
        if labels.is_empty()
            || shape != [labels.len(), 32, 32, 3]
            || labels
                .iter()
                .any(|y: &[f32; 4]| !matches!(y[0], 0.0 | 1.0) || !y.iter().all(|v| v.is_finite()))
        {
            return Err("invalid crop shape or training target".into());
        }
        let n = labels.iter().filter(|v| v[0] == 1.).count();
        if positives.len() != expected.len()
            || positives.iter().any(|&x| x < 0)
            || positives.iter().try_fold(0i64, |a, &v| a.checked_add(v)) != Some(n as i64)
        {
            return Err("inconsistent foreground counts".into());
        }
        Ok(Self {
            input: Examples { pairs, labels },
            positives,
        })
    }
    fn write(&self, path: &Path, ids: &[u32]) -> Result<()> {
        let mut writer = Writer::create(path)?;
        writer.integers(
            "seeds",
            &ids.iter().copied().map(i64::from).collect::<Vec<_>>(),
        )?;
        writer.integers("positive", &self.positives)?;
        writer.bytes(
            "x",
            &[self.input.labels.len(), 32, 32, 3],
            &self.input.pairs,
        )?;
        writer.rows_f32("y", &self.input.labels)?;
        writer.finish()?;
        Ok(())
    }
}
fn bundle(crops: &Path, output: &Path, seeds: &[u32]) -> Result<[usize; 3]> {
    if seeds.is_empty() || output.exists() {
        return Err("expected a training schedule and a new archive".into());
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let stage = tempfile::tempdir_in(parent)?;
    let new = stage.path().join("data.zip");
    let mut out = ZipWriter::new(fs::File::create_new(&new)?);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let (mut n, mut foreground) = (0, 0);
    for (k, ids) in seeds.chunks(128).enumerate() {
        let name = format!("{:05}.npz", k * 128);
        let block = Block::read(&crops.join(&name), ids)?;
        n += block.input.labels.len();
        foreground += block.positives.iter().sum::<i64>() as usize;
        let path = stage.path().join(name.as_str());
        block.write(&path, ids)?;
        out.start_file(format!("data/crops/{name}"), options)?;
        io::copy(&mut fs::File::open(&path)?, &mut out)?;
        fs::remove_file(path)?;
    }
    out.finish()?.sync_all()?;
    fs::hard_link(new, output)?;
    Ok([seeds.len(), n, foreground])
}
pub fn package(root: &Path, output: &Path) -> Result<[usize; 3]> {
    bundle(&root.join("crops"), output, &Schedule::Shots.seeds()?)
}
fn identity(row: &Value, job: &matrix::Job) -> Result<()> {
    if row["seed"] != job.0 || row["club"] != job.1 || row["kind"] != job.2 {
        return Err(format!("trial {} has mismatched metadata", job.0).into());
    }
    Ok(())
}
fn round(value: &mut Value) -> Result<()> {
    if value.is_f64() {
        let n = value.as_f64().ok_or("invalid floating point value")?;
        *value = json!(format!("{n:.6}").parse::<f64>()?);
    }
    Ok(())
}
fn paired(root: &Path, train: Vec<matrix::Job>, test: Vec<matrix::Job>) -> Result<Value> {
    let trials = |stem: &str| -> Result<Vec<Value>> {
        let mut data: Value =
            serde_json::from_slice(&fs::read(root.join(format!("{stem}.json")))?)?;
        let Value::Array(rows) = data["trials"].take() else {
            return Err("missing trials".into());
        };
        if rows.len() != test.len() {
            return Err("test length mismatch".into());
        }
        Ok(rows)
    };
    let prior = trials("prior")?;
    let mut tests = trials("final")?;
    for ((job, old), new) in test.iter().zip(prior).zip(&mut tests) {
        identity(&old, job)?;
        identity(new, job)?;
        let mut before = json!({});
        for key in ["tracked", "passed", "read", "linked", "localized"] {
            before[key] = old.get(key).ok_or("missing baseline metric")?.clone();
        }
        new["before"] = before;
    }
    let mut counts = BTreeMap::new();
    for block in files(&root.join("data/crops"))? {
        let mut data = Reader::open(&block)?;
        let ids = data.integers("seeds")?;
        let positive = data.integers("positive")?;
        if ids.len() != positive.len() {
            return Err("inconsistent crop counts".into());
        }
        for (id, n) in ids.into_iter().zip(positive) {
            if n < 0 || counts.insert(u32::try_from(id)?, n).is_some() {
                return Err("invalid or repeated crop count".into());
            }
        }
    }
    let mut training = Vec::with_capacity(train.len());
    let mut clubs: BTreeSet<_> = curriculum::NAMES.into_iter().map(str::to_owned).collect();
    for job in train {
        let seed = job.0;
        let mut clip = Reader::open(&root.join(format!("data/train/{seed}.npz")))?;
        let mut row: Value = serde_json::from_str(&clip.string("info")?)?;
        identity(&row, &job)?;
        if row["private_plate"] == true {
            return Err("private footage is excluded from reports".into());
        }
        clubs.insert(job.1);
        let map = row.as_object_mut().ok_or("expected training metadata")?;
        for key in ["camera", "format", "empirical", "start", "offset"] {
            map.remove(key).ok_or("incomplete training metadata")?;
        }
        for value in map.values_mut() {
            round(value)?;
        }
        if let Some(values) = row["shot"].as_array_mut() {
            for v in values {
                round(v)?;
            }
        }
        row["positive"] = json!(counts.get(&seed).ok_or("missing crop count")?);
        training.push(row);
    }
    Ok(json!({"clubs":clubs,"training":training,"tests":tests}))
}
pub fn viewer(root: &Path, output: &Path) -> Result<()> {
    let data = paired(
        root,
        matrix::training_plan("train")?,
        matrix::training_plan("test")?,
    )?;
    let encoded = format!("{}\n", serde_json::to_string(&data)?);
    let html = include_str!("../../../../../vision/shot_report.html")
        .replace(
            "/* PHYSICS */",
            &include_str!("../../../../../course/physics.js").replace("export ", ""),
        )
        .replace("/* TRIALS */null", &encoded.replace("</", "<\\/"));
    if output.extension().is_none_or(|e| e != "json") {
        return Err("expected JSON report path".into());
    }
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(output, encoded)?;
    fs::write(output.with_extension("html"), html)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_valid_numeric_training_inputs_are_exported() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("00000.npz");
        let out = root.path().join("training.zip");
        let mut data = Block {
            input: Examples {
                pairs: vec![120; 6144],
                labels: vec![[1., 0.1, 0.2, 0.3], [0.; 4]],
            },
            positives: vec![1, 0],
        };
        data.write(&path, &[41, 42])?;
        fs::write(root.path().join("notes.txt"), b"excluded")?;
        assert!(bundle(root.path(), &out, &[41, 99]).is_err());
        assert!(!out.exists());
        assert_eq!(bundle(root.path(), &out, &[41, 42])?, [2, 2, 1]);
        assert!(bundle(root.path(), &out, &[41, 42]).is_err());
        let mut zip = zip::ZipArchive::new(fs::File::open(out)?)?;
        assert_eq!(
            zip.file_names().collect::<Vec<_>>(),
            ["data/crops/00000.npz"]
        );
        let reconstructed = root.path().join("reloaded.npz");
        io::copy(
            &mut zip.by_index(0)?,
            &mut fs::File::create(&reconstructed)?,
        )?;
        let saved = Block::read(&reconstructed, &[41, 42])?;
        assert_eq!(saved.input.pairs, data.input.pairs);
        assert_eq!(saved.input.labels, data.input.labels);
        assert_eq!(saved.positives, data.positives);
        for (i, (count, number)) in [(2, 1.), (1, f32::NAN), (1, 0.5)].into_iter().enumerate() {
            data.positives[0] = count;
            data.input.labels[0][0] = number;
            let invalid = root.path().join(format!("bad{i}.npz"));
            data.write(&invalid, &[41, 42])?;
            assert!(Block::read(&invalid, &[41, 42]).is_err());
        }
        let extra = root.path().join("extra.npz");
        let mut writer = Writer::create(&extra)?;
        writer.integer("extra", 1)?;
        writer.finish()?;
        assert!(Block::read(&extra, &[41, 42]).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "original pre-curriculum train metadata, crops and paired score reports"]
    fn paired_report() -> Result<()> {
        let root = PathBuf::from(std::env::var("LEAD_ROUNDS")?).join("matrix");
        let report = paired(&root, matrix::plan("train")?, matrix::plan("test")?)?;
        assert_eq!(report["training"].as_array().unwrap().len(), 4342);
        assert_eq!(report["tests"].as_array().unwrap().len(), 979);
        Ok(())
    }
}
