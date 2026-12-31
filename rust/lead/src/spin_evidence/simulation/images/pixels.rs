use super::{err, Result};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use zune_core::{colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;
pub(super) fn blur(pixels: &mut [[u8; 4]], width: usize, sigma: f64) {
    for c in 0..3 {
        let plane = pixels.iter().map(|p| p[c]).collect::<Vec<_>>();
        let filtered = crate::venue::flight_study::optics::blur(&plane, width, sigma);
        for (p, x) in pixels.iter_mut().zip(filtered) {
            p[c] = x;
        }
    }
}
pub(super) fn encode(bytes: &[u8], w: usize, h: usize, quality: u8) -> Result<Vec<u8>> {
    let mut out = vec![];
    let mut encoder = Encoder::new(&mut out, quality);
    encoder.set_sampling_factor(SamplingFactor::F_2_2);
    encoder
        .encode(
            bytes,
            w.try_into().map_err(err)?,
            h.try_into().map_err(err)?,
            ColorType::Rgb,
        )
        .map_err(err)?;
    Ok(out)
}
pub fn decode(packet: &[u8]) -> Result<(Vec<u8>, usize, usize)> {
    let options = DecoderOptions::default()
        .set_max_width(8192)
        .set_max_height(8192)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(std::io::Cursor::new(packet), options);
    decoder.decode_headers().map_err(err)?;
    let (w, h) = decoder.dimensions().ok_or("missing JPEG dimensions")?;
    let bytes = decoder.decode().map_err(err)?;
    if bytes.len() != w * h * 3 {
        return Err("expected RGB image".into());
    }
    Ok((bytes, w, h))
}
/// Pixel-centered linear resampling. The private empty plate is always a
/// complete 16:9 image, independent of the size of the rolling-shutter crop.
pub fn resize(rgb: &[u8], w: usize, h: usize, width: usize, height: usize) -> Result<Vec<u8>> {
    if [w, h, width, height]
        .into_iter()
        .any(|n| !(1..=8192).contains(&n))
        || rgb.len() != w * h * 3
    {
        return Err("bad source or destination size".into());
    }
    if (w, h) == (width, height) {
        return Ok(rgb.to_vec());
    }
    let offsets = |n: usize, out: usize| {
        (0..out)
            .map(|x| {
                let f =
                    (((x as f64 + 0.5) * n as f64 / out as f64) - 0.5).clamp(0., (n - 1) as f64);
                let i = f as usize;
                (
                    i,
                    (i + 1).min(n - 1),
                    (f.fract() * 2048.).round_ties_even() as u32,
                )
            })
            .collect::<Vec<_>>()
    };
    let mut bytes = Vec::with_capacity(3 * width * height);
    let columns = offsets(w, width);
    for (i, j, v) in offsets(h, height) {
        for &(a, b, u) in &columns {
            for c in 0..3 {
                let line = |r: usize| {
                    (2048 - u) * rgb[3 * (r * w + a) + c] as u32
                        + u * rgb[3 * (r * w + b) + c] as u32
                };
                let s = if w == 2 * width && h == 2 * height {
                    (line(i) + line(j) + 2048) >> 12
                } else {
                    ((((line(i) >> 4) * (2048 - v)) >> 16) + (((line(j) >> 4) * v) >> 16) + 2) >> 2
                };
                bytes.push(s as u8);
            }
        }
    }
    Ok(bytes)
}
