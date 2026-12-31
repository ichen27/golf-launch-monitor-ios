use super::*;
use crate::npz::Reader;
use std::path::PathBuf;
use zune_core::{colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;

fn original() -> PathBuf {
    std::env::var_os("LEAD_PAIRED_ORIGINAL")
        .expect("set LEAD_PAIRED_ORIGINAL")
        .into()
}
fn json_file(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn close(a: &Value, b: &Value) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => assert!(
            (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-8,
            "{x} vs {y}"
        ),
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len());
            for (l, r) in x.iter().zip(y) {
                close(l, r)
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            assert_eq!(x.len(), y.len(), "{a} vs {b}");
            for (k, v) in x {
                close(v, &y[k])
            }
        }
        _ => assert_eq!(a, b),
    }
}
#[test]
fn split_seed_exposure_and_camera_bounds() -> Result<()> {
    let mut e = super::super::data::read_events(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/engine-video/event.jsonl"),
    )?
    .remove(0);
    e["family"] = json!("single");
    e["index"] = json!(10);
    e["version"] = json!("camera-accuracy-v1");
    assert!(Trial::new(&e, 10, Split::Dev, false).is_err());
    assert!(Trial::new(&e, 11, Split::Train, false).is_err());
    for split in [Split::Train, Split::Test] {
        e["split"] = json!(split.label());
        for miss in [false, true] {
            let t = Trial::new(&e, 10, split, miss)?;
            assert_eq!(
                t.seed,
                if split == Split::Train {
                    11_500_020
                } else {
                    11_600_020
                } + u32::from(miss)
            );
            assert!(t.exposure >= 0.00028 && t.exposure <= 0.0026);
            assert_eq!(t.roster()?["reference"].is_null(), miss);
            let swing = Swing::engine(&e, t.seed, t.tee(), miss)?;
            for v in ["Behind", "Trail", "Lead"] {
                let view = t.camera(v, &swing, t.exposure)?;
                assert_eq!(view.frame.crop.is_some(), v == "Behind");
                if let Some([x, y]) = view.frame.crop {
                    assert!(x + 464 <= 540 && y + 192 <= 960);
                }
                assert_eq!(view.cam.readout, t.scan);
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires the three original paired archives"]
fn compare_all_schedules_and_cameras() -> Result<()> {
    for (sub, split) in [
        ("full", Split::Dev),
        ("accuracy/train", Split::Train),
        ("accuracy/test", Split::Test),
    ] {
        let root = original().join(sub);
        let trials = schedule(&root, split)?;
        let roster = json_file(&root.join("roster.json"));
        assert_eq!(trials.len(), 550);
        assert_eq!(roster.as_array().unwrap().len(), 550);
        for (i, t) in trials.iter().enumerate() {
            close(&t.roster()?, &roster[i]);
            let swing = Swing::engine(&t.event, t.seed, t.tee(), t.miss)?;
            let folder = root.join(format!("data/{i:03}"));
            let mut expected = json_file(&folder.join("truth.json"));
            expected["views"] = json!({});
            close(&t.truth(i, t.exposure)?, &expected);
            for name in ["Behind", "Trail", "Lead"] {
                let camera = t.camera(name, &swing, t.exposure)?;
                close(
                    &camera.meta,
                    &json_file(&folder.join(format!("{name}.json"))),
                );
            }
        }
    }
    Ok(())
}
fn frames(path: &Path) -> Result<Vec<Vec<u8>>> {
    let mut archive = Reader::open(path)?;
    let (_, bytes) = archive.bytes("jpeg")?;
    let mut start = 0;
    let mut frames = vec![];
    for end in archive.integers("ends")? {
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder = JpegDecoder::new_with_options(
            std::io::Cursor::new(&bytes[start..end as usize]),
            options,
        );
        frames.push(decoder.decode().map_err(err)?);
        start = end as usize;
    }
    assert_eq!(start, bytes.len());
    Ok(frames)
}
#[test]
#[ignore = "requires macOS CGL and original JPEG archives"]
fn compare_standard_and_short_pixels() -> Result<()> {
    let root = original();
    let t = Trial::new(
        &json_file(&root.join("full/events/0.json")),
        0,
        Split::Dev,
        false,
    )?;
    let temp = tempfile::tempdir().map_err(err)?;
    let mut cameras = Cameras::new()?;
    for (name, sub, short) in [
        ("data", "full/data/000", false),
        ("short", "render/short/000", true),
    ] {
        let folder = temp.path().join(name);
        cameras.render(&folder, &t, 0, short)?;
        let reference = root.join(sub);
        let truth = json_file(&folder.join("truth.json"));
        let expected = json_file(&reference.join("truth.json"));
        for view in truth["views"].as_object().unwrap().keys() {
            let path = format!("{view}.npz");
            let a = frames(&folder.join(&path))?;
            let b = frames(&reference.join(&path))?;
            assert_eq!(a.len(), b.len());
            assert_eq!(a.len(), truth["views"][view].as_array().unwrap().len());
            let mut peak_visibility = 0_f64;
            let mut peak_mae = 0_f64;
            for (frame, (f, g)) in a.iter().zip(&b).enumerate() {
                assert_eq!(f.len(), g.len());
                let sum = f
                    .iter()
                    .zip(g)
                    .map(|(x, y)| x.abs_diff(*y) as u64)
                    .sum::<u64>();
                peak_mae = peak_mae.max(sum as f64 / f.len() as f64);
                let l = &truth["views"][view][frame];
                let r = &expected["views"][view][frame];
                for i in 0..4 {
                    close(&l[i], &r[i]);
                }
                peak_visibility =
                    peak_visibility.max((l[4].as_f64().unwrap() - r[4].as_f64().unwrap()).abs());
            }
            eprintln!("{view} {name} {} frames, max mean RGB error {peak_mae}, max visible fraction error {peak_visibility}",a.len());
            assert!(peak_mae < 2.);
            assert!(peak_visibility < 0.01);
        }
    }
    Ok(())
}
