//! Sensor variation uses only the public preset and the event/view tag.
use super::*;
use crate::venue::flight_study::optics::blur;
use sha2::{Digest, Sha256};

const PRESETS: [&str; 3] = [
    include_str!("../../../../../../../examples/dimple-camera/behind-varying.json"),
    include_str!("../../../../../../../examples/dimple-camera/trail-varying.json"),
    include_str!("../../../../../../../examples/dimple-camera/trail-steady.json"),
];

pub fn adapt(rgb: &[u8], view: &str, token: &str) -> Result<Vec<u8>> {
    if !VIEWS.contains(&view) || rgb.is_empty() || !rgb.len().is_multiple_of(SIZE) {
        return Err("bad capture dimensions or view".into());
    }
    let hash = Sha256::digest(format!("{token}{view}"));
    let seed = u64::from_be_bytes(hash[..8].try_into()?) >> 4;
    let mut rng = Rng::new(seed);
    let mode = if view == "behind" {
        0
    } else {
        1 + rng.index(2)
    };
    let preset: Value = serde_json::from_str(PRESETS[mode])?;
    let sigma = 0.30 + 0.55 * rng.uniform();
    let gain = 0.75 + (1.08 - 0.75) * rng.uniform();
    let bias = -6. + 12. * rng.uniform();
    let flicker = number(&preset["alternating_luma"])?;
    let noise_sigma = number(&preset["noise_sigma"])?;
    let tables: [[u8; 256]; 2] = [-1., 1.].map(|phase| {
        std::array::from_fn(|level| {
            (gain * level as f64 + bias + phase * flicker).round_ties_even() as u8
        })
    });
    let noise = (0..2 * AREA)
        .map(|_| (rng.normal() * noise_sigma) as f32)
        .collect::<Vec<_>>();
    let mut out = vec![0; rgb.len()];
    for (j, (image, dst)) in rgb
        .as_chunks::<SIZE>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<SIZE>().0)
        .enumerate()
    {
        let phase = (j + seed as usize) % 2;
        for c in 0..3 {
            let channel = image
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| p[c])
                .collect::<Vec<_>>();
            for (k, v) in blur(&channel, SIDE, sigma).into_iter().enumerate() {
                let source = tables[phase][v as usize] as f32;
                dst[3 * k + c] = (source + noise[phase * AREA + k]).round_ties_even() as u8;
            }
        }
        if view == "lead" {
            for p in dst.as_chunks_mut::<3>().0 {
                let [r, g, b] = p.map(u32::from);
                let y = ((9798 * r + 19235 * g + 3735 * b + 16384) >> 15) as u8;
                *p = [y; 3];
            }
        }
    }
    Ok(out)
}

pub fn encode(path: &Path, produce: impl FnOnce(&mut dyn Write) -> Result<()>) -> Result<()> {
    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-n",
            "-f",
            "rawvideo",
            "-s",
            "192x192",
            "-pix_fmt",
            "rgb24",
            "-framerate",
            "240",
            "-i",
            "pipe:0",
            "-an",
            "-vf",
            "format=yuv420p",
            "-filter_threads",
            "1",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "17",
            "-threads",
            "2",
            "-g",
            "27",
            "-bf",
            "0",
            "-sc_threshold",
            "0",
            "-video_track_timescale",
            "60000",
        ])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()?;
    let result = produce(&mut child.stdin.take().ok_or("no encoder input")?);
    let status = child.wait()?;
    result?;
    if !status.success() {
        return Err("encoder failed".into());
    }
    Ok(())
}

/// The earlier approved captures supply train/dev only. Fresh renders supply
/// test only. The inventory may omit retired test events in the older files.
pub fn ingest(root: &Path, source: &Path, club: usize) -> Result<()> {
    if club >= 39 {
        return Err("unexpected club index".into());
    }
    let (previous, _) = sources(root)?;
    let name = format!("club{club:02}");
    let prior = source.canonicalize()?.parent()
        == Some(previous.join("captures").canonicalize()?.as_path());
    let hash = digest(source)?;
    if prior && hash != read(&previous.join("receipts").join(format!("{name}.json")))?["source"] {
        return Err("wrong source bytes".into());
    }
    let selected = if prior { &previous } else { root };
    let plan = read(&selected.join("plans").join(format!("{name}.json")))?;
    let mut reader = Reader::open(source)?;
    let ids = reader.strings("ids")?;
    let planned = list(&plan["shots"])?
        .iter()
        .map(|r| string(&r["id"]))
        .collect::<Result<Vec<_>>>()?;
    if ids != planned || ids.len() != if prior { 40 } else { 6 } {
        return Err("wrong render order".into());
    }
    let (shape, pixels) = reader.bytes("pixels")?;
    if shape != [ids.len(), EXPOSURES, 3, SIDE, SIDE, 3] {
        return Err("wrong RGB geometry".into());
    }
    let inventory = read(&root.join("protocol/inventory.json"))?;
    let mut lookup = BTreeMap::new();
    for row in list(&inventory)? {
        let key = (string(&row["event_id"])?, string(&row["view"])?);
        if lookup.insert(key, row).is_some() {
            return Err("duplicate event and view".into());
        }
    }
    let splits: &[&str] = if prior { &["train", "dev"] } else { &["test"] };
    for &split in splits {
        let dir = root.join("video").join(split);
        fs::create_dir_all(&dir)?;
        let video = dir.join(format!("{name}.mp4"));
        let receipt = video.with_extension("json");
        if receipt.try_exists()? {
            if verify(&video)?["source"] != hash {
                return Err("unexpected prior source".into());
            }
            continue;
        }
        if video.try_exists()? {
            return Err("partial video without receipt".into());
        }
        let tmp = tempfile::tempdir_in(&dir)?;
        let encoded = tmp.path().join(format!("{name}.mp4"));
        let mut entries = Vec::new();
        encode(&encoded, |sink| {
            let mut clip = Vec::with_capacity(EXPOSURES * SIZE);
            for (i, id) in ids.iter().enumerate() {
                for (j, view) in VIEWS.into_iter().enumerate() {
                    let Some(row) = lookup
                        .get(&(id.as_str(), view))
                        .filter(|r| r["split"] == split)
                    else {
                        continue;
                    };
                    clip.clear();
                    for t in 0..EXPOSURES {
                        let start = ((i * EXPOSURES + t) * 3 + j) * SIZE;
                        clip.extend_from_slice(&pixels[start..start + SIZE]);
                    }
                    let raw = format!("{:x}", Sha256::digest(&clip));
                    if prior && raw != row["asset_sha256"] {
                        return Err("RGB hash changed".into());
                    }
                    entries.push(json!([id, view, raw]));
                    sink.write_all(&adapt(&clip, view, id)?)?;
                }
            }
            Ok(())
        })?;
        if entries.len() != count(split)? * 3 / 39 {
            return Err("unbalanced club count".into());
        }
        let info = json!({"source":hash,"sha256":digest(&encoded)?,"entries":entries});
        let manifest = encoded.with_extension("json");
        write(&manifest, &info)?;
        fs::rename(encoded, video)?;
        fs::rename(manifest, receipt)?;
    }
    Ok(())
}
