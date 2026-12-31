//! Archived portrait windows and native model interchange. These helpers do
//! not select new models or add these synthetic windows to an active dataset.
use serde_json::Value;
use std::{
    fs,
    io::{BufReader, Read},
    path::Path,
};
use zune_core::{colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;

type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
const MAGIC: &[u8; 8] = b"DTPS0001";
const COUNT: usize = 16 * 192 * 464;

pub fn read_window(path: &Path) -> Result<(Value, Vec<u8>)> {
    let meta = serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)?;
    Ok((meta, frames_from(&path.with_extension("jpg"))?))
}
pub fn frames_from(path: &Path) -> Result<Vec<u8>> {
    use std::io::BufRead;
    let mut file = BufReader::new(fs::File::open(path).map_err(err)?);
    if file
        .fill_buf()
        .map_err(err)?
        .starts_with(b"\x89PNG\r\n\x1a\n")
    {
        let mut decoder = png::Decoder::new(file);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(err)?;
        if reader.info().size() != (464, 16 * 192) {
            return Err("incomplete camera burst".into());
        }
        let mut bytes = vec![0; reader.output_buffer_size().ok_or("PNG size overflow")?];
        let frame = reader.next_frame(&mut bytes).map_err(err)?;
        let stride = frame.color_type.samples();
        let decoded = bytes[..frame.buffer_size()]
            .chunks_exact(stride)
            .map(|pixel| match pixel {
                &[r, g, b, ..] => {
                    ((u32::from(r) * 9797 + u32::from(g) * 19234 + u32::from(b) * 3737) >> 15) as u8
                }
                _ => pixel[0],
            })
            .collect::<Vec<_>>();
        if decoded.len() != COUNT {
            return Err("incomplete grayscale stack".into());
        }
        return Ok(decoded);
    }
    let options = DecoderOptions::default()
        .set_max_width(464)
        .set_max_height(16 * 192)
        .jpeg_set_out_colorspace(ColorSpace::Luma);
    let mut decoder = JpegDecoder::new_with_options(file, options);
    decoder.decode_headers().map_err(err)?;
    if decoder.dimensions() != Some((464, 16 * 192)) {
        return Err("incomplete camera burst".into());
    }
    let frames = decoder.decode().map_err(err)?;
    if frames.len() != COUNT {
        return Err("expected grayscale frames".into());
    }
    Ok(frames)
}

/// The published 33-club matrix, in its original order. Columns are nominal
/// loft in degrees, speed in mph, length in metres and mass in kilograms.
pub fn clubs() -> Vec<(String, [f64; 4])> {
    let mut result = vec![("Driver".into(), [10.5, 106., 1.135, 0.203])];
    for (i, loft) in [2, 3, 4, 5, 7, 9]
        .into_iter()
        .zip([13., 15., 17., 19., 22., 25.])
    {
        let n = i as f64;
        result.push((
            format!("{i}W"),
            [loft, 103. - 1.7 * n, 1.13 - 0.012 * n, 0.207 + 0.003 * n],
        ));
    }
    for i in 2..=7 {
        let n = i as f64;
        result.push((
            format!("{i}H"),
            [
                12. + 3. * n,
                98. - 2. * n,
                1.065 - 0.012 * n,
                0.225 + 0.004 * n,
            ],
        ));
    }
    for (i, loft) in (2..=9).zip([17., 20., 23., 26., 30., 34., 38., 42.]) {
        let n = i as f64;
        result.push((
            format!("{i}i"),
            [loft, 99. - 2.5 * n, 1.008 - 0.013 * n, 0.217 + 0.007 * n],
        ));
    }
    for loft in (44..=64).step_by(2) {
        let label = match loft {
            46 => "PW".into(),
            50 => "GW".into(),
            56 => "SW".into(),
            60 => "LW".into(),
            _ => format!("{loft}°"),
        };
        let l = loft as f64;
        result.push((label, [l, 80. - 0.42 * (l - 44.), 0.884, 0.291]));
    }
    result.push(("Putter".into(), [3., 9., 0.86, 0.35]));
    result
}

pub fn validate_models(models: &Path) -> Result<()> {
    for name in [
        "PortraitSetup",
        "PortraitDense",
        "PortraitPrecision",
        "PortraitSolver",
    ] {
        let path = models.join(format!("{name}.bin"));
        if !fs::metadata(&path).is_ok_and(|f| f.is_file() && f.len() > 0) {
            return Err(format!("missing asset {}", path.display()));
        }
    }
    let mut header = [0; 8];
    fs::File::open(models.join("PortraitSolver.bin"))
        .map_err(err)?
        .read_exact(&mut header)
        .map_err(err)?;
    if &header != MAGIC {
        return Err("expected a trail-arm solver".into());
    }
    Ok(())
}
pub mod export;
#[cfg(unix)]
pub mod native;
pub mod optical;
#[cfg(test)]
pub(crate) fn archive_root() -> Result<std::path::PathBuf> {
    use std::path::PathBuf;
    if let Some(root) = std::env::var_os("LEAD_PORTRAIT") {
        return Ok(PathBuf::from(root));
    }
    let session = PathBuf::from(std::env::var_os("LEAD_SPIN_SESSION").ok_or("set LEAD_PORTRAIT")?);
    Ok(session.with_file_name("dimple-portrait-v4-1215"))
}
pub mod history;
pub mod matrix;
mod regression;
pub mod residual;
pub mod score;
pub mod stations;
#[cfg(test)]
mod tests;
pub mod training;
pub mod views;
