//! Historical 192-square RGB detector study. Infer sees the pixels and
//! camera selection only. Read the frozen answer key separately in score.
use crate::{
    detector::proposals,
    model::{Architecture, Model},
    samples::Data,
    training::{dense_loss, digest},
    weights, Result,
};
use lead::{
    impact::contact::random::Rng,
    venue::flight_study::{movie::rtx, write, VIEWS},
    zones::{
        disk::{targets, Dot, Errors, FRAMES, INDOOR},
        SIDE, SIZE,
    },
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use tch::{
    nn::{AdamW, OptimizerConfig},
    Device, Kind, Reduction, Tensor,
};
pub mod color;
mod fit;
pub use fit::reproduce_archived;
pub type Point = [f64; 2];
pub const HEADS: [(&str, Architecture, usize); 3] = [
    ("BallNet", Architecture::Setup, 6),
    ("DenseBall", Architecture::Dense, 5),
    ("PrecisionNet", Architecture::Precision, 6),
];
type Estimate = [f64; 4];
type Panel = [Option<Estimate>; 18];
pub struct Models {
    ball: Model,
    dense: Model,
    precision: Model,
}

pub(crate) fn half_pair(
    frame: &[u8],
    reference: &[u8],
    left: usize,
    top: usize,
    n: usize,
    bytes: &mut Vec<u8>,
) {
    for y in (top..top + n).step_by(2) {
        for x in (left..left + n).step_by(2) {
            let i = 3 * (y * SIDE + x);
            for p in [frame, reference] {
                for k in i..i + 3 {
                    let sum = p[k] as u16
                        + p[k + 3] as u16
                        + p[k + 3 * SIDE] as u16
                        + p[k + 3 * SIDE + 3] as u16;
                    bytes.push(((sum + 2) / 4) as u8);
                }
            }
        }
    }
}
fn outputs<const K: usize>(
    model: &Model,
    pixels: &[u8],
    size: i64,
    channels: i64,
) -> Result<Vec<[f32; K]>> {
    if pixels.is_empty() {
        return Ok(vec![]);
    }
    let images = Tensor::from_slice(pixels).view([-1, size, size, channels]);
    let out = model
        .forward(&images, false)?
        .to_device(Device::Cpu)
        .contiguous()
        .view([-1]);
    let values = Vec::<f32>::try_from(out)?;
    let (rows, tail) = values.as_chunks::<K>();
    if !tail.is_empty() || values.iter().any(|v| !v.is_finite()) {
        return Err("invalid detector output".into());
    }
    Ok(rows.to_vec())
}
impl Models {
    pub fn load(dir: &Path, v: &str, device: Device) -> Result<Self> {
        if !VIEWS.contains(&v) {
            return Err("unknown camera".into());
        }
        let manifest: Value = serde_json::from_slice(&fs::read(dir.join("training.json"))?)?;
        let load = |i: usize| -> Result<Model> {
            let (name, kind, _) = HEADS[i];
            let key = format!("{v}-{name}.pt");
            let path = dir.join(&key);
            if digest(&path)? != manifest["models"][&key]["sha256"] {
                return Err("model changed after training".into());
            }
            Model::load(kind, &path, device)
        };
        Ok(Self {
            ball: load(0)?,
            dense: load(1)?,
            precision: load(2)?,
        })
    }
    pub fn infer(&self, images: &[u8]) -> Result<Value> {
        if images.len() != 27 * SIZE {
            return Err("expected native 27-pose camera record".into());
        }
        let _guard = tch::no_grad_guard();
        let frames = FRAMES.map(|i| &images[i * SIZE..(i + 1) * SIZE]);
        let (mut crops, mut points, mut pairs) = (vec![], vec![], vec![]);
        for (i, frame) in frames.iter().enumerate() {
            for p in color::candidates(frame, SIDE, SIDE, true)? {
                crops.extend(color::patch(frame, SIDE, p)?);
                points.push((i, p));
            }
            half_pair(frame, frames[0], 0, 0, SIDE, &mut pairs);
        }
        let mut ball: Panel = [None; 18];
        let pred = outputs::<4>(&self.ball, &crops, 32, 3)?;
        if pred.len() != points.len() {
            return Err("missing BallNet patch decision".into());
        }
        for ((i, [x, y]), [logit, u, v, d]) in points.into_iter().zip(pred) {
            let score = (1f32 / (1. + (-logit).exp())) as f64;
            let diameter = 11. + 6. * f64::from(d);
            if score >= 0.65
                && diameter > 3.
                && diameter < 26.
                && ball[i].is_none_or(|p| score > p[3])
            {
                ball[i] = Some([x + 4. * u as f64, y + 4. * v as f64, diameter, score]);
            }
        }
        let heat = outputs::<4>(&self.dense, &pairs, 96, 6)?;
        if heat.len() != 18 * 24 * 24 {
            return Err("wrong shape for full-zone heat map".into());
        }
        let mut dense: Panel = [None; 18];
        let mut fine: Panel = [None; 18];
        let mut refine = vec![];
        let mut positions = vec![];
        for (i, map) in heat.as_chunks::<576>().0.iter().enumerate() {
            if let Some(&p) = proposals(map, 24)?.first().filter(|p| p[3] >= 0.50) {
                dense[i] = Some(p);
                let (rgb, xy) = color::pair(frames[i], frames[0], SIDE, [p[0], p[1]])?;
                positions.push((i, xy, p[3]));
                refine.extend(rgb);
            }
        }
        let offsets = outputs::<6>(&self.precision, &refine, 32, 6)?;
        if offsets.len() != positions.len() {
            return Err("missing precision return".into());
        }
        for ((i, [x, y], score), [u, v, d, ..]) in positions.into_iter().zip(offsets) {
            fine[i] = Some([x + u as f64, y + v as f64, 12. + d as f64, score]);
        }
        Ok(json!({"BallNet":ball,"DenseBall":dense,"PrecisionNet":fine}))
    }
}
pub fn predict(root: &Path, dir: &Path, device: Device) -> Result<()> {
    let mut models = BTreeMap::new();
    for v in VIEWS {
        models.insert(v, Models::load(dir, v, device)?);
    }
    let mut pred = json!({});
    rtx::clips(root, "test", |id, v, images| {
        if pred[id].get(v).is_some() {
            return Err("duplicate test input".into());
        }
        pred[id][v] = models.get(v).ok_or("unknown camera")?.infer(images)?;
        Ok(())
    })?;
    let file = dir.join("predictions.json");
    write(&file, &pred)?;
    write(
        &dir.join("receipt.json"),
        &json!({"predictions":digest(&file)?,"training":digest(&dir.join("training.json"))?,
        "device":format!("{device:?}").to_lowercase()}),
    )
}
fn evaluate(keys: &BTreeMap<String, Value>, predictions: &Value, views: &[&str]) -> Result<Value> {
    if keys.is_empty()
        || predictions
            .as_object()
            .is_none_or(|m| m.len() != keys.len())
        || keys.keys().any(|id| {
            predictions[id]
                .as_object()
                .is_none_or(|m| m.len() != views.len() || views.iter().any(|v| !m.contains_key(*v)))
        })
    {
        return Err("incomplete test roster".into());
    }
    let mut result = json!({});
    for &v in views {
        let mut records: [BTreeMap<String, Errors>; 3] = Default::default();
        let mut excluded = BTreeMap::new();
        let mut empty = [0; 3];
        for (id, label) in keys {
            let target = targets(&label["shot"], v)?;
            let p = &predictions[id][v];
            if p.as_object().is_none_or(|m| m.len() != 3)
                || HEADS
                    .iter()
                    .any(|&(name, _, _)| p[name].as_array().is_none_or(|rows| rows.len() != 18))
            {
                return Err("missing detector decisions".into());
            }
            let club = format!("club:{}", label["club"].as_str().ok_or("missing club")?);
            for (j, (kind, truth)) in target.into_iter().enumerate() {
                if truth.is_none() {
                    *excluded.entry(kind).or_insert(0) += 1;
                }
                for (k, (name, _, _)) in HEADS.into_iter().enumerate() {
                    let observed = &p[name][j];
                    if kind == "empty" && !observed.is_null() {
                        empty[k] += 1;
                    }
                    if let Some(t) = truth {
                        for key in ["all", kind, &club] {
                            records[k]
                                .entry(key.to_owned())
                                .or_default()
                                .add(t, observed)?;
                        }
                    }
                }
            }
        }
        let mut models = json!({});
        for (k, (name, _, _)) in HEADS.into_iter().enumerate() {
            let mut stats = json!({"false_on_empty":empty[k],"by_club":{}});
            for key in ["all", "setup", "airborne", "rest"] {
                stats[key] = records[k]
                    .entry(key.to_owned())
                    .or_default()
                    .summarize(false);
            }
            for (key, group) in &records[k] {
                if let Some(club) = key.strip_prefix("club:") {
                    stats["by_club"][club] = group.summarize(false);
                }
            }
            models[name] = stats;
        }
        result[v] = json!({"events":keys.len(),"excluded":excluded,"models":models});
    }
    Ok(result)
}
pub fn score(root: &Path, dir: &Path) -> Result<Value> {
    let receipt: Value = serde_json::from_slice(&fs::read(dir.join("receipt.json"))?)?;
    for key in ["training", "predictions"] {
        if receipt[key] != digest(&dir.join(format!("{key}.json")))? {
            return Err("changed frozen detector artifact".into());
        }
    }
    let pred = serde_json::from_slice(&fs::read(dir.join("predictions.json"))?)?;
    evaluate(&rtx::labels(root, "test")?, &pred, &VIEWS)
}

#[cfg(test)]
mod tests;
