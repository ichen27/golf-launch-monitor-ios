//! Render an instantaneous, local Storm pair for each selected scene. Class
//! colors are authored only in the second pass and never enter observations.
use super::{
    generate::{checked, sha, string},
    Result,
};
use lead::{
    archive,
    camera::{number, target},
    camera_main::{self, HEIGHT, WIDTH},
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, io::BufReader, path::Path, process::Command};

fn render(stage: &Path, session: &Path, out: &Path) -> Result<()> {
    let output = Command::new("usdrecord")
        .args(["--sessionLayer"])
        .arg(session)
        .args([
            "--cam",
            "/World/Lead",
            "--frames",
            "312:348",
            "--imageWidth",
            &WIDTH.to_string(),
        ])
        .arg(stage)
        .arg(out)
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    if !output.stderr.is_empty() {
        eprintln!("{}", String::from_utf8_lossy(&output.stderr));
    }
    Ok(())
}
fn read(path: &Path) -> Result<Vec<u8>> {
    let mut decoder = png::Decoder::new(BufReader::new(fs::File::open(path)?)).read_info()?;
    let mut pixels = vec![0; decoder.output_buffer_size().ok_or("image too large")?];
    let frame = decoder.next_frame(&mut pixels)?;
    if (frame.width, frame.height, frame.bit_depth)
        != (WIDTH as u32, HEIGHT as u32, png::BitDepth::Eight)
    {
        return Err("unexpected raster".into());
    }
    match frame.color_type {
        png::ColorType::Rgba => Ok(pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect()),
        png::ColorType::Rgb => Ok(pixels),
        _ => Err("expected an RGB or RGBA render".into()),
    }
}
fn visible(mask: &[u8], f: &Value, name: &str) -> Result<bool> {
    if f[format!("{name}_in_frame")] != true {
        return Ok(false);
    }
    let px = &f[format!("{name}_px")];
    let x = number(&px[0])?.round() as i32;
    let y = number(&px[1])?.round() as i32;
    // Require support at the landmark itself, not just an object elsewhere.
    let mut hits = 0;
    let radius = if name == "ball" { 1 } else { 3 };
    for j in (y - radius).max(0)..=(y + radius).min(HEIGHT as i32 - 1) {
        for i in (x - radius).max(0)..=(x + radius).min(WIDTH as i32 - 1) {
            let off = (j * WIDTH as i32 + i) as usize * 3;
            let (r, g, b) = (mask[off], mask[off + 1], mask[off + 2]);
            if b > 200
                && if name == "ball" {
                    g > 200 && r < 100
                } else {
                    r > 200 && g < 100
                }
            {
                hits += 1
            }
        }
    }
    Ok(hits >= 2)
}

fn capture(dir: &Path, scene: &mut Value, output: &Path, tmp: &Path) -> Result<Value> {
    let id = string(&scene["clip_id"])?.to_owned();
    let frames = scene["frames"].as_array_mut().ok_or("missing frames")?;
    if frames.len() != 37 {
        return Err("missing ticks".into());
    }
    for mode in ["storm", "mask"] {
        render(
            &dir.join("scene.usda"),
            &tmp.join(format!("{mode}.usda")),
            &tmp.join(format!("{mode}-####.###.png")),
        )?;
    }
    let mut luma = Vec::with_capacity(WIDTH * HEIGHT * 37);
    let mut totals = [0; 2];
    for (i, f) in frames.iter_mut().enumerate() {
        let frame = 312 + i;
        let image = read(&tmp.join(format!("storm-{frame:08}.png")))?;
        let mask = read(&tmp.join(format!("mask-{frame:08}.png")))?;
        luma.extend(
            image.as_chunks::<3>().0.iter().map(|c| {
                ((54 * c[0] as u32 + 183 * c[1] as u32 + 19 * c[2] as u32 + 128) >> 8) as u8
            }),
        );
        for (j, name) in ["ball", "club"].into_iter().enumerate() {
            f[format!("{name}_visible")] = json!(visible(&mask, f, name)?);
            let positive = target(f, name);
            totals[j] += usize::from(positive);
            f[format!("{name}_target")] = json!(positive);
        }
    }
    if totals.contains(&0) {
        return Err(format!("no usable targets for {id}: {totals:?}").into());
    }
    archive::write_clip(&output.join("clips"), scene, &luma)?;
    let result = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-framerate",
            "12",
            "-start_number",
            "312",
            "-i",
        ])
        .arg(tmp.join("storm-%08d.png"))
        .args([
            "-frames:v",
            "37",
            "-threads",
            "2",
            "-c:v",
            "libx264",
            "-crf",
            "16",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(output.join("preview").join(format!("{id}.mp4")))
        .status()?;
    if !result.success() {
        return Err("could not encode review".into());
    }
    for mode in ["storm", "mask"] {
        for frame in 312..=348 {
            fs::remove_file(tmp.join(format!("{mode}-{frame:08}.png")))?
        }
    }
    println!("{id} | ball {} | club {}", totals[0], totals[1]);
    Ok(
        json!({"id":id,"split":scene["split"],"head":scene["head"],"template":scene["template_id"],
        "delivery":scene["club"]["delivery"],"ball_targets":totals[0],"club_targets":totals[1],
        "launch":scene["club"]["separation_mph_deg_deg_rpm_deg"],"venue":scene["venue"]}),
    )
}
fn samples(n: usize, cap: usize) -> Vec<usize> {
    let k = n.min(cap);
    if k == 0 {
        return vec![];
    }
    if k == 1 {
        return vec![n / 2];
    }
    (0..k).map(|j| j * (n - 1) / (k - 1)).collect()
}
/// Recreate capture order before scoring. It also fixes the per-clip crop.
pub(super) fn selected<'a>(root: &Path, book: &'a Value, limit: usize) -> Result<Vec<&'a Value>> {
    if limit == 0 {
        return Err("expected a positive per-group limit".into());
    }
    if book["review_only"] != true
        || book["schema"] != camera_main::SET
        || book["camera_profile"] != camera_main::PROFILE
    {
        return Err("unexpected collection".into());
    }
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for item in book["cases"].as_array().ok_or("missing cases")? {
        let id = string(&item["id"])?;
        if !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            || id.is_empty()
        {
            return Err("invalid clip id".into());
        }
        let dir = root.join("scenes").join(id);
        let scene: Value =
            serde_json::from_slice(&checked(&dir.join("scene.json"), &item["sha256"])?)?;
        camera_main::require(&scene["camera"])?;
        if scene["clip_id"] != id
            || item["split"] != scene["split"]
            || item["motion"] != scene["motion_id"]
            || scene["review_only"] != true
        {
            return Err("inconsistent scene identity".into());
        }
        if item["diagnostic"] != false || scene["diagnostic"] != false {
            continue;
        }
        let toe = number(&scene["club"]["delivery"]["toe_mm"])?;
        groups
            .entry((
                string(&scene["split"])?.to_owned(),
                string(&scene["head"])?.to_owned(),
            ))
            .or_default()
            .push((toe, item));
    }
    if groups.is_empty() {
        return Err("no candidate scenes".into());
    }
    let mut cases = Vec::new();
    for ((split, head), mut pool) in groups {
        pool.sort_by(|a, b| a.0.total_cmp(&b.0));
        let early = book["historical"] == true;
        let count = if early && split == "dev" {
            limit.min(4)
        } else {
            limit
        };
        for mut j in samples(pool.len(), count) {
            if early && head == "stealth_plus" {
                j = (j + 1) % pool.len();
            }
            cases.push(pool[j].1);
        }
    }
    Ok(cases)
}

pub fn run(root: &Path, out: &Path, limit: usize, compact: bool) -> Result<()> {
    let bytes = fs::read(root.join("collection.json"))?;
    let book: Value = serde_json::from_slice(&bytes)?;
    let cases = selected(root, &book, limit)?;
    fs::create_dir(out)?;
    for child in ["clips", "preview", "layers"] {
        fs::create_dir(out.join(child))?
    }
    let tmp = out.join("layers");
    fs::write(tmp.join("storm.usda"), include_str!("storm.usda"))?;
    fs::write(tmp.join("mask.usda"), include_str!("mask.usda"))?;
    let mut reviews = Vec::new();
    for item in cases {
        let dir = root.join("scenes").join(string(&item["id"])?);
        let mut scene: Value =
            serde_json::from_slice(&checked(&dir.join("scene.json"), &item["sha256"])?)?;
        checked(&dir.join("scene.usda"), &scene["stage_sha256"])?;
        let instant: Value = serde_json::from_slice(&checked(
            &dir.join("instant.json"),
            &item["instant_sha256"],
        )?)?;
        scene["frames"] = instant["frames"].clone();
        for k in ["phase", "readout_s", "exposure_s"] {
            scene[k] = json!(0.)
        }
        let review = capture(&dir, &mut scene, out, &tmp)?;
        if compact {
            let clip = out.join("clips").join(string(&item["id"])?);
            let manifest: Value = serde_json::from_slice(&fs::read(clip.join("manifest.json"))?)?;
            lead::compact::pack_main_clip(&clip, string(&manifest["pixels_sha256"])?)?;
        }
        reviews.push(review);
    }
    let audit = json!({"review_only":true,"camera_profile":camera_main::PROFILE,"collection_sha256":sha(&bytes),"renderer":"Storm instantaneous",
                     "per_group_limit":limit,"clips":reviews});
    fs::write(out.join("audit.json"), serde_json::to_vec_pretty(&audit)?)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spread_without_repeating() {
        assert_eq!(samples(6, 3), vec![0, 2, 5]);
        assert_eq!(samples(2, 4), vec![0, 1]);
        assert_eq!(samples(3, 1), vec![1]);
    }
    #[test]
    fn require_nearby_class_pixels() {
        let mut mask = vec![0; WIDTH * HEIGHT * 3];
        let f =
            json!({"ball_px":[0,0,5],"ball_in_frame":true,"club_px":[0,0],"club_in_frame":true});
        mask[0..6].copy_from_slice(&[5, 255, 255, 5, 255, 255]);
        assert!(visible(&mask, &f, "ball").unwrap());
        assert!(!visible(&mask, &f, "club").unwrap());
    }
}
