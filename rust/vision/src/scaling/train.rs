//! Historical study only. Refit on supervised crops and choose checkpoints
//! and distillation teachers with development labels alone.
use super::{
    data::{digest, Samples, Split},
    *,
};
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, time::Instant};
use tch::nn::OptimizerConfig;

fn array(x: Tensor) -> Result<Vec<f32>> {
    Ok(Vec::try_from(x)?)
}
fn average(x: &Tensor) -> Tensor {
    x.abs().mean_dim(0, false, Kind::Float)
}
fn selected(record: &Value) -> Result<f64> {
    let index = record["best_epoch"]
        .as_u64()
        .and_then(|n| n.checked_sub(1))
        .ok_or("missing best epoch")? as usize;
    let mae: [f64; 3] = serde_json::from_value(record["history"][index]["dev_mae_px"].clone())?;
    Ok(mae.iter().sum::<f64>() / 3.)
}
pub fn teachers(training: &Value) -> Result<Vec<String>> {
    let mut scores = vec![];
    for name in ["B", "C", "D", "E", "F"] {
        scores.push((name, selected(&training[name])?));
    }
    scores.sort_by(|a, b| a.1.total_cmp(&b.1));
    Ok(scores[..2].iter().map(|v| v.0.to_owned()).collect())
}
pub fn fit_archived(
    root: &Path,
    name: &str,
    device: Device,
    epochs: usize,
    batch: usize,
    teachers: &[String],
) -> Result<Value> {
    let data = Samples::read(root, Split::Train)?;
    let dev = Samples::read(root, Split::Dev)?;
    Fit {
        data,
        dev,
        device,
        batch,
        epochs,
    }
    .run(root, name, teachers)
}
struct Fit {
    data: Samples,
    dev: Samples,
    device: Device,
    batch: usize,
    epochs: usize,
}
impl Fit {
    fn run(&self, root: &Path, name: &str, teachers: &[String]) -> Result<Value> {
        let Self {
            data,
            dev,
            device,
            batch,
            epochs,
        } = self;
        let (device, batch, epochs) = (*device, *batch, *epochs);
        let label = if teachers.is_empty() { name } else { "student" };
        let path = root.join(format!("{label}.pt"));
        let report = root.join(format!("{label}.json"));
        let lr = match name {
            "A" => 0.001,
            "B" => 0.00045,
            "C" | "C1" => 0.0004,
            "D" => 0.00015,
            "E" => 0.0001,
            "F" => 0.00007,
            _ => return Err("unknown refiner".into()),
        };
        if batch < 2
            || epochs == 0
            || path.exists()
            || report.exists()
            || teachers.iter().collect::<BTreeSet<_>>().len() != teachers.len()
            || teachers
                .iter()
                .any(|t| name != "A" || t == "A" || !NAMES.contains(&t.as_str()))
        {
            return Err(
                "expected fresh output, positive budget and distinct larger teachers for A".into(),
            );
        }
        let x = &data.images;
        let b = &data.base;
        let mut y = data
            .targets
            .as_ref()
            .ok_or("expected training labels")?
            .shallow_clone();
        let vy = dev.targets.as_ref().ok_or("expected validation labels")?;
        if !teachers.is_empty() {
            let mut soft = y.zeros_like();
            for teacher in teachers {
                soft += Refiner::restore(root, teacher, device)?.predict(x, b, 256)?
                    / teachers.len() as f64;
            }
            y = y * 0.75 + soft * 0.25;
        }
        tch::manual_seed(721);
        let mut model = Refiner::new(name, Device::Cpu)?;
        model.store.set_device(device);
        let mut opt = nn::AdamW::default().build(&model.store, lr)?;
        let n = y.size()[0];
        let steps = (n as usize).div_ceil(batch);
        let start = Instant::now();
        let mut history = vec![];
        let mut best = f64::INFINITY;
        let mut best_epoch = 0;
        let scratch = tempfile::tempdir_in(root)?;
        tch::manual_seed(812);
        for epoch in 0..epochs {
            let mut total = Tensor::zeros([], (Kind::Float, device));
            let order = Tensor::randperm(n, (Kind::Int64, Device::Cpu));
            for (i, mut ids) in order.split(batch as i64, 0).into_iter().enumerate() {
                if ids.size()[0] == 1 {
                    ids = ids.repeat([2])
                }
                let step = epoch * steps + i;
                let warm = ((step + 1) as f64 / steps.min(30) as f64).min(1.);
                opt.set_lr(
                    lr * warm
                        * (0.55
                            + 0.45
                                * (std::f64::consts::PI * step as f64 / (steps * epochs) as f64)
                                    .cos()),
                );
                let yhat =
                    model.forward(&x.index_select(0, &ids), &b.index_select(0, &ids), true)?;
                let loss = yhat.smooth_l1_loss(
                    &y.index_select(0, &ids).to_device(device),
                    tch::Reduction::Mean,
                    0.2,
                );
                opt.backward_step_clip_norm(&loss, 1.);
                total += loss.detach() * ids.size()[0];
            }
            let mae = average(&(vy - model.predict(&dev.images, &dev.base, batch)?));
            let score = mae.mean(Kind::Float).double_value(&[]);
            if !score.is_finite() {
                return Err("nonfinite validation".into());
            }
            history.push(json!({"epoch":epoch+1,"train_loss":total.double_value(&[])/n as f64,"dev_mae_px":array(mae)?,"seconds":(start.elapsed().as_secs_f64()*100.).round()/100.}));
            if score < best {
                best = score;
                best_epoch = epoch + 1;
                let tmp = scratch.path().join("best.pt");
                model.save(&tmp, best_epoch)?;
                fs::rename(tmp, &path)?;
            }
        }
        let mut record = json!({"name":name,"parameters":model.parameters(),"train":n,"dev":vy.size()[0],"batch":batch,"device":format!("{device:?}").to_lowercase(),
        "teachers":(!teachers.is_empty()).then_some(teachers),"dev_baseline_px":array(average(vy))?,"best_epoch":best_epoch,"history":history});
        #[cfg(unix)]
        {
            let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
            // SAFETY: successful getrusage initializes the entire caller-owned output.
            if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } == 0 {
                record["peak_rss"] = json!(unsafe { usage.assume_init() }.ru_maxrss);
            }
        }
        fs::write(
            report,
            format!("{}\n", serde_json::to_string_pretty(&record)?),
        )?;
        Ok(record)
    }
}
/// A published manifest requires all original hashes. Never train or choose
/// replacement weights when replaying it.
pub fn checkpoints(root: &Path, device: Device, published: Option<&Value>) -> Result<Value> {
    let mut training = json!({});
    let mut counts = None;
    for label in NAMES.into_iter().chain(["student"]) {
        let (name, group) = if label == "student" {
            ("A", teachers(&training)?)
        } else {
            (label, vec![])
        };
        let file = root.join(format!("{label}.json"));
        let mut r = match published {
            Some(manifest) => manifest[label].clone(),
            None if file.is_file() => serde_json::from_slice(&fs::read(file)?)?,
            None => fit_archived(root, name, device, 4, 256, &group)?,
        };
        let found: Vec<String> =
            serde_json::from_value::<Option<_>>(r["teachers"].clone())?.unwrap_or_default();
        let n = (
            r["train"].as_u64().ok_or("missing train count")?,
            r["dev"].as_u64().ok_or("missing dev count")?,
        );
        if n.0 == 0
            || n.1 == 0
            || counts.replace(n).is_some_and(|m| n != m)
            || r["name"] != name
            || found != group
            || (published.is_none() && r["device"] != format!("{device:?}").to_lowercase())
            || r["history"].as_array().map(Vec::len) != Some(4)
            || r["batch"] != 256
        {
            return Err(format!("incompatible training record for {label}").into());
        }
        selected(&r)?;
        let hash = digest(&root.join(format!("{label}.pt")))?;
        if published.is_some() && r["sha256"] != hash {
            return Err(format!("unexpected checkpoint for {label}").into());
        }
        r["sha256"] = hash.into();
        training[label] = r;
    }
    Ok(training)
}
#[cfg(test)]
#[test]
fn student_and_refit_guards() -> Result<()> {
    tch::set_num_threads(1);
    let tmp = tempfile::tempdir()?;
    let samples = || Samples {
        images: Tensor::randint(256, [3, 5, 32, 32, 3], (Kind::Uint8, Device::Cpu)),
        base: Tensor::ones([3, 2], (Kind::Float, Device::Cpu)),
        targets: Some(Tensor::zeros([3, 3], (Kind::Float, Device::Cpu))),
        clips: vec![],
        proposals: vec![],
    };
    let study = Fit {
        data: samples(),
        dev: samples(),
        batch: 2,
        epochs: 1,
        device: Device::Cpu,
    };
    assert!(study.run(tmp.path(), "B", &["C".into()]).is_err());
    assert!(study
        .run(tmp.path(), "A", &["C".into(), "C".into()])
        .is_err());
    assert_eq!(study.run(tmp.path(), "A", &[])?["best_epoch"], 1);
    assert!(study.run(tmp.path(), "A", &[]).is_err());
    Ok(())
}
