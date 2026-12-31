//! Compare the 16 original synthetic exposures to an externally returned
//! burst. Check the transport identity before opening any image.
use super::pilot;
pub mod stills;
use crate::{
    impact::evidence::parse,
    npz,
    venue::{
        media::{Fonts, Frame, Rgb},
        omni_render::{plan_hash, CLASSES},
    },
    video_club::export,
};
use dimple_ios_tools::Result;
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
const W: usize = 960;
const H: usize = 540;
const N: usize = 16;
fn read(path: &Path) -> Result<Value> {
    Ok(parse(&fs::read(path)?)?)
}
fn json_file(path: &Path, value: &Value) -> Result<()> {
    let mut f = fs::File::create_new(path)?;
    writeln!(f, "{}", serde_json::to_string_pretty(value)?)?;
    Ok(())
}
pub fn save_archived(
    p: &pilot::Pilot,
    folder: &Path,
    assets: &Path,
    usd: bool,
    baseline: bool,
) -> Result<()> {
    if p.labels["planHash"] != plan_hash(&p.plan)?
        || p.plan["frames"].as_array().is_none_or(|a| a.len() != N)
    {
        return Err("inconsistent local transport".into());
    }
    fs::create_dir(folder)?;
    json_file(&folder.join("plan.json"), &p.plan)?;
    json_file(&folder.join("answers.json"), &p.labels)?;
    if usd {
        export::save(
            &folder.join("impact.usdc"),
            &pilot::export_usd(&p.plan, assets)?,
        )?;
    }
    if baseline {
        let mut writer =
            std::io::BufWriter::new(fs::File::create_new(folder.join("baseline.npy"))?);
        let header =
            format!("{{'descr': '|u1', 'fortran_order': False, 'shape': ({N}, {H}, {W}, 3), }}");
        writer.write_all(b"\x93NUMPY\x01\x00\x76\x00")?;
        writeln!(writer, "{header:<117}")?;
        let mut count = 0;
        pilot::baseline(p, |index, pixels| {
            if index != count || pixels.len() != W * H {
                return Err("invalid baseline frame".into());
            }
            writer
                .write_all(pixels.as_flattened())
                .map_err(|e| e.to_string())?;
            count += 1;
            Ok(())
        })?;
        if count != N {
            return Err("incomplete local reference".into());
        }
        writer.flush()?;
    }
    Ok(())
}
pub fn inspect_frame(rgb: &[Rgb], coverage: &[Rgb], label: &Value) -> Result<Value> {
    if rgb.len() != W * H || coverage.len() != W * H {
        return Err("expected 960 x 540 RGB and coverage".into());
    }
    let (lo, hi) = rgb
        .as_flattened()
        .iter()
        .fold((255_u8, 0_u8), |(lo, hi), &x| (lo.min(x), hi.max(x)));
    if hi - lo < 10 {
        return Err("constant burst image".into());
    }
    let mut mass = [0_u64; 3];
    let mut x = 0_u64;
    let mut y = 0_u64;
    for (i, p) in coverage.iter().enumerate() {
        for (v, &c) in mass.iter_mut().zip(p) {
            *v += u64::from(c)
        }
        x += (i % W) as u64 * u64::from(p[0]);
        y += (i / W) as u64 * u64::from(p[0]);
    }
    let [u, v, _]: [f64; 3] = serde_json::from_value(label["ballXYDiameter"].clone())?;
    let center = (mass[0] > 0).then(|| [x, y].map(|s| s as f64 / mass[0] as f64));
    let error = center.map(|[a, b]| (a - u).hypot(b - v));
    let [ball, head, shaft] = mass.map(|k| k as f64 / 255.);
    Ok(
        json!({"coveragePixels":{"ball":ball,"head":head,"shaft":shaft},"ballCentroid":center,"offsetPixels":error}),
    )
}
struct Burst {
    labels: Value,
    heading: String,
    baseline: Vec<u8>,
}
impl Burst {
    fn open(root: &Path, rtx: &Path) -> Result<Self> {
        let plan = read(&root.join("plan.json"))?;
        let answers = read(&root.join("answers.json"))?;
        let complete = read(&rtx.join("complete.json"))?;
        if complete["planHash"] != answers["planHash"]
            || answers["planHash"] != plan_hash(&plan)?
            || complete["classes"] != json!(CLASSES)
            || complete["frames"] != N
            || [&answers, &plan]
                .iter()
                .any(|s| s["frames"].as_array().is_none_or(|v| v.len() != N))
        {
            return Err("render, plan and local answers do not match".into());
        }
        let file = npyz::NpyFile::new(std::io::BufReader::new(fs::File::open(
            root.join("baseline.npy"),
        )?))?;
        if file.shape() != [N as u64, H as u64, W as u64, 3] || file.order() != npyz::Order::C {
            return Err("missing baseline frames".into());
        }
        let outcome = if answers["control"] == true {
            "Practice swing"
        } else {
            "Strike"
        };
        let heading = format!(
            "{}    /    {outcome}    /    {} light",
            plan["club"].as_str().unwrap_or("Club"),
            plan["light"].as_str().unwrap_or("day")
        );
        Ok(Self {
            heading,
            labels: answers["frames"].clone(),
            baseline: file.into_vec::<u8>()?,
        })
    }
    fn frame(&self, rtx: &Path, index: usize) -> Result<(Frame, Frame, Frame, Value)> {
        let mut input = npz::Reader::open(&rtx.join(format!("{index:03}.npz")))?;
        let mut decode = |k: &str| -> Result<Frame> {
            let (size, data) = input.bytes(k)?;
            if size != [H, W, 3] {
                return Err("wrong burst shape".into());
            }
            Ok(Frame {
                width: W,
                height: H,
                pixels: data.as_chunks::<3>().0.to_vec(),
            })
        };
        let rgb = decode("rgb")?;
        let coverage = decode("coverage")?;
        let reference = Frame {
            width: W,
            height: H,
            pixels: self.baseline.as_chunks::<3>().0[index * W * H..(index + 1) * W * H].to_vec(),
        };
        let stats = inspect_frame(&rgb.pixels, &coverage.pixels, &self.labels[index])?;
        Ok((reference, rgb, coverage, stats))
    }
}
const COLORS: [Rgb; 3] = [[252, 239, 152], [101, 201, 238], [200, 151, 247]];
fn panel(
    fonts: &Fonts,
    title: &str,
    row: (Frame, Frame, Frame, Value),
    label: &Value,
) -> Result<Frame> {
    let (baseline, rgb, mask, stats) = row;
    let mut out = Frame::blank([1600, 900], [16, 22, 25]);
    let white = [225, 232, 229];
    fonts.write(&mut out, (40, 23), title, (32, 1, white), false);
    let t = label["seconds"].as_f64().ok_or("missing capture clock")? * 1000.;
    fonts.write(
        &mut out,
        (1350, 23),
        &format!("{t:+06.2} ms"),
        (31, 1, [147, 225, 189]),
        false,
    );
    let [x, y, _]: [f64; 3] = serde_json::from_value(label["ballXYDiameter"].clone())?;
    let left = x.round_ties_even().clamp(125., 835.) as usize - 125;
    let top = y.round_ties_even().clamp(64., 476.) as usize - 64;
    for (offset, image, name) in [(40, baseline, "Dimple"), (810, rgb, "Omniverse RTX")] {
        fonts.write(&mut out, (offset, 79), name, (24, 1, white), false);
        out.paste(&image.resize([750, 422]), offset, 120);
        for y in 0..256 {
            for x in 0..500 {
                out.pixels[(570 + y) * 1600 + offset + x] =
                    image.pixels[(top + y / 2) * W + left + x / 2]
            }
        }
    }
    for (j, name) in CLASSES.into_iter().enumerate() {
        fonts.write(
            &mut out,
            (1330, 710 + 32 * j),
            name,
            (21, 1, COLORS[j]),
            false,
        )
    }
    for (y, s) in [
        (584, "2x ball detail"),
        (629, "240 fps source"),
        (663, "60x slower"),
        (733, "Visible ball area"),
    ] {
        fonts.write(&mut out, (564, y), s, (21, 1, white), false)
    }
    let mass = stats["coveragePixels"]["ball"]
        .as_f64()
        .ok_or("invalid mass")?;
    fonts.write(
        &mut out,
        (564, 769),
        &format!("{mass:.1} px"),
        (24, 1, COLORS[0]),
        false,
    );
    for y in 0..128 {
        for x in 0..250 {
            let p = mask.pixels[(top + y) * W + left + x];
            out.pixels[(y + 570) * 1600 + x + 1310] = std::array::from_fn(|j| {
                let value = p
                    .iter()
                    .zip(COLORS)
                    .map(|(&k, c)| u32::from(k) * u32::from(c[j]))
                    .sum::<u32>();
                (value / 255).min(255) as u8
            });
        }
    }
    fonts.write(
        &mut out,
        (40, 849),
        "Synthetic impact study    /    Simulated camera and visibility    /    No phone footage",
        (22, 0, [158, 176, 178]),
        false,
    );
    Ok(out)
}
pub fn review(root: &Path, rtx: &Path, out: &Path) -> Result<()> {
    let data = Burst::open(root, rtx)?;
    let fonts = Fonts::load()?;
    if out.symlink_metadata().is_ok() {
        return Err("expected a new review directory".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let tmp = tempfile::tempdir_in(parent)?;
    let mut writer = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "1600x900",
            "-r",
            "4",
            "-i",
            "pipe:0",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-filter_threads",
            "1",
            "-crf",
            "16",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(tmp.path().join("review.mp4"))
        .stdin(Stdio::piped())
        .spawn()?;
    let mut report = vec![];
    let result = (|| -> Result<()> {
        let mut input = writer.stdin.take().ok_or("missing movie writer")?;
        for i in 0..N {
            let row = data.frame(rtx, i)?;
            report.push(row.3.clone());
            let view = panel(&fonts, &data.heading, row, &data.labels[i])?;
            if i == 7 {
                let mut poster = fs::File::create_new(tmp.path().join("departure.jpg"))?;
                jpeg_encoder::Encoder::new(&mut poster, 94).encode(
                    view.pixels.as_flattened(),
                    1600,
                    900,
                    jpeg_encoder::ColorType::Rgb,
                )?;
            }
            input.write_all(view.pixels.as_flattened())?;
        }
        Ok(())
    })();
    let status = writer.wait()?;
    result?;
    if !status.success() {
        return Err("movie encoding failed".into());
    }
    if CLASSES.iter().any(|&k| {
        !report
            .iter()
            .any(|r| r["coveragePixels"][k].as_f64().is_some_and(|v| v > 0.))
    }) {
        return Err("a class is missing throughout the burst".into());
    }
    json_file(&tmp.path().join("visibility.json"), &json!(report))?;
    fs::rename(tmp.path(), out)?;
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let [root, rtx, out] = args else {
        return Err("omni-review ROOT RTX NEW_OUTPUT".into());
    };
    review(Path::new(root), Path::new(rtx), Path::new(out))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weighted_center_and_occlusion() -> Result<()> {
        let mut rgb = vec![[0; 3]; W * H];
        rgb[0] = [255; 3];
        let mut mask = vec![[0; 3]; W * H];
        let label = json!({"ballXYDiameter":[42,23,15]});
        let v = inspect_frame(&rgb, &mask, &label)?;
        assert!(v["offsetPixels"].is_null() && v["ballCentroid"].is_null());
        mask[23 * W + 41][0] = 170;
        mask[23 * W + 44][0] = 85;
        mask[0][1] = 255;
        let v = inspect_frame(&rgb, &mask, &label)?;
        assert_eq!(
            v["coveragePixels"],
            json!({"ball":1.0,"head":1.0,"shaft":0.0})
        );
        assert_eq!(v["ballCentroid"], json!([42., 23.]));
        assert_eq!(v["offsetPixels"], 0.);
        assert!(inspect_frame(&rgb, &mask[..120], &label).is_err());
        rgb[0] = [0; 3];
        assert!(inspect_frame(&rgb, &mask, &label).is_err());
        Ok(())
    }
    #[test]
    fn manifest_rejects_other_plan_or_missing_frames() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let plan = json!({"frames":vec![json!([]);16]});
        let key = plan_hash(&plan)?;
        json_file(&root.join("plan.json"), &plan)?;
        json_file(
            &root.join("answers.json"),
            &json!({"planHash":key,"frames":plan["frames"]}),
        )?;
        let file = root.join("complete.json");
        json_file(
            &file,
            &json!({"planHash":"wrong","frames":16,"classes":CLASSES}),
        )?;
        assert!(matches!(Burst::open(root,root),Err(e)if e.to_string().contains("do not match")));
        fs::remove_file(&file)?;
        json_file(
            &file,
            &json!({"planHash":key,"frames":16,"classes":CLASSES}),
        )?;
        let mut baseline = fs::File::create_new(root.join("baseline.npy"))?;
        baseline.write_all(b"\x93NUMPY\x01\x00\x76\x00")?;
        let header = "{'descr': '|u1', 'fortran_order': False, 'shape': (16, 540, 960, 3), }";
        writeln!(baseline, "{header:<117}")?;
        baseline.set_len((128 + N * H * W * 3) as u64)?;
        assert!(Burst::open(root, root)?.frame(root, 0).is_err());
        Ok(())
    }
    #[test]
    fn synthetic_review_preserves_every_frame() -> Result<()> {
        if std::env::var_os("LEAD_RUNS").is_none() {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let other = root.join("returned");
        fs::create_dir(&other)?;
        let plan = json!({"frames":vec![json!([]);N]});
        let digest = plan_hash(&plan)?;
        let frames = (0..N)
            .map(|i| json!({"seconds":(i as f64-6.)/240.,"ballXYDiameter":[480.,270.,12.]}))
            .collect::<Vec<_>>();
        json_file(&root.join("plan.json"), &plan)?;
        json_file(
            &root.join("answers.json"),
            &json!({"planHash":digest,"frames":frames}),
        )?;
        json_file(
            &other.join("complete.json"),
            &json!({"planHash":digest,"frames":N,"classes":CLASSES}),
        )?;
        let mut baseline = fs::File::create_new(root.join("baseline.npy"))?;
        baseline.write_all(b"\x93NUMPY\x01\x00\x76\x00")?;
        let header = "{'descr': '|u1', 'fortran_order': False, 'shape': (16, 540, 960, 3), }";
        writeln!(baseline, "{header:<117}")?;
        baseline.set_len((128 + N * H * W * 3) as u64)?;
        let i = (270 * W + 480) * 3;
        let mut raw = vec![50_u8; W * H * 3];
        raw[i] = 200;
        let mut mask = vec![0_u8; W * H * 3];
        mask[i..i + 3].fill(255);
        let first = other.join("000.npz");
        let mut packet = npz::Writer::create(&first)?;
        packet.bytes("rgb", &[H, W, 3], &raw)?;
        packet.bytes("coverage", &[H, W, 3], &mask)?;
        packet.finish()?;
        for k in 1..N {
            fs::hard_link(&first, other.join(format!("{k:03}.npz")))?;
        }
        let out = root.join("review");
        review(root, &other, &out)?;
        let metrics = read(&out.join("visibility.json"))?;
        let rows = metrics.as_array().ok_or("expected frame visibility list")?;
        assert_eq!(rows.len(), N);
        assert!(rows.iter().all(|row| row["offsetPixels"] == 0.));
        assert!(out.join("review.mp4").metadata()?.len() > 1024);
        assert!(out.join("departure.jpg").metadata()?.len() > 1024);
        assert!(review(root, &other, &out).is_err());
        Ok(())
    }
}
