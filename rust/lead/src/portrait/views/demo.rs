//! Synchronized 6 Hz diagnostic for the two historical sample swings.
//! Decode just the original crop at the original frame indices, before
//! overlaying measured club speed on the last nine moving frames.
use super::*;
use crate::venue::media::{Fonts, Frame};
use std::{
    io::Write,
    process::{Command, Stdio},
};
const ORDER: [&str; 4] = ["range", "narrow", "raised", "guide"];
const BG: [u8; 3] = [21, 26, 32];
const WHITE: [u8; 3] = [248; 3];
const SIZE: usize = 704 * 380 * 3;
const MOVING: usize = 28;
fn crop(path: &Path) -> Result<Vec<u8>> {
    let c: Value =
        serde_json::from_slice(&fs::read(path.join("setup.json")).map_err(err)?).map_err(err)?;
    let ball = &c["calibration"]["ball"];
    let coord = |k: &str| num(&ball[k]).map(|v| (2. * v).round_ties_even() as i32);
    let (u, v) = (coord("x")?, coord("y")?);
    if !(352..=1920 - 352).contains(&u) || !(220..=1080 - 160).contains(&v) {
        return Err("crop extends outside movie".into());
    }
    let filter = format!(
        "trim=start_frame=21:end_frame=49,format=rgb24,crop=704:380:{}:{}",
        u - 352,
        v - 220
    );
    let out = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-threads", "1", "-i"])
        .arg(path.join("swing.mp4"))
        .args([
            "-filter_threads",
            "1",
            "-vf",
            &filter,
            "-fps_mode",
            "passthrough",
            "-frames:v",
            "28",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-threads",
            "1",
            "-",
        ])
        .output()
        .map_err(err)?;
    if !out.status.success() || out.stdout.len() != SIZE * MOVING {
        return Err(format!("incomplete movie in {}", path.display()));
    }
    Ok(out.stdout)
}
fn render(clips: &Path, rows: &Value, output: &mut impl Write) -> Result<()> {
    let fonts = Fonts::load()?;
    for (i, club) in [(4, "Driver"), (5, "7 iron")] {
        let tiles = ORDER
            .iter()
            .map(|view| crop(&clips.join(format!("{i:04}-{view}"))))
            .collect::<Result<Vec<_>>>()?;
        let mut frame = Frame::blank([1440, 900], BG);
        for (j, name) in ORDER.iter().enumerate() {
            let (x, y) = (720 * (j % 2), 450 * (j / 2));
            let [distance, angle, h] = mount(name)?;
            fonts.write(
                &mut frame,
                (x + 17, y + 26),
                &format!(
                    "{angle} deg   /   {distance:.2} m away   /   {:.0} cm high",
                    h * 100.
                ),
                (21, 0, WHITE),
                false,
            );
            fonts.write(
                &mut frame,
                (x + 477, y + 26),
                &format!("{club}   {:.1} mph", num(&rows[i]["truth"]["speed"])?),
                (21, 1, [255, 182, 82]),
                false,
            );
        }
        for k in 0..MOVING {
            for (j, &view) in ORDER.iter().enumerate() {
                let (x, y) = (720 * (j % 2), 450 * (j / 2));
                let data = &tiles[j][k * SIZE..(k + 1) * SIZE];
                for (r, source) in data.as_chunks::<{ 704 * 3 }>().0.iter().enumerate() {
                    let idx = 1440 * (y + 54 + r) + x + 8;
                    frame.pixels[idx..idx + 704]
                        .as_flattened_mut()
                        .copy_from_slice(source);
                }
                if k >= 19 {
                    let reading = &rows[i]["views"][view];
                    let label = match reading.get("club") {
                        Some(c) => format!("Club {:.1} mph", num(&c["speed"])?),
                        None => "Club unavailable".to_owned(),
                    };
                    frame.rect(x + 8, y + 379, 313, 56, BG);
                    fonts.write(&mut frame, (x + 19, y + 406), &label, (24, 1, WHITE), false);
                }
            }
            output.write_all(frame.pixels.as_flattened()).map_err(err)?;
        }
        for _ in 0..6 {
            output.write_all(frame.pixels.as_flattened()).map_err(err)?;
        }
    }
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let [clips, rows, out] = args else {
        return Err("view-demo CLIPS ROWS.json OUTPUT.mp4".into());
    };
    let rows: Value = serde_json::from_slice(&fs::read(rows).map_err(err)?).map_err(err)?;
    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-n",
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "1440x900",
            "-r",
            "6",
            "-i",
            "-",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-crf",
            "18",
            "-movflags",
            "+faststart",
        ])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let result = render(
        Path::new(clips),
        &rows,
        &mut child.stdin.take().ok_or("missing movie input")?,
    );
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(err)?;
    result?;
    if !status.success() {
        return Err("failed to encode placement review".into());
    }
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "requires FFmpeg with libx264 and a review typeface"]
fn sample_crops_and_timing() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(err)?;
    let root = tmp.path();
    let archive = Path::new("../../examples/impact-views");
    for i in [4, 5] {
        for v in ORDER {
            let dir = root.join(format!("{i:04}-{v}"));
            fs::create_dir(&dir).map_err(err)?;
            for name in ["setup.json", "swing.mp4"] {
                fs::copy(archive.join("sample/0001-range").join(name), dir.join(name))
                    .map_err(err)?;
            }
        }
    }
    let out = root.join("demo.mp4");
    run(&[root, &archive.join("rows.json"), &out].map(|p| p.to_string_lossy().into_owned()))?;
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,r_frame_rate,nb_frames",
            "-of",
            "csv=p=0",
        ])
        .arg(out)
        .output()
        .map_err(err)?;
    assert!(probe.status.success());
    assert_eq!(
        String::from_utf8_lossy(&probe.stdout).trim(),
        "1440,900,6/1,68"
    );
    Ok(())
}
