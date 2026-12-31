//! A clip never straddles two splits. Only matched proposals in the training
//! and development sets have labels. Test metadata is kept out of the model.
use super::*;
use lead::{npz::Reader, spin_evidence::simulation::curriculum::VERSION};
use serde_json::Value;
use std::fs;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    Train,
    Dev,
    Regression,
    Fresh,
}
impl Split {
    pub fn name(self) -> &'static str {
        match self {
            Self::Train => "train",
            Self::Dev => "dev",
            Self::Regression => "regression",
            Self::Fresh => "fresh",
        }
    }
    pub fn supervised(self) -> bool {
        matches!(self, Self::Train | Self::Dev)
    }
    fn bounds(self, legacy: bool) -> (i64, i64) {
        let (train, dev, test) = if legacy {
            (12000, 12600, 240)
        } else {
            (12064, 13920, 928)
        };
        match self {
            Self::Train => (6100000, 6100000 + train),
            Self::Dev => (6100000 + train, 6100000 + dev),
            Self::Regression => (6400000, 6400000 + test),
            Self::Fresh => (6400000 + test, 6400000 + 2 * test),
        }
    }
}

pub struct Samples {
    pub images: Tensor,
    pub base: Tensor,
    pub targets: Option<Tensor>,
    pub proposals: Vec<Vec<f64>>,
    pub clips: Vec<Value>,
}
impl Samples {
    pub fn read(root: &Path, split: Split) -> Result<Self> {
        Self::load(root, split, false)
    }
    // Restricted to archived evaluations, never silently accept a cache from an older bag.
    pub(super) fn load(root: &Path, split: Split, legacy: bool) -> Result<Self> {
        let (mut next, end) = split.bounds(legacy);
        let mut shards = fs::read_dir(root.join(split.name()))?
            .map(|e| e.map(|s| s.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        shards.retain(|p| {
            p.extension().is_some_and(|x| x == "npz")
                && p.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.len() == 5 && s.bytes().all(|c| c.is_ascii_digit()))
        });
        shards.sort();
        let mut images = vec![];
        let mut proposals = vec![];
        let mut clips = vec![];
        for path in shards {
            let mut f = Reader::open(&path)?;
            if if legacy {
                f.contains("curriculum")
            } else {
                !f.contains("curriculum") || f.string("curriculum")? != VERSION
            } {
                return Err("stale scaling cache or mixed split".into());
            }
            let seeds = f.integers("seeds")?;
            let counts = f.integers("counts")?;
            let meta: Vec<Value> = serde_json::from_str(&f.string("meta")?)?;
            let (shape, x) = f.bytes("x")?;
            let rows = f.matrix("rows")?;
            let n = rows.len();
            let cols = if split.supervised() { 8 } else { 5 };
            if seeds.is_empty()
                || seeds.len() != counts.len()
                || !seeds.iter().copied().eq((next..).take(seeds.len()))
                || counts.iter().any(|&k| k < 0 || k > n as i64)
                || counts.iter().sum::<i64>() != n as i64
                || shape != [n, 5, 32, 32, 3]
                || rows
                    .iter()
                    .any(|v| v.len() != cols || v.iter().any(|v| !v.is_finite()))
            {
                return Err("invalid scaling shard or mixed split".into());
            }
            if split.supervised() && !meta.is_empty()
                || !split.supervised()
                    && (meta.len() != seeds.len()
                        || meta
                            .iter()
                            .enumerate()
                            .any(|(i, m)| m["seed"] != seeds[i] || m["count"] != counts[i]))
            {
                return Err("misaligned evaluation labels".into());
            }
            next += seeds.len() as i64;
            images.push(Tensor::from_slice(&x).view([n as i64, 5, 32, 32, 3]));
            proposals.extend(rows);
            clips.extend(meta);
        }
        if next != end || proposals.is_empty() {
            return Err("incomplete scaling split".into());
        }
        let columns = |i, j| {
            Tensor::from_slice(
                &proposals
                    .iter()
                    .flat_map(|v| v[i..j].iter().map(|x| *x as f32))
                    .collect::<Vec<_>>(),
            )
            .view([-1, (j - i) as i64])
        };
        Ok(Self {
            images: Tensor::cat(&images, 0),
            base: columns(3, 5),
            targets: split.supervised().then(|| columns(5, 8)),
            proposals,
            clips,
        })
    }
}

use crate::{
    ball::{BallNet, Video},
    zones::color,
};
use lead::{
    impact::contact::random::Rng,
    npz::Writer,
    spin_evidence::simulation::curriculum::{Revision, MIN_VIDEO},
};
use serde_json::json;

pub(super) fn digest(file: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    std::io::copy(&mut fs::File::open(file)?, &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}
pub fn window(video: &Video, i: usize, point: [f64; 2]) -> Result<Vec<u8>> {
    if i >= video.frames.len() {
        return Err("missing frame".into());
    }
    let mut out = Vec::with_capacity(5 * 32 * 32 * 3);
    for k in 0..5 {
        let j = (i + k).saturating_sub(2).min(video.frames.len() - 1);
        out.extend(color::patch(&video.frames[j], video.w, point)?)
    }
    Ok(out)
}
fn select(video: &Video, net: &BallNet, seed: u32, supervised: bool) -> Result<Vec<Vec<f64>>> {
    let found = net.detect(&video.frames, video.w, video.h, None)?;
    let mut rows = vec![];
    let mut groups = [vec![], vec![]];
    for (i, frame) in found.iter().enumerate() {
        for &[x, y, d, p] in frame {
            let mut row = vec![i as f64, x, y, d, p];
            if supervised {
                let [u, v, size, vis, t] = video.truth[i];
                if vis >= 0.72 && (u - x).hypot(v - y) <= 4. && (size - d).abs() <= 6. {
                    row.extend([u - x, v - y, size - d]);
                    groups[usize::from(t > 0. && video.info["miss"] == false)].push(row);
                }
            } else {
                rows.push(row)
            }
        }
    }
    let mut rng = Rng::new(seed.into());
    for (group, n) in groups.iter().zip([1, 4]) {
        rows.extend(
            rng.permutation(group.len())
                .into_iter()
                .take(n)
                .map(|k| group[k].clone()),
        );
    }
    Ok(rows)
}

/// Create only bag-v3 shards from the original published RGB detector.
pub fn prepare(root: &Path, weights: &Path, out: &Path, split: Split) -> Result<()> {
    if digest(weights)? != "a78921cdc6b1117add05167b349249f4c475750e91a0bbe441bb29a2647efcef" {
        return Err("expected BallNet shots.pt from v0.1.0".into());
    }
    let net = BallNet::load(weights, Device::Cpu)?;
    if !net.color {
        return Err("expected RGB detector".into());
    }
    let train = split.supervised();
    let (source, base, batch) = if train {
        ("train", 6100000, 200)
    } else {
        ("test", 6400000, 40)
    };
    let tag = format!("field-{source}");
    let (first, stop) = split.bounds(false);
    let dir = out.join(split.name());
    fs::create_dir_all(&dir)?;
    let mut last = None;
    for seeds in (first..stop).collect::<Vec<_>>().chunks(batch) {
        let file = dir.join(format!("{:05}.npz", seeds[0] - base));
        if file.exists() {
            continue;
        }
        let mut pixels = vec![];
        let mut rows = vec![];
        let mut counts = vec![];
        let mut meta = vec![];
        for &seed in seeds {
            let offset = (seed - base) as usize;
            if last.as_ref().is_none_or(|(k, _)| *k != offset / MIN_VIDEO) {
                last = Some((
                    offset / MIN_VIDEO,
                    Revision::BagV3.block(&tag, offset / MIN_VIDEO)?,
                ));
            }
            let v = Video::read(&root.join(source).join(format!("{seed}.npz")))?;
            let m = &v.info;
            Revision::BagV3.verify(
                &last.as_ref().unwrap().1[offset % MIN_VIDEO],
                m,
                &tag,
                seed as u32,
            )?;
            if m["seed"] != seed
                || m["empirical"] != false
                || m["private_plate"] == true
                || (!train && m["crop"] != json!([0, 0, 960, 540]))
            {
                return Err("unexpected source clip".into());
            }
            let selected = select(&v, &net, seed as u32, train)?;
            counts.push(selected.len() as i64);
            if !train {
                let mut record = json!({"frames":v.frames.len(),"count":selected.len()});
                for k in ["seed", "camera", "exposure", "shot", "miss", "foam"] {
                    record[k] = m[k].clone()
                }
                meta.push(record);
            }
            for row in selected {
                pixels.extend(window(&v, row[0] as usize, [row[1], row[2]])?);
                rows.push(row);
            }
        }
        if rows.is_empty() {
            return Err("no detector candidates in scaling shard".into());
        }
        let stage = tempfile::tempdir_in(&dir)?;
        let tmp = stage.path().join("part.npz");
        let mut f = Writer::create(&tmp)?;
        f.string("curriculum", VERSION)?;
        f.integers("counts", &counts)?;
        f.integers("seeds", seeds)?;
        f.string("meta", &serde_json::to_string(&meta)?)?;
        f.bytes("x", &[rows.len(), 5, 32, 32, 3], &pixels)?;
        f.matrix("rows", &rows)?;
        f.finish()?;
        fs::rename(tmp, file)?;
    }
    Samples::read(out, split)?;
    Ok(())
}
