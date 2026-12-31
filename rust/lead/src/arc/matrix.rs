//! Read two-dimensional NumPy numeric arrays only. No pickle or object
//! arrays. The replay can include extra predictions after the launch columns.
use super::*;
use std::io::Read;
use zip::ZipArchive;

const MAX_BYTES: u64 = 256 << 20;

fn matrix<const N: usize>(reader: impl Read, n: usize, archive: bool) -> Result<Vec<[f64; N]>> {
    let mut data = Vec::new();
    reader.take(MAX_BYTES + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_BYTES
        || data.len() < 12
        || &data[..6] != b"\x93NUMPY"
        || data[7] != 0
    {
        return Err("expected a numeric NPY matrix".into());
    }
    let (offset, length) = match data[6] {
        1 => (10, usize::from(u16::from_le_bytes(data[8..10].try_into()?))),
        2 | 3 => (12, u32::from_le_bytes(data[8..12].try_into()?) as usize),
        _ => return Err("unsupported NPY version".into()),
    };
    let header = std::str::from_utf8(
        data.get(offset..offset + length)
            .ok_or("short NPY header")?,
    )?
    .trim();
    let field = |name: &str| -> Result<&str> {
        let (_, text) = header
            .split_once(&format!("'{name}'"))
            .ok_or("missing NPY field")?;
        Ok(text
            .trim_start()
            .strip_prefix(':')
            .ok_or("invalid NPY header")?
            .trim_start())
    };
    let order = field("fortran_order")?.split(',').next().unwrap().trim();
    let fortran = match order {
        "True" => true,
        "False" => false,
        _ => return Err("invalid matrix order".into()),
    };
    let shape = field("shape")?
        .strip_prefix('(')
        .and_then(|s| s.split_once(')'))
        .ok_or("invalid matrix shape")?
        .0;
    let (r, c) = shape.split_once(',').ok_or("expected a matrix")?;
    let (rows, cols) = (r.trim().parse::<usize>()?, c.trim().parse::<usize>()?);
    let dtype = field("descr")?
        .strip_prefix('\'')
        .and_then(|s| s.split_once('\''))
        .ok_or("invalid NPY type")?
        .0;
    let [endian, kind, width] = *dtype.as_bytes() else {
        return Err("unsupported NPY type".into());
    };
    if !matches!(endian, b'<' | b'>' | b'=' | b'|')
        || !matches!(
            (kind, width),
            (b'f', b'4' | b'8') | (b'i' | b'u', b'1' | b'2' | b'4' | b'8')
        )
    {
        return Err("expected numeric replay values".into());
    }
    let width = usize::from(width - b'0');
    let bytes = &data[offset + length..];
    if rows < n
        || cols < N
        || (!archive && rows != n)
        || (archive && N == 5 && cols != N)
        || rows.checked_mul(cols).and_then(|m| m.checked_mul(width)) != Some(bytes.len())
    {
        return Err("wrong dimensions in frozen comparison or replay".into());
    }
    let big = endian == b'>' || (endian == b'=' && cfg!(target_endian = "big"));
    let scalar = |i: usize| {
        let mut a = [0u8; 8];
        a[..width].copy_from_slice(&bytes[i * width..(i + 1) * width]);
        if big {
            a[..width].reverse();
        }
        let bits = u64::from_le_bytes(a);
        match (kind, width) {
            (b'f', 8) => f64::from_bits(bits),
            (b'f', _) => f32::from_bits(bits as u32) as f64,
            (b'i', _) => {
                let shift = 64 - width * 8;
                (((bits << shift) as i64) >> shift) as f64
            }
            _ => bits as f64,
        }
    };
    Ok((rows - n..rows)
        .map(|r| std::array::from_fn(|c| scalar(if fortran { c * rows + r } else { r * cols + c })))
        .collect())
}

pub(super) fn replay(path: &Path, n: usize) -> Result<Vec<Shot>> {
    matrix(fs::File::open(path)?, n, false)
}

pub(super) fn verify(path: &Path, replay: &[Shot], truth: &[[f64; 7]]) -> Result<()> {
    let mut archive = ZipArchive::new(fs::File::open(path)?)?;
    let n = replay.len();
    let x = matrix::<5>(archive.by_name("x.npy")?, 2 * n, true)?;
    let y = matrix::<2>(archive.by_name("y.npy")?, 2 * n, true)?;
    for (i, target) in truth.iter().enumerate() {
        if x[i] != target[..5]
            || x[n + i] != replay[i]
            || y[i] != target[5..]
            || y[n + i] != target[5..]
        {
            return Err("replay or reference rows disagree with the frozen comparison".into());
        }
    }
    Ok(())
}
