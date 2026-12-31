//! Historical launch-v1 residual measurement heads. Each model consumes the
//! same frozen observations. Labels are used only in the training module.
use crate::{weights, Result};
use glam::DVec3 as V;
use lead::spin_evidence::{
    contrast::benchmark,
    simulation::{
        images::Lens,
        trajectory::{self, Point},
    },
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    time::{Duration, Instant},
};
use tch::{nn, Device, Kind, Tensor};

pub const WIDTH: usize = 9;
pub const RUNS: [(&str, usize); 11] = [
    ("frame", 4000),
    ("blur", 4000),
    ("tcn", 4000),
    ("geometry", 4000),
    ("hybrid", 4000),
    ("transformer", 4000),
    ("hybrid", 24000),
    ("transformer", 24000),
    ("hybrid", 96000),
    ("transformer", 96000),
    ("tcn", 96000),
];
pub type Feature = [f32; 6];
pub type Embedding = [f32; 198];
pub type Correction = Vec<[f64; 3]>;
type Window = [[f32; 216]; WIDTH];

/// Align the proposal centers to their sensor rows before differencing.
/// Masked rows stay zero, including their velocities and time differences.
fn features(meta: &[Feature], z: &[Embedding]) -> Result<Window> {
    if meta.len() != z.len()
        || z.len() > WIDTH
        || !meta
            .iter()
            .flatten()
            .chain(z.iter().flatten())
            .all(|v| v.is_finite())
    {
        return Err("malformed feature window".into());
    }
    let mut data = [[0.; 216]; WIDTH];
    let mut previous: Option<[f32; 4]> = None;
    for (i, ([t, u, v, exposure, readout, focal], h)) in meta.iter().copied().zip(z).enumerate() {
        let [x, y, d] = [u + h[192], v + h[193], h[194] * 30.];
        let time = t + 240. * readout * ((y + 0.5) / 540. - 0.5);
        data[i][..198].copy_from_slice(h);
        data[i][198..204].copy_from_slice(&[
            exposure * 240.,
            readout * 240.,
            (focal - 850.) / 100.,
            (x - 480.) / 480.,
            (y - 270.) / 270.,
            1.,
        ]);
        if let Some([a, b, c, last]) = previous {
            let dt: f32 = time - last;
            let vel = |x: f32| x / dt.max(0.2) / 30.;
            let motion = [vel(x - a), vel(y - b), vel(d - c), dt / 3.];
            data[i][204..208].copy_from_slice(&motion);
            data[i - 1][208..212].copy_from_slice(&motion);
        }
        previous = Some([x, y, d, time]);
    }
    for row in &mut data[..z.len()] {
        for j in 0..4 {
            row[212 + j] = (row[208 + j] - row[204 + j]) * 3.;
        }
        for x in row {
            *x = x.clamp(-8., 8.);
        }
    }
    Ok(data)
}
fn windows(n: usize) -> Vec<std::ops::Range<usize>> {
    if n == 0 {
        return vec![];
    }
    let last = n.saturating_sub(WIDTH);
    (0..last)
        .step_by(4)
        .chain([last])
        .map(|i| i..n.min(i + WIDTH))
        .collect()
}

fn linear(p: nn::Path, i: i64, o: i64) -> nn::Linear {
    let bound = (i as f64).sqrt().recip();
    let init = nn::Init::Uniform {
        lo: -bound,
        up: bound,
    };
    nn::Linear {
        ws: p.var("weight", &[o, i], init),
        bs: Some(p.var("bias", &[o], init)),
    }
}
fn norm(p: nn::Path, c: i64) -> nn::LayerNorm {
    nn::layer_norm(p, vec![c], Default::default())
}
enum Mix {
    Frame,
    Attention(nn::Linear, nn::Linear),
    Convolution { w: Tensor, b: Tensor, dilation: i64 },
}
struct Block {
    norm: nn::LayerNorm,
    mix: Mix,
    feed: nn::Sequential,
}
impl Block {
    fn new(p: nn::Path, kind: &str, c: i64, i: usize) -> Self {
        let mix = if kind == "frame" {
            Mix::Frame
        } else if kind == "transformer" || (kind == "hybrid" && i != 0) {
            Mix::Attention(linear(&p / "qkv", c, c * 3), linear(&p / "proj", c, c))
        } else {
            let bound = (3. * c as f64).sqrt().recip();
            let init = nn::Init::Uniform {
                lo: -bound,
                up: bound,
            };
            let conv = &p / "conv";
            Mix::Convolution {
                w: conv.var("weight", &[c, c, 3], init),
                b: conv.var("bias", &[c], init),
                dilation: if matches!(kind, "tcn" | "geometry") {
                    1 << i
                } else {
                    1
                },
            }
        };
        let ff = &p / "ff";
        let feed = nn::seq()
            .add(norm(&ff / 0, c))
            .add(linear(&ff / 1, c, 2 * c))
            .add_fn(|x| x.gelu("none"))
            .add(linear(&ff / 3, 2 * c, c));
        Self {
            norm: norm(&p / "norm", c),
            mix,
            feed,
        }
    }
    fn forward(&self, x: Tensor, mask: &Tensor) -> Tensor {
        let h = x.apply(&self.norm) * mask;
        let y = match &self.mix {
            Mix::Frame => h,
            Mix::Convolution { w, b, dilation } => h
                .transpose(1, 2)
                .conv1d(w, Some(b), 1, *dilation, *dilation, 1)
                .transpose(1, 2),
            Mix::Attention(qkv, proj) => {
                let (b, n, c) = x.size3().unwrap();
                let q = h
                    .apply(qkv)
                    .view([b, n, 3, 4, c / 4])
                    .permute([2, 0, 3, 1, 4]);
                let logits = q.get(0).matmul(&q.get(1).transpose(-1, -2))
                    * ((c / 4) as f64).sqrt().recip()
                    + (mask.view([b, 1, 1, n]) - 1.) * 1e4;
                logits
                    .softmax(-1, Kind::Float)
                    .matmul(&q.get(2))
                    .transpose(1, 2)
                    .reshape([b, n, c])
                    .apply(proj)
            }
        };
        let x = x + y;
        (&x + x.apply(&self.feed)) * mask
    }
}
pub struct Head {
    store: nn::VarStore,
    kind: String,
    inp: nn::Linear,
    position: Option<Tensor>,
    layers: Vec<Block>,
    out: nn::LayerNorm,
    project: nn::Linear,
}
impl Head {
    pub fn new(kind: &str, device: Device) -> Result<Self> {
        let (width, depth) = match kind {
            "frame" | "blur" => (64, 2),
            "tcn" | "geometry" => (80, 3),
            "hybrid" => (96, 2),
            "transformer" => (192, 4),
            _ => return Err("unknown measurement head".into()),
        };
        let store = nn::VarStore::new(device);
        let p = store.root();
        let inp = linear(&p / "inp", if kind == "frame" { 204 } else { 216 }, width);
        let position = matches!(kind, "hybrid" | "transformer")
            .then(|| p.randn("position", &[1, WIDTH as i64, width], 0., 0.02));
        let layers = (0..depth)
            .map(|i| Block::new(&p / "layers" / i, kind, width, i))
            .collect();
        let out = norm(&p / "out" / 0, width);
        let project = nn::linear(
            &p / "out" / 1,
            width,
            5,
            nn::LinearConfig {
                ws_init: nn::Init::Const(0.),
                bs_init: Some(nn::Init::Const(0.)),
                bias: true,
            },
        );
        Ok(Self {
            kind: kind.into(),
            store,
            inp,
            position,
            layers,
            out,
            project,
        })
    }
    pub fn load(path: &Path, kind: &str) -> Result<Self> {
        let mut head = Self::new(kind, Device::Cpu)?;
        weights::load_state(&mut head.store, path, Some(kind))?;
        Ok(head)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        weights::write_state(
            path,
            self.store.variables().into_iter().collect(),
            Some(&self.kind),
        )
    }
    fn forward(&self, data: &Tensor) -> Tensor {
        let mask = data.narrow(2, 203, 1);
        let mut x = data.narrow(2, 0, self.inp.ws.size()[1]).apply(&self.inp) * &mask;
        if let Some(p) = &self.position {
            x = (x + p) * &mask;
        }
        for layer in &self.layers {
            x = layer.forward(x, &mask);
        }
        x.apply(&self.out).apply(&self.project) * mask
    }
    pub fn corrections(&self, records: &[Value]) -> Result<Vec<Option<Correction>>> {
        let _guard = tch::no_grad_guard();
        let mut ranges = vec![];
        let mut data = vec![];
        for r in records {
            let n = r["track"].as_array().ok_or("missing track")?.len();
            if n > 0 {
                let meta: Vec<Feature> = serde_json::from_value(r["features"].clone())?;
                let z = r["embedding"]
                    .as_array()
                    .ok_or("missing embeddings")?
                    .iter()
                    .map(|row| {
                        let v: Vec<f32> = serde_json::from_value(row.clone())?;
                        Ok(v.try_into().map_err(|_| "expected 198 frozen features")?)
                    })
                    .collect::<Result<Vec<Embedding>>>()?;
                if n != meta.len() || n != z.len() {
                    return Err("measurement count differs from features".into());
                }
                for r in windows(n) {
                    data.push(features(&meta[r.clone()], &z[r])?);
                }
            }
            ranges.push(n);
        }
        if data.is_empty() {
            return Ok(vec![None; records.len()]);
        }
        let x = Tensor::from_slice(data.as_flattened().as_flattened())
            .view([-1, WIDTH as i64, 216])
            .to_device(self.store.device());
        let y = (self.forward(&x).narrow(2, 0, 3) * 0.25).to_device(Device::Cpu);
        if !bool::try_from(y.isfinite().all())? {
            return Err("nonfinite temporal correction".into());
        }
        let predictions = Vec::<Vec<Vec<f32>>>::try_from(y)?;
        let mut rows = predictions.iter();
        Ok(ranges
            .into_iter()
            .map(|n| {
                if n == 0 {
                    return None;
                }
                let mut d = vec![[0.; 3]; n];
                let mut count = vec![0.; n];
                for ix in windows(n) {
                    for (i, v) in ix.zip(rows.next().unwrap()) {
                        for (dst, src) in d[i].iter_mut().zip(v) {
                            *dst += f64::from(*src);
                        }
                        count[i] += 1.;
                    }
                }
                for (row, c) in d.iter_mut().zip(count) {
                    for y in row {
                        *y = (*y / c).clamp(-1., 1.);
                    }
                }
                Some(d)
            })
            .collect())
    }
}
fn sha(path: &Path) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(fs::read(path)?)))
}

pub mod data;
pub mod frontend;
pub mod predict;
#[cfg(test)]
mod tests;
pub mod training;
