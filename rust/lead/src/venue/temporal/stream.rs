//! Opaque pose banks, chronological playback and the paired occlusion stress test.
//! No pose index or synthetic timing data leaves the decoder.
use super::super::flight_study::splits;
use super::*;
use crate::{
    impact::contact::random::Rng,
    npz::{Reader, Writer},
    zones::{SIDE, SIZE},
};
use dimple_ios_tools::data::write_new;
use sha2::{Digest, Sha256};
mod pack;
pub use pack::{audit, pack, prepare, seal_keys};
#[cfg(test)]
mod tests;
pub const VIEWS: [&str; 3] = ["behind", "trail", "lead"];
pub fn opaque(family: &str, view: &str) -> String {
    hash(format!("raw-{family}-{view}").as_bytes())[..28].to_owned()
}
pub(super) fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn rng_from_key(key: &str) -> Result<Rng> {
    Ok(Rng::new(u64::from_str_radix(
        key.get(..16).ok_or("invalid stream key")?,
        16,
    )?))
}
pub fn schedule(clubs: &[String], salt: &str) -> Result<Vec<Value>> {
    if clubs.len() != 39 || clubs.iter().collect::<BTreeSet<_>>().len() != 39 {
        return Err("incomplete bag".into());
    }
    let mut rows = Vec::with_capacity(1560);
    let mut seeds = BTreeSet::new();
    for (c, club) in clubs.iter().enumerate() {
        for (split, count) in [("train", 15), ("dev", 2), ("test", 3)] {
            let token =
                |key: &str| hash(format!("continuous-v1/{salt}/{c}/{split}/{key}").as_bytes());
            let mut rng = Rng::new(u64::from_str_radix(&token("order")[..15], 16)?);
            let mut heights = vec![0];
            if split == "dev" {
                heights.push(1 + rng.index(102))
            } else {
                heights.extend((0..3).map(|b| 1 + 34 * b + (13 * c + 7 * b) % 34));
                if split == "train" {
                    heights.extend([0, 0, 1, 35, 102]);
                    heights.extend((0..11).map(|j| 1 + (13 * c + 11 * j) % 102))
                }
            }
            let mut actions: Vec<_> = heights.iter().map(|&h| ("strike", h)).collect();
            for j in 0..2 * count - heights.len() {
                actions.push((
                    ["practice", "whiff"][j % 2],
                    heights[rng.index(heights.len())],
                ));
            }
            for (j, k) in rng.permutation(actions.len()).into_iter().enumerate() {
                let (kind, tee) = actions[k];
                let seed =
                    3_000_000_000u64 + u64::from_str_radix(&token(&format!("seed-{j}"))[..7], 16)?;
                if !seeds.insert(seed) {
                    return Err("duplicate physical seed".into());
                }
                rows.push(json!({"club":club,"teeMM":tee,"kind":kind,"split":split,"seed":seed,
                    "family":&token(&format!("pair-{}",j/2))[..24],"id":&token(&j.to_string())[..24]}))
            }
        }
    }
    for split in ["train", "test"] {
        if rows
            .iter()
            .filter(|r| r["split"] == split && r["kind"] == "strike")
            .map(|r| r["teeMM"].as_u64().unwrap())
            .collect::<BTreeSet<_>>()
            != (0..103).collect()
        {
            return Err("incomplete tee coverage".into());
        }
    }
    Ok(rows)
}
fn bump(rgb: &mut [u8], rng: &mut Rng) -> Result<()> {
    let n = rgb.len() / SIZE;
    if n <= 25 || n > u32::MAX as usize || !rgb.len().is_multiple_of(SIZE) {
        return Err("invalid playback length".into());
    }
    let mut scratch = vec![0; SIZE];
    for _ in 0..1 + rng.index(3) {
        let start = rng.index(n - 25);
        let end = start + 4 + rng.index(20);
        let (u, v) = (rng.index(11) as i32 - 5, rng.index(11) as i32 - 5);
        for frame in rgb[start * SIZE..end * SIZE].as_chunks_mut::<SIZE>().0 {
            scratch.copy_from_slice(frame);
            for y in 0..SIDE {
                let from_y = (y as i32 + v).clamp(0, 191) as usize;
                let source = &scratch[3 * SIDE * from_y..][..3 * SIDE];
                let dest = &mut frame[3 * SIDE * y..][..3 * SIDE];
                let offset = u.unsigned_abs() as usize * 3;
                if u > 0 {
                    dest[..3 * SIDE - offset].copy_from_slice(&source[offset..]);
                    for pixel in dest[3 * SIDE - offset..].as_chunks_mut::<3>().0 {
                        pixel.copy_from_slice(&source[3 * SIDE - 3..])
                    }
                } else {
                    dest[offset..].copy_from_slice(&source[..3 * SIDE - offset]);
                    for pixel in dest[..offset].as_chunks_mut::<3>().0 {
                        pixel.copy_from_slice(&source[..3])
                    }
                }
            }
        }
    }
    Ok(())
}
pub fn playback(banks: [&[u8]; 2], indices: [&[i64]; 2], key: &str) -> Result<Vec<u8>> {
    let mut frames = vec![];
    for (poses, ticks) in banks.into_iter().zip(indices) {
        if poses.len() != 27 * SIZE || ticks.iter().any(|t| !(0..27).contains(t)) {
            return Err("invalid pose or pose bank".into());
        }
        for &k in ticks {
            frames.extend_from_slice(&poses[k as usize * SIZE..][..SIZE])
        }
    }
    bump(&mut frames, &mut rng_from_key(key)?)?;
    Ok(frames)
}
pub fn occlude(frames: &mut [u8], spec: [i64; 6]) -> Result<()> {
    let [mid, x, y, r, color, sign] = spec;
    if r <= 0
        || ![-1, 1].contains(&sign)
        || spec.iter().any(|&v| i32::try_from(v).is_err())
        || !frames.len().is_multiple_of(SIZE)
    {
        return Err("invalid occlusion parameters".into());
    }
    let color = u8::try_from(color)?;
    for t in 0.max(mid - 2 * r)..(frames.len() as i64 / SIZE as i64).min(mid + 2 * r + 1) {
        let cx = x + ((sign * (t - mid) * 31) as f64 / r as f64).round_ties_even() as i64;
        for v in 0.max(y - 22)..192.min(y + 23) {
            for u in 0.max(cx - 31)..192.min(cx + 32) {
                if ((u - cx) as f64 / 31.).powi(2) + ((v - y) as f64 / 22.).powi(2) <= 1. {
                    let p = t as usize * SIZE + 3 * (v as usize * SIDE + u as usize);
                    frames[p..p + 3].fill(color)
                }
            }
        }
    }
    Ok(())
}
pub fn decode(path: &Path, stress: bool) -> Result<Vec<u8>> {
    let mut f = Reader::open(path)?;
    let (shape, mut bank) = f.bytes("bank")?;
    let (dim, idx) = f.bytes("index")?;
    let (size, covers) = f.int_array("cover")?;
    if shape != [54, 192, 192, 3]
        || dim != [idx.len()]
        || idx.len() <= 36
        || idx.iter().any(|&i| i >= 54)
        || size != [covers.len() / 6, 6]
    {
        return Err("invalid video dictionary".into());
    }
    let mut rng = Rng::new(f.integer("sensor")?.try_into()?);
    let gain = 0.86 + (1.10 - 0.86) * rng.uniform();
    let black = rng.index(11) as f64 - 5.;
    let apply = |bytes: &mut [u8], gain: f64, black: f64| {
        let ramp: [u8; 256] = std::array::from_fn(|i| (gain * i as f64 + black) as u8);
        for v in bytes {
            *v = ramp[*v as usize]
        }
    };
    apply(&mut bank, gain, black);
    let mut frames = Vec::with_capacity(idx.len() * SIZE);
    for k in idx {
        frames.extend_from_slice(&bank[k as usize * SIZE..][..SIZE])
    }
    if stress {
        for &spec in covers.as_chunks::<6>().0 {
            occlude(&mut frames, spec)?
        }
    }
    bump(&mut frames, &mut rng)?;
    let first = rng.index(frames.len() / SIZE - 36);
    let response = 0.77 + (1.21 - 0.77) * rng.uniform();
    apply(&mut frames[first * SIZE..(first + 32) * SIZE], response, 0.);
    Ok(frames)
}
