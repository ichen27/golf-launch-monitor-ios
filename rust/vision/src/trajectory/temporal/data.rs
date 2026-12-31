//! Motion-aligned training crops. Generate validation first and keep the
//! observation count per scene, including all empty control scenes.
use super::{
    frontend::{embed, PRECISION},
    training::{SHARD, START, TOTAL, TRAIN},
    *,
};
use crate::{
    model::{Architecture, Model},
    trajectory::crop,
};
use lead::{
    impact::contact::random::Rng,
    npz::Writer,
    spin_evidence::simulation::{
        curriculum::{self, Revision, Trial, MIN_VIDEO, VERSION},
        images::{decode, Clip},
    },
};
struct Patch {
    pixels: Vec<u8>,
    meta: Feature,
    target: [f32; 5],
}
fn extract(file: &Path, trial: &Trial, seed: u32, revision: Revision) -> Result<Vec<Patch>> {
    let clip = Clip::read(file)?;
    revision.verify(trial, &clip.info, "field-train", seed)?;
    patches(file, seed, &clip)
}
fn patches(file: &Path, seed: u32, clip: &Clip) -> Result<Vec<Patch>> {
    let info = &clip.info;
    let [left, top, w, h] = serde_json::from_value::<[i64; 4]>(info["crop"].clone())?;
    if file.file_stem().and_then(|v| v.to_str()) != Some(seed.to_string().as_str())
        || !(START..START + TOTAL as i64).contains(&(seed as i64))
        || info["format"] != "bgr"
        || info["empirical"] != false
        || info["private_plate"] == true
        || (w, h) != (224, 144)
    {
        return Err("expected a synthetic training crop".into());
    }
    let cam = Lens::parse(&info["camera"])?.camera;
    let exposure = info["exposure"].as_f64().ok_or("missing exposure")?;
    let mut rng = Rng::new(seed as u64 + 456);
    let image = |i: usize| -> Result<Vec<u8>> {
        let (pixels, x, y) = decode(&clip.frames[i])?;
        if (x, y) != (224, 144) {
            return Err("unexpected crop size".into());
        }
        Ok(pixels)
    };
    let reference = image(0)?;
    let mut out = vec![];
    for (i, &[u, v, d, visibility, time]) in clip.truth.iter().enumerate() {
        if time <= 0.
            || info["miss"] == true
            || visibility < 0.6
            || !(2.0..222.).contains(&u)
            || !(2.0..142.).contains(&v)
        {
            continue;
        }
        let noise = [rng.normal(), rng.normal()];
        let scale = [0.2, 0.45, 0.75, 1.1][rng.index(4)];
        let (pixels, [a, b]) = crop(
            &image(i)?,
            &reference,
            224,
            144,
            [u + noise[0] * scale, v + noise[1] * scale],
        )?;
        let j = clip.truth[i.saturating_sub(1)];
        let k = clip.truth[(i + 1).min(clip.truth.len() - 1)];
        if k[4] <= j[4] {
            return Err("expected strictly ordered crop times".into());
        }
        let velocity = |axis: usize| (k[axis] - j[axis]) * exposure / (k[4] - j[4]);
        out.push(Patch {
            pixels,
            meta: [
                i as f64,
                a + left as f64,
                b + top as f64,
                exposure,
                cam.readout,
                cam.focal,
            ]
            .map(|v| v as f32),
            target: [u - a, v - b, d - 12., velocity(0), velocity(1)].map(|v| v as f32),
        });
    }
    Ok(out)
}
fn save(path: &Path, first: usize, groups: Vec<Vec<Patch>>, net: &Model) -> Result<()> {
    if groups.len() != SHARD {
        return Err("incomplete temporal shard".into());
    }
    let lengths = groups.iter().map(|g| g.len() as i64).collect::<Vec<_>>();
    let mut x = vec![];
    let mut y = vec![];
    let mut z = vec![];
    let mut pixels = vec![];
    for item in groups.into_iter().flatten() {
        x.push(item.meta);
        y.push(item.target);
        pixels.extend(item.pixels);
        if x.len() % 512 == 0 {
            z.extend(embed(net, &pixels)?);
            pixels.clear();
        }
    }
    z.extend(embed(net, &pixels)?);
    if z.len() != x.len() || x.is_empty() {
        return Err("missing frozen observations".into());
    }
    let start = START + first as i64;
    let stage = tempfile::tempdir_in(path.parent().ok_or("missing cache directory")?)?;
    let temp = stage.path().join("cache.npz");
    let mut writer = Writer::create(&temp)?;
    writer.string("curriculum", VERSION)?;
    writer.integers("seeds", &(start..start + SHARD as i64).collect::<Vec<_>>())?;
    writer.integers("lengths", &lengths)?;
    writer.rows_f32("features", &x)?;
    writer.rows_f32("labels", &y)?;
    writer.rows_f16("embedding", &z)?;
    writer.finish()?;
    fs::hard_link(&temp, path)?;
    Ok(())
}

pub fn prepare(
    source: &Path,
    weights: &Path,
    out: &Path,
    device: Device,
    workers: usize,
) -> Result<()> {
    if workers == 0 || sha(weights)? != PRECISION {
        return Err("need a worker and the released precision net".into());
    }
    let net = Model::load(Architecture::Precision, weights, device)?;
    fs::create_dir_all(out)?;
    for first in (TRAIN..TOTAL)
        .step_by(SHARD)
        .chain((0..TRAIN).step_by(SHARD))
    {
        let path = out.join(format!("{first:06}.npz"));
        if path.exists() {
            training::Data::load(out, first, SHARD)?;
            continue;
        }
        let mut trials = vec![];
        for group in first / MIN_VIDEO..=(first + SHARD - 1) / MIN_VIDEO {
            trials.extend(curriculum::block("field-train", group)?);
        }
        let begin = first % MIN_VIDEO;
        let groups = std::thread::scope(|scope| -> Result<Vec<_>> {
            let mut tasks = vec![];
            let chunk = SHARD.div_ceil(workers.min(16));
            for (k, part) in trials[begin..begin + SHARD].chunks(chunk).enumerate() {
                tasks.push(scope.spawn(move || {
                    part.iter()
                        .enumerate()
                        .map(|(i, trial)| {
                            let seed = START as u32 + (first + k * chunk + i) as u32;
                            extract(
                                &source.join(format!("{seed}.npz")),
                                trial,
                                seed,
                                Revision::BagV3,
                            )
                            .map_err(|e| e.to_string())
                        })
                        .collect::<std::result::Result<Vec<_>, _>>()
                }))
            }
            let mut groups = vec![];
            for task in tasks {
                groups.extend(task.join().map_err(|_| "crop worker stopped")??);
            }
            Ok(groups)
        })?;
        save(&path, first, groups, &net)?;
    }
    Ok(())
}

#[test]
#[ignore = "original 224 by 144 crop and frozen development release"]
fn aligned_training_patch() -> Result<()> {
    use lead::npz::Reader;
    tch::set_num_threads(1);
    let root = std::path::PathBuf::from(std::env::var("LEAD_ROUNDS")?);
    let mut frozen = Reader::open(&root.join("temporal-v1/train/000000.npz"))?;
    let n = frozen.integers("lengths")?[0] as usize;
    // The original panel precedes both bag revisions. A later crop reuses
    // the same seed, so identify the source by its archived bytes.
    let source = root.join("trajectory/crop/6100000.npz");
    assert_eq!(
        sha(&source)?,
        "31ec301b068d0e391ed0e13788b38b004ba35ca566cda12f23c9529f02f60207"
    );
    let row = &Revision::BagV3.block("field-train", 0)?[0];
    assert!(extract(&source, row, START as u32, Revision::BagV3).is_err());
    let samples = patches(&source, START as u32, &Clip::read(&source)?)?;
    assert_eq!(samples.len(), n);
    assert!(n > 1);
    for ((patch, meta), labels) in samples
        .iter()
        .zip(frozen.rows_f32::<6>("features")?)
        .zip(frozen.rows_f32::<5>("labels")?)
    {
        assert_eq!(patch.meta, meta);
        assert_eq!(patch.target, labels);
    }
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("000000.npz");
    let net = Model::load(
        Architecture::Precision,
        &root.join("trajectory/precision.pt"),
        Device::Cpu,
    )?;
    let mut fixture = vec![samples];
    fixture.resize_with(SHARD, Vec::new);
    save(&path, 0, fixture, &net)?;
    let mut reader = Reader::open(&path)?;
    let mut peak = 0_f64;
    for (current, original) in reader
        .rows::<198>("embedding")?
        .into_iter()
        .zip(frozen.rows::<198>("embedding")?)
    {
        for (a, b) in current.into_iter().zip(original) {
            peak = peak.max((a - b).abs());
        }
    }
    eprintln!("crop activation peak {peak}");
    assert!(peak < 0.01);
    training::Data::load(temp.path(), 0, SHARD)?;
    Ok(())
}
