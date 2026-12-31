//! Offline motion viewer. The selected clips, predictions and key live in
//! the page so the review works without a server or any live model files.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    collections::BTreeMap,
    io::Write,
    process::{Command, Stdio},
};
fn read(path: &Path) -> Result<Value> {
    serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)
}
/// Embed an RGB review frame as a WebP data URL.
pub fn image(data: &[u8], width: u32, height: u32, quality: u8) -> Result<String> {
    let mut png = vec![];
    {
        let mut encoder = png::Encoder::new(&mut png, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .map_err(err)?
            .write_image_data(data)
            .map_err(err)?;
    }
    let mut process = Command::new("cwebp")
        .args(["-quiet", "-q", &quality.to_string(), "-o", "-", "--", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cwebp: {e}"))?;
    let sent = process
        .stdin
        .take()
        .ok_or("missing WebP input")?
        .write_all(&png);
    let output = process.wait_with_output().map_err(err)?;
    sent.map_err(err)?;
    if !output.status.success() || output.stdout.get(8..12) != Some(b"WEBP") {
        return Err("failed to encode WebP review".into());
    }
    Ok(format!(
        "data:image/webp;base64,{}",
        STANDARD.encode(output.stdout)
    ))
}

fn thumbnail(rgb: &[u8]) -> Vec<u8> {
    let mut result = vec![0; 640 * 360 * 3];
    for (i, p) in result.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let j = (i / 640 * 1920 + i % 640) * 9;
        *p = std::array::from_fn(|k| {
            let mut total = 0;
            for dy in 0..3 {
                for dx in [0, 3, 6] {
                    total += rgb[j + k + dy * 1920 * 3 + dx] as u16;
                }
            }
            ((total + 4) / 9) as u8
        });
    }
    result
}
fn detail(rgb: &[u8], x: f64, y: f64) -> Vec<u8> {
    let mut result = Vec::with_capacity(52 * 52 * 3);
    for row in 0..52 {
        let y = (2. * y - 25. + row as f64).clamp(0., 1079.);
        for col in 0..52 {
            let x = (2. * x - 25. + col as f64).clamp(0., 1919.);
            for k in 0..3 {
                let sample = |dx: usize, dy: usize| {
                    rgb[3 * ((y as usize + dy).min(1079) * 1920 + (x as usize + dx).min(1919)) + k]
                        as f64
                };
                let a = |v| sample(0, v) * (1. - x.fract()) + sample(1, v) * x.fract();
                result.push((a(0) * (1. - y.fract()) + a(1) * y.fract()).round_ties_even() as u8);
            }
        }
    }
    result
}
pub fn build(folder: &Path, out: &Path) -> Result<()> {
    let labels = read(&folder.join("confirm/labels.json"))?;
    let results = read(&folder.join("final.json"))?;
    let mut examples = json!({});
    for (name, result) in results.as_object().ok_or("invalid predictions")? {
        let (ordinal, view) = name.split_once('-').ok_or("missing camera view")?;
        if !matches!(ordinal, "001" | "005" | "007" | "036") {
            continue;
        }
        if !matches!(view, "30" | "45" | "45-high") || labels.get(name).is_none() {
            return Err("unknown confirmation view".into());
        }
        let mut track = BTreeMap::new();
        for v in result["track"].as_array().ok_or("missing optical track")? {
            let (k, x, y, _): (usize, f64, f64, f64) =
                serde_json::from_value(v.clone()).map_err(err)?;
            track.insert(k, (x, y));
        }
        let mut paths = fs::read_dir(folder.join("confirm").join(name))
            .map_err(err)?
            .map(|p| p.map(|e| e.path()))
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(err)?;
        paths.retain(|p| p.extension().is_some_and(|e| e == "jpg"));
        paths.sort();
        if paths.is_empty() {
            return Err("missing review frames".into());
        }
        let mut frames = vec![];
        let mut patches = json!({});
        for (i, path) in paths.into_iter().enumerate() {
            let (rgb, w, h) = decode(&fs::read(path).map_err(err)?)?;
            if (w, h) != (1920, 1080) {
                return Err("invalid full-frame dimensions".into());
            }
            frames.push(image(&thumbnail(&rgb), 640, 360, 73)?);
            if let Some(&(x, y)) = track.get(&i) {
                patches[i.to_string()] = json!(image(&detail(&rgb, x, y), 52, 52, 100)?);
            }
        }
        examples[name] =
            json!({"frames":frames,"detail":patches,"truth":labels[name],"result":result});
    }
    let payload = json!({"examples":examples,"counts":read(&out.join("results.json"))?,"varied":read(&out.join("varied.json"))?,"optics":read(&out.join("optics.json"))?});
    let html = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../vision/motion.html"
    ))
    .replace("/*DATA*/", &payload.to_string().replace('<', "\\u003c"));
    fs::write(out.join("index.html"), html).map_err(err)
}
pub fn run(args: &[String]) -> Result<()> {
    let [folder, out] = args else {
        return Err("motion-report FOLDER REPORT_DIR".into());
    };
    build(Path::new(folder), Path::new(out))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pixel_center_and_edge_replication() {
        let mut rgb = vec![0; 1920 * 1080 * 3];
        rgb[..3].copy_from_slice(&[9, 18, 27]);
        assert_eq!(&thumbnail(&rgb)[..3], &[1, 2, 3]);
        assert_eq!(&detail(&rgb, 12.5, 12.5)[..3], &[9, 18, 27]);
        assert_eq!(&detail(&rgb, -10., -10.)[..3], &[9, 18, 27]);
    }
    #[test]
    #[ignore = "private motion gallery and cwebp"]
    fn offline_browser() -> Result<()> {
        let folder = std::path::PathBuf::from(std::env::var("LEAD_MOTION").map_err(err)?);
        let output = tempfile::tempdir().map_err(err)?;
        for file in ["results.json", "varied.json", "optics.json"] {
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../examples/motion")
                    .join(file),
                output.path().join(file),
            )
            .map_err(err)?;
        }
        build(&folder, output.path())?;
        let page = fs::read_to_string(output.path().join("index.html")).map_err(err)?;
        assert!(
            page.matches("data:image/webp;base64,UklGR").count() > 200
                && !page.contains("/*DATA*/")
        );
        Ok(())
    }
}
