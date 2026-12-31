//! The validation tail is independent of all three nested training prefixes.
use super::*;
use lead::npz::Reader;
use lead::spin_evidence::simulation::curriculum::VERSION;
use tch::nn::OptimizerConfig;
pub const SHARD: usize = 500;
pub const TRAIN: usize = 96_000;
pub const TOTAL: usize = 100_000;
pub const START: i64 = 6_100_000;

pub struct Data {
    x: Tensor,
    y: Tensor,
}
impl Data {
    pub fn load(root: &Path, start: usize, n: usize) -> Result<Self> {
        load(root, start, n, false)
    }
    fn on(self, device: Device) -> Self {
        Self {
            x: self.x.to_device(device),
            y: self.y.to_device(device),
        }
    }
}

fn load(root: &Path, start: usize, n: usize, original: bool) -> Result<Data> {
    if !start.is_multiple_of(SHARD)
        || !n.is_multiple_of(SHARD)
        || n == 0
        || start.checked_add(n).is_none_or(|end| end > TOTAL)
    {
        return Err("invalid training range".into());
    }
    let mut xs = vec![];
    let mut ys = vec![];
    for first in (start..start + n).step_by(SHARD) {
        let mut d = Reader::open(&root.join(format!("{first:06}.npz")))?;
        if if original {
            d.contains("curriculum")
        } else {
            !d.contains("curriculum") || d.string("curriculum")? != VERSION
        } {
            return Err("stale temporal cache".into());
        }
        let expected = START + first as i64;
        if !d
            .integers("seeds")?
            .into_iter()
            .eq(expected..expected + SHARD as i64)
        {
            return Err("training source mismatch".into());
        }
        let lengths = d.integers("lengths")?;
        let meta = d.rows_f32::<6>("features")?;
        let labels = d.rows_f32::<5>("labels")?;
        let z: Vec<_> = d
            .rows::<198>("embedding")?
            .into_iter()
            .map(|r| r.map(|v| v as f32))
            .collect();
        if lengths.len() != SHARD
            || lengths.iter().any(|&n| !(0..=WIDTH as i64).contains(&n))
            || lengths.iter().sum::<i64>() as usize != z.len()
            || meta.len() != z.len()
            || labels.len() != z.len()
            || labels.iter().flatten().any(|x| !x.is_finite())
        {
            return Err("bad feature shard".into());
        }
        let mut x = vec![];
        let mut y = vec![];
        let mut i = 0;
        for length in lengths {
            let end = i + length as usize;
            if length >= 2 {
                x.push(features(&meta[i..end], &z[i..end])?);
                let mut target = [[0_f32; 5]; WIDTH];
                for row in i..end {
                    let l = labels[row];
                    for (j, v) in l.into_iter().enumerate() {
                        target[row - i][j] = if j < 3 {
                            (v - z[row][192 + j]) * 4.
                        } else {
                            v / 12.
                        };
                    }
                }
                y.push(target);
            }
            i = end;
        }
        if !x.is_empty() {
            xs.push(Tensor::from_slice(x.as_flattened().as_flattened()).view([
                -1,
                WIDTH as i64,
                216,
            ]));
            ys.push(Tensor::from_slice(y.as_flattened().as_flattened()).view([
                -1,
                WIDTH as i64,
                5,
            ]));
        }
    }
    if xs.is_empty() {
        return Err("no usable temporal examples".into());
    }
    Ok(Data {
        x: Tensor::cat(&xs, 0),
        y: Tensor::cat(&ys, 0),
    })
}

fn objective(pred: &Tensor, target: &Tensor, data: &Tensor, kind: &str) -> Tensor {
    let valid = data.narrow(2, 203, 1);
    let error = pred.narrow(2, 0, 3) - target.narrow(2, 0, 3);
    let mut loss = error.abs().sum(Kind::Float);
    if kind != "frame" {
        loss += ((pred.narrow(2, 3, 2) - target.narrow(2, 3, 2)).abs() * &valid).sum(Kind::Float)
            * 0.12;
    }
    if kind == "geometry" {
        let diameter = (data.select(2, 194) + 12.).clamp_min(3.);
        let focal = data.select(2, 200) * 100. + 850.;
        let depth = focal * (-0.04267) * 0.25 * error.select(2, 2) / diameter.square();
        let dt = (data.select(2, 207).narrow(1, 1, 8) * 3.).clamp_min(0.25);
        let speed = (depth.narrow(1, 1, 8) - depth.narrow(1, 0, 8)) * 240. / dt;
        loss += (speed.abs() * valid.select(2, 0).narrow(1, 1, 8)).sum(Kind::Float) * 0.018;
    }
    loss / valid.sum(Kind::Float).clamp_min(1.)
}

fn metrics(output: &Tensor, validation: &Data) -> Result<Vec<f32>> {
    let e = (output.narrow(2, 0, 3) - validation.y.narrow(2, 0, 3)).abs() * 0.25;
    let means = e.sum_dim_intlist([0_i64, 1].as_slice(), false, Kind::Float)
        / validation.x.select(2, 203).sum(Kind::Float);
    let values = Vec::<f32>::try_from(means.to_device(Device::Cpu))?;
    if values.iter().any(|v| !v.is_finite()) {
        return Err("nonfinite validation metrics".into());
    }
    Ok(values)
}
struct Trial<'a> {
    root: &'a Path,
    kind: &'a str,
    count: usize,
    seed: u32,
    epochs: usize,
}
impl Trial<'_> {
    fn fit(&self, train: &Data, validation: &Data) -> Result<Value> {
        let Self {
            root,
            kind,
            count,
            seed,
            epochs,
        } = *self;
        let name = format!("{kind}-{count}-{seed}");
        let path = root.join(format!("{name}.pt"));
        if path.exists() || epochs == 0 {
            return Err("need a fresh run and positive epoch count".into());
        }
        let device = train.x.device();
        tch::manual_seed(seed as i64);
        let head = Head::new(kind, device)?;
        let n = train.x.size()[0];
        let mut info = json!({"name":name,"kind":kind,"seed":seed,"source_clips":count,"tracks":n,
            "observations":i64::try_from(train.x.select(2,203).sum(Kind::Int64))?,
            "parameters":head.store.trainable_variables().iter().map(|p|p.numel()).sum::<usize>(),
            "device":format!("{device:?}").to_lowercase(),"epochs":epochs,
            "initial":metrics(&validation.y.zeros_like(),validation)?,"history":[]});
        let lr = if kind == "transformer" {
            0.0007
        } else {
            0.0015
        };
        let mut opt = nn::AdamW::default().wd(0.015).build(&head.store, lr)?;
        let mut best = f64::INFINITY;
        let stage = tempfile::tempdir_in(root)?;
        let saved = stage.path().join("head.pt");
        let start = Instant::now();
        tch::manual_seed(seed as i64 + 1000);
        for epoch in 0..epochs {
            let phase = std::f64::consts::PI * epoch as f64 / epochs as f64;
            opt.set_lr(0.00005 + 0.5 * (lr - 0.00005) * (1. + phase.cos()));
            for ix in Tensor::randperm(n, (Kind::Int64, Device::Cpu)).split(512, 0) {
                let ix = ix.to_device(device);
                let x = train.x.index_select(0, &ix);
                let target = train.y.index_select(0, &ix);
                let loss = objective(&head.forward(&x), &target, &x, kind);
                if !f64::try_from(&loss)?.is_finite() {
                    return Err("nonfinite temporal loss".into());
                }
                opt.backward_step_clip_norm(&loss, 1.);
            }
            let _guard = tch::no_grad_guard();
            let pred = Tensor::cat(
                &validation
                    .x
                    .split(512, 0)
                    .iter()
                    .map(|x| head.forward(x))
                    .collect::<Vec<_>>(),
                0,
            );
            let mae = metrics(&pred, validation)?;
            let error = mae.iter().copied().map(f64::from).sum::<f64>();
            if error < best {
                best = error;
                info["selected"] = json!(epoch + 1);
                if saved.exists() {
                    fs::remove_file(&saved)?;
                }
                head.save(&saved)?;
            }
            info["history"].as_array_mut().unwrap().push(json!({"epoch":epoch+1,"mae":mae,"seconds":(start.elapsed().as_secs_f64()*100.).round()/100.}));
        }
        serde_json::to_writer_pretty(fs::File::create_new(path.with_extension("json"))?, &info)?;
        fs::hard_link(saved, path)?;
        Ok(info)
    }
}

pub fn train_archived(
    root: &Path,
    device: Device,
    seed: u32,
    epochs: usize,
    max_clips: usize,
) -> Result<()> {
    if !matches!(max_clips, 4000 | 24000 | 96000) || epochs == 0 {
        return Err("invalid nested training limit".into());
    }
    let folder = root.join("train");
    let val = Data::load(&folder, TRAIN, TOTAL - TRAIN)?.on(device);
    let mut data = None;
    for (kind, count) in RUNS {
        if count > max_clips || root.join(format!("{kind}-{count}-{seed}.pt")).exists() {
            continue;
        }
        if !matches!(&data,Some((n,_)) if *n==count) {
            data = Some((count, Data::load(&folder, 0, count)?.on(device)));
        }
        Trial {
            root,
            kind,
            count,
            seed,
            epochs,
        }
        .fit(&data.as_ref().unwrap().1, &val)?;
    }
    Ok(())
}
#[test]
fn all_heads_backpropagate() -> Result<()> {
    tch::set_num_threads(1);
    let x = Tensor::zeros([1, 9, 216], (Kind::Float, Device::Cpu));
    let valid = x.narrow(1, 0, 4).narrow(2, 203, 1);
    let _ = valid.shallow_clone().fill_(1.);
    for (kind, _) in &RUNS[..6] {
        let net = Head::new(kind, Device::Cpu)?;
        let loss = objective(
            &net.forward(&x),
            &x.narrow(2, 203, 1).expand([-1, -1, 5], true),
            &x,
            kind,
        );
        loss.backward();
        assert!(f64::try_from(loss)?.is_finite());
        assert!(f64::try_from(net.project.bs.unwrap().grad().abs().sum(Kind::Float))? > 0.);
    }
    Ok(())
}
#[test]
#[ignore = "frozen pre-curriculum training shards"]
fn original_validation_tail_and_first_update() -> Result<()> {
    tch::set_num_threads(2);
    let dir = Path::new(&std::env::var("LEAD_TEMPORAL_V1")?).join("train");
    assert!(Data::load(&dir, 0, 500).is_err());
    let data = load(&dir, 0, 4000, true)?;
    let val = load(&dir, TRAIN, TOTAL - TRAIN, true)?;
    let root = tempfile::tempdir()?;
    let info = Trial {
        root: root.path(),
        kind: "frame",
        count: 4000,
        seed: 417,
        epochs: 1,
    }
    .fit(&data, &val)?;
    let original: Value = serde_json::from_str(include_str!(
        "../../../../../examples/temporal/training.json"
    ))?;
    let reference = &original["frame-4000-417"];
    for k in ["observations", "tracks", "parameters"] {
        assert_eq!(info[k], reference[k]);
    }
    for k in 0..3 {
        for a in [&info, reference] {
            assert!(
                a["history"][0]["mae"][k].as_f64().unwrap() < a["initial"][k].as_f64().unwrap()
            );
        }
        assert!(
            (info["initial"][k].as_f64().unwrap() - reference["initial"][k].as_f64().unwrap())
                .abs()
                < 1e-5
        );
    }
    eprintln!("first epoch {info}");
    Ok(())
}
