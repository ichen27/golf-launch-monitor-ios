//! Peak-limited RGBE dome. Keep the horizon fixed and let the distant
//! light cast the single hard shadow in the historical camera study.
use super::*;
use std::io::{BufRead, BufReader, BufWriter, Write};

fn radiance(mut source: impl BufRead, mut target: impl Write) -> Result<()> {
    let invalid = "expected a floating point 2:1 Radiance panorama";
    let mut line = String::new();
    let mut format = false;
    for _ in 0..128 {
        line.clear();
        if source.read_line(&mut line).map_err(error)? == 0 {
            return Err(invalid.into());
        }
        if line.trim().is_empty() {
            break;
        }
        format |= line.trim() == "FORMAT=32-bit_rle_rgbe";
    }
    line.clear();
    source.read_line(&mut line).map_err(error)?;
    let parts: Vec<_> = line.split_whitespace().collect();
    let ["-Y", h, "+X", w] = parts.as_slice() else {
        return Err(invalid.into());
    };
    let h = h.parse::<usize>().map_err(error)?;
    let w = w.parse::<usize>().map_err(error)?;
    if !format || !(8..32768).contains(&w) || h.checked_mul(2) != Some(w) {
        return Err(invalid.into());
    }
    writeln!(
        target,
        "#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {h} +X {w}"
    )
    .map_err(error)?;
    let mut row = vec![0; 4 * w];
    for _ in 0..h {
        let mut header = [0; 4];
        source.read_exact(&mut header).map_err(error)?;
        if header != [2, 2, (w >> 8) as u8, w as u8] {
            return Err("expected scanline RGBE".into());
        }
        for channel in row.chunks_exact_mut(w) {
            let mut pos = 0;
            while pos < w {
                let mut count = [0];
                source.read_exact(&mut count).map_err(error)?;
                let n = count[0] as usize;
                let run = n > 128;
                let n = if run { n - 128 } else { n };
                if n == 0 || pos + n > w {
                    return Err("malformed RGBE run".into());
                }
                let data = &mut channel[pos..pos + n];
                if run {
                    source.read_exact(&mut count).map_err(error)?;
                    data.fill(count[0]);
                } else {
                    source.read_exact(data).map_err(error)?;
                }
                pos += n;
            }
        }
        for i in 0..w {
            let peak = row[i].max(row[w + i]).max(row[2 * w + i]);
            let e = row[3 * w + i];
            if (peak as f64) * 2f64.powi(e as i32 - 136) > 4. {
                for j in [i, w + i, 2 * w + i] {
                    row[j] = ((row[j] as u16 * 128) / peak as u16) as u8
                }
                row[3 * w + i] = 131;
            }
        }
        target.write_all(&header).map_err(error)?;
        for channel in row.chunks_exact(w) {
            for part in channel.chunks(128) {
                target
                    .write_all(&[part.len() as u8])
                    .and_then(|()| target.write_all(part))
                    .map_err(error)?;
            }
        }
    }
    target.flush().map_err(error)
}
pub fn prepare(
    root: &Path,
    maps: &Path,
    hdr: Option<&Path>,
    grass: Option<&Path>,
    normal: Option<&Path>,
) -> Result<PathBuf> {
    let out = root.join("venue");
    fs::create_dir_all(&out).map_err(error)?;
    let sky =
        fs::File::open(hdr.unwrap_or(&maps.join("limpopo_golf_course_2k.hdr"))).map_err(error)?;
    let mut clipped = Vec::new();
    radiance(BufReader::new(sky), BufWriter::new(&mut clipped))?;
    fs::write(out.join("range.hdr"), clipped).map_err(error)?;
    for (name, src) in [
        (
            "fairway",
            grass.map(Path::to_owned).unwrap_or(maps.join(COLOR)),
        ),
        ("carpet", maps.join("Grass005_1K-JPG_Color.jpg")),
    ] {
        let dir = out.join(name);
        fs::create_dir_all(&dir).map_err(error)?;
        fs::copy(src, dir.join(COLOR)).map_err(error)?;
        fs::copy(normal.unwrap_or(&maps.join(NORMAL)), dir.join(NORMAL)).map_err(error)?;
    }
    let mut credits = fs::read_to_string(maps.join("SOURCES.md")).map_err(error)?;
    credits.push_str("\nRange variant uses a peak-limited Limpopo panorama. The carpet colour is Grass005, stored under the shared shader's Grass001 filename. Both surfaces use Grass001 normals.\n");
    fs::write(out.join("SOURCES.md"), credits).map_err(error)?;
    Ok(out)
}

#[test]
fn clips_only_sun_and_rejects_bad_runs() -> Result<()> {
    let mut source = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 4 +X 8\n".to_vec();
    for exp in [123, 129, 131, 139] {
        source.extend([2, 2, 0, 8, 136, 220, 136, 110, 136, 55, 136, exp]);
    }
    let mut out = Vec::new();
    radiance(&source[..], &mut out)?;
    assert!(out.ends_with(&[8, 131, 131, 131, 131, 131, 131, 131, 131]));
    assert!(out
        .windows(9)
        .any(|s| s == [8, 220, 220, 220, 220, 220, 220, 220, 220]));
    assert!(out
        .windows(9)
        .any(|s| s == [8, 64, 64, 64, 64, 64, 64, 64, 64]));
    let mut again = Vec::new();
    radiance(&out[..], &mut again)?;
    assert_eq!(out, again);
    source.pop();
    assert!(radiance(&source[..], Vec::new()).is_err());
    source.pop();
    source.push(137);
    assert!(radiance(&source[..], Vec::new()).is_err());
    Ok(())
}
