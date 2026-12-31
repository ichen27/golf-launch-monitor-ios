//! Typography for the paired plates. Labels are outside the recorded pixels.
use crate::Result;
use ab_glyph::{point, Font, FontArc, ScaleFont};
use image::{Rgb, RgbImage};
use std::{fs, path::Path};
pub(super) const PAPER: [u8; 3] = [244, 245, 238];
pub(super) const LIGHT: [u8; 3] = [182, 200, 194];
pub(super) const MINT: [u8; 3] = [156, 222, 179];
pub(super) const WARM: [u8; 3] = [255, 191, 131];
pub(super) const INK: [u8; 3] = [16, 36, 35];
pub(super) struct Fonts([FontArc; 2]);
impl Fonts {
    pub fn load() -> Result<Self> {
        let face = |bold: bool| -> Result<FontArc> {
            let names = if bold {
                ["Arial Bold.ttf", "DejaVuSans-Bold.ttf"]
            } else {
                ["Arial.ttf", "DejaVuSans.ttf"]
            };
            let extra = std::env::var("DIMPLE_FONT_DIR").unwrap_or_default();
            for folder in [
                extra.as_str(),
                "/System/Library/Fonts/Supplemental",
                "/usr/share/fonts/truetype/dejavu",
                "/usr/share/fonts/dejavu",
                "C:/Windows/Fonts",
            ] {
                for name in names {
                    let file = Path::new(folder).join(name);
                    if file.is_file() {
                        return Ok(FontArc::try_from_vec(fs::read(file)?)?);
                    }
                }
            }
            Err("Install Arial or DejaVu Sans regular and bold or set DIMPLE_FONT_DIR".into())
        };
        Ok(Self([face(false)?, face(true)?]))
    }
    pub fn draw(
        &self,
        img: &mut RgbImage,
        s: &str,
        [x, y]: [i32; 2],
        size: i32,
        align: f32,
        rgb: [u8; 3],
    ) {
        let face = &self.0[usize::from(size < 0)];
        let height = size.unsigned_abs() as f32;
        let f = face.as_scaled(
            height * face.height_unscaled() / face.units_per_em().unwrap_or(face.height_unscaled()),
        );
        let mut width = 0.;
        let mut previous = None;
        let mut glyphs = vec![];
        for c in s.chars() {
            let mut glyph = f.scaled_glyph(c);
            if let Some(before) = previous {
                width += f.kern(before, glyph.id);
            }
            previous = Some(glyph.id);
            glyph.position = point(width, y as f32 + 0.5 * (f.ascent() + f.descent()));
            width += f.h_advance(glyph.id);
            glyphs.push(glyph);
        }
        for mut glyph in glyphs {
            glyph.position.x += x as f32 - align * width;
            if let Some(outline) = f.outline_glyph(glyph) {
                let b = outline.px_bounds().min;
                outline.draw(|u, v, a| {
                    let x = b.x as i32 + u as i32;
                    let y = b.y as i32 + v as i32;
                    if let Some(pixel) = img.get_pixel_mut_checked(x as u32, y as u32) {
                        let old = pixel.0;
                        *pixel = Rgb(std::array::from_fn(|i| {
                            (old[i] as f32 * (1. - a) + rgb[i] as f32 * a).round() as u8
                        }));
                    }
                })
            }
        }
    }
}
