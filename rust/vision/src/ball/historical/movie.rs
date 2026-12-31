//! RGB panels shared by the historical side view and the four-mount reel.
use super::*;
use lead::venue::media::{Fonts, Frame as Picture, Rgb};
use std::{
    io::Write,
    process::{Command, Stdio},
};

pub(super) const BG: Rgb = [11, 25, 30];
pub(super) const PANEL: Rgb = [20, 41, 48];
pub(super) const MINT: Rgb = [115, 241, 194];
pub(super) const MUTED: Rgb = [164, 187, 194];
pub(super) const GOLD: Rgb = [255, 203, 117];
pub(super) const WHITE: Rgb = [244, 247, 246];

pub(super) struct Page<'a> {
    pub image: Picture,
    fonts: &'a Fonts,
}
impl<'a> Page<'a> {
    pub fn new(size: [usize; 2], fonts: &'a Fonts) -> Self {
        Self {
            image: Picture::blank(size, BG),
            fonts,
        }
    }
    pub fn text(&mut self, x: usize, y: usize, value: &str, size: u32, color: Rgb, bold: bool) {
        self.fonts.write(
            &mut self.image,
            (x, y),
            value,
            (size, usize::from(bold), color),
            false,
        );
    }
    pub fn panel(&mut self, [x, y, w, h]: [usize; 4], r: usize, fill: Rgb) {
        for i in 0..h {
            let dy = r.saturating_sub(i.min(h - 1 - i)) as f64;
            let edge = (r as f64 - ((r * r) as f64 - dy * dy).sqrt()).round() as usize;
            self.image.rect(x + edge, y + i, w - 2 * edge, 1, fill);
        }
    }
    pub fn paste(&mut self, x: usize, y: usize, w: usize, h: usize, pixels: &[u8]) -> Result<()> {
        if pixels.len() != w * h * 3 || x + w > self.image.width || y + h > self.image.height {
            return Err("invalid review frame".into());
        }
        for (j, row) in pixels.chunks_exact(w * 3).enumerate() {
            let start = (y + j) * self.image.width + x;
            self.image.pixels[start..start + w].copy_from_slice(row.as_chunks::<3>().0);
        }
        Ok(())
    }
    pub fn ring(&mut self, x: f64, y: f64, r: f64, weight: f64, color: Rgb) {
        let line = (r - weight).max(0.);
        let w = self.image.width;
        let h = self.image.height;
        for j in (y - r).max(0.) as usize..=((y + r) as usize).min(h - 1) {
            for i in (x - r).max(0.) as usize..=((x + r) as usize).min(w - 1) {
                let d = (i as f64 - x).powi(2) + (j as f64 - y).powi(2);
                if d >= line * line && d <= r * r {
                    self.image.pixels[j * w + i] = color;
                }
            }
        }
    }
    pub fn path(&mut self, samples: &[[f64; 4]], r: f64, color: Rgb) {
        for pair in samples.windows(2) {
            let [_, x, y, _] = pair[0];
            let [_, u, v, _] = pair[1];
            let steps = (u - x).hypot(v - y).ceil().clamp(1., 2048.) as usize;
            for i in 0..=steps {
                let f = i as f64 / steps as f64;
                self.ring(46. + x + f * (u - x), 161. + y + f * (v - y), r, r, color);
            }
        }
    }
}
pub(super) enum Mode {
    Grid,
    Rear,
}
pub(super) fn encode(
    out: &Path,
    mode: Mode,
    draw: impl FnOnce(&mut dyn Write, &Fonts) -> Result<()>,
) -> Result<()> {
    let fonts = Fonts::load()?;
    let (size, hz, preset, quality) = match mode {
        Mode::Grid => ("1920x1200", "6", "fast", "21"),
        Mode::Rear => ("1600x960", "30", "veryfast", "17"),
    };
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-v", "error", "-n", "-threads", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", size,
        "-r", hz, "-i", "pipe:0",
    ]);
    if matches!(mode, Mode::Grid) {
        cmd.args(["-vf", "fps=30"]);
    }
    let mut child = cmd
        .args([
            "-c:v",
            "libx264",
            "-threads",
            "1",
            "-preset",
            preset,
            "-crf",
            quality,
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()?;
    let result = draw(
        &mut child.stdin.take().ok_or("missing FFmpeg input")?,
        &fonts,
    );
    let status = child.wait()?;
    result?;
    if !status.success() {
        return Err("video encoding failed".into());
    }
    Ok(())
}

pub fn multiview(root: &Path, out: &Path) -> Result<()> {
    let scores = read(&root.join("grid.json"))?;
    let scores = scores.as_array().ok_or("missing grid scores")?;
    let lookup = scores
        .iter()
        .map(|v| Ok((v["clip"].as_str().ok_or("missing clip")?, v)))
        .collect::<Result<std::collections::BTreeMap<_, _>>>()?;
    if lookup.len() != scores.len() {
        return Err("duplicate camera result".into());
    }
    encode(out, Mode::Grid, |sink, fonts| {
        for (number, index) in [0, 1, 2, 3, 4, 5, 18].into_iter().enumerate() {
            let mut panels = Vec::new();
            for (h, a) in [(10, 0), (10, 45), (90, 0), (90, 45)] {
                let (name, clip) = grid_clip(root, index, h, a)?;
                let row = lookup.get(name.as_str()).ok_or("missing grid score")?;
                let points: Vec<[f64; 4]> = serde_json::from_value(row["tracks"].clone())?;
                panels.push((clip, *row, points));
            }
            let info = &panels[0].0.info;
            let title = format!("{}    ·    {}", room(info)?, club(info)?);
            let [speed, angle, direction] = reference(info)?;
            let detail = if miss(info)? {
                "Practice swing".to_string()
            } else {
                format!(
                    "{speed:.1} mph    /    {angle:.1}° launch    /    {direction:+.1}° direction"
                )
            };
            let count = panels.iter().map(|p| p.0.frames.len()).min().unwrap_or(0);
            for i in 0..count {
                let mut page = Page::new([1920, 1200], fonts);
                page.text(27, 30, "SWINGSCOPE     /     SIMULATION", 23, MINT, true);
                page.text(480, 30, &title, 26, WHITE, true);
                page.text(970, 30, &detail, 25, WHITE, false);
                let ms = (i as f64 + offset(info)?) * 1000. / 240.;
                page.text(1740, 30, &format!("{ms:+.1} ms"), 27, GOLD, true);
                for (j, (clip, row, points)) in panels.iter().enumerate() {
                    let (x, y) = (960 * (j % 2), 60 + 540 * (j / 2));
                    page.paste(x, y, 960, 540, &clip.frames[i])?;
                    page.panel([x + 16, y + 16, 314, 49], 8, BG);
                    let direction = if row["angle"] == 0 {
                        "Behind"
                    } else {
                        "45° offset"
                    };
                    page.text(
                        x + 32,
                        y + 40,
                        &format!("{} cm     /     {direction}", row["cm"]),
                        24,
                        WHITE,
                        true,
                    );
                    for &[k, u, v, d] in points {
                        if k <= i as f64 {
                            let r = if k == i as f64 { d / 2. + 6. } else { 3. };
                            page.ring(x as f64 + u, y as f64 + v, r, 3., GOLD);
                        }
                    }
                    if i + 1 == count {
                        let estimate: Option<[f64; 4]> =
                            serde_json::from_value(row["estimate"].clone())?;
                        let msg = estimate.map_or_else(
                            || "No reading".to_string(),
                            |[s, a, d, _]| format!("{s:.1} mph   /   {a:.1}°   /   {d:+.1}°"),
                        );
                        page.panel([x + 16, y + 469, 426, 55], 8, BG);
                        let color = if passed(row, "estimate")? { MINT } else { GOLD };
                        page.text(x + 32, y + 496, &msg, 25, color, true);
                    }
                }
                page.text(
                    26,
                    1170,
                    "40× slower     /     240 fps capture",
                    23,
                    MUTED,
                    false,
                );
                page.text(553,1170,"Gold circles show tracked centers. Final estimates show speed, launch and direction.",23,WHITE,false);
                page.text(1810, 1170, &format!("{} / 7", number + 1), 24, MINT, true);
                for _ in 0..if i + 1 == count { 8 } else { 1 } {
                    sink.write_all(page.image.pixels.as_flattened())?;
                }
            }
        }
        Ok(())
    })
}

#[test]
#[ignore = "local FFmpeg, ffprobe and review fonts"]
fn synchronized_four_views() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::create_dir(root.join("grid"))?;
    let mut rows = Vec::new();
    // Distinct gray levels let the decoded montage verify panel placement.
    for (h, a, luma) in [(10, 0, 30), (10, 45, 75), (90, 0, 135), (90, 45, 200)] {
        let source = format!("color=c=0x{luma:02x}{luma:02x}{luma:02x}:s=960x540");
        let packet = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &source,
                "-frames:v",
                "1",
                "-c:v",
                "mjpeg",
                "-threads",
                "1",
                "-f",
                "image2pipe",
                "pipe:1",
            ])
            .output()?;
        assert!(packet.status.success());
        for i in [0, 1, 2, 3, 4, 5, 18] {
            let name = format!("{i:04}-{h:02}-{a:02}.npz");
            let miss = i == 18;
            let actual = [120., 10., 1., 6.75];
            Clip{
              info:json!({"format":"bgr","seed":902000+i,"cm":h,"angle":a,"empirical":false,"miss":miss,"inside":i%2==0,"club":"Fixture","shot":[120.,10.,1.,3200.,2.],"start":-7,"offset":0.25}),
              frames:vec![packet.stdout.clone()],
              truth:vec![[0.;5]],
            }.write(&root.join("grid").join(&name))?;
            rows.push(json!({"clip":name,"cm":h,"angle":a,"tracks":[[0,357.,182.,14.]],"miss":miss,"estimate":(!miss).then_some(actual),"actual":actual}));
        }
    }
    fs::write(root.join("grid.json"), serde_json::to_vec(&rows)?)?;
    let out = root.join("views.mp4");
    multiview(root, &out)?;
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,nb_frames,avg_frame_rate",
            "-of",
            "json",
        ])
        .arg(&out)
        .output()?;
    assert!(probe.status.success());
    let metadata: Value = serde_json::from_slice(&probe.stdout)?;
    let stream = &metadata["streams"][0];
    assert_eq!(stream["width"], 1920);
    assert_eq!(stream["height"], 1200);
    assert_eq!(stream["nb_frames"], "280");
    assert_eq!(stream["avg_frame_rate"], "30/1");
    let sample = Command::new("ffmpeg")
        .args(["-v", "error", "-threads", "1", "-i"])
        .arg(&out)
        .args([
            "-frames:v",
            "1",
            "-pix_fmt",
            "rgb24",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()?;
    assert!(sample.status.success());
    assert_eq!(sample.stdout.len(), 1920 * 1200 * 3);
    for (x, y, gray) in [
        (480, 330, 30),
        (1440, 330, 75),
        (480, 870, 135),
        (1440, 870, 200),
    ] {
        let offset = (y * 1920 + x) * 3;
        assert!(sample.stdout[offset..offset + 3]
            .iter()
            .all(|v| v.abs_diff(gray) < 6));
    }
    Ok(())
}
