//! Restricted tensor operators shared with the historical Swift reader.
//! All persisted weights are finite row-major arrays with explicit shapes.
use super::*;
use tch::{nn, nn::OptimizerConfig, Device, Kind, Reduction, Tensor};
pub enum Layer {
    Conv {
        weight: Tensor,
        bias: Tensor,
        kernel: i64,
        stride: i64,
        pad: i64,
    },
    Linear(nn::Linear),
    Relu,
    Tanh,
    Sigmoid,
    Avg,
    Max,
    Flatten,
}
pub struct Network {
    pub store: nn::VarStore,
    pub layers: Vec<Layer>,
    side: i64,
    channels: i64,
}
fn vars(p: &nn::Path, dims: &[i64]) -> (Tensor, Tensor) {
    // Match LibTorch's Python front end by drawing weight before bias.
    let bound = (dims[1..].iter().product::<i64>() as f64).sqrt().recip();
    let init = nn::Init::Uniform {
        lo: -bound,
        up: bound,
    };
    (p.var("weight", dims, init), p.var("bias", &dims[..1], init))
}
impl Network {
    pub fn new(side: i64, channels: i64) -> Self {
        Self {
            store: nn::VarStore::new(Device::Cpu),
            layers: Vec::new(),
            side,
            channels,
        }
    }
    fn path(&self) -> nn::Path<'_> {
        self.store.root() / self.layers.len()
    }
    pub fn conv(&mut self, input: i64, output: i64, kernel: i64, stride: i64, pad: i64) {
        let (weight, bias) = vars(&self.path(), &[output, input, kernel, kernel]);
        self.layers.push(Layer::Conv {
            weight,
            bias,
            kernel,
            stride,
            pad,
        });
    }
    pub fn dense(&mut self, input: i64, output: i64) {
        let (ws, bs) = vars(&self.path(), &[output, input]);
        self.layers
            .push(Layer::Linear(nn::Linear { ws, bs: Some(bs) }));
    }
    pub fn ball(deep: bool) -> Self {
        let mut net = Self::new(28, 1);
        let w = if deep { 8 } else { 4 };
        net.conv(1, w, 3, 2, 1);
        net.layers.push(Layer::Relu);
        if deep {
            net.conv(w, w, 3, 1, 1);
            net.layers.push(Layer::Relu)
        }
        net.conv(w, 2 * w, 3, 2, 1);
        net.layers.extend([Layer::Relu, Layer::Flatten]);
        net.dense(2 * w * 7 * 7, 6 * w);
        net.layers.push(Layer::Relu);
        net.dense(6 * w, 4);
        net
    }
    pub fn club(large: bool) -> Self {
        let mut net = Self::new(32, 3);
        let convs = if large {
            vec![(3, 12, 5, 2, 2), (12, 16, 3, 1, 1), (16, 24, 3, 2, 1)]
        } else {
            vec![(3, 6, 3, 2, 1), (6, 10, 3, 2, 1)]
        };
        for (i, o, k, s, p) in convs {
            net.conv(i, o, k, s, p);
            net.layers.push(Layer::Relu)
        }
        let (width, h) = if large { (24, 40) } else { (10, 24) };
        net.layers.extend([Layer::Avg, Layer::Flatten]);
        net.dense(16 * width, h);
        net.layers.push(Layer::Relu);
        net.dense(h, 7);
        net
    }
    pub fn mlp(input: i64, hidden: &[i64], output: i64) -> Self {
        let mut net = Self::new(0, 1);
        let mut n = input;
        for &size in hidden {
            net.dense(n, size);
            net.layers.push(Layer::Tanh);
            n = size
        }
        net.dense(n, output);
        net
    }
    pub fn predict(&self, input: &Tensor) -> Tensor {
        self.layers
            .iter()
            .fold(input.shallow_clone(), |x, m| match m {
                Layer::Conv {
                    weight,
                    bias,
                    stride,
                    pad,
                    ..
                } => x.conv2d(weight, Some(bias), *stride, *pad, 1, 1),
                Layer::Linear(m) => x.apply(m),
                Layer::Relu => x.relu(),
                Layer::Tanh => x.tanh(),
                Layer::Sigmoid => x.sigmoid(),
                Layer::Flatten => x.flatten(1, -1),
                Layer::Avg => x.avg_pool2d([2, 2], [2, 2], [0, 0], false, true, None),
                Layer::Max => x.max_pool2d_default(2),
            })
    }
    pub fn values(&self, x: &[Vec<f64>]) -> Result<Vec<Vec<f64>>> {
        let x = tensor(x)?;
        let y = tch::no_grad(|| self.predict(&x));
        Ok(Vec::<Vec<f64>>::try_from(y.to_kind(Kind::Double))?)
    }
    pub fn export(&self) -> Result<Value> {
        let (mut width, mut channels) = (self.side, self.channels);
        if !(0..=128).contains(&width) || !(1..=64).contains(&channels) {
            return Err("invalid image shape".into());
        }
        let mut size = width * width * channels;
        let mut inputs = size;
        let mut layers = Vec::new();
        let parameters = |mut layer: Value, w: &Tensor, b: &Tensor| -> Result<Value> {
            let flat = |v: &Tensor| Vec::<f32>::try_from(v.detach().flatten(0, -1));
            let (a, b) = (flat(w)?, flat(b)?);
            if !a.iter().chain(&b).all(|v| v.is_finite()) {
                return Err("nonfinite network parameters".into());
            }
            layer["weights"] = json!(a);
            layer["bias"] = json!(b);
            Ok(layer)
        };
        for m in &self.layers {
            let layer = match m {
                Layer::Conv {
                    weight,
                    bias,
                    kernel,
                    stride,
                    pad,
                } => {
                    let (k, s, p) = (*kernel, *stride, *pad);
                    let dims = weight.size();
                    if dims.len() != 4
                        || dims[1..] != [channels, k, k]
                        || !matches!(k, 1 | 3 | 5)
                        || !matches!(s, 1 | 2)
                        || !(p == 0 || p == k / 2)
                        || width == 0
                        || width + 2 * p < k
                    {
                        return Err("unsupported convolution".into());
                    }
                    channels = dims[0];
                    width = (width + 2 * p - k) / s + 1;
                    size = width * width * channels;
                    parameters(
                        json!({"op":"conv","kernel":k,"stride":s,"pad":p}),
                        weight,
                        bias,
                    )?
                }
                Layer::Flatten => {
                    width = 0;
                    continue;
                }
                Layer::Avg | Layer::Max => {
                    if width < 2 {
                        return Err("expected nonoverlapping 2x2 pool".into());
                    }
                    width /= 2;
                    size = width * width * channels;
                    json!({"op":if matches!(m,Layer::Max){"max"}else{"avg"}})
                }
                Layer::Linear(m) => {
                    let dims = m.ws.size();
                    if inputs == 0 {
                        inputs = dims[1];
                        size = inputs
                    }
                    if width != 0 || size != dims[1] {
                        return Err("invalid linear input shape".into());
                    }
                    size = dims[0];
                    parameters(
                        json!({"op":"dense"}),
                        &m.ws,
                        m.bs.as_ref().ok_or("missing affine bias")?,
                    )?
                }
                Layer::Relu => json!({"op":"relu"}),
                Layer::Tanh => json!({"op":"tanh"}),
                Layer::Sigmoid => json!({"op":"sigmoid"}),
            };
            layers.push(layer);
        }
        if inputs == 0 || layers.is_empty() || size < 1 {
            return Err("empty network".into());
        }
        Ok(json!({"version":1,"inputs":inputs,"side":self.side,"outputs":size,"layers":layers}))
    }
}
pub fn tensor(rows: &[Vec<f64>]) -> Result<Tensor> {
    let width = rows.first().ok_or("empty training matrix")?.len();
    if width == 0
        || rows
            .iter()
            .any(|r| r.len() != width || r.iter().any(|x| !x.is_finite()))
    {
        return Err("invalid training matrix".into());
    }
    let values = rows.iter().flatten().map(|&v| v as f32).collect::<Vec<_>>();
    Ok(Tensor::from_slice(&values).reshape([rows.len() as i64, width as i64]))
}
pub fn train_archived(
    x: &[Vec<f64>],
    y: &[Vec<f64>],
    widths: &[i64],
    seed: i64,
) -> Result<Network> {
    if x.len() != y.len() || widths.iter().any(|&n| n <= 0) {
        return Err("invalid network training shape".into());
    }
    let (x, y) = (tensor(x)?, tensor(y)?);
    let mu = x.mean_dim(0, false, Kind::Float);
    let sd = x.std_dim(0, false, false).clamp_min(0.03);
    let z = (&x - &mu) / &sd;
    tch::manual_seed(seed);
    let mut net = Network::mlp(z.size()[1], widths, y.size()[1]);
    let mut optimizer = nn::AdamW::default().wd(0.018).build(&net.store, 0.016)?;
    for epoch in 0..300 {
        if epoch == 220 {
            optimizer.set_lr(0.004)
        }
        let loss = net.predict(&z).smooth_l1_loss(&y, Reduction::Mean, 0.13);
        optimizer.backward_step(&loss)
    }
    if let Layer::Linear(first) = &mut net.layers[0] {
        tch::no_grad(|| {
            let _ = first.ws.g_div_(&sd);
            let _ = first.bs.as_mut().unwrap().g_sub_(&first.ws.matmul(&mu));
        })
    }
    Ok(net)
}
#[cfg(test)]
mod archive;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frozen_reader_accepts_only_supported_finite_shapes() -> Result<()> {
        let mut bad = Network::new(10, 1);
        bad.conv(1, 3, 7, 1, 0);
        assert!(bad.export().is_err());
        let mut bad = Network::new(10, 1);
        bad.dense(2, 1);
        assert!(bad.export().is_err());
        let mut bad = Network::mlp(2, &[], 1);
        if let Layer::Linear(first) = &mut bad.layers[0] {
            tch::no_grad(|| {
                let _ = first.bs.as_mut().unwrap().fill_(f64::NAN);
            });
        }
        assert!(bad.export().is_err());
        for large in [true, false] {
            for (net, channels, side, outputs) in [
                (Network::ball(large), 1, 28, 4),
                (Network::club(large), 3, 32, 7),
            ] {
                let z = Tensor::zeros([2, channels, side, side], (Kind::Float, Device::Cpu));
                let y = net.predict(&z);
                assert_eq!(y.size(), [2, outputs]);
                y.sum(Kind::Float).backward();
                let spec = net.export()?;
                assert_eq!(spec["inputs"], side * side * channels);
                assert_eq!(spec["outputs"], outputs)
            }
        }
        Ok(())
    }
}
