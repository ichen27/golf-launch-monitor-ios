//! Complete swing folds prevent camera frames from crossing their own fit.
//! The control clips enter inference only after final adaptation.
use super::*;
use lead::{
    impact::contact::random::Rng,
    video_club::portrait::{replay, score},
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Write};
type Points = [[f64; 2]; 5];
struct Example {
    pixels: Vec<u8>,
    xy: Points,
}
struct Affine {
    a: f64,
    b: f64,
    tx: f64,
    ty: f64,
}
impl Affine {
    fn draw(rng: &mut Rng) -> Self {
        let (s, c) = (-9. + 18. * rng.uniform()).to_radians().sin_cos();
        let scale = 0.78 + 0.41 * rng.uniform();
        let (a, b) = (scale * c, scale * s);
        let tx = (1. - a) * 80. - b * 44. - 15. + 30. * rng.uniform();
        let ty = b * 80. + (1. - a) * 44. - 7. + 14. * rng.uniform();
        Self { a, b, tx, ty }
    }
    fn transform(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let (x, y) = ((x - 0.5) / 2., (y - 0.5) / 2.);
        [
            (self.a * x + self.b * y + self.tx) * 2. + 0.5,
            (-self.b * x + self.a * y + self.ty) * 2. + 0.5,
        ]
    }
    fn warp(&self, src: &Example) -> Example {
        let det = self.a * self.a + self.b * self.b;
        let (a, b) = (self.a / det, -self.b / det);
        let tx = -(a * self.tx + b * self.ty);
        let ty = b * self.tx - a * self.ty;
        let mut pixels = vec![0; 5 * W * H];
        // Same fixed-point bilinear grid and replicated edge for all frames.
        let fixed = |x: f64| (x * 1024.).round_ties_even() as i32;
        for y in 0..H {
            let x0 = fixed(b * y as f64 + tx) + 16;
            let y0 = fixed(a * y as f64 + ty) + 16;
            for x in 0..W {
                let u = (x0 + fixed(a * x as f64)) >> 5;
                let v = (y0 + fixed(-b * x as f64)) >> 5;
                let (wx, wy) = ((u & 31) as u32, (v & 31) as u32);
                let at = |i: i32, j: i32| {
                    ((v >> 5) + j).clamp(0, H as i32 - 1) as usize * W
                        + ((u >> 5) + i).clamp(0, W as i32 - 1) as usize
                };
                let ids = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                for k in 0..5 {
                    let [p, q, r, s] = ids.map(|i| src.pixels[k * W * H + i] as u32);
                    let left = (32 - wx) * p + wx * q;
                    let right = (32 - wx) * r + wx * s;
                    pixels[k * W * H + y * W + x] =
                        (((32 - wy) * left + wy * right + 512) >> 10) as u8;
                }
            }
        }
        Example {
            pixels,
            xy: src.xy.map(|p| self.transform(p)),
        }
    }
}
fn adapt(
    seed: &Path,
    examples: &[&Example],
    synthetic: &[Example],
    out: &Path,
    device: Device,
) -> Result<()> {
    if examples.is_empty() || synthetic.is_empty() {
        return Err("missing adaptation examples".into());
    }
    tch::manual_seed(982);
    let mut rng = Rng::new(982);
    let net = Model::load(seed, device)?;
    let mut opt = AdamW::default().build(&net.store, 0.00028)?;
    let grid = grid(device);
    for _ in 0..65 {
        let mut pixels = Vec::with_capacity(20 * 5 * W * H);
        let mut centers = vec![];
        let mut push = |example: &Example| {
            pixels.extend_from_slice(&example.pixels);
            centers.push(example.xy.map(|p| p.map(|v| v as f32)));
        };
        let ids: [usize; 10] = std::array::from_fn(|_| rng.index(examples.len()));
        for i in ids {
            push(&Affine::draw(&mut rng).warp(examples[i]))
        }
        for _ in 0..10 {
            push(&synthetic[rng.index(synthetic.len())])
        }
        let (data, points) = tensors(TrainingSet { pixels, centers });
        let gain = Tensor::rand([20, 1, 1, 1], (Kind::Float, device)) * 0.8 + 0.65;
        let data = data.to_device(device).to_kind(Kind::Float);
        let images = (&data - 110.) * &gain + 70. + gain.rand_like() * 80. + data.randn_like() * 2.;
        // Inference mode keeps the learned running statistics fixed. The
        // gradients still update the convolution and affine parameters.
        let logits = net.forward(&images.clamp(0., 255.), false)?;
        opt.backward_step(&objective(logits, heat(&points.to_device(device), &grid)));
    }
    fs::create_dir(out)?;
    let mut info = read(&seed.join("fit.json"))?;
    info["phoneClips"] = json!(examples.len());
    info["steps"] = json!(65);
    info["adaptSeed"] = json!(982);
    net.save(out, info)?;
    crate::coreml::club::export_archived(out, out)?;
    Ok(())
}
fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn example(m: &Value, raw: &[u8], points: Points) -> Result<Example> {
    let (pixels, [x, y]) = data::patch(raw, serde_json::from_value(m["address"].clone())?)?;
    Ok(Example {
        pixels,
        xy: points.map(|[u, v]| [u - x as f64, v - y as f64]),
    })
}
fn training(folder: &Path, known: &BTreeSet<String>) -> Result<Vec<Example>> {
    if folder.file_name().is_none_or(|s| s != "train") {
        return Err("only mix in training clips".into());
    }
    let mut examples = vec![];
    let input = folder.join("inputs");
    for id in data::input_ids(&input)?.into_iter().take(768) {
        let file = format!("{id}.json");
        let label = read(&folder.join("answers").join(&file))?;
        if !known.contains(label["family"].as_str().ok_or("missing family")?) {
            return Err("unrecognized training family".into());
        }
        let (m, raw) = data::read_input(&input.join(&file))?;
        let centers: [Option<[f64; 2]>; 5] = serde_json::from_value(label["centers"].clone())?;
        examples.push(example(&m, &raw, centers.map(|p| p.unwrap_or([-999.; 2])))?);
    }
    Ok(examples)
}
pub fn adapt_archived(
    seed: &Path,
    train: &Path,
    phone: &Path,
    annotations: &Path,
    binary: &Path,
    out: &Path,
    device: Device,
) -> Result<()> {
    tch::set_num_threads(2);
    let info = read(&seed.join("fit.json"))?;
    if digest(&seed.join("head.pt"))? != info["sha256"] || info.get("phoneClips").is_some() {
        return Err("require a verified unadapted checkpoint".into());
    }
    let known: BTreeSet<String> = serde_json::from_value(info["trainFamilies"].clone())?;
    let synthetic = training(train, &known)?;
    let manual = score::annotations(annotations)?;
    if manual.len() < 8 {
        return Err("too few complete independent swings".into());
    }
    let mut seen = BTreeSet::new();
    let mut clips = BTreeMap::new();
    let mut controls = vec![];
    for id in data::input_ids(phone)? {
        let (meta, raw) = data::read_input(&phone.join(format!("{id}.json")))?;
        if !seen.insert(Sha256::digest(&raw)) {
            return Err("duplicate camera burst across IDs".into());
        }
        if let Some(points) = manual.get(&id) {
            clips.insert(id, example(&meta, &raw, points.map(|p| p.to_array()))?);
        } else {
            controls.push(id);
        }
    }
    if clips.len() != manual.len() {
        return Err("missing labeled phone burst".into());
    }
    if out.exists() {
        return Err("choose a new output directory".into());
    }
    fs::create_dir_all(out)?;
    let mut combined = tempfile::NamedTempFile::new_in(out)?;
    let keys: Vec<_> = clips.keys().cloned().collect();
    for fold in 0..=4 {
        let (folder, held, name) = if fold < 4 {
            (
                out.join(fold.to_string()),
                data::partition(&keys, fold),
                "held.jsonl",
            )
        } else {
            (out.join("final"), controls.clone(), "controls.jsonl")
        };
        let examples: Vec<_> = clips
            .iter()
            .filter_map(|(id, row)| (!held.contains(id)).then_some(row))
            .collect();
        adapt(seed, &examples, &synthetic, &folder, device)?;
        let result = folder.join(name);
        replay::replay(
            binary,
            &folder.join("PortraitClub.bin"),
            phone,
            &held,
            &result,
            false,
        )?;
        combined.write_all(&fs::read(result)?)?;
    }
    combined.persist_noclobber(out.join("crossfit.jsonl"))?;
    Ok(())
}
#[test]
fn affine_registration_preserves_relative_timing() {
    let src = Example {
        pixels: (0..5 * H * W).map(|i| (i % 251) as u8).collect(),
        xy: [[1., 5.]; 5],
    };
    let identity = Affine {
        a: 1.,
        b: 0.,
        tx: 0.,
        ty: 0.,
    };
    let same = identity.warp(&src);
    assert_eq!(same.pixels, src.pixels);
    assert_eq!(same.xy, src.xy);
    let shift = Affine {
        tx: 1.,
        ty: -1.,
        ..identity
    }
    .warp(&src);
    for k in 0..5 {
        assert_eq!(shift.xy[k], [3., 3.]);
        assert_eq!(shift.pixels[k * H * W], src.pixels[k * H * W + W]);
    }
}
