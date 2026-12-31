//! Compact per-camera regression tables for the historical Swift reader.
//! Preserve every float32 comparison with a float64 cut by rounding down.
use super::*;
use crate::impact::evidence::V1Format;
use serde::Serialize;
use std::{fs, io::Write};
struct Compact;
impl serde_json::ser::Formatter for Compact {
    fn write_f64<W: ?Sized + Write>(&mut self, w: &mut W, v: f64) -> std::io::Result<()> {
        V1Format.write_f64(w, v)
    }
    fn write_string_fragment<W: ?Sized + Write>(
        &mut self,
        w: &mut W,
        s: &str,
    ) -> std::io::Result<()> {
        V1Format.write_string_fragment(w, s)
    }
}
#[derive(Serialize)]
struct Header<'a> {
    view: &'a str,
    fields: &'a [&'a str],
    clubs: &'a [String],
    depth: usize,
    roots: Vec<usize>,
    centers: Vec<&'a [f64]>,
    baseline: &'a [Target],
    minimum: Target,
    maximum: Target,
}
fn nodes(f: &Forest, out: &mut Vec<u8>) -> Result<()> {
    f.validate()?;
    for i in 0..f.feature.len() {
        let leaf = f.left[i] == i;
        let jump = f.right[i].checked_sub(i).ok_or("backward child")?;
        let (feature, v) = if leaf {
            (0_u16, f.value[i] as f32)
        } else {
            if f.left[i] != i + 1 || jump < 2 {
                return Err("invalid node order".into());
            }
            let cut = f.cut[i] as f32;
            (
                f.feature[i] as u16,
                if f64::from(cut) > f.cut[i] {
                    cut.next_down()
                } else {
                    cut
                },
            )
        };
        if !v.is_finite() {
            return Err("unrepresentable measurement value".into());
        }
        out.extend(feature.to_le_bytes());
        out.extend(u16::try_from(jump)?.to_le_bytes());
        out.extend(v.to_le_bytes());
    }
    Ok(())
}
fn pack(view: &str, model: &Model) -> Result<Vec<u8>> {
    let roots: Vec<_> = model.forest.roots.iter().flatten().copied().collect();
    if !VIEWS.contains(&view)
        || model.clubs.len() != 39
        || model.clubs.iter().any(String::is_empty)
        || model.clubs.iter().collect::<BTreeSet<_>>().len() != 39
        || model.centers.len() != 39
        || model.baseline.len() != 39
        || roots.first() != Some(&0)
        || roots.windows(2).any(|p| p[0] >= p[1])
    {
        return Err("incompatible measurement export".into());
    }
    let header = Header {
        view,
        fields: &FIELDS,
        clubs: &model.clubs,
        depth: DEPTH,
        roots,
        centers: model.centers.iter().map(|x| x.as_slice()).collect(),
        baseline: &model.baseline,
        minimum: model.low,
        maximum: model.high,
    };
    let mut out = b"RTXMEAS1\0\0\0\0".to_vec();
    header.serialize(&mut serde_json::Serializer::with_formatter(
        &mut out, Compact,
    ))?;
    let size = u32::try_from(out.len() - 12)?;
    out[8..12].copy_from_slice(&size.to_le_bytes());
    nodes(&model.forest, &mut out)?;
    Ok(out)
}
pub fn export_archived(root: &Path, dest: &Path) -> Result<()> {
    let folder = root.join("metrics");
    verify_models(&folder)?;
    let frozen = load(&root.join("frozen.json"))?;
    let mut batches = vec![];
    for v in VIEWS {
        let path = folder.join(format!("{v}.npz"));
        if frozen["assets"][format!("metrics/{v}.npz")] != digest(&path)? {
            return Err("modified measurement checkpoint".into());
        }
        batches.push((v, pack(v, &Model::load(&path)?)?));
    }
    let target = dest.join("metrics");
    fs::create_dir_all(&target)?;
    for (v, blob) in batches {
        fs::write(target.join(format!("{v}.bin")), blob)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Model {
        let mut f = Forest {
            depth: DEPTH,
            ..Default::default()
        };
        for _ in FIELDS {
            let mut starts = vec![];
            for _ in 0..TREES {
                let i = f.left.len();
                starts.push(i);
                f.left.extend([i + 1, i + 1, i + 2]);
                f.right.extend([i + 2, i + 1, i + 2]);
                f.feature.extend([DESIGN - 1; 3]);
                f.cut.extend([0.; 3]);
                f.value.extend([0., -1.25, 2.5]);
            }
            f.roots.push(starts);
        }
        Model {
            clubs: (0..39).map(|n| format!("club {n}")).collect(),
            centers: vec![[0.; WIDTH]; 39],
            baseline: vec![[0.; 14]; 39],
            low: [0.; 14],
            high: [1.; 14],
            forest: f,
        }
    }
    #[test]
    fn preserve_comparisons_and_schema() -> Result<()> {
        let mut m = example();
        for v in [0_f32, 0.1, -1.25, 55., -1312.568] {
            let limit = f64::from(v).next_down();
            m.forest.cut[0] = limit;
            let bytes = pack("lead", &m)?;
            assert_eq!(&bytes[..8], b"RTXMEAS1");
            let end = 12 + u32::from_le_bytes(bytes[8..12].try_into()?) as usize;
            let header: Value = serde_json::from_slice(&bytes[12..end])?;
            assert_eq!(header["fields"], json!(FIELDS));
            assert_eq!(header["view"], "lead");
            assert_eq!(header["clubs"], json!(m.clubs));
            assert_eq!(header["roots"].as_array().unwrap().len(), 672);
            let body = &bytes[end..];
            assert_eq!(body.len(), 8 * m.forest.left.len());
            assert_eq!(&body[..4], &[216, 0, 2, 0]);
            let x = f32::from_le_bytes(body[4..8].try_into()?);
            assert!(f64::from(x) <= limit && f64::from(x.next_up()) > limit);
            for (i, value) in [(8, -1.25), (16, 2.5)] {
                assert_eq!(&body[i..i + 4], &[0; 4]);
                assert_eq!(f32::from_le_bytes(body[i + 4..i + 8].try_into()?), value);
            }
        }
        Ok(())
    }
    #[test]
    fn invalid_forests_are_not_packaged() {
        for mode in 0..5 {
            let mut m = example();
            match mode {
                0 => m.forest.right[0] = 999999,
                1 => m.forest.left[0] = 2,
                2 => m.forest.feature[0] = DESIGN,
                3 => m.forest.cut[0] = f64::NAN,
                _ => m.clubs[0] = "club 3".into(),
            }
            assert!(pack("behind", &m).is_err());
        }
    }
    #[test]
    #[ignore = "original regression checkpoints and iOS pack"]
    fn all_original_measurement_bytes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = std::path::PathBuf::from(std::env::var("LEAD_RTX")?);
        let pack = std::path::PathBuf::from(std::env::var("LEAD_JOINT")?).join("../pack");
        export_archived(&root, dir.path())?;
        for v in VIEWS {
            let file = format!("metrics/{v}.bin");
            assert_eq!(
                digest(&dir.path().join(&file))?,
                digest(&pack.join(file))?,
                "{v}"
            );
        }
        Ok(())
    }
}
