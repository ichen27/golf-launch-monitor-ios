//! Learn the address patch detector from stationary frames. The labels and
//! camera identifiers are checked before opening the associated image.
use crate::{
    detector::{AREA, HEIGHT, WIDTH},
    model::{Architecture, Model},
    samples::{self, Data, Entry},
    training::digest,
    weights, Result,
};
use lead::{impact::contact::random::Rng, portrait::frames_from};
use serde_json::{json, Value};
use std::{f64::consts::PI, fs, path::Path};
use tch::{
    nn::{AdamW, OptimizerConfig},
    Device, Kind, Reduction, Tensor,
};

type Point = [f64; 2];
type Dot = [f64; 3];
type Patch = [u8; 1024];

pub fn crop(frame: &[u8], xy: Point) -> Result<(Patch, Point)> {
    crop_at::<WIDTH>(frame, xy)
}
fn crop_at<const W: usize>(frame: &[u8], [x, y]: Point) -> Result<(Patch, Point)> {
    if frame.len() != W * HEIGHT
        || !(15.0..(W - 16) as f64).contains(&x)
        || !(15.0..176.).contains(&y)
    {
        return Err("setup mark must leave space for a 32-pixel crop".into());
    }
    let (x, y) = (x as usize, y as usize);
    let mut out = [0; 1024];
    for (r, dest) in out.as_chunks_mut::<32>().0.iter_mut().enumerate() {
        let at = (y + r - 15) * W + x - 15;
        dest.copy_from_slice(&frame[at..at + 32]);
    }
    Ok((out, [x as f64 + 0.5, y as f64 + 0.5]))
}
fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The allowed centers are at least 15 pixels inside the frame. Neither
/// blur reaches the image border, so no padding rule is needed.
fn distractor<const W: usize>(frame: &[u8], center: Point, radius: f64, shift: f64) -> Point {
    let stride = W + 1;
    let mut sums = vec![0u32; (HEIGHT + 1) * stride];
    for (y, row) in frame.as_chunks::<W>().0.iter().enumerate() {
        let mut sum = 0;
        for (x, &v) in row.iter().enumerate() {
            sum += u32::from(v);
            sums[(y + 1) * stride + x + 1] = sums[y * stride + x + 1] + sum;
        }
    }
    let mean = |x: usize, y: usize, r: usize| {
        let a = (y - r) * stride + x - r;
        let k = 2 * r + 1;
        let b = a + k * stride;
        let area = (k * k) as u32;
        (sums[b + k] + sums[a] - sums[b] - sums[a + k] + area / 2) / area
    };
    let mut best = None;
    for y in 15..=175 {
        for x in 15..=W - 17 {
            let p = [x as f64, y as f64];
            if distance(p.map(|v| v + shift), center) < radius {
                continue;
            }
            let contrast = mean(x, y, 2).saturating_sub(mean(x, y, 12));
            if best.is_none_or(|(v, _)| v < contrast) {
                best = Some((contrast, p));
            }
        }
    }
    best.unwrap().1
}
pub fn append(data: &mut Data<4>, frame: &[u8], [x, y, d]: Dot, rng: &mut Rng) -> Result<()> {
    if !(d > 3. && d < 24. && x.is_finite() && y.is_finite()) {
        return Err("invalid projected setup ball".into());
    }
    for [dx, dy] in [
        [rng.normal().clamp(-3., 3.), rng.normal().clamp(-3., 3.)],
        [-6. + 12. * rng.uniform(), -6. + 12. * rng.uniform()],
    ] {
        let (image, [u, v]) = crop(frame, [x + dx, y + dy])?;
        data.pairs.extend(image);
        data.labels.push([
            1.,
            ((x - u) / 4.) as f32,
            ((y - v) / 4.) as f32,
            ((d - 11.) / 6.) as f32,
        ]);
    }
    let radius = 25. + d / 2.;
    let angle = PI + PI * rng.uniform();
    let near = [x + radius * angle.cos(), y + radius * angle.sin()];
    for p in [near, distractor::<WIDTH>(frame, [x, y], radius, 0.)] {
        let (image, mark) = crop(frame, p)?;
        if distance(mark, [x, y]) <= 16. * 2_f64.sqrt() + d / 2. {
            return Err("setup ball inside negative crop".into());
        }
        data.pairs.extend(image);
        data.labels.push([0.; 4]);
    }
    Ok(())
}
struct Example {
    pixels: Vec<u8>,
    mark: Point,
    dot: Dot,
}
fn read(root: &Path, split: &str, id: &str, expected: Option<(&str, bool)>) -> Result<Example> {
    if id.contains(['/', '\\']) || id.is_empty() {
        return Err("invalid setup window".into());
    }
    let input = root.join("inputs").join(split).join(format!("{id}.json"));
    let meta: Value = serde_json::from_slice(&fs::read(&input)?)?;
    if meta["mode"] != "portrait" || meta["station"] != "trailArm" {
        return Err("wrong setup station".into());
    }
    let truth: Value = serde_json::from_slice(&fs::read(
        root.join("answers").join(split).join(format!("{id}.json")),
    )?)?;
    if expected.is_some_and(|(family, miss)| truth["family"] != family || truth["miss"] != miss) {
        return Err("wrong training family or whiff flag".into());
    }
    let mark = serde_json::from_value(meta["address"].clone())?;
    let dot = serde_json::from_value(truth["dots"][0].clone())?;
    let mut pixels = frames_from(&input.with_extension("jpg"))?;
    pixels.truncate(AREA);
    Ok(Example { mark, dot, pixels })
}
fn training_data(root: &Path, entries: &[Entry]) -> Result<Data<4>> {
    let mut rng = Rng::new(8302);
    let mut rows = Data::default();
    for (key, family, miss) in entries {
        let ex = read(root, "train", key, Some((family, *miss)))?;
        append(&mut rows, &ex.pixels, ex.dot, &mut rng)?;
    }
    Ok(rows)
}
pub fn valid([score, dx, dy, d]: [f64; 4]) -> bool {
    let diameter = 11. + 6. * d;
    [score, dx, dy, d].into_iter().all(f64::is_finite)
        && score >= (0.65_f64 / 0.35).ln()
        && diameter > 3.
        && diameter < 24.
        && dx.abs().max(dy.abs()) <= 2.
}
pub fn development(root: &Path, net: &Model) -> Result<Value> {
    let _guard = tch::no_grad_guard();
    let mut files = fs::read_dir(root.join("inputs/dev"))?
        .map(|e| e.map(|f| f.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    files.retain(|p| p.extension().is_some_and(|e| e == "jpg"));
    files.sort();
    let mut errors = Vec::new();
    let (mut controls, mut initial, mut diameter) = (0usize, 0., 0.);
    for path in &files {
        let id = path
            .file_stem()
            .and_then(|x| x.to_str())
            .ok_or("invalid setup path")?;
        let Example {
            pixels,
            mark,
            dot: [x, y, d],
        } = read(root, "dev", id, None)?;
        let (a, center) = crop(&pixels, mark)?;
        let (b, _) = crop(&pixels, [mark[0] - 48., mark[1]])?;
        let input = Tensor::from_slice(&[a, b].concat()).view([2, 32, 32, 1]);
        let output = net.forward(&input, false)?.to_device(Device::Cpu);
        let pred = |i| std::array::from_fn(|j| output.double_value(&[i, j as i64]));
        controls += usize::from(valid(pred(1)));
        let p = pred(0);
        if valid(p) {
            initial += distance(mark, [x, y]);
            errors.push(distance(
                [center[0] + p[1] * 4., center[1] + p[2] * 4.],
                [x, y],
            ));
            diameter += (11. + 6. * p[3] - d).abs();
        }
    }
    if errors.is_empty() {
        return Err("no accepted setup detections".into());
    }
    errors.sort_by(f64::total_cmp);
    let n = errors.len() as f64;
    let q = 0.95 * (n - 1.);
    let p95 = errors[q as usize] * (1. - q.fract()) + errors[q.ceil() as usize] * q.fract();
    Ok(
        json!({"windows":files.len(),"accepted":errors.len(),"false_accepts_at_offset":controls,
        "mean_initial_px":initial/n,"mean_refined_px":errors.iter().sum::<f64>()/n,
        "p95_refined_px":p95,"diameter_mae_px":diameter/n}),
    )
}
pub fn optimize(
    net: &Model,
    images: &Tensor,
    labels: &Tensor,
    epochs: usize,
    lr: f64,
) -> Result<()> {
    let n = images.size4()?.0;
    if n == 0
        || epochs == 0
        || labels.size() != [n, 4]
        || net.kind != Architecture::Setup
        || !lr.is_finite()
        || lr <= 0.
    {
        return Err("invalid setup fitting parameters".into());
    }
    let device = net.store.device();
    let images = images.to_device(device);
    let labels = labels.to_device(device);
    let mut opt = AdamW::default().build(&net.store, lr)?;
    for epoch in 0..epochs {
        opt.set_lr(
            0.00018 + (lr - 0.00018) * (1. + (PI * epoch as f64 / epochs as f64).cos()) / 2.,
        );
        for batch in Tensor::randperm(n, (Kind::Int64, device)).split(192, 0) {
            let y = labels.index_select(0, &batch);
            let p = net.forward(&images.index_select(0, &batch), true)?;
            let mask = y.select(1, 0);
            let score = p.select(1, 0).binary_cross_entropy_with_logits::<Tensor>(
                &mask,
                None,
                None,
                Reduction::Mean,
            );
            let error = p
                .narrow(1, 1, 3)
                .smooth_l1_loss(&y.narrow(1, 1, 3), Reduction::None, 0.12);
            let loss =
                score + (mask * error.mean_dim(1, false, Kind::Float)).mean(Kind::Float) * 4.;
            if !f64::try_from(&loss)?.is_finite() {
                return Err("nonfinite setup loss".into());
            }
            opt.backward_step(&loss);
        }
    }
    Ok(())
}

pub fn reproduce_archived(
    pilot: &Path,
    root: &Path,
    out: &Path,
    count: usize,
    epochs: usize,
    device: Device,
) -> Result<Value> {
    if out.try_exists()? || epochs == 0 {
        return Err("use a new setup model directory and at least one epoch".into());
    }
    tch::manual_seed(2657);
    tch::set_num_threads(2);
    let entries = samples::schedule(pilot, count)?;
    let data = training_data(root, &entries)?;
    let net = Model::new(Architecture::Setup, device);
    let x = Tensor::from_slice(&data.pairs).view([-1, 32, 32, 1]);
    let y = Tensor::from_slice(data.labels.as_flattened()).view([-1, 4]);
    optimize(&net, &x, &y, epochs, 0.002)?;
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let dir = tempfile::tempdir_in(parent)?;
    let file = dir.path().join("setup.pt");
    weights::save(&file, net.store.variables().into_iter().collect())?;
    let net = Model::load(Architecture::Setup, &file, Device::Cpu)?;
    let record = json!({"device":format!("{device:?}").to_lowercase(),"epochs":epochs,"events":count,"windows":entries.len(),
        "samples":data.labels.len(),"positives":data.labels.iter().filter(|t|t[0]>0.).count(),
        "ordered_ids_sha256":samples::schedule_hash(&entries)?,"sha256":digest(&file)?,"development":development(root,&net)?});
    fs::write(
        dir.path().join("training.json"),
        serde_json::to_vec_pretty(&record)?,
    )?;
    fs::rename(dir.path(), out)?;
    Ok(record)
}

#[cfg(test)]
mod tests;

pub mod zones;
