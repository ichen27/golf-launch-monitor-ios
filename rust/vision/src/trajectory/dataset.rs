//! Disjoint 240-clip shards for the original RGB detector and refiner.
use super::{crop, half};
use crate::{samples::Data, Result};
use lead::{
    impact::contact::random::Rng,
    npz::{Reader, Writer},
    spin_evidence::{
        dual::scene::Renderer,
        simulation::{
            curriculum::{self, MIN_VIDEO, VERSION},
            images::{decode, field::Request, Clip},
            trajectory::score::seeds,
        },
    },
};
use std::{fs, path::Path};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    Dense,
    Precision,
}
impl Stage {
    pub fn folder(self) -> &'static str {
        match self {
            Self::Dense => "patches",
            Self::Precision => "detail",
        }
    }
    pub fn side(self) -> usize {
        match self {
            Self::Dense => 40,
            Self::Precision => 32,
        }
    }
}
pub fn render_archived(root: &Path, split: &str, extended: bool, workers: usize) -> Result<()> {
    let evaluation = matches!(split, "development" | "holdout");
    if workers == 0 || (extended && !evaluation) {
        return Err("extended windows are for evaluation only and workers must be positive".into());
    }
    let ids = seeds(split)?;
    let full = split != "crop";
    let dir = root.join(split);
    fs::create_dir_all(&dir)?;
    if evaluation {
        for entry in fs::read_dir(&dir)? {
            if entry?.path().extension().is_some_and(|ext| ext == "npz") {
                return Err(
                    "use an empty evaluation directory to avoid mixing window lengths".into(),
                );
            }
        }
    }
    let workers = workers.min(std::thread::available_parallelism()?.get());
    std::thread::scope(|scope| -> Result<()> {
        let mut tasks = vec![];
        for i in 0..workers {
            let dir = &dir;
            let ids = ids.clone().skip(i).step_by(workers);
            tasks.push(scope.spawn(move || -> std::result::Result<(), String> {
                let (w, h) = if full { (960, 540) } else { (224, 144) };
                let mut renderer = None;
                for seed in ids {
                    let mut q = Request::new(seed, full);
                    q.post_frames = if extended { 26 } else { 14 };
                    let file = dir.join(format!("{seed}.npz"));
                    if file.exists() {
                        q.verify_existing(&file)?;
                        continue;
                    }
                    if renderer.is_none() {
                        renderer = Some(Renderer::new(w, h, true)?);
                    }
                    q.write(renderer.as_ref().unwrap(), &file)?;
                }
                Ok(())
            }));
        }
        for task in tasks {
            task.join().map_err(|_| "camera render worker stopped")??;
        }
        Ok(())
    })
}
fn dense_indices(truth: &[[f64; 5]], full: bool, rng: &mut Rng) -> Vec<usize> {
    let mut indices = vec![];
    for moving in [false, true] {
        let usable = truth
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                (if moving {
                    p[4] > 0. && p[3] > 0.55
                } else {
                    p[4] < 0. && p[3] > 0.65
                })
                .then_some(i)
            })
            .collect::<Vec<_>>();
        let limit = if !moving {
            1
        } else if full {
            11
        } else {
            3
        };
        indices.extend(
            rng.permutation(usable.len())
                .into_iter()
                .take(limit)
                .map(|i| usable[i]),
        );
    }
    indices.push(rng.index(truth.len()));
    indices
}
fn dense(frames: &[Vec<u8>], truth: &[[f64; 5]], w: usize, h: usize, seed: u32) -> Result<Data<4>> {
    if w < 80 || h < 80 || frames.len() != truth.len() || frames.is_empty() {
        return Err("invalid dense training window".into());
    }
    let mut rng = Rng::new(seed as u64);
    let ids = dense_indices(truth, w == 960, &mut rng);
    let mut data = Data::default();
    for (k, &i) in ids.iter().enumerate() {
        let [u, v, d, f, _] = truth[i];
        let (cx, cy, lo, n) = if k + 1 == ids.len() {
            if rng.uniform() < 0.65 {
                (truth[0][0], truth[0][1], 26., 53)
            } else {
                (w as f64 * rng.uniform(), h as f64 * rng.uniform(), 26., 53)
            }
        } else {
            (u, v, 8., 16)
        };
        let mut coord = |c: f64, size: usize| {
            2 * ((c / 2.).round_ties_even() - 20. - lo + rng.index(n) as f64)
                .clamp(0., (size / 2 - 40) as f64) as usize
        };
        let x = coord(cx, w);
        let y = coord(cy, h);
        let patch = |frame: &[u8]| -> Result<_> {
            if frame.len() != w * h * 3 {
                return Err("incomplete RGB frame".into());
            }
            let mut bytes = Vec::with_capacity(80 * 80 * 3);
            for j in y..y + 80 {
                let p = (j * w + x) * 3;
                bytes.extend_from_slice(&frame[p..p + 240]);
            }
            half(&bytes, 80, 80)
        };
        for (a, b) in patch(&frames[i])?
            .as_chunks::<3>()
            .0
            .iter()
            .zip(patch(&frames[0])?.as_chunks::<3>().0)
        {
            data.pairs.extend_from_slice(a);
            data.pairs.extend_from_slice(b);
        }
        data.labels
            .push([u - x as f64, v - y as f64, d, f].map(|v| v as f32));
    }
    Ok(data)
}
fn detail(
    frames: &[Vec<u8>],
    truth: &[[f64; 5]],
    w: usize,
    h: usize,
    seed: u32,
) -> Result<Data<3>> {
    if frames.len() != truth.len() || frames.is_empty() {
        return Err("missing precision frames".into());
    }
    let mut rng = Rng::new(seed as u64 + 70);
    let mut data = Data::default();
    for (i, &[u, v, d, f, t]) in truth.iter().enumerate() {
        if f < 0.75 || (t < 0. && i > 1) {
            continue;
        }
        let jitter = [rng.normal(), rng.normal()];
        let sd = [0.25, 0.5, 1., 1.5][rng.index(4)];
        let (pixels, [a, b]) = crop(
            &frames[i],
            &frames[0],
            w,
            h,
            [u + sd * jitter[0], v + sd * jitter[1]],
        )?;
        data.pairs.extend(pixels);
        data.labels.push([u - a, v - b, d - 12.].map(|v| v as f32));
    }
    Ok(data)
}
pub(super) fn shard<const K: usize>(
    file: &Path,
    stage: Stage,
    expected: &[u32],
) -> Result<Data<K>> {
    let mut archive = Reader::open(file)?;
    let counts = archive
        .integers("counts")?
        .into_iter()
        .map(usize::try_from)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let ids = archive
        .integers("seeds")?
        .into_iter()
        .map(u32::try_from)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let (dims, pairs) = archive.bytes("x")?;
    let labels = archive.rows_f32::<K>("y")?;
    if ids != expected
        || dims != [labels.len(), stage.side(), stage.side(), 6]
        || labels.iter().flatten().any(|v| !v.is_finite())
    {
        return Err("mixed, misordered or incomplete training samples".into());
    }
    curriculum::check_cache(
        &archive.string("curriculum")?,
        &counts,
        &ids,
        dims[0],
        labels.len(),
    )?;
    Ok(Data { pairs, labels })
}
fn examples<const K: usize>(
    path: &Path,
    split: &str,
    seed: u32,
    trial: &curriculum::Trial,
    stage: Stage,
) -> Result<Data<K>> {
    let clip = Clip::read(path)?;
    trial.verify(&clip.info, split, seed)?;
    if clip.info["empirical"] != false || clip.info["format"] != "bgr" {
        return Err("require synthetic RGB training data".into());
    }
    let (w, h) = if split == "crop" {
        (224, 144)
    } else {
        (960, 540)
    };
    let frames = clip
        .frames
        .iter()
        .map(|packet| -> Result<_> {
            let (pixels, width, height) = decode(packet)?;
            if (w, h) != (width, height) {
                return Err("unexpected training resolution".into());
            }
            Ok(pixels)
        })
        .collect::<Result<Vec<_>>>()?;
    fn convert<const A: usize, const B: usize>(d: Data<A>) -> Result<Data<B>> {
        if A != B {
            return Err("incompatible training labels".into());
        }
        Ok(Data {
            pairs: d.pairs,
            labels: d
                .labels
                .into_iter()
                .map(|a| std::array::from_fn(|i| a[i]))
                .collect(),
        })
    }
    match stage {
        Stage::Dense => convert(dense(&frames, &clip.truth, w, h, seed)?),
        Stage::Precision => convert(detail(&frames, &clip.truth, w, h, seed)?),
    }
}
pub fn prepare_archived(root: &Path, stage: Stage, workers: usize) -> Result<()> {
    match stage {
        Stage::Dense => prepare::<4>(root, stage, workers),
        Stage::Precision => prepare::<3>(root, stage, workers),
    }
}
fn prepare<const K: usize>(root: &Path, stage: Stage, workers: usize) -> Result<()> {
    if workers == 0 {
        return Err("invalid worker count".into());
    }
    let workers = workers.min(std::thread::available_parallelism()?.get());
    let cache = root.join(stage.folder());
    fs::create_dir_all(&cache)?;
    for split in ["crop", "training"] {
        let range = seeds(split)?;
        let start = range.start;
        let blocks = (0..range.len().div_ceil(MIN_VIDEO))
            .map(|i| curriculum::block(split, i))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for ids in range.collect::<Vec<_>>().chunks(240) {
            let path = cache.join(format!("{}.npz", ids[0]));
            if path.exists() {
                shard::<K>(&path, stage, ids)?;
                continue;
            }
            let mut all = Data::<K>::default();
            let mut counts = vec![];
            for batch in ids.chunks(workers) {
                std::thread::scope(|scope| -> Result<()> {
                    let mut tasks = vec![];
                    for &seed in batch {
                        let index = (seed - start) as usize;
                        let trial = &blocks[index / MIN_VIDEO][index % MIN_VIDEO];
                        tasks.push(scope.spawn(move || {
                            examples::<K>(
                                &root.join(split).join(format!("{seed}.npz")),
                                split,
                                seed,
                                trial,
                                stage,
                            )
                            .map_err(|e| e.to_string())
                        }));
                    }
                    for t in tasks {
                        let data = t.join().map_err(|_| "RGB patch worker stopped")??;
                        if data.labels.is_empty() {
                            return Err("empty sample group".into());
                        }
                        counts.push(data.labels.len() as i64);
                        all.pairs.extend(data.pairs);
                        all.labels.extend(data.labels);
                    }
                    Ok(())
                })?;
            }
            let stage_dir = tempfile::tempdir_in(&cache)?;
            let file = stage_dir.path().join("patches.npz");
            let mut out = Writer::create(&file)?;
            out.string("curriculum", VERSION)?;
            out.integers("seeds", &ids.iter().map(|&n| n as i64).collect::<Vec<_>>())?;
            out.integers("counts", &counts)?;
            out.bytes(
                "x",
                &[all.labels.len(), stage.side(), stage.side(), 6],
                &all.pairs,
            )?;
            out.rows_f32("y", &all.labels)?;
            out.finish()?;
            fs::hard_link(file, path)?;
        }
    }
    Ok(())
}
#[test]
fn sampling_uses_separate_visibility_and_background_rules() -> Result<()> {
    let data = vec![
        vec![20; 80 * 80 * 3],
        vec![50; 80 * 80 * 3],
        vec![70; 80 * 80 * 3],
    ];
    let labels = [
        [37., 39., 10., 1., -0.01],
        [41., 37., 9., 0.6, 0.02],
        [44., 30., 9., 0.9, 0.03],
    ];
    let d = dense(&data, &labels, 80, 80, 310002)?;
    assert_eq!(d.labels.len(), 4);
    assert_eq!(d.labels[0], [37., 39., 10., 1.]);
    assert_eq!(d.pairs.len(), 4 * 40 * 40 * 6);
    let p = detail(&data, &labels, 80, 80, 310002)?;
    assert_eq!(p.labels.len(), 2);
    assert_eq!(
        &p.pairs[32 * 32 * 6..32 * 32 * 6 + 6],
        &[70, 70, 70, 20, 20, 20]
    );
    assert!(render_archived(Path::new("."), "training", true, 1).is_err());
    Ok(())
}
