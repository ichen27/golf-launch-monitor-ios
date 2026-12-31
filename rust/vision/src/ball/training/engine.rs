//! Historical engine-video-v2 crop extraction. Keep labels and derived
//! crops separate from blind replay movies. No model or app entry point.
use super::*;
use lead::spin_evidence::dual::engine;
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader},
    path::Component,
};

fn id(row: &Value) -> Result<&str> {
    let id = row["id"].as_str().ok_or("missing training ID")?;
    if row["variant"] != "engine-video-v2"
        || row["split"] != "train"
        || id.len() != 20
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("only v2 training rows have usable visibility and split labels".into());
    }
    Ok(id)
}

pub fn labels(row: &Value) -> Result<Vec<[f64; 5]>> {
    id(row)?;
    let frames: Vec<[f64; 5]> = serde_json::from_value(row["frames"].clone())?;
    let visibility: Vec<f64> = serde_json::from_value(row["visibility"].clone())?;
    if frames.len() < 120 || frames.len() != visibility.len() {
        return Err("invalid frame or visibility count".into());
    }
    frames
        .into_iter()
        .zip(visibility)
        .map(|(frame, visible)| {
            let [t, x, y, d, _] = frame;
            if !frame.into_iter().all(f64::is_finite) || d <= 0. || !(0.0..=1.0).contains(&visible)
            {
                return Err("invalid frame geometry or exposure coverage".into());
            }
            Ok([
                (x + 0.5) / 2. - 0.5,
                (y + 0.5) / 2. - 0.5,
                d / 2.,
                visible,
                t / 60000.,
            ])
        })
        .collect()
}

fn extract(movie: &Path, row: &Value) -> Result<Examples> {
    let truth = labels(row)?;
    let ticks = row["frames"]
        .as_array()
        .ok_or("missing frames")?
        .iter()
        .map(|f| f[0].as_i64().ok_or("invalid frame tick"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    engine::verify(movie, &ticks, 1920, 1080)?;
    let start = truth.len() - 63;
    let mut truth = truth[start..start + 30].to_vec();
    // shots() includes jittered visible targets with positive flight time.
    // A whiff keeps its usual stationary detector positives without extras.
    let miss = row["miss"].as_bool().ok_or("missing contact type")?;
    let impact = if miss {
        0.
    } else {
        row["impactSeconds"]
            .as_f64()
            .ok_or("missing contact time")?
    };
    for target in &mut truth {
        target[4] = if miss { 0. } else { target[4] - impact };
    }
    let mut frames = Vec::with_capacity(30);
    lead::video_club::color::frames(movie, start, 30, [1920, 1080], |pixels| {
        let mut rgb = crate::trajectory::half(pixels, 1920, 1080).map_err(|e| e.to_string())?;
        for p in rgb.as_chunks_mut::<3>().0 {
            p.swap(0, 2);
        }
        frames.push(rgb);
        Ok(())
    })?;
    shots(&Video {
        frames,
        truth,
        info: json!({"seed":row["seed"]}),
        w: 960,
        h: 540,
    })
}

// Resolve every existing ancestor before creating any directories. A symlink
// in an output prefix must never route private labels into the input tree.
fn destination(output: &Path, inputs: &Path) -> Result<PathBuf> {
    let mut result = PathBuf::new();
    for part in std::path::absolute(output)?.components() {
        match part {
            Component::ParentDir => {
                result.pop();
            }
            Component::CurDir => {}
            _ => {
                result.push(part);
                if result.is_symlink() {
                    result = result.canonicalize()?;
                }
            }
        }
    }
    if result.starts_with(inputs.canonicalize()?) || result.exists() {
        return Err("expected fresh output outside blind inputs".into());
    }
    Ok(result)
}
pub fn export(root: &Path, output: &Path) -> Result<Value> {
    let inputs = root.join("inputs");
    let source = inputs.join("train");
    let answers = root.join("answers/train.jsonl");
    if [&inputs, &source, &answers, &root.join("answers")]
        .into_iter()
        .any(|p| p.is_symlink())
    {
        return Err("linked training paths".into());
    }
    let output = destination(output, &inputs)?;
    let reader = BufReader::new(fs::File::open(answers)?);
    fs::create_dir_all(output.parent().ok_or("missing output parent")?)?;
    fs::create_dir(&output)?;
    let mut seen = BTreeSet::new();
    let mut crops = 0;
    let mut positive = 0;
    for line in reader.lines() {
        let row: Value = serde_json::from_str(&line?)?;
        let code = id(&row)?;
        let folder = source.join(code);
        let movie = folder.join("swing.mp4");
        if !seen.insert(code.to_owned()) || folder.is_symlink() || movie.is_symlink() {
            return Err("duplicate or linked training movie".into());
        }
        let data = extract(&movie, &row)?;
        let n = data.labels.len();
        let mut w = Writer::create(&output.join(format!("{code}.npz")))?;
        w.bytes("x", &[n, 32, 32, 3], &data.pairs)?;
        w.rows_f32("y", &data.labels)?;
        w.finish()?;
        crops += n;
        positive += data.labels.iter().filter(|v| v[0] == 1.).count();
    }
    if positive == 0 {
        return Err("no positive training crops".into());
    }
    let stats =
        json!({"clips":seen.len(),"crops":crops,"positive":positive,"negative":crops-positive});
    fs::write(output.join("summary.json"), format!("{stats:#}\n"))?;
    Ok(stats)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row() -> Value {
        let frames: Vec<_> = (0..120)
            .map(|i| json!([i * 250, 1040.5, 660.5, 22, 2000]))
            .collect();
        json!({"variant":"engine-video-v2","id":"a".repeat(20),"split":"train","frames":frames,"visibility":vec![0.8;120]})
    }
    #[test]
    #[ignore = "private engine-video-v2 five-shot development archive in LEAD_SPIN_SESSION"]
    fn archived_crops() -> Result<()> {
        let root = PathBuf::from(std::env::var("LEAD_SPIN_SESSION")?).join("video");
        let temp = tempfile::tempdir()?;
        let result = temp.path().join("actual");
        let summary = export(&root.join("final"), &result)?;
        eprintln!("engine crops {summary}");
        assert_eq!(
            summary,
            json!({"clips":5,"crops":350,"positive":125,"negative":225})
        );
        let mut changed = 0;
        let mut pixels = 0;
        for entry in fs::read_dir(result)? {
            let path = entry?.path();
            if path.extension().is_none_or(|e| e != "npz") {
                continue;
            }
            let mut expected =
                Reader::open(&root.join("final-crops").join(path.file_name().unwrap()))?;
            let mut actual = Reader::open(&path)?;
            let ey = expected.rows_f32::<4>("y")?;
            let ay = actual.rows_f32::<4>("y")?;
            assert_eq!(ey.len(), ay.len());
            let distance = ey
                .iter()
                .flatten()
                .zip(ay.iter().flatten())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            if distance >= 1e-6 {
                eprintln!(
                    "{:?} first differences {:?}",
                    path.file_name(),
                    ey.iter()
                        .zip(&ay)
                        .enumerate()
                        .filter(|(_, (a, b))| a != b)
                        .take(4)
                        .collect::<Vec<_>>()
                );
            }
            assert!(distance < 1e-6, "max target difference {distance}");
            let (es, ex) = expected.bytes("x")?;
            let (s, x) = actual.bytes("x")?;
            assert_eq!(es, s);
            changed += ex.iter().zip(&x).filter(|(a, b)| a != b).count();
            pixels += x.len();
        }
        eprintln!("engine crop channel changes {changed}/{pixels}");
        assert_eq!(pixels, 350 * 32 * 32 * 3);
        assert_eq!(changed, 0);
        Ok(())
    }
    #[test]
    fn pixel_centers_and_units() -> Result<()> {
        let result = labels(&row())?;
        assert_eq!(result.len(), 120);
        assert_eq!(result[1], [520., 330., 11., 0.8, 1. / 240.]);
        Ok(())
    }
    #[test]
    fn reject_non_training_and_unusable_labels() {
        for (k, v) in [
            ("split", json!("test")),
            ("split", json!("dev")),
            ("variant", json!("engine-video-v1")),
            ("id", json!("../test")),
            ("visibility", json!([])),
            ("visibility", json!(vec![1.5; 120])),
            ("visibility", json!(vec![f64::NAN; 120])),
        ] {
            let mut data = row();
            data[k] = v;
            assert!(labels(&data).is_err());
        }
        let mut data = row();
        data["frames"][112][3] = json!(0);
        assert!(labels(&data).is_err());
    }
    #[test]
    fn no_output_inside_blind_tree() -> Result<()> {
        let root = tempfile::tempdir()?;
        let blind = root.path().join("inputs");
        fs::create_dir(&blind)?;
        assert!(destination(&blind.join("study"), &blind).is_err());
        assert!(destination(&root.path().join("temp/../inputs/private"), &blind).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&blind, root.path().join("alias"))?;
            assert!(destination(&root.path().join("alias/train/x"), &blind).is_err());
        }
        assert!(destination(&root.path().join("study"), &blind).is_ok());
        Ok(())
    }
}
