//! Exposure comparison at identical simulated times. Truth centers both
//! views to show blur, so the video is unsuitable as a tracking input.
use super::{decode, err, resize, Path, Renderer, Request, Result};
use crate::venue::media::{Fonts, Frame as Picture};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn patch(rgb: &[u8], w: usize, h: usize, x: f64, y: f64) -> Result<Vec<u8>> {
    if w == 0
        || h == 0
        || w.checked_mul(h).and_then(|n| n.checked_mul(3)) != Some(rgb.len())
        || !x.is_finite()
        || !y.is_finite()
    {
        return Err("invalid image or crop center".into());
    }
    let at = |v: f64, extent: usize| {
        let t = v.clamp(0., (extent - 1) as f64);
        let a = t as usize;
        (a, (a + 1).min(extent - 1), t.fract())
    };
    let mut result = Vec::with_capacity(160 * 90 * 3);
    for j in 0..90 {
        let (a, b, dy) = at(y - 44.5 + j as f64, h);
        for i in 0..160 {
            let (l, r, dx) = at(x - 79.5 + i as f64, w);
            for c in 0..3 {
                let row = |k: usize| {
                    rgb[(k * w + l) * 3 + c] as f64 * (1. - dx)
                        + rgb[(k * w + r) * 3 + c] as f64 * dx
                };
                result.push((row(a) * (1. - dy) + row(b) * dy).round() as u8);
            }
        }
    }
    Ok(result)
}

/// Reproduce the historical exposure figure without selecting new shots.
pub fn compare(root: &Path) -> Result<()> {
    let renderer = Renderer::new(960, 540, true)?;
    let exposures = [0.5, 4.038];
    let mut views = Vec::new();
    for ms in exposures {
        let mut req = Request::new(6400097, true);
        req.exposure = Some(ms / 1000.);
        views.push(req.render(&renderer)?);
    }
    let count = views.iter().map(|v| v.frames.len()).min().unwrap_or(0);
    if count <= 10 {
        return Err("comparison lacks the reference frame".into());
    }
    let fonts = Fonts::load().map_err(err)?;
    let mut child = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "1280x496",
            "-r",
            "4",
            "-i",
            "pipe:0",
            "-vcodec",
            "libx264",
            "-threads",
            "1",
            "-crf",
            "16",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(root.join("exposure.mp4"))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let encode = (|| -> Result<()> {
        let mut pipe = child.stdin.take().ok_or("no video input")?;
        for j in 0..count {
            let mut picture = Picture::blank([1280, 496], [12, 26, 32]);
            for (i, clip) in views.iter().enumerate() {
                let [x, y, _, _, t] = clip.truth[j];
                if (t - views[0].truth[j][4]).abs() > 1e-9 {
                    return Err("unmatched simulation times".into());
                }
                let (rgb, w, h) = decode(&clip.frames[j])?;
                let data = resize(&patch(&rgb, w, h, x, y)?, 160, 90, 640, 360)?;
                let offset = 640 * i;
                for (k, row) in data.as_chunks::<{ 640 * 3 }>().0.iter().enumerate() {
                    let p = (k + 76) * 1280 + offset;
                    picture.pixels[p..p + 640].copy_from_slice(row.as_chunks::<3>().0);
                }
                fonts.write(
                    &mut picture,
                    (offset + 24, 38),
                    &format!("{} ms exposure", exposures[i]),
                    (29, 1, [190, 239, 143]),
                    false,
                );
                fonts.write(
                    &mut picture,
                    (offset + 24, 467),
                    &format!(
                        "Simulated orange foam   /   240 fps   /   {:+.1} ms",
                        t * 1000.
                    ),
                    (19, 0, [230, 233, 240]),
                    false,
                );
            }
            if j == 10 {
                picture.save_png(&root.join("exposure.png")).map_err(err)?;
            }
            pipe.write_all(picture.pixels.as_flattened()).map_err(err)?;
        }
        Ok(())
    })();
    let status = child.wait().map_err(err)?;
    encode?;
    if !status.success() {
        return Err("failed to encode exposure comparison".into());
    }
    Ok(())
}

#[test]
fn centered_crop_interpolates_and_repeats_borders() -> Result<()> {
    let pixels = [0, 4, 80, 10, 24, 60, 20, 44, 40, 30, 64, 20];
    let crop = patch(&pixels, 2, 2, 0., 0.)?;
    assert_eq!(&crop[..3], &pixels[..3]);
    let c = (160 * 45 + 80) * 3;
    assert_eq!(&crop[c..c + 3], &[15, 34, 50]);
    assert_eq!(&crop[crop.len() - 3..], &pixels[9..]);
    Ok(())
}
#[test]
#[ignore = "macOS OpenGL and local FFmpeg"]
fn exposure_demo() -> Result<()> {
    let dst = tempfile::tempdir().map_err(err)?;
    compare(dst.path())?;
    let image = Picture::read(&dst.path().join("exposure.png")).map_err(err)?;
    assert_eq!(image.size(), [1280, 496]);
    assert!(
        std::fs::metadata(dst.path().join("exposure.mp4"))
            .map_err(err)?
            .len()
            > 10000
    );
    assert!((76..436).any(|y| {
        let i = 1280 * y;
        image.pixels[i..i + 640] != image.pixels[i + 640..i + 1280]
    }));
    Ok(())
}
