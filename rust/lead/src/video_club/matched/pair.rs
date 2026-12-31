//! Upright crops share a single recording mark across the camera pair.
//! Frame holds are for inspection and never feed the measurement pipeline.
use super::*;
use crate::venue::media::{poster, Fonts, Frame, Rgb, BG, GREY, MINT, WHITE};
use std::{
    io::Write,
    process::{Command, Stdio},
};
const SIDES: [(&str, Rgb); 2] = [("iPhone", MINT), ("Omniverse", [132, 199, 255])];
const TITLES: [&str; 4] = ["Daylight", "Overcast", "Olive mat", "Dusk"];
pub(super) fn crop(f: &Frame, p: P, size: [usize; 2]) -> Result<Frame> {
    let [w, h] = size;
    if w > f.width || h > f.height || w == 0 || h == 0 || !p.is_finite() {
        return Err("invalid review detail crop".into());
    }
    let u = (p.x.round_ties_even() as usize)
        .saturating_sub(w / 2)
        .min(f.width - w);
    let v = (p.y.round_ties_even() as usize)
        .saturating_sub(h / 2)
        .min(f.height - h);
    let mut out = Frame::blank(size, [0; 3]);
    for j in 0..h {
        let k = (j + v) * f.width + u;
        out.pixels[j * w..(j + 1) * w].copy_from_slice(&f.pixels[k..k + w]);
    }
    Ok(out)
}
fn detail(f: &Frame, p: P, [w, h]: [usize; 2]) -> Result<Frame> {
    Ok(crop(f, p, [w / 3, h / 3])?.resize([w, h]))
}
fn plate(labels: &Fonts, frames: &[Vec<Frame>; 2], i: usize, title: &str, p: P) -> Result<Frame> {
    let w = frames[0][i].width;
    let mut f = Frame::blank([2 * w + 56, 1344], BG);
    labels.write(
        &mut f,
        (22, 34),
        &format!("{title}   /   30 fps"),
        (30, 1, WHITE),
        false,
    );
    let timing = if i == 40 {
        "STRIKE MARKER".to_owned()
    } else {
        format!("{:+.0} ms", (i as f64 - 40.) * 1000. / 30.)
    };
    labels.write(&mut f, (2 * w + 34, 34), &timing, (24, 2, WHITE), true);
    for (j, (name, color)) in SIDES.into_iter().enumerate() {
        let x = 20 + j * (w + 16);
        labels.write(&mut f, (x, 86), name, (25, 1, color), false);
        labels.write(
            &mut f,
            (x + w, 86),
            if j == 0 {
                "Recording"
            } else {
                "Neutral 7-iron"
            },
            (20, 0, GREY),
            true,
        );
        let image = &frames[j][i];
        f.paste(image, x, 116);
        f.paste(&detail(image, p, [w, 195])?, x, 1088);
    }
    labels.write(
        &mut f,
        (20, 1314),
        "3× ball detail    /    Separate swings aligned at the estimated strike",
        (21, 1, GREY),
        false,
    );
    Ok(f)
}
fn contact(labels: &Fonts, frames: &[Vec<Frame>; 2], title: &str, p: P) -> Result<Frame> {
    let mut f = Frame::blank([1384, 662], BG);
    labels.write(
        &mut f,
        (22, 36),
        &format!("{title}   /   Ball detail"),
        (30, 1, WHITE),
        false,
    );
    for (j, text) in ["−33 ms", "Strike marker", "+33 ms"]
        .into_iter()
        .enumerate()
    {
        let x = 20 + 452 * j;
        labels.write(
            &mut f,
            (x + 220 - text.chars().count() * 6, 97),
            text,
            (23, 1, GREY),
            false,
        );
        for (k, (label, color)) in SIDES.into_iter().enumerate() {
            let y = 124 + k * 257;
            if j == 0 {
                labels.write(&mut f, (x, y - 25), label, (21, 1, color), false)
            }
            f.paste(&detail(&frames[k][39 + j], p, [441, 207])?, x, y)
        }
    }
    labels.write(
        &mut f,
        (20, 626),
        "iPhone above, Omniverse below. The phone marker is an estimate within a 30 fps recording.",
        (22, 0, GREY),
        false,
    );
    Ok(f)
}
pub(super) fn movie(
    out: &Path,
    [w, h]: [usize; 2],
    fps: usize,
    crf: usize,
    produce: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<()> {
    let mut child = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-n",
            "-filter_threads",
            "1",
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgb24",
            "-video_size",
            &format!("{w}x{h}"),
            "-framerate",
            &fps.to_string(),
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            &crf.to_string(),
            "-movflags",
            "+faststart",
        ])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(error)?;
    let mut pipe = child.stdin.take().ok_or("missing encoder input")?;
    let result = produce(&mut pipe);
    drop(pipe);
    let status = child.wait().map_err(error)?;
    result?;
    if !status.success() {
        return Err("comparison encoding failed".into());
    }
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let [root] = args else {
        return Err("matched-pair STUDY".into());
    };
    let root = Path::new(root);
    let labels = Fonts::load()?;
    let mut sheet = Frame::blank([1788, 1432], BG);
    labels.write(
        &mut sheet,
        (24, 42),
        "Range study   /   Strike markers",
        (39, 1, WHITE),
        false,
    );
    labels.write(
        &mut sheet,
        (1762, 42),
        "Four recordings     •     One synthetic swing",
        (26, 0, GREY),
        true,
    );
    for (i, style) in STYLES.into_iter().enumerate() {
        let dir = root.join(style);
        let w = review::width(style)?;
        let report = read(&dir.join("metrics.json"))?;
        let phone = &report["phone"];
        let p = P::new(number(&phone["u"])?, number(&phone["v"])?);
        let cam = camera::Camera {
            size: [w, 960],
            eye: V::ZERO,
            axes: M::IDENTITY,
            focal: 1.,
        };
        let images = [
            measure::decode(&dir.join("Phone.mp4"), cam, 30)?,
            measure::decode(&dir.join("Render.mp4"), cam, 30)?,
        ];
        let path = dir.join("Pair.mp4");
        if path.exists() {
            return Err(format!("{} already exists", path.display()));
        }
        let title = TITLES[i];
        poster(
            &dir.join("Impact.jpg"),
            &contact(&labels, &images, title, p)?,
        )?;
        let x = 24 + (i % 2) * 882;
        let y = 110 + (i / 2) * 667;
        labels.write(&mut sheet, (x, y), title, (32, 1, WHITE), false);
        for (j, (label, color)) in SIDES.into_iter().enumerate() {
            let a = x + j * 436;
            labels.write(&mut sheet, (a + 416, y), label, (24, 1, color), true);
            let scale = (416. / w as f64).min(576. / 960.);
            let img = images[j][40].resize([
                (w as f64 * scale).round() as usize,
                (960. * scale).round() as usize,
            ]);
            sheet.paste(&img, a + (416 - img.width) / 2, y + 34)
        }
        movie(&path, [2 * w + 56, 1344], 30, 16, |pipe| {
            for k in 0_usize..61 {
                let image = plate(&labels, &images, k, title, p)?;
                let n = match k.abs_diff(40) {
                    0 => 18,
                    1 | 2 => 9,
                    _ => 4,
                };
                for _ in 0..n {
                    pipe.write_all(image.pixels.as_flattened()).map_err(error)?
                }
            }
            Ok(())
        })?;
        println!("Composed {style}");
    }
    poster(&root.join("Matched.jpg"), &sheet)
}
#[test]
fn detail_stays_in_the_frame() -> Result<()> {
    let mut f = Frame::blank([20, 10], [0; 3]);
    for (i, p) in f.pixels.iter_mut().enumerate() {
        *p = [(i % 20) as u8, (i / 20) as u8, 0]
    }
    let part = crop(&f, P::new(19., 0.), [6, 4])?;
    assert_eq!(part.pixels[0], [14, 0, 0]);
    assert_eq!(*part.pixels.last().unwrap(), [19, 3, 0]);
    assert!(crop(&f, P::ZERO, [21, 1]).is_err());
    Ok(())
}
