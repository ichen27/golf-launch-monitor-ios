//! Historical club delivery study. The two models share the same cropped
//! pre-impact tracks. Selection sees only the development partition.
use crate::{weights, Result};
use lead::spin_evidence::simulation::curriculum::{
    generate, Options, Trial, MIN_PAIRS, NAMES, PAIRS,
};
use serde_json::{json, Value};
use std::{fs, path::Path};
use tch::{
    nn::{self, OptimizerConfig},
    Device, Kind, Reduction, Tensor,
};
pub mod tracks;
pub const VERSION: &str = "bag-v3-short-game-v1";
pub const CENTER: [f64; 3] = [70., 0., -3.];
pub const SCALE: [f64; 3] = [25., 9., 5.];

pub fn validate_short_game(batch: &[Trial]) -> Result<()> {
    let mut chips = [false; 5];
    let mut tees = [[false; 4]; 8];
    let mut ground = [false; 8];
    for row in batch {
        if row.assignment.kind == "chip" {
            if !(3.0..=40.).contains(&row.speed) {
                return Err("Missing chip speeds".into());
            }
            chips[[10., 18., 25., 32.].partition_point(|&x| row.speed >= x)] = true;
        }
        let club = row.assignment.club;
        if club < 8 {
            let limit = if club == 0 { 0.07 } else { 0.035 };
            if !(0.0..=limit).contains(&row.tee) {
                return Err(format!("Missing tee heights for {}", NAMES[club]).into());
            }
            ground[club] |= row.tee == 0.;
            tees[club][((row.tee * 4. / limit) as usize).min(3)] = true;
        }
    }
    if chips.contains(&false) {
        return Err("Missing chip speeds".into());
    }
    for (i, seen) in tees.iter().enumerate() {
        if !ground[i] || seen.contains(&false) {
            return Err(format!("Missing tee heights for {}", NAMES[i]).into());
        }
    }
    Ok(())
}
pub struct Panel {
    pub rows: Vec<Trial>,
    pub tracks: Vec<tracks::Track>,
    pub targets: Vec<[f32; 3]>,
}
impl Panel {
    pub fn data(n: usize, seed: u32) -> Result<Self> {
        let rows = generate(
            n,
            seed,
            Options {
                extended: true,
                short_game: true,
                allow_partial: n < MIN_PAIRS,
                ..Default::default()
            },
        )?;
        if n >= MIN_PAIRS {
            validate_short_game(&rows)?
        }
        let labels = rows.iter().map(Trial::delivery).collect::<Vec<_>>();
        let tracks = tracks::tracks(&labels, seed as u64 + 100, Some(&rows))?;
        let targets = labels
            .iter()
            .map(|t| std::array::from_fn(|i| ((t[i] - CENTER[i]) / SCALE[i]) as f32))
            .collect();
        Ok(Self {
            rows,
            tracks,
            targets,
        })
    }
    pub fn split(name: &str) -> Result<Self> {
        let (_, n, seed, _) = PAIRS
            .into_iter()
            .find(|r| r.0 == name)
            .ok_or("Unknown delivery partition")?;
        Self::data(n, seed)
    }
    pub fn input(&self) -> Tensor {
        Tensor::from_slice(self.tracks.as_flattened().as_flattened()).view([-1, 12, 9])
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Head {
    Tcn,
    Transformer,
}
impl Head {
    pub fn name(self) -> &'static str {
        match self {
            Self::Tcn => "tcn",
            Self::Transformer => "transformer",
        }
    }
    fn parse(name: &str) -> Result<Self> {
        match name {
            "tcn" => Ok(Self::Tcn),
            "transformer" => Ok(Self::Transformer),
            _ => Err("Unknown delivery network".into()),
        }
    }
}
pub(super) struct Layer {
    w: Tensor,
    b: Tensor,
}
impl Layer {
    fn new(path: nn::Path<'_>, dims: &[i64]) -> Self {
        let span = 1. / (dims[1..].iter().product::<i64>() as f64).sqrt();
        let init = nn::Init::Uniform {
            lo: -span,
            up: span,
        };
        Self {
            w: path.var("weight", dims, init),
            b: path.var("bias", &dims[..1], init),
        }
    }
    fn conv(&self, x: &Tensor, d: i64) -> Tensor {
        x.conv1d(&self.w, Some(&self.b), 1, d, d, 1)
    }
    fn linear(&self, x: &Tensor) -> Tensor {
        x.linear(&self.w, Some(&self.b))
    }
}
enum Context {
    Temporal([Layer; 2]),
    Attention([Layer; 5]),
}
pub struct Model {
    pub(crate) store: nn::VarStore,
    pub kind: Head,
    stem: Layer,
    context: Context,
    head: [Layer; 2],
}
impl Model {
    pub fn new(kind: Head) -> Self {
        let store = nn::VarStore::new(Device::Cpu);
        let p = store.root();
        let stem = Layer::new(&p / "stem" / 0, &[32, 9, 3]);
        let context = match kind {
            Head::Tcn => {
                Context::Temporal([0, 2].map(|i| Layer::new(&p / "context" / i, &[32, 32, 3])))
            }
            Head::Transformer => Context::Attention([
                Layer::new(&p / "q", &[32, 32]),
                Layer::new(&p / "k", &[32, 32]),
                Layer::new(&p / "v", &[32, 32]),
                Layer::new(&p / "ff" / 0, &[64, 32]),
                Layer::new(&p / "ff" / 2, &[32, 64]),
            ]),
        };
        let head = [
            Layer::new(&p / "head" / 1, &[64, 384]),
            Layer::new(&p / "head" / 3, &[6, 64]),
        ];
        Self {
            store,
            kind,
            stem,
            context,
            head,
        }
    }
    pub fn load_file(path: &Path, kind: Head) -> Result<Self> {
        let mut model = Self::new(kind);
        weights::load(&mut model.store, path)?;
        Ok(model)
    }
    pub fn selected(root: &Path) -> Result<Self> {
        let info: Value = serde_json::from_slice(&fs::read(root.join("club.json"))?)?;
        if info["curriculum"] != VERSION {
            return Err("Mismatched delivery curriculum".into());
        }
        let kind = Head::parse(
            info["selected"]
                .as_str()
                .ok_or("Missing delivery selection")?,
        )?;
        Self::load_file(&root.join(format!("{}.pt", kind.name())), kind)
    }
    fn forward(&self, x: &Tensor) -> Tensor {
        let h = self.stem.conv(&x.transpose(1, 2), 1).relu();
        let h = match &self.context {
            Context::Temporal([a, b]) => &h + b.conv(&a.conv(&h, 2).relu(), 4).relu(),
            Context::Attention([q, k, v, a, b]) => {
                let h = h.transpose(1, 2);
                let prob = (q.linear(&h).matmul(&k.linear(&h).transpose(1, 2)) / 32_f64.sqrt())
                    .softmax(2, Kind::Float);
                let h = &h + prob.matmul(&v.linear(&h));
                &h + b.linear(&a.linear(&h).relu())
            }
        };
        let y = self.head[1].linear(&self.head[0].linear(&h.flatten(1, -1)).relu());
        Tensor::cat(&[y.narrow(1, 0, 3), y.narrow(1, 3, 3).softplus() + 0.02], 1)
    }
    pub fn predict(&self, x: &Tensor) -> Result<Tensor> {
        if x.size().len() != 3
            || x.size()[0] == 0
            || x.size()[1..] != [12, 9]
            || x.kind() != Kind::Float
            || x.device() != Device::Cpu
        {
            return Err("Expected nonempty CPU float tracks N×12×9".into());
        }
        let _guard = tch::no_grad_guard();
        let y = Tensor::cat(
            &x.split(512, 0)
                .iter()
                .map(|b| self.forward(b))
                .collect::<Vec<_>>(),
            0,
        );
        if !bool::try_from(y.isfinite().all())? {
            return Err("Non-finite club prediction".into());
        }
        Ok(y)
    }
    pub fn score(&self, panel: &Panel) -> Result<Value> {
        let pred: Vec<Vec<f32>> = Vec::try_from(self.predict(&panel.input())?)?;
        let mut mae = [0.; 3];
        let mut calibrated = [0.; 3];
        let mut hits = 0;
        for (y, t) in pred.iter().zip(&panel.targets) {
            for j in 0..3 {
                let error = (y[j] - t[j]).abs() as f64 * SCALE[j];
                mae[j] += error;
                calibrated[j] += y[3 + j] as f64 * SCALE[j];
                hits += usize::from(j == 0 && error <= 3.);
            }
        }
        let n = panel.rows.len() as f64;
        Ok(
            json!({"mae":mae.map(|v|v/n),"predicted_mae":calibrated.map(|v|v/n),"within3":hits as f64/n}),
        )
    }
}
fn fit(
    store: &nn::VarStore,
    x: &Tensor,
    y: &Tensor,
    epochs: usize,
    delivery: bool,
    forward: impl Fn(&Tensor) -> Tensor,
) -> Result<()> {
    let n = x.size()[0];
    if n < MIN_PAIRS as i64 || y.size()[0] != n || epochs == 0 {
        return Err("Missing complete delivery panel".into());
    }
    let mut opt = nn::AdamW::default().build(store, 0.003)?;
    let weights = Tensor::from_slice(&[3_f32, 1., 1.]);
    for epoch in 0..epochs {
        if epoch == epochs * 3 / 4 {
            opt.set_lr(0.0007);
        }
        for idx in Tensor::randperm(n, (Kind::Int64, Device::Cpu)).split(512, 0) {
            let out = forward(&x.index_select(0, &idx));
            let target = y.index_select(0, &idx);
            let loss = if delivery {
                let error = (out.narrow(1, 0, 3) - target).abs();
                (&error * &weights).mean(Kind::Float)
                    + (out.narrow(1, 3, 3) - error.detach())
                        .square()
                        .mean(Kind::Float)
            } else {
                out.smooth_l1_loss(&target, Reduction::Mean, 0.35)
            };
            if !f64::try_from(&loss)?.is_finite() {
                return Err("Invalid delivery loss".into());
            }
            opt.backward_step(&loss);
        }
    }
    Ok(())
}
pub fn score_archived(models: &[Model]) -> Result<Value> {
    let mut report = json!({"curriculum":VERSION});
    let mut winner = None;
    for split in ["dev", "test"] {
        let panel = Panel::split(&format!("delivery-{split}"))?;
        for model in models {
            let name = model.kind.name();
            let score = model.score(&panel)?;
            let e = score["mae"][0].as_f64().ok_or("Invalid score")?;
            if split == "dev" && winner.is_none_or(|(_, best)| e < best) {
                winner = Some((name, e));
            }
            report[name][split] = score;
        }
        report["constant_direction"][split] = tracks::control(&panel);
    }
    report["selected"] = json!(winner.ok_or("Empty delivery comparison")?.0);
    Ok(report)
}
pub fn train_archived(out: &Path) -> Result<Value> {
    fs::create_dir(out)?;
    tch::set_num_threads(2);
    let panel = Panel::split("delivery-train")?;
    let x = panel.input();
    let y = Tensor::from_slice(panel.targets.as_flattened()).view([-1, 3]);
    let mut models = vec![];
    for kind in [Head::Tcn, Head::Transformer] {
        tch::manual_seed(71);
        let model = Model::new(kind);
        fit(&model.store, &x, &y, 30, true, |x| model.forward(x))?;
        weights::save(
            &out.join(format!("{}.pt", kind.name())),
            model.store.variables().into_iter().collect(),
        )?;
        models.push(model);
    }
    let report = score_archived(&models)?;
    fs::write(out.join("club.json"), format!("{report:#}\n"))?;
    Ok(report)
}
pub mod audit;
pub mod fusion;
#[cfg(test)]
mod tests;
