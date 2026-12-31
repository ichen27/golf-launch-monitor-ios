//! SpinNet ranks optical correlation peaks. A no-read and the raw
//! strongest peak are kept separately from the learned selection.
use super::*;
use lead::spin_evidence::simulation::images::motion::{
    spin::{evidence, Peak},
    SpinBurst,
};
pub struct Input {
    pub burst: SpinBurst,
    pub pose: [f64; 3],
    pub rate: usize,
    pub scale: usize,
}
impl Input {
    pub fn read(z: &mut Reader) -> Result<Self> {
        let (shape, images) = z.bytes("images")?;
        let times = z.vector("times")?;
        if shape != [times.len(), 112, 112] {
            return Err("unexpected spin crop dimensions".into());
        }
        let burst = SpinBurst {
            images,
            times,
            track: z.rows("track")?,
            angles: vector(z, "angles")?,
        };
        Ok(Self {
            burst,
            pose: vector(z, "pose")?,
            rate: z.integer("rate")?.try_into()?,
            scale: z.integer("scale")?.try_into()?,
        })
    }
    fn peaks(&self, refine: bool) -> Result<Vec<Peak>> {
        Ok(evidence(
            &self.burst,
            self.pose,
            self.rate,
            self.scale,
            refine,
        )?)
    }
}
pub struct Prediction {
    pub selected: Option<[f64; 2]>,
    pub score: f64,
    pub raw: Option<[f64; 2]>,
}
pub struct SpinNet {
    store: nn::VarStore,
    ranker: nn::Sequential,
    stats: Stats<14, 2>,
}
pub fn ranker(path: nn::Path) -> nn::Sequential {
    dense(path, [14, 32, 16, 1])
}
impl SpinNet {
    pub fn load(path: &Path) -> Result<Self> {
        let store = nn::VarStore::new(Device::Cpu);
        let ranker = ranker(store.root() / "rank");
        let stats = checkpoint::load(path, &store)?;
        Ok(Self {
            store,
            ranker,
            stats,
        })
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        checkpoint::save(path, &self.store, &self.stats)
    }
    pub fn baseline(&self) -> [f64; 2] {
        self.stats.baseline
    }
    pub fn predict(&self, input: &Input, refine: bool) -> Result<Prediction> {
        let peaks = input.peaks(refine)?;
        if peaks.is_empty() {
            return Ok(Prediction {
                selected: None,
                score: 0.,
                raw: None,
            });
        }
        let _guard = tch::no_grad_guard();
        let data = peaks.iter().map(|p| p.hints).collect::<Vec<_>>();
        let scores = self
            .ranker
            .forward(&self.stats.tensor(&data))
            .sigmoid()
            .view([-1]);
        let best = scores.argmax(0, false).int64_value(&[]);
        Ok(Prediction {
            selected: Some(peaks[best as usize].coordinate),
            score: scores.double_value(&[best]),
            raw: Some(peaks[0].coordinate),
        })
    }
}
pub fn train_archived(folder: &Path, out: &Path) -> Result<()> {
    tch::set_num_threads(2);
    tch::manual_seed(101);
    let mut goals = vec![];
    let mut features = vec![];
    let mut labels = vec![];
    for file in checked_bursts(folder, "spin", "train")? {
        let mut z = Reader::open(&file)?;
        let goal = vector::<2>(&mut z, "goal")?;
        goals.push(goal);
        for peak in Input::read(&mut z)?.peaks(false)? {
            features.push(peak.hints);
            let [rpm, tilt] = peak.coordinate;
            labels.push(f32::from(
                (rpm - goal[0]).abs() <= 300. && (tilt - goal[1]).abs() <= 5.,
            ));
        }
    }
    if !labels.contains(&1.) || !labels.contains(&0.) {
        return Err("need correct and incorrect rotation hypotheses".into());
    }
    let stats = Stats::fit(&features, &goals)?;
    let x = stats.tensor(&features);
    let y = Tensor::from_slice(&labels).view([-1, 1]);
    let store = nn::VarStore::new(Device::Cpu);
    let model = ranker(store.root() / "rank");
    let mut opt = nn::AdamW::default().build(&store, 0.004)?;
    for _ in 0..32 {
        for ids in Tensor::randperm(x.size()[0], (Kind::Int64, Device::Cpu)).split(512, 0) {
            let loss = model
                .forward(&x.index_select(0, &ids))
                .binary_cross_entropy_with_logits::<Tensor>(
                    &y.index_select(0, &ids),
                    None,
                    None,
                    tch::Reduction::Mean,
                );
            opt.backward_step(&loss);
        }
    }
    checkpoint::save(out, &store, &stats)
}
