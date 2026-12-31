//! Preserve the different white, color, matrix and field training schedules.
//! Every positive uses original RGB pixels, and inference receives no targets.
use super::*;
use crate::samples::Data;
use lead::{
    impact::contact::random::Rng,
    npz::{Reader, Writer},
    portrait::matrix,
    spin_evidence::simulation::curriculum::{self, MIN_VIDEO, VERSION},
};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};
const SHOT_START: u32 = 4_400_000;
const FIELD_START: u32 = 6_100_000;
pub type Examples = Data<4>;

fn add(
    data: &mut Examples,
    clip: &Video,
    i: usize,
    [u, v]: [f64; 2],
    foreground: bool,
) -> Result<()> {
    let [x, y, d, _, _] = clip.truth[i];
    data.pairs
        .extend(color::patch(&clip.frames[i], clip.w, [u, v])?);
    data.labels.push(if foreground {
        [1., (x - u) / 4., (y - v) / 4., (d - 11.) / 6.].map(|v| v as f32)
    } else {
        [0.; 4]
    });
    Ok(())
}
fn append(to: &mut Examples, other: Examples) {
    to.pairs.extend(other.pairs);
    to.labels.extend(other.labels);
}
fn seed(v: &Video) -> Result<u32> {
    Ok(v.info["seed"]
        .as_u64()
        .ok_or("missing clip seed")?
        .try_into()?)
}

fn examples(clip: &Video, rng: &mut Rng, original: bool) -> Result<Examples> {
    let mut data = Examples::default();
    if original && clip.info.get("curriculum").is_some() {
        let visible: Vec<_> = (0..clip.frames.len())
            .filter(|&i| clip.truth[i][3] > 0.72)
            .collect();
        if visible.is_empty() {
            return Err("no visible training target".into());
        }
        let i = visible[rng.index(visible.len())];
        let [x, y, _, _, _] = clip.truth[i];
        add(
            &mut data,
            clip,
            i,
            [x + 4. * rng.uniform() - 2., y + 4. * rng.uniform() - 2.],
            true,
        )?;
    }
    let (first, step, filter) = if original {
        (0, 1, Filter::White)
    } else {
        (rng.index(2), 2, Filter::Color)
    };
    for i in (first..clip.frames.len()).step_by(step) {
        let [x, y, d, visibility, _] = clip.truth[i];
        let points = filter.proposals(&clip.frames[i], clip.w, clip.h)?;
        let order = if original {
            (0..points.len()).collect()
        } else {
            rng.permutation(points.len())
        };
        let mut negatives = 0;
        for j in order {
            let [a, b] = points[j];
            let distance = (x - a).hypot(y - b);
            if distance < 6. && visibility > 0.72 {
                add(&mut data, clip, i, [a, b], true)?;
                let mut jitter = || {
                    if original {
                        rng.uniform() * 4. - 2.
                    } else {
                        rng.index(5) as f64 - 2.
                    }
                };
                add(&mut data, clip, i, [a + jitter(), b + jitter()], true)?;
            } else if distance > d * 0.5 + 5. && negatives < 3 {
                add(&mut data, clip, i, [a, b], false)?;
                negatives += 1;
            }
        }
    }
    Ok(data)
}

fn white_examples(folder: &Path, coverage: &Path) -> Result<Examples> {
    let mut rng = Rng::new(145);
    let mut data = Examples::default();
    for file in curriculum::with_panel(folder, coverage, "train")? {
        append(&mut data, examples(&Video::read(&file)?, &mut rng, true)?);
    }
    if ![0., 1.]
        .iter()
        .all(|v| data.labels.iter().any(|p| p[0] == *v))
    {
        return Err("both foreground and background are required".into());
    }
    Ok(data)
}
fn train(net: &BallNet, data: Examples, epochs: usize, lr: f64, target: &Path) -> Result<()> {
    if target.exists() {
        return Err("refusing to overwrite BallNet".into());
    }
    if data.labels.is_empty() || data.pairs.len() != data.labels.len() * 32 * 32 * 3 {
        return Err("invalid BallNet training batch".into());
    }
    let x = Tensor::from_slice(&data.pairs).view([-1, 32, 32, 3]);
    let y = Tensor::from_slice(data.labels.as_flattened()).view([-1, 4]);
    drop(data);
    crate::setup::optimize(&net.model, &x, &y, epochs, lr)?;
    net.save(target)
}
pub fn white_archived(
    folder: &Path,
    coverage: &Path,
    target: &Path,
    epochs: usize,
    device: Device,
) -> Result<()> {
    tch::manual_seed(19);
    let data = white_examples(folder, coverage)?;
    train(
        &BallNet {
            model: Model::new(Architecture::Setup, device),
            color: false,
        },
        data,
        epochs,
        0.002,
        target,
    )
}
pub fn calibrate(folder: &Path, coverage: &Path, weights: &Path, target: &Path) -> Result<usize> {
    let net = BallNet::load(weights, Device::Cpu)?;
    let mut features = vec![];
    let mut errors = vec![];
    for file in curriculum::with_panel(folder, coverage, "train")? {
        let video = Video::read(&file)?;
        if video.info["miss"] == true {
            continue;
        }
        let cam = lead::spin_evidence::simulation::images::Lens::parse(&video.info["camera"])?;
        let hits = net.detect(&video.frames, video.w, video.h, None)?;
        let (path, estimated) = track::measure(&cam, &hits, false, 5.)?;
        if let Some(y) = estimated {
            let target: [f64; 5] = serde_json::from_value(video.info["shot"].clone())?;
            features.push(track::descriptors(&path, y)?);
            errors.push(std::array::from_fn(|k| target[k] - y[k]));
        }
    }
    Rear::fit(&features, &errors)?.save(target)?;
    Ok(features.len())
}

fn files(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut files = fs::read_dir(folder)?
        .map(|v| v.map(|v| v.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    files.retain(|p| p.extension().is_some_and(|s| s == "npz"));
    files.sort();
    if files.is_empty() {
        return Err("missing training data".into());
    }
    Ok(files)
}
pub struct ColorTraining<'a> {
    pub white: &'a Path,
    pub coverage: &'a Path,
    pub color: &'a Path,
    pub practice: Option<&'a Path>,
    pub original: &'a Path,
    pub epochs: usize,
    pub device: Device,
}
impl ColorTraining<'_> {
    pub fn reproduce_archived(&self, target: &Path, workers: usize) -> Result<()> {
        tch::manual_seed(19);
        let mut net = BallNet::load(self.original, self.device)?;
        if self.practice.is_some() != net.color {
            return Err("apply color adaptation before practice-ball fine-tuning".into());
        }
        let mut data = white_examples(self.white, self.coverage)?;
        let mut paths = files(self.color)?;
        if let Some(extra) = self.practice {
            paths = paths.into_iter().step_by(5).chain(files(extra)?).collect();
        }
        let before = data.labels.len();
        for part in paths.chunks(128) {
            for item in batch(part, workers, |p| {
                let video = Video::read(p)?;
                examples(&video, &mut Rng::new(seed(&video)? as u64), false)
            })? {
                append(&mut data, item);
            }
        }
        if data.labels.len() == before {
            return Err("no colored crops".into());
        }
        net.color = true;
        train(
            &net,
            data,
            self.epochs,
            if self.practice.is_some() {
                0.00065
            } else {
                0.0012
            },
            target,
        )
    }
}
fn batch(
    paths: &[PathBuf],
    workers: usize,
    extract: impl Fn(&Path) -> Result<Examples> + Sync,
) -> Result<Vec<Examples>> {
    if workers == 0 || paths.is_empty() {
        return Err("missing clips or workers".into());
    }
    std::thread::scope(|scope| {
        let mut jobs = vec![];
        for part in paths.chunks(paths.len().div_ceil(workers.min(16))) {
            let f = &extract;
            jobs.push(scope.spawn(move || {
                part.iter()
                    .map(|file| f(file).map_err(|e| e.to_string()))
                    .collect::<std::result::Result<Vec<_>, _>>()
            }));
        }
        let mut data = vec![];
        for job in jobs {
            data.extend(job.join().map_err(|_| "patch worker stopped")??);
        }
        Ok(data)
    })
}
fn shots(clip: &Video) -> Result<Examples> {
    let id = seed(clip)?;
    let mut data = examples(clip, &mut Rng::new(id as u64), false)?;
    let mut rng = Rng::new(id as u64 + 332);
    let mut extras = (0..clip.frames.len())
        .filter(|&i| {
            let [u, v, _, visible, time] = clip.truth[i];
            time > 0. && visible >= 0.72 && (16.0..944.).contains(&u) && (16.0..524.).contains(&v)
        })
        .collect::<Vec<_>>();
    if extras.is_empty() && clip.info.get("curriculum").is_some() {
        extras = (0..clip.frames.len())
            .filter(|&i| clip.truth[i][3] >= 0.72)
            .collect();
        if extras.is_empty() {
            return Err("no visible shot target".into());
        }
    }
    for k in rng.sample(extras.len(), extras.len().min(3))? {
        let i = extras[k];
        let [x, y, _, _, _] = clip.truth[i];
        let mut jitter = |v: f64| v.round_ties_even() + rng.index(5) as f64 - 2.5;
        add(&mut data, clip, i, [jitter(x), jitter(y)], true)?;
    }
    Ok(data)
}
fn field(clip: &Video) -> Result<Examples> {
    let mut rng = Rng::new(seed(clip)? as u64 + 2);
    let mut data = Examples::default();
    let visible = |airborne: bool| {
        (0..clip.frames.len())
            .filter(|&i| {
                let [x, y, _, vis, t] = clip.truth[i];
                vis > 0.7
                    && (!airborne || t > 0.)
                    && (19.0..205.).contains(&x)
                    && (19.0..125.).contains(&y)
            })
            .collect::<Vec<_>>()
    };
    let mut usable = visible(true);
    if usable.is_empty() {
        usable = visible(false);
    }
    if usable.is_empty() {
        return Err("no visible field target".into());
    }
    let i = usable[rng.index(usable.len())];
    let [x, y, _, _, _] = clip.truth[i];
    let mut jitter = |v: f64| v.floor() + rng.index(5) as f64 - 1.5;
    add(&mut data, clip, i, [jitter(x), jitter(y)], true)?;
    for i in rng.permutation(clip.frames.len()).into_iter().take(4) {
        let [x, y, d, _, _] = clip.truth[i];
        let points = Filter::Color
            .proposals(&clip.frames[i], clip.w, clip.h)?
            .into_iter()
            .filter(|[a, b]| (x - a).hypot(y - b) > d + 36.)
            .collect::<Vec<_>>();
        if !points.is_empty() {
            add(&mut data, clip, i, points[rng.index(points.len())], false)?;
            break;
        }
    }
    Ok(data)
}

#[derive(Clone, Copy)]
pub enum Schedule {
    Shots,
    Field(usize),
}
impl Schedule {
    fn seeds(self) -> Result<Vec<u32>> {
        match self {
            Self::Shots => Ok(matrix::training_plan("train")?
                .into_iter()
                .map(|j| j.0)
                .collect()),
            Self::Field(n) if (MIN_VIDEO..=100_000).contains(&n) => {
                Ok((FIELD_START..FIELD_START + n as u32).collect())
            }
            _ => Err("field training count outside the original split".into()),
        }
    }
    fn chunks(self) -> usize {
        match self {
            Self::Field(_) => 500,
            Self::Shots => 128,
        }
    }
    fn file(self, dir: &Path, i: usize) -> PathBuf {
        dir.join(match self {
            Self::Field(_) => format!("{i}.npz"),
            Self::Shots => format!("{i:05}.npz"),
        })
    }
    fn extract(self, file: &Path) -> Result<Examples> {
        let clip = Video::read(file)?;
        let id = seed(&clip)?;
        if file.file_stem().and_then(|s| s.to_str()) != Some(id.to_string().as_str()) {
            return Err("wrong training clip".into());
        }
        match self {
            Self::Field(_) => {
                curriculum::verify_row(&clip.info, "field-train", id)?;
                if !(FIELD_START..FIELD_START + 100000).contains(&id) {
                    return Err("field example outside training range".into());
                }
                field(&clip)
            }
            Self::Shots => {
                if id >= SHOT_START {
                    curriculum::verify_row(&clip.info, "shots-train", id)?;
                }
                shots(&clip)
            }
        }
    }
    pub fn collect(self, root: &Path, cache: &Path, workers: usize, stream: bool) -> Result<()> {
        let field = matches!(self, Self::Field(_));
        let seeds = self.seeds()?;
        if !field && cache.exists() {
            return Err("use a new shot cache".into());
        }
        fs::create_dir_all(cache)?;
        for (k, ids) in seeds.chunks(self.chunks()).enumerate() {
            let file = self.file(cache, k * self.chunks());
            if field && file.exists() {
                self.read(&file, ids)?;
                continue;
            }
            let paths = ids
                .iter()
                .map(|id| root.join(format!("train/{id}.npz")))
                .collect::<Vec<_>>();
            if field || stream {
                let start = Instant::now();
                while paths.iter().any(|p| !p.is_file()) {
                    if start.elapsed() >= Duration::from_secs(if field { 180 } else { 120 }) {
                        return Err("incomplete rendered batch".into());
                    }
                    std::thread::sleep(Duration::from_secs(if field { 2 } else { 1 }));
                }
                if !field {
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
            let chunks = batch(&paths, workers, |p| self.extract(p))?;
            let mut data = Examples::default();
            let mut counts = vec![];
            for item in chunks {
                counts.push(if field {
                    item.labels.len()
                } else {
                    item.labels.iter().filter(|p| p[0] == 1.).count()
                } as i64);
                append(&mut data, item);
            }
            if data.labels.is_empty() {
                return Err("empty training block".into());
            }
            let stage = tempfile::tempdir_in(cache)?;
            let tmp = stage.path().join("patches.npz");
            let mut writer = Writer::create(&tmp)?;
            writer.bytes("x", &[data.labels.len(), 32, 32, 3], &data.pairs)?;
            writer.rows_f32("y", &data.labels)?;
            writer.integers(
                "seeds",
                &ids.iter().copied().map(i64::from).collect::<Vec<_>>(),
            )?;
            if field {
                writer.string("curriculum", VERSION)?;
            }
            writer.integers(if field { "counts" } else { "positive" }, &counts)?;
            writer.finish()?;
            fs::hard_link(&tmp, file)?;
        }
        Ok(())
    }
    fn read(self, path: &Path, ids: &[u32]) -> Result<Examples> {
        let mut file = Reader::open(path)?;
        if !file
            .integers("seeds")?
            .into_iter()
            .eq(ids.iter().copied().map(i64::from))
        {
            return Err("incomplete or mixed seed cache".into());
        }
        let (shape, pairs) = file.bytes("x")?;
        let labels = file.rows_f32("y")?;
        if shape != [labels.len(), 32, 32, 3] || labels.iter().flatten().any(|x| !x.is_finite()) {
            return Err("inconsistent BallNet labels".into());
        }
        match self {
            Self::Field(_) => {
                let counts = file
                    .integers("counts")?
                    .into_iter()
                    .map(usize::try_from)
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                curriculum::check_cache(
                    &file.string("curriculum")?,
                    &counts,
                    ids,
                    shape[0],
                    labels.len(),
                )?;
            }
            Self::Shots => {
                let positives = file.integers("positive")?;
                if positives.len() != ids.len()
                    || ids
                        .iter()
                        .zip(positives)
                        .any(|(&s, n)| n < 0 || (s >= SHOT_START && n == 0))
                {
                    return Err("missing bag training positives".into());
                }
            }
        }
        Ok(Examples { pairs, labels })
    }
    pub fn reproduce_archived(
        self,
        cache: &Path,
        prior: &Path,
        out: &Path,
        device: Device,
        epochs: usize,
    ) -> Result<()> {
        let seeds = self.seeds()?;
        if files(cache)?.len() != seeds.len().div_ceil(self.chunks()) {
            return Err("unexpected shard count".into());
        }
        let mut data = Examples::default();
        for (k, ids) in seeds.chunks(self.chunks()).enumerate() {
            append(
                &mut data,
                self.read(&self.file(cache, k * self.chunks()), ids)?,
            );
        }
        let (seed, epochs, lr) = match self {
            Self::Shots => (191, epochs, 0.00035),
            Self::Field(_) => (236, 3, 0.00024),
        };
        tch::manual_seed(seed);
        let net = BallNet::load(prior, device)?;
        if !net.color {
            return Err("expected a color checkpoint".into());
        }
        train(&net, data, epochs, lr, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "original detector crops from both pre-curriculum schedules"]
    fn archived_patches() -> Result<()> {
        let root = PathBuf::from(std::env::var("LEAD_ROUNDS")?);
        for (folder, shard, expected, field_mode) in [
            ("validation", "0.npz", 6_100_000, true),
            ("matrix/data", "00000.npz", 4_100_000, false),
        ] {
            let base = root.join(folder);
            let mut file = Reader::open(&base.join("crops").join(shard))?;
            let ids = file.integers("seeds")?;
            assert_eq!(ids[0], expected);
            let (dims, rgb) = file.bytes("x")?;
            let labels = file.rows_f32::<4>("y")?;
            assert_eq!(dims, [labels.len(), 32, 32, 3]);
            let counts = file.integers(if field_mode { "counts" } else { "positive" })?;
            let mut index = 0;
            for (&id, &count) in ids.iter().zip(&counts).take(8) {
                let clip = Video::read(&base.join(format!("train/{id}.npz")))?;
                let examples = if field_mode {
                    field(&clip)?
                } else {
                    shots(&clip)?
                };
                let size = examples.labels.len();
                let n = if field_mode {
                    size
                } else {
                    examples.labels.iter().filter(|v| v[0] == 1.).count()
                };
                assert_eq!(n, count as usize, "seed {id}");
                for (j, label) in examples.labels.iter().enumerate() {
                    let other = labels[index + j];
                    assert!(
                        label.iter().zip(other).all(|(a, b)| (a - b).abs() < 1e-5),
                        "seed {id} row {j} {label:?} vs {other:?}"
                    );
                }
                let archived = &rgb[index * 3072..(index + size) * 3072];
                let error = examples
                    .pairs
                    .iter()
                    .zip(archived)
                    .map(|(a, b)| a.abs_diff(*b) as usize)
                    .sum::<usize>();
                assert!(
                    error as f64 / (archived.len() as f64) < 0.05,
                    "seed {id} RGB difference {error} over {} values",
                    archived.len()
                );
                index += size;
            }
            eprintln!("{folder} 8 archival videos {index} patches");
        }
        Ok(())
    }
}
pub mod archive;
pub mod engine;
