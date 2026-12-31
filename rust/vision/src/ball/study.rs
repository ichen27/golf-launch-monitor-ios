//! The historical 17-feature correction combines a calibrated camera with
//! BallNet tracks. Audit three assumed camera distances on the same five views.
use super::*;
use lead::spin_evidence::simulation::{
    curriculum::{self, MIN_VIDEO, VERSION},
    images::Lens,
    track::{Estimate, CAP},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};
use tch::{
    nn::{self, OptimizerConfig},
    Reduction,
};

pub const AUDIT: [(u32, u32); 5] = [(10, 0), (90, 0), (30, 45), (90, 60), (65, 37)];
const MODES: [(&str, f64); 3] = [("nominal", 1.), ("short", 0.98), ("long", 1.02)];
fn base(split: &str) -> Result<u32> {
    match split {
        "train" => Ok(801000),
        "grid" => Ok(902000),
        "confirm" => Ok(953000),
        "residual" => Ok(1100000),
        "audit" => Ok(1200000),
        _ => Err("unknown placement split".into()),
    }
}
fn integer(r: &Value, k: &str) -> Result<u32> {
    Ok(r[k].as_u64().ok_or("missing index")?.try_into()?)
}
pub fn validate(rows: &[Value], split: &str, coverage: bool) -> Result<()> {
    let start = base(split)?;
    let mut seeds: BTreeMap<u32, BTreeMap<(u32, u32), Value>> = BTreeMap::new();
    for r in rows {
        let id = integer(r, "seed")?;
        if !(start..start + 10000).contains(&id) || r["empirical"] != false {
            return Err("expected fresh synthetic clips for this split".into());
        }
        let key = (integer(r, "cm")?, integer(r, "angle")?);
        let group = seeds.entry(id).or_default();
        let label = json!([r["target"], r["inside"], r["miss"]]);
        if !r["inside"].is_boolean()
            || !r["miss"].is_boolean()
            || group.values().any(|v| *v != label)
            || group.insert(key, label).is_some()
        {
            return Err("duplicate or mismatched swing".into());
        }
        if coverage && r["curriculum"] != VERSION {
            return Err("legacy launch observation".into());
        }
    }
    if seeds.is_empty()
        || seeds.values().any(|v| {
            if split == "audit" {
                v.keys().copied().collect::<BTreeSet<_>>() != BTreeSet::from(AUDIT)
            } else {
                v.len() != 1
            }
        })
    {
        return Err("incomplete camera split".into());
    }
    if coverage
        && (seeds.len() < MIN_VIDEO || !seeds.keys().copied().eq(start..start + seeds.len() as u32))
    {
        return Err("incomplete seed prefix".into());
    }
    Ok(())
}

pub fn extract(net: &BallNet, path: &Path) -> Result<Value> {
    let video = Video::read(path)?;
    let hits = net.detect(&video.frames, video.w, video.h, None)?;
    let info = &video.info;
    let lens = Lens::parse(&info["camera"])?;
    let mut result = json!({});
    for (name, scale) in MODES {
        let c = &lens.camera;
        let cam = Lens::new(c.eye * scale, lens.aim * scale, c.focal, lens.k1, c.readout)?;
        let (path, y) = track::measure(&cam, &hits, true, 5.)?;
        result[name] = json!([
            y.map(|v| json!(v)),
            y.map(|v| track::features(&cam, &path, v))
                .transpose()?
                .map(|v| json!(v))
        ]);
    }
    let seed = integer(info, "seed")?;
    curriculum::verify_row(info, curriculum::video_split(seed)?, seed)?;
    for k in [
        "seed",
        "cm",
        "angle",
        "inside",
        "miss",
        "empirical",
        "curriculum",
    ] {
        result[k] = info[k].clone();
    }
    result["target"] = if info["miss"] == true {
        Value::Null
    } else {
        json!([info["shot"][0], info["shot"][1], info["shot"][2]])
    };
    Ok(result)
}
pub fn collect(folder: &Path, weights: &Path, workers: usize) -> Result<Vec<Value>> {
    let mut files = fs::read_dir(folder)?
        .map(|f| f.map(|v| v.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    files.retain(|f| f.extension().is_some_and(|s| s == "npz"));
    files.sort();
    if files.is_empty() || workers == 0 {
        return Err("need clips and positive worker count".into());
    }
    std::thread::scope(|scope| {
        let mut jobs = vec![];
        for part in files.chunks(files.len().div_ceil(workers.min(16))) {
            jobs.push(scope.spawn(move || -> std::result::Result<Vec<_>, String> {
                let net = BallNet::load(weights, Device::Cpu).map_err(|e| e.to_string())?;
                part.iter()
                    .map(|file| extract(&net, file).map_err(|e| e.to_string()))
                    .collect()
            }));
        }
        let mut out = vec![];
        for job in jobs {
            out.extend(job.join().map_err(|_| "camera worker stopped")??);
        }
        Ok(out)
    })
}

fn dense(p: nn::Path, input: i64, output: i64) -> nn::Linear {
    let bound = 1. / (input as f64).sqrt();
    let init = nn::Init::Uniform {
        lo: -bound,
        up: bound,
    };
    nn::Linear {
        ws: p.var("weight", &[output, input], init),
        bs: Some(p.var("bias", &[output], init)),
    }
}
fn array<const N: usize>(t: Tensor) -> Result<[f64; N]> {
    Ok(Vec::<f64>::try_from(t)?
        .try_into()
        .map_err(|_| "wrong parameter count")?)
}
fn rows<const N: usize, const M: usize>(t: Tensor) -> Result<[[f64; N]; M]> {
    Ok(t.transpose(0, 1)
        .unbind(0)
        .into_iter()
        .map(array)
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| "wrong layer width")?)
}

pub fn fit_archived(samples: &[[f64; 17]], targets: &[[f64; 3]]) -> Result<Adjustment> {
    if samples.len() < 50
        || samples.len() != targets.len()
        || !targets.iter().flatten().all(|v| v.is_finite())
    {
        return Err("need fifty paired tracks and three finite errors per track".into());
    }
    let (center, scale) = track::standardize(samples)?;
    let x = samples
        .iter()
        .flat_map(|r| (0..17).map(move |k| ((r[k] - center[k]) / scale[k]) as f32))
        .collect::<Vec<_>>();
    let y = targets
        .iter()
        .flat_map(|r| (0..3).map(|k| (r[k] / CAP[k]) as f32))
        .collect::<Vec<_>>();
    let x = Tensor::from_slice(&x).view([-1, 17]);
    let y = Tensor::from_slice(&y).view([-1, 3]);
    tch::manual_seed(312);
    let vs = nn::VarStore::new(Device::Cpu);
    let a = dense(vs.root() / 0, 17, 16);
    let b = dense(vs.root() / 2, 16, 3);
    let mut opt = nn::AdamW::default().wd(0.02).build(&vs, 0.004)?;
    for _ in 0..80 {
        for ids in
            Tensor::randperm(samples.len() as i64, (tch::Kind::Int64, Device::Cpu)).split(64, 0)
        {
            let out = x.index_select(0, &ids).apply(&a).tanh().apply(&b).tanh();
            let loss = out.smooth_l1_loss(&y.index_select(0, &ids), Reduction::Mean, 0.10);
            opt.backward_step(&loss);
        }
    }
    Ok(Adjustment {
        center,
        scale,
        w1: rows(a.ws)?,
        w2: rows(b.ws)?,
        b1: array(a.bs.unwrap())?,
        b2: array(b.bs.unwrap())?,
    })
}
fn quantile(errors: &[[f64; 3]], p: f64) -> [f64; 3] {
    let index = (errors.len() - 1) as f64 * p;
    std::array::from_fn(|i| {
        let mut v = errors.iter().map(|r| r[i]).collect::<Vec<_>>();
        v.sort_by(f64::total_cmp);
        let a = v[index.floor() as usize];
        a + index.fract() * (v[index.ceil() as usize] - a)
    })
}
fn stats(e: &[[f64; 3]]) -> Value {
    let passed = e
        .iter()
        .filter(|d| d[0] <= 3. && d[1] <= 1.5 && d[2] <= 1.5)
        .count();
    json!({"passed":passed,"median_abs":(!e.is_empty()).then(||quantile(e,0.5)),"p90_abs":(!e.is_empty()).then(||quantile(e,0.9))})
}
pub fn metrics(rows: &[&Value], model: &Adjustment, mode: &str, offset: [f64; 3]) -> Result<Value> {
    let hits = rows.iter().filter(|r| r["miss"] == false).count();
    let mut errors: [Vec<[f64; 3]>; 3] = Default::default();
    let mut false_triggers = 0;
    for r in rows {
        let Some(y) = serde_json::from_value::<Option<Estimate>>(r[mode][0].clone())? else {
            continue;
        };
        if r["miss"] == true {
            false_triggers += 1;
            continue;
        }
        let target: [f64; 3] = serde_json::from_value(r["target"].clone())?;
        let corrected = model.adjust(serde_json::from_value(r[mode][1].clone())?, y)?;
        for (i, error) in errors.iter_mut().enumerate() {
            let predicted = match i {
                0 => y,
                1 => corrected,
                _ => [y[0] + offset[0], y[1] + offset[1], y[2] + offset[2], y[3]],
            };
            error.push(std::array::from_fn(|k| (target[k] - predicted[k]).abs()));
        }
    }
    Ok(
        json!({"strikes":hits,"misses":rows.len()-hits,"read":errors[0].len(),"false_triggers":false_triggers,"geometry":stats(&errors[0]),"corrected":stats(&errors[1]),"constant":stats(&errors[2])}),
    )
}
fn evaluate(rows: &[Value], model: &Adjustment, offset: [f64; 3]) -> Result<Value> {
    let mut results = json!({});
    for (mode, _) in MODES {
        let score = |f: &dyn Fn(&Value) -> bool| {
            metrics(
                &rows.iter().filter(|v| f(v)).collect::<Vec<_>>(),
                model,
                mode,
                offset,
            )
        };
        results[mode]["all"] = score(&|_| true)?;
        results[mode]["indoor"] = score(&|v| v["inside"] == true)?;
        results[mode]["outdoor"] = score(&|v| v["inside"] == false)?;
        for (h, a) in AUDIT {
            results[mode][format!("{h}cm_{a}deg")] = score(&|r| r["cm"] == h && r["angle"] == a)?;
        }
    }
    Ok(results)
}
fn fit_rows(rows: &[Value]) -> Result<(Adjustment, usize, [f64; 3])> {
    let mut x = vec![];
    let mut errors = vec![];
    for r in rows {
        if r["miss"] == false && !r["nominal"][0].is_null() {
            let raw: Estimate = serde_json::from_value(r["nominal"][0].clone())?;
            let target: [f64; 3] = serde_json::from_value(r["target"].clone())?;
            x.push(serde_json::from_value(r["nominal"][1].clone())?);
            errors.push(std::array::from_fn(|j| target[j] - raw[j]));
        }
    }
    Ok((fit_archived(&x, &errors)?, x.len(), quantile(&errors, 0.5)))
}
pub fn run_archived(train: &[Value], audit: &[Value], out: &Path) -> Result<Value> {
    validate(train, "residual", true)?;
    validate(audit, "audit", true)?;
    let (model, n, offset) = fit_rows(train)?;
    let results = evaluate(audit, &model, offset)?;
    let report = json!({"training_clips":train.len(),"training_tracks":n,"audit_swings":audit.len()/AUDIT.len(),"constant_offset":offset,"results":results});
    model.save(&out.with_extension("npz"))?;
    serde_json::to_writer_pretty(fs::File::create_new(out)?, &report)?;
    Ok(report)
}
#[cfg(test)]
mod tests;
