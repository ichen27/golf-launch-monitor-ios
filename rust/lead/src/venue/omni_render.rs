//! Archive-only sensor and mesh replay for the first Dimple synthetic plans.
//! Scans and visual comparisons are excluded from labeled capture before I/O.
use super::{point, V};
use crate::{
    impact::evidence::V1Format,
    local::{integrate, schedule},
    npz::Writer,
};
use glam::DMat3 as M;
use serde::Serialize;
#[cfg(test)]
use serde_json::json;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub mod apparel;
pub mod golfer;
pub mod pathtrace;
pub mod scan;
mod scene;
pub use scene::{binding_manifest, build_scene};
pub mod tailor;
pub mod whole;

fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| "expected finite number".into())
}
fn size(v: &Value) -> Result<usize> {
    Ok(v.as_u64().ok_or("expected integer")?.try_into()?)
}
fn array(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected sample array".into())
}

pub const CLASSES: [&str; 3] = ["ball", "head", "shaft"];
/// Archived engine-video plans retain the v1 float and Unicode spelling,
/// but unlike the evidence reports they use compact separators.
pub(crate) struct PlanFormat;
impl serde_json::ser::Formatter for PlanFormat {
    fn write_string_fragment<W: ?Sized + std::io::Write>(
        &mut self,
        w: &mut W,
        s: &str,
    ) -> std::io::Result<()> {
        V1Format.write_string_fragment(w, s)
    }
    fn write_f64<W: ?Sized + std::io::Write>(&mut self, w: &mut W, x: f64) -> std::io::Result<()> {
        V1Format.write_f64(w, x)
    }
}
pub fn plan_hash(plan: &Value) -> Result<String> {
    let mut bytes = vec![];
    [plan].serialize(&mut serde_json::Serializer::with_formatter(
        &mut bytes, PlanFormat,
    ))?;
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}
pub fn masks(labels: &Value, ids: &[u32], width: usize, height: usize) -> Result<Vec<[u8; 3]>> {
    if width.checked_mul(height) != Some(ids.len()) || ids.is_empty() {
        return Err("unexpected segmentation dimensions".into());
    }
    let mut keys = BTreeMap::new();
    for (id, label) in labels
        .as_object()
        .ok_or("missing semantic idToLabels map")?
    {
        if let Some(i) = CLASSES.iter().position(|name| label["class"] == *name) {
            keys.insert(id.parse::<u32>()?, i);
        }
    }
    Ok(ids
        .iter()
        .map(|id| {
            let mut channels = [0; 3];
            if let Some(&k) = keys.get(id) {
                channels[k] = 1;
            }
            channels
        })
        .collect())
}
pub fn save_sharp(
    folder: &Path,
    index: usize,
    slot: usize,
    width: usize,
    height: usize,
    rgb: &[[u8; 3]],
) -> Result<()> {
    if width.checked_mul(height) != Some(rgb.len()) || rgb.is_empty() {
        return Err("sharp render must be top-down RGB8".into());
    }
    let file = fs::File::create_new(folder.join(format!("sharp-{index:03}-{slot:02}.png")))?;
    let mut encoder = png::Encoder::new(file, width.try_into()?, height.try_into()?);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgb.as_flattened())?;
    writer.finish()?;
    Ok(())
}

/// A single synchronized, top-down annotator sample. Semantic IDs may
/// change between subframes, so the map travels with the pixels.
pub struct Sample {
    pub rgb: Vec<[u8; 3]>,
    pub ids: Vec<u32>,
    pub labels: Value,
}
pub fn capture(
    plan: &Value,
    output: &Path,
    sharp: bool,
    mut receive: impl FnMut(usize, usize, &Value) -> Result<Sample>,
) -> Result<()> {
    if plan["review_only"] == true || plan["scan"] == true {
        return Err("visual comparisons cannot produce labeled training captures".into());
    }
    let width = size(&plan["camera"]["width"])?;
    let height = size(&plan["camera"]["height"])?;
    let samples = size(&plan["samples"])?;
    let frames = array(&plan["frames"])?;
    if width == 0
        || height == 0
        || width > 4096
        || height > 4096
        || !(1..=128).contains(&samples)
        || frames.is_empty()
        || frames
            .iter()
            .any(|items| items.as_array().is_none_or(|slots| slots.len() != samples))
    {
        return Err("incomplete exposure plan".into());
    }
    let bins = schedule(
        height,
        number(&plan["exposure"])?,
        number(&plan["readout"])?,
        samples,
    )?;
    for (index, group) in frames.iter().enumerate() {
        let mut images = Vec::with_capacity(samples);
        let mut coverage = vec![[0f32; 3]; width * height];
        for (slot, (pose, bin)) in array(group)?.iter().zip(&bins).enumerate() {
            let sample = receive(index, slot, pose)?;
            let selected = masks(&sample.labels, &sample.ids, width, height)?;
            if sample.rgb.len() != selected.len() {
                return Err("RGB and segmentation sizes differ".into());
            }
            for (i, (pixel, mask)) in coverage.iter_mut().zip(selected).enumerate() {
                for (c, label) in pixel.iter_mut().zip(mask) {
                    *c += bin.weights[i / width] * label as f32;
                }
            }
            if sharp {
                save_sharp(output, index, slot, width, height, &sample.rgb)?;
            }
            images.push(sample.rgb);
        }
        let integrated = integrate(images.iter().map(Vec::as_slice), &bins)?;
        let packed = coverage
            .into_iter()
            .map(|row| row.map(|v| (255. * v).round_ties_even() as u8))
            .collect::<Vec<_>>();
        let mut file = Writer::create(&output.join(format!("{index:03}.npz")))?;
        for (name, pixels) in [("rgb", integrated), ("coverage", packed)] {
            file.bytes(name, &[height, width, 3], pixels.as_flattened())?;
        }
        file.finish()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distributed_rtx_frames_match_the_visibility_report() -> Result<()> {
        use std::io::Read;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/omniverse");
        let report: Value = serde_json::from_slice(&fs::read(root.join("rtx-report.json"))?)?;
        assert_eq!(report["scenes"].as_object().unwrap().len(), 3);
        let mut count = 0;
        let temp = tempfile::tempdir()?;
        let npz = temp.path().join("frame.npz");
        for name in ["driver", "7-iron", "whiff"] {
            let row = &report["scenes"][name];
            let file = format!("rtx-{name}.zip");
            assert_eq!(row["filename"], file);
            let bytes = fs::read(root.join(file))?;
            assert_eq!(
                row["archiveSHA256"],
                format!("{:x}", Sha256::digest(&bytes))
            );
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes))?;
            let complete: Value = serde_json::from_reader(zip.by_name("complete.json")?)?;
            assert_eq!(complete["classes"], json!(CLASSES));
            assert_eq!(complete["frames"], 16);
            assert_eq!(complete["planHash"], row["planHash"]);
            assert_eq!(array(&row["visibility"])?.len(), 16);
            for (i, stats) in array(&row["visibility"])?.iter().enumerate() {
                let mut bytes = Vec::new();
                zip.by_name(&format!("{i:03}.npz"))?
                    .read_to_end(&mut bytes)?;
                fs::write(&npz, &bytes)?;
                let mut packet = crate::npz::Reader::open(&npz)?;
                assert!(packet.keys_exact(&["rgb", "coverage"]));
                let (shape, rgb) = packet.bytes("rgb")?;
                assert_eq!(shape, [540, 960, 3]);
                assert!(rgb.iter().max().unwrap() - rgb.iter().min().unwrap() > 10);
                let (shape, mask) = packet.bytes("coverage")?;
                assert_eq!(shape, [540, 960, 3]);
                let mut area = [0_u64; 3];
                for pixel in mask.as_chunks::<3>().0 {
                    for i in 0..3 {
                        area[i] += u64::from(pixel[i])
                    }
                }
                for (k, sum) in CLASSES.into_iter().zip(area) {
                    assert!(sum > 0);
                    assert!(
                        (sum as f64 / 255. - number(&stats["coveragePixels"][k])?).abs() < 1e-7
                    );
                }
                count += 1;
            }
        }
        assert_eq!(report["frameCount"], count);
        Ok(())
    }
    #[test]
    fn coverage_is_exposure_weighted_and_ids_are_read_per_slot() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        for plan in [json!({"review_only":true}), json!({"scan":true})] {
            let e = capture(&plan, tmp.path(), false, |_, _, _| {
                panic!("requested review pixels")
            })
            .unwrap_err();
            assert!(e.to_string().contains("training captures"));
        }
        let plan = json!({"camera":{"width":2,"height":1},"samples":2,"exposure":0.001,"readout":0.,"frames":[[0,1]]});
        capture(&plan, tmp.path(), true, |_, i, _| {
            Ok(Sample {
                ids: vec![7, 8],
                rgb: vec![[i as u8 * 200, 10, 0]; 2],
                labels: if i == 0 {
                    json!({"7":{"class":"ball"},"8":{"class":"shaft"}})
                } else {
                    json!({"7":{"class":"head"},"8":{"class":"shaft"}})
                },
            })
        })?;
        let mut reader = crate::npz::Reader::open(&tmp.path().join("000.npz"))?;
        assert_eq!(reader.bytes("coverage")?.1, [128, 128, 0, 0, 0, 255]);
        assert_eq!(reader.bytes("rgb")?.1, [141, 10, 0, 141, 10, 0]);
        assert!(save_sharp(tmp.path(), 0, 1, 2, 1, &[[1, 2, 3]; 2]).is_err());
        assert_eq!(
            plan_hash(&json!({"a":1}))?,
            format!("{:x}", Sha256::digest(br#"[{"a":1}]"#))
        );
        Ok(())
    }
}
