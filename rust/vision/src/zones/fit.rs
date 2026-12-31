//! Fixed archival sampler. Frame zero belongs to the same clip as every
//! paired crop, except for the prescribed indoor comparison plate.
use super::*;
#[derive(Default)]
pub(super) struct Samples {
    pub ball: Data<4>,
    pub dense: Data<4>,
    pub detail: Data<3>,
}
fn jitter(rng: &mut Rng, point: Point, half: f64) -> Point {
    point.map(|v| v - half + 2. * half * rng.uniform())
}
fn distance([x, y]: Point, [u, v]: Point) -> f64 {
    (x - u).hypot(y - v)
}
impl Samples {
    fn append(
        &mut self,
        image: &[u8],
        reference: &[u8],
        dot: Option<Dot>,
        rng: &mut Rng,
    ) -> Result<()> {
        let candidates = color::candidates(image, SIDE, SIDE, true)?;
        let center = if let Some([x, y, d]) = dot {
            let xy = [x, y];
            let nearest = candidates.iter().find(|&&v| distance(v, xy) < 5.);
            for mark in std::iter::once(jitter(rng, xy, 2.)).chain(nearest.copied()) {
                self.ball.pairs.extend(color::patch(image, SIDE, mark)?);
                self.ball.labels.push(
                    [1., (x - mark[0]) / 4., (y - mark[1]) / 4., (d - 11.) / 6.].map(|v| v as f32),
                );
            }
            for sigma in [0.55, 1.65] {
                let noise = xy.map(|v| v + sigma * rng.normal());
                let (pair, [u, v]) = color::pair(image, reference, SIDE, noise)?;
                self.detail.pairs.extend(pair);
                self.detail
                    .labels
                    .push([(x - u) as f32, (y - v) as f32, (d - 12.) as f32]);
            }
            jitter(rng, xy, 23.)
        } else {
            jitter(rng, [96.; 2], 56.)
        };
        let negative = |p: &Point| dot.is_none_or(|[x, y, _]| distance(*p, [x, y]) > 24.);
        let mut negatives = candidates
            .into_iter()
            .filter(negative)
            .take(2)
            .collect::<Vec<_>>();
        if negatives.is_empty() {
            let p = jitter(rng, [95.5; 2], 79.5);
            if negative(&p) {
                negatives.push(p);
            }
        }
        for p in negatives {
            self.ball.pairs.extend(color::patch(image, SIDE, p)?);
            self.ball.labels.push([0.; 4]);
        }
        let [left, top] =
            center.map(|v| ((v / 2.).round_ties_even() * 2. - 40.).clamp(0., 112.) as usize);
        half_pair(image, reference, left, top, 80, &mut self.dense.pairs);
        self.dense.labels.push(dot.map_or([0.; 4], |[x, y, d]| {
            [
                (x - left as f64) as f32,
                (y - top as f64) as f32,
                d as f32,
                1.,
            ]
        }));
        Ok(())
    }
    pub(super) fn clip(
        &mut self,
        shot: &Value,
        v: &str,
        images: &[u8],
        rng: &mut Rng,
    ) -> Result<()> {
        if images.len() != 27 * SIZE {
            return Err("invalid frame count".into());
        }
        let target = targets(shot, v)?;
        if target[0].0 != "setup" {
            return Err("missing setup on training shot".into());
        }
        let mut selected = vec![0, 1];
        for (range, n) in [(2..10, 1), (10..18, 2)] {
            let valid = range.filter(|&i| target[i].1.is_some()).collect::<Vec<_>>();
            selected.extend(
                rng.permutation(valid.len())
                    .into_iter()
                    .take(n)
                    .map(|i| valid[i]),
            );
        }
        for i in selected {
            let k = FRAMES[i] * SIZE;
            self.append(&images[k..k + SIZE], &images[..SIZE], target[i].1, rng)?;
        }
        Ok(())
    }
}
pub(super) fn training(root: &Path) -> Result<(BTreeMap<String, Samples>, usize)> {
    let keys = rtx::labels(root, "train")?;
    let mut rng = Rng::new(17041);
    let mut data: BTreeMap<String, Samples> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    rtx::clips(root, "train", |id, view, rgb| {
        if !VIEWS.contains(&view) || !seen.insert((id.to_owned(), view.to_owned())) {
            return Err("duplicate or unknown training view".into());
        }
        let shot = &keys.get(id).ok_or("unknown training attempt")?["shot"];
        data.entry(view.to_owned())
            .or_default()
            .clip(shot, view, rgb, &mut rng)
    })?;
    if keys.is_empty() || seen.len() != keys.len() * 3 {
        return Err("incomplete training inputs".into());
    }
    for v in VIEWS {
        let sample = rtx::indoor(root, v)?;
        let dot = [sample.center.x, sample.center.y, sample.radius * 2.];
        for i in INDOOR {
            data.get_mut(v).ok_or("missing camera")?.append(
                &sample.rgb[i * SIZE..(i + 1) * SIZE],
                &sample.rgb[150 * SIZE..151 * SIZE],
                Some(dot),
                &mut rng,
            )?;
        }
    }
    Ok((data, keys.len()))
}

pub(super) fn optimize<const K: usize>(
    model: &Model,
    data: Data<K>,
    epochs: usize,
) -> Result<Value> {
    let n = data.labels.len() as i64;
    let (side, channels, k) = match model.kind {
        Architecture::Setup => (32, 3, 4),
        Architecture::Dense => (40, 6, 4),
        Architecture::Precision => (32, 6, 3),
    };
    if n == 0 || epochs == 0 || K != k || data.pairs.len() as i64 != n * side * side * channels {
        return Err("incomplete detector fitting inputs".into());
    }
    let x = Tensor::from_slice(&data.pairs).view([n, side, side, channels]);
    let y = Tensor::from_slice(data.labels.as_flattened()).view([n, K as i64]);
    drop(data);
    let device = model.store.device();
    let lr = if model.kind == Architecture::Precision {
        0.0015
    } else {
        0.002
    };
    let mut opt = AdamW::default().build(&model.store, lr)?;
    let mut losses = vec![];
    for epoch in 0..epochs {
        opt.set_lr(
            0.00012
                + (lr - 0.00012)
                    * (1. + (std::f64::consts::PI * epoch as f64 / epochs as f64).cos())
                    / 2.,
        );
        let mut total = Tensor::zeros([], (Kind::Float, device));
        for ids in Tensor::randperm(n, (Kind::Int64, Device::Cpu)).split(128, 0) {
            let row = y.index_select(0, &ids).to_device(device);
            let pred = model.forward(&x.index_select(0, &ids), true)?;
            let loss = match model.kind {
                Architecture::Dense => dense_loss(&pred, &row)?,
                Architecture::Setup => {
                    let mask = row.select(1, 0);
                    let reg = pred.narrow(1, 1, 3).smooth_l1_loss(
                        &row.narrow(1, 1, 3),
                        Reduction::None,
                        0.12,
                    );
                    pred.select(1, 0)
                        .binary_cross_entropy_with_logits::<Tensor>(
                            &mask,
                            None,
                            None,
                            Reduction::Mean,
                        )
                        + (mask * reg.mean_dim(1, false, Kind::Float)).mean(Kind::Float) * 4.
                }
                Architecture::Precision => crate::training::precision_loss(&pred, &row),
            };
            total += loss.detach() * ids.size()[0];
            opt.backward_step(&loss);
        }
        let avg = f64::try_from(total)? / n as f64;
        if !avg.is_finite() {
            return Err("nonfinite detector training loss".into());
        }
        losses.push(avg);
    }
    Ok(json!({"samples":n,"epochs":epochs,"loss":losses}))
}
pub fn reproduce_archived(root: &Path, dir: &Path, device: Device) -> Result<()> {
    fs::create_dir(dir)?;
    tch::manual_seed(17041);
    let (mut data, n) = training(root)?;
    let mut manifest = json!({"seed":17041,"device":format!("{device:?}").to_lowercase(),"events":n,"indoor_frames":INDOOR,"models":{}});
    for v in VIEWS {
        let mut samples = data.remove(v).ok_or("missing training camera")?;
        for (name, kind, epochs) in HEADS {
            let model = Model::new(kind, device);
            let mut run = match kind {
                Architecture::Setup => optimize(&model, std::mem::take(&mut samples.ball), epochs)?,
                Architecture::Dense => {
                    optimize(&model, std::mem::take(&mut samples.dense), epochs)?
                }
                Architecture::Precision => {
                    optimize(&model, std::mem::take(&mut samples.detail), epochs)?
                }
            };
            let file = format!("{v}-{name}.pt");
            let path = dir.join(&file);
            weights::save(&path, model.store.variables().into_iter().collect())?;
            run["sha256"] = json!(digest(&path)?);
            manifest["models"][file] = run;
        }
    }
    write(&dir.join("training.json"), &manifest)
}
