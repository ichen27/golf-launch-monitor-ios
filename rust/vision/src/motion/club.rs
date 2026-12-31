//! Historical down-the-line ClubNet. Every pixel used in the fit is from
//! the pre-contact window determined by the separate launch detector.
use super::*;
use glam::DVec2 as P;
use lead::spin_evidence::simulation::images::motion::camera;
const CENTER: [f64; 3] = [75., 0., -3.];
const SPREAD: [f64; 3] = [20., 6., 5.];
const PLANE: usize = 160 * 320;
const DOWNSAMPLED: usize = 80 * 160;
pub struct Burst {
    pub images: Vec<u8>,
    pub times: Vec<f64>,
    pub ball: [f64; 2],
    pub origin: [f64; 2],
    pub pose: [f64; 3],
    pub rate: usize,
}
impl Burst {
    pub fn read(z: &mut Reader) -> Result<Self> {
        let (shape, images) = z.bytes("images")?;
        let times = z.vector("times")?;
        if shape != [times.len(), 160, 320] {
            return Err("invalid club images".into());
        }
        Ok(Self {
            images,
            times,
            ball: vector(z, "ball")?,
            origin: vector(z, "origin")?,
            pose: vector(z, "pose")?,
            rate: z.integer("rate")?.try_into()?,
        })
    }
    fn inputs(&self) -> Result<Vec<f32>> {
        let n = self.times.len();
        if n < 3 || self.images.len() != n * PLANE {
            return Err("expected three or more 320 by 160 images".into());
        }
        let mut values = vec![0.; n * 2 * DOWNSAMPLED];
        let mut mean = vec![0.; DOWNSAMPLED];
        for (i, pixels) in self.images.as_chunks::<PLANE>().0.iter().enumerate() {
            for (j, m) in mean.iter_mut().enumerate() {
                let k = j / 160 * 640 + j % 160 * 2;
                let total = [k, k + 1, k + 320, k + 321]
                    .into_iter()
                    .map(|a| pixels[a] as u16)
                    .sum::<u16>();
                let x = ((total + 2) / 4) as f32;
                values[2 * i * DOWNSAMPLED + j] = x;
                *m += x;
            }
        }
        for i in 0..n {
            for (j, m) in mean.iter().enumerate() {
                let k = i * 2 * DOWNSAMPLED + j;
                let x = values[k];
                values[k] = (x - 110.) / 70.;
                values[k + DOWNSAMPLED] = (x - m / n as f32) / 40.;
            }
        }
        Ok(values)
    }

    /// Millisecond trajectory in a local plane through the resting ball.
    /// No club identity or inferred impact time is included in the vector.
    fn features(&self, peaks: &[Location]) -> Result<Option<[f64; 23]>> {
        let lens = camera(self.pose, 1, self.rate)?;
        let cam = lens.camera;
        let size = cam.eye.length() / cam.focal * 1000.;
        let good: Vec<_> = peaks
            .iter()
            .zip(&self.times)
            .filter(|(p, _)| p.confidence > -1.5)
            .collect();
        if good.len() < 2
            || peaks.len() != self.times.len()
            || self.times.windows(2).any(|x| x[1] <= x[0])
        {
            return Ok(None);
        }
        let pixels = good
            .iter()
            .map(|(p, _)| p.xy + P::from_array(self.origin))
            .collect::<Vec<_>>();
        let mut times = good
            .iter()
            .zip(&pixels)
            .map(|((_, t), q)| **t + cam.readout * ((q.y + 0.5) / cam.height as f64 - 0.5))
            .collect::<Vec<_>>();
        let end = *times.last().unwrap();
        for t in &mut times {
            *t = (*t - end) * 1000.
        }
        if -times[0] < 3. || times.windows(2).any(|t| t[1] <= t[0]) {
            return Ok(None);
        }
        let coords: Vec<_> = pixels
            .iter()
            .map(|p| (*p - P::from_array(self.ball)) * size)
            .collect();
        let span = coords.iter().copied().reduce(P::max).unwrap()
            - coords.iter().copied().reduce(P::min).unwrap();
        if span.length() < 12. {
            return Ok(None);
        }
        let n = good.len() as f64;
        let tbar = times.iter().sum::<f64>() / n;
        let mean = coords.iter().sum::<P>() / n;
        let v = times
            .iter()
            .zip(&coords)
            .map(|(t, p)| (t - tbar) * (*p - mean))
            .sum::<P>()
            / times.iter().map(|t| (t - tbar).powi(2)).sum::<f64>();
        let b = mean - v * tbar;
        let residual: Vec<_> = times
            .iter()
            .zip(&coords)
            .map(|(t, p)| *p - (b + v * *t))
            .collect();
        let var = residual.iter().map(|p| *p * *p).sum::<P>() / n;
        let last = good.len() - 1;
        let [a, h, d] = self.pose;
        let values = [
            a,
            h,
            d,
            self.rate as f64 / 240.,
            n,
            times[0],
            v.x,
            v.y,
            b.x,
            b.y,
            span.x,
            span.y,
            residual[0].x,
            residual[0].y,
            residual[last].x,
            residual[last].y,
            var.x.sqrt(),
            var.y.sqrt(),
            coords[0].x,
            coords[0].y,
            coords[last].x,
            coords[last].y,
            good.iter().map(|(p, _)| p.confidence as f64).sum::<f64>() / n,
        ];
        Ok(values.iter().all(|v| v.is_finite()).then_some(values))
    }
}

#[derive(Clone, Copy)]
struct Location {
    xy: P,
    confidence: f32,
}
fn peaks(logits: Tensor) -> Result<Vec<Location>> {
    let values = Vec::<f32>::try_from(logits.to_device(Device::Cpu).view([-1]))?;
    let mut peaks = vec![];
    for row in values.as_chunks::<800>().0 {
        let best = (0..800)
            .reduce(|i, j| if row[j] > row[i] { j } else { i })
            .unwrap();
        let (u, v) = (best % 40, best / 40);
        let mut sum = 0f32;
        let mut weighted = P::ZERO;
        for y in v.saturating_sub(1)..=(v + 1).min(19) {
            for x in u.saturating_sub(1)..=(u + 1).min(39) {
                let w = (row[y * 40 + x] - row[best]).exp();
                weighted += P::new(x as f64, y as f64) * w as f64;
                sum += w;
            }
        }
        peaks.push(Location {
            xy: weighted * 8. / sum as f64 + P::splat(3.5),
            confidence: row[best],
        });
    }
    Ok(peaks)
}
fn locator(path: nn::Path) -> nn::SequentialT {
    let mut net = nn::seq_t();
    for (i, (a, b)) in [(2, 12), (12, 20), (20, 32), (32, 32)]
        .into_iter()
        .enumerate()
    {
        let conv = nn::ConvConfig {
            stride: if i < 2 { 2 } else { 1 },
            padding: 1,
            bias: false,
            ws_init: initial(a * 9),
            ..Default::default()
        };
        net = net
            .add(nn::conv2d(&path / (3 * i), a, b, 3, conv))
            .add(nn::batch_norm2d(
                &path / (3 * i + 1),
                b,
                nn::BatchNormConfig {
                    ws_init: nn::Init::Const(1.),
                    ..Default::default()
                },
            ))
            .add_fn(|x| x.relu());
    }
    net.add(nn::conv2d(
        &path / 12,
        32,
        1,
        1,
        nn::ConvConfig {
            ws_init: initial(32),
            bs_init: initial(32),
            ..Default::default()
        },
    ))
}
pub struct ClubNet {
    store: nn::VarStore,
    locator: nn::SequentialT,
    reg: nn::Sequential,
    stats: Stats<23, 3>,
}
pub struct Prediction {
    pub delivery: Option<[f64; 3]>,
    pub centers: Vec<Option<[f64; 2]>>,
}
impl ClubNet {
    pub fn load(path: &Path) -> Result<Self> {
        let store = nn::VarStore::new(Device::Cpu);
        let locator = locator(store.root() / "net");
        let reg = dense(store.root() / "reg", [23, 64, 48, 3]);
        let stats = checkpoint::load(path, &store)?;
        Ok(Self {
            store,
            locator,
            reg,
            stats,
        })
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        checkpoint::save(path, &self.store, &self.stats)
    }
    pub fn baseline(&self) -> [f64; 3] {
        self.stats.baseline
    }
    pub fn predict(&self, burst: &Burst) -> Result<Prediction> {
        let _guard = tch::no_grad_guard();
        let input = Tensor::from_slice(&burst.inputs()?).view([-1, 2, 80, 160]);
        let loc = peaks(self.locator.forward_t(&input, false))?;
        let centers = loc
            .iter()
            .map(|p| (p.confidence > -1.5).then(|| p.xy.to_array()))
            .collect();
        let mut delivery = None;
        if let Some(f) = burst.features(&loc)? {
            let values =
                Vec::<f32>::try_from(self.reg.forward(&Tensor::from_slice(&self.stats.apply(f))))?;
            let y = std::array::from_fn(|i| values[i] as f64 * SPREAD[i] + CENTER[i]);
            if y.iter().all(|v| v.is_finite()) && y[0] > 10. && y[0] < 150. {
                delivery = Some(y)
            }
        }
        Ok(Prediction { delivery, centers })
    }
}
#[test]
fn stationary_is_not_a_delivery() -> Result<()> {
    let input = Burst {
        images: vec![0; PLANE * 5],
        times: (0..5).map(|i| i as f64 / 240.).collect(),
        origin: [1., 1.],
        ball: [1., 1.],
        pose: [45., 0.3, 2.5],
        rate: 240,
    };
    assert!(input
        .features(
            &[Location {
                xy: P::ZERO,
                confidence: 1.
            }; 5]
        )?
        .is_none());
    Ok(())
}

pub fn train_archived(folder: &Path, out: &Path, device: Device, epochs: usize) -> Result<()> {
    if epochs == 0 {
        return Err("at least one locator epoch is required".into());
    }
    tch::manual_seed(73);
    tch::set_num_threads(2);
    let mut inputs = Vec::new();
    let mut targets = Vec::new();
    let mut bursts = Vec::new();
    let mut goals = Vec::new();
    for path in checked_bursts(folder, "club", "train")? {
        let mut z = Reader::open(&path)?;
        let mut b = Burst::read(&mut z)?;
        let centers = z.rows::<2>("center")?;
        if centers.len() != b.times.len() {
            return Err("center count mismatch".into());
        }
        inputs.extend(b.inputs()?);
        b.images = vec![];
        for [a, b] in centers {
            for j in 0..800 {
                let x = 8. * (j % 40) as f64 + 3.5;
                let y = 8. * (j / 40) as f64 + 3.5;
                targets.push((-((a - x).powi(2) + (b - y).powi(2)) / 65.).exp() as f32);
            }
        }
        goals.push(vector::<3>(&mut z, "goal")?);
        bursts.push(b);
    }
    let x = Tensor::from_slice(&inputs)
        .view([-1, 2, 80, 160])
        .to_device(device);
    let y = Tensor::from_slice(&targets)
        .view([-1, 1, 20, 40])
        .to_device(device);
    drop(inputs);
    drop(targets);
    let mut store = nn::VarStore::new(device);
    let net = locator(store.root() / "net");
    let mut opt = nn::AdamW::default().build(&store, 0.003)?;
    for _ in 0..epochs {
        for ids in Tensor::randperm(x.size()[0], (Kind::Int64, device)).split(128, 0) {
            let logits = net.forward_t(&x.index_select(0, &ids), true);
            let label = y.index_select(0, &ids);
            let bce = logits.binary_cross_entropy_with_logits::<Tensor>(
                &label,
                None,
                None,
                tch::Reduction::None,
            );
            let loss = (bce * (logits.sigmoid() - label).square()).sum(Kind::Float) / ids.size()[0];
            opt.backward_step(&loss);
        }
    }
    let mut centers = vec![];
    {
        let _guard = tch::no_grad_guard();
        for batch in x.split(128, 0) {
            centers.extend(peaks(net.forward_t(&batch, false))?);
        }
    }
    let mut features = vec![];
    let mut labels = vec![];
    let mut start = 0;
    for (b, goal) in bursts.into_iter().zip(&goals) {
        let end = start + b.times.len();
        if let Some(f) = b.features(&centers[start..end])? {
            features.push(f);
            labels.extend((0..3).map(|k| ((goal[k] - CENTER[k]) / SPREAD[k]) as f32));
        }
        start = end;
    }
    drop(opt);
    store.set_device(Device::Cpu);
    let stats = Stats::fit(&features, &goals)?;
    let x = stats.tensor(&features);
    let y = Tensor::from_slice(&labels).view([-1, 3]);
    let weights = Tensor::from_slice(&[3f32, 1., 1.]);
    let reg = dense(store.root() / "reg", [23, 64, 48, 3]);
    let mut opt = nn::AdamW::default().build(&store, 0.004)?;
    for _ in 0..110 {
        for ids in Tensor::randperm(x.size()[0], (Kind::Int64, Device::Cpu)).split(128, 0) {
            let err = reg.forward(&x.index_select(0, &ids)).smooth_l1_loss(
                &y.index_select(0, &ids),
                tch::Reduction::None,
                0.3,
            );
            opt.backward_step(&(err * &weights).mean(Kind::Float));
        }
    }
    checkpoint::save(out, &store, &stats)
}
