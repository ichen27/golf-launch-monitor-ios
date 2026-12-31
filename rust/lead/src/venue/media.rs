//! RGB review frames. Rasterize graphics and labels locally, with FFmpeg
//! providing the original H.264 and JPEG containers and codecs.
use super::{fs, Path, Result};
use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};
use std::{
    io::{BufReader, Write},
    process::{Command, Stdio},
};
pub type Rgb = [u8; 3];
pub const BG: Rgb = [13, 22, 28];
pub const WHITE: Rgb = [246, 248, 249];
pub const MINT: Rgb = [114, 230, 188];
pub const GREY: Rgb = [185, 199, 204];

#[derive(Clone)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Rgb>,
}

pub fn blend(pixel: &mut Rgb, rgb: Rgb, weight: f64) {
    for (dst, src) in pixel.iter_mut().zip(rgb) {
        *dst = (*dst as f64 * (1. - weight) + src as f64 * weight).round_ties_even() as u8;
    }
}

impl Frame {
    pub fn blank([width, height]: [usize; 2], color: Rgb) -> Self {
        Self {
            width,
            height,
            pixels: vec![color; width * height],
        }
    }
    pub fn read(path: &Path) -> Result<Self> {
        let file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut reader = png::Decoder::new(BufReader::new(file))
            .read_info()
            .map_err(|e| e.to_string())?;
        let info = reader.info();
        if info.bit_depth != png::BitDepth::Eight
            || info.width > 4096
            || info.height > 4096
            || !matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
        {
            return Err("expected an RGB or RGBA render at most 4096 px per side".into());
        }
        let mut frame = Self::blank([info.width as usize, info.height as usize], BG);
        if info.color_type == png::ColorType::Rgb {
            reader
                .next_frame(frame.pixels.as_flattened_mut())
                .map_err(|e| e.to_string())?;
        } else {
            let mut bytes = vec![[0; 4]; frame.pixels.len()];
            reader
                .next_frame(bytes.as_flattened_mut())
                .map_err(|e| e.to_string())?;
            for (p, [r, g, b, _]) in frame.pixels.iter_mut().zip(bytes) {
                *p = [r, g, b];
            }
        }
        Ok(frame)
    }
    pub fn size(&self) -> [usize; 2] {
        [self.width, self.height]
    }
    pub fn save_png(&self, path: &Path) -> Result<()> {
        if self.width.checked_mul(self.height) != Some(self.pixels.len())
            || self.pixels.is_empty()
            || self.width > u32::MAX as usize
            || self.height > u32::MAX as usize
        {
            return Err("invalid RGB dimensions".into());
        }
        let mut encoder = png::Encoder::new(
            fs::File::create(path).map_err(|e| e.to_string())?,
            self.width as u32,
            self.height as u32,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut out = encoder.write_header().map_err(|e| e.to_string())?;
        out.write_image_data(self.pixels.as_flattened())
            .map_err(|e| e.to_string())?;
        out.finish().map_err(|e| e.to_string())
    }
    pub fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: Rgb) {
        for row in self.pixels.chunks_exact_mut(self.width).skip(y).take(h) {
            let end = x.saturating_add(w).min(self.width);
            if x < end {
                row[x..end].fill(color);
            }
        }
    }
    pub fn paste(&mut self, image: &Self, x: usize, y: usize) {
        for (src, dst) in image
            .pixels
            .chunks_exact(image.width)
            .zip(self.pixels.chunks_exact_mut(self.width).skip(y))
        {
            let n = image.width.min(self.width.saturating_sub(x));
            if n > 0 {
                dst[x..x + n].copy_from_slice(&src[..n]);
            }
        }
    }
    pub fn resize(&self, [w, h]: [usize; 2]) -> Self {
        fn weights(from: usize, to: usize) -> Vec<Vec<(usize, f64)>> {
            let ratio = from as f64 / to as f64;
            let s = ratio.max(1.);
            (0..to)
                .map(|i| {
                    let c = (i as f64 + 0.5) * ratio - 0.5;
                    let mut ws = Vec::new();
                    let mut sum = 0.;
                    for j in
                        (c - 3. * s).ceil() as usize..=((c + 3. * s).floor() as usize).min(from - 1)
                    {
                        let z = (j as f64 - c) / s * std::f64::consts::PI;
                        let v = if z == 0. {
                            1.
                        } else {
                            z.sin() * (z / 3.).sin() * 3. / (z * z)
                        };
                        ws.push((j, v));
                        sum += v;
                    }
                    for (_, a) in &mut ws {
                        *a /= sum;
                    }
                    ws
                })
                .collect()
        }
        let filter = |pixels: &[Rgb], stride: usize, ws: &[(usize, f64)]| {
            let mut s = [0.; 3];
            for &(i, w) in ws {
                let p = pixels[i * stride];
                for k in 0..3 {
                    s[k] += p[k] as f64 * w;
                }
            }
            s.map(|v| v.round() as u8)
        };
        let (xws, yws) = (weights(self.width, w), weights(self.height, h));
        let mut tmp = Self::blank([w, self.height], BG);
        for (src, dst) in self
            .pixels
            .chunks_exact(self.width)
            .zip(tmp.pixels.chunks_exact_mut(w))
        {
            for (p, ws) in dst.iter_mut().zip(&xws) {
                *p = filter(src, 1, ws);
            }
        }
        let mut out = Self::blank([w, h], BG);
        for (dst, ws) in out.pixels.chunks_exact_mut(w).zip(yws) {
            for (x, p) in dst.iter_mut().enumerate() {
                *p = filter(&tmp.pixels[x..], w, &ws);
            }
        }
        out
    }
}

pub struct Fonts([FontVec; 3]);
impl Fonts {
    pub fn width(&self, text: &str, size: u32, weight: usize) -> usize {
        let font = &self.0[weight];
        let scale = font.as_scaled(PxScale::from(
            size as f32 * font.height_unscaled() / font.units_per_em().unwrap_or(1000.),
        ));
        text.chars()
            .map(|ch| scale.h_advance(font.glyph_id(ch)))
            .sum::<f32>()
            .round() as usize
    }
    pub fn load() -> Result<Self> {
        let load = |index: u32| {
            let bold = index != 5;
            let options = [
                ("/System/Library/Fonts/Avenir Next.ttc", index),
                (
                    if bold {
                        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"
                    } else {
                        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
                    },
                    0,
                ),
                (
                    if bold {
                        "C:/Windows/Fonts/arialbd.ttf"
                    } else {
                        "C:/Windows/Fonts/arial.ttf"
                    },
                    0,
                ),
            ];
            options
                .into_iter()
                .find_map(|(p, i)| FontVec::try_from_vec_and_index(fs::read(p).ok()?, i).ok())
                .ok_or("review labels need Avenir Next, DejaVu Sans or Arial")
        };
        Ok(Self([load(5)?, load(2)?, load(0)?]))
    }
    pub fn write(
        &self,
        f: &mut Frame,
        origin: (usize, usize),
        text: &str,
        style: (u32, usize, Rgb),
        right: bool,
    ) {
        let (size, weight, color) = style;
        let font = &self.0[weight];
        let px = size as f32 * font.height_unscaled() / font.units_per_em().unwrap_or(1000.);
        let scale = font.as_scaled(PxScale::from(px));
        let mut x = origin.0 as f32;
        let y = origin.1 as f32 + (scale.ascent() + scale.descent()) * 0.5;
        if right {
            x -= text
                .chars()
                .map(|ch| scale.h_advance(font.glyph_id(ch)))
                .sum::<f32>();
        }
        for c in text.chars() {
            let id = font.glyph_id(c);
            let g = id.with_scale_and_position(px, point(x, y));
            if let Some(outline) = font.outline_glyph(g) {
                let start = outline.px_bounds().min;
                outline.draw(|u, v, a| {
                    let x = start.x as i32 + u as i32;
                    let y = start.y as i32 + v as i32;
                    if x >= 0 && y >= 0 && x < f.width as i32 && y < f.height as i32 {
                        blend(
                            &mut f.pixels[y as usize * f.width + x as usize],
                            color,
                            a as f64,
                        );
                    }
                });
            }
            x += scale.h_advance(id);
        }
    }
}

fn pipe(
    path: &Path,
    size: [usize; 2],
    still: bool,
    write: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<()> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-v",
        "error",
        "-nostdin",
        "-y",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        &format!("{}x{}", size[0], size[1]),
        "-r",
        "30",
        "-i",
        "pipe:0",
        "-an",
        "-threads",
        "2",
        "-filter_threads",
        "1",
    ]);
    if still {
        cmd.args(["-frames:v", "1", "-pix_fmt", "yuvj444p", "-q:v", "2"]);
    } else {
        cmd.args([
            "-c:v",
            "libx264",
            "-crf",
            "15",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ]);
    }
    let mut process = cmd
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let result = write(&mut process.stdin.take().ok_or("missing encoder pipe")?);
    let status = process.wait().map_err(|e| e.to_string())?;
    result?;
    if !status.success() {
        return Err(format!("FFmpeg failed writing {}", path.display()));
    }
    Ok(())
}
pub fn poster(path: &Path, frame: &Frame) -> Result<()> {
    pipe(path, frame.size(), true, |sink| {
        sink.write_all(frame.pixels.as_flattened())
            .map_err(|e| e.to_string())
    })
}
pub fn video(
    path: &Path,
    size: [usize; 2],
    frames: impl IntoIterator<Item = Result<Frame>>,
) -> Result<()> {
    pipe(path, size, false, |sink| {
        let mut first = true;
        for item in frames {
            let frame = item?;
            if frame.size() != size {
                return Err("unexpected frame dimensions".into());
            }
            if first {
                poster(&path.with_extension("jpg"), &frame)?;
                first = false;
            }
            sink.write_all(frame.pixels.as_flattened())
                .map_err(|e| e.to_string())?;
        }
        if first {
            return Err("empty video source".into());
        }
        Ok(())
    })
}
