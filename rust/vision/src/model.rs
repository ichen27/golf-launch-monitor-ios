//! The three detector architectures used by the recorder. Layer names and
//! tensor ordering match the frozen state dictionaries, including batch norm.
use crate::Result;
use std::path::Path;
use tch::{
    nn::{self, ModuleT},
    Device, Kind, Tensor,
};

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum Architecture {
    Setup,
    Dense,
    Precision,
}
pub struct Model {
    pub store: nn::VarStore,
    pub kind: Architecture,
    net: nn::SequentialT,
}
pub(crate) fn block(p: nn::Path, input: i64, output: i64, stride: i64) -> nn::SequentialT {
    let opts = nn::ConvConfig {
        stride,
        padding: 1,
        bias: false,
        ..Default::default()
    };
    let bn = nn::BatchNormConfig {
        ws_init: nn::Init::Const(1.),
        ..Default::default()
    };
    nn::seq_t()
        .add(nn::conv2d(&p / 0, input, output, 3, opts))
        .add(nn::batch_norm2d(&p / 1, output, bn))
        .add_fn(Tensor::silu)
}
fn setup(p: nn::Path) -> nn::SequentialT {
    let mut layers = nn::seq_t();
    for (idx, input, output) in [(0, 3, 12), (3, 12, 20), (6, 20, 24)] {
        layers = layers
            .add(nn::conv2d(
                &p / idx,
                input,
                output,
                3,
                nn::ConvConfig {
                    padding: 1,
                    ..Default::default()
                },
            ))
            .add_fn(|t| t.relu().max_pool2d_default(2));
    }
    layers
        .add_fn(|t| t.flatten(1, -1))
        .add(nn::linear(&p / 10, 384, 64, Default::default()))
        .add_fn(Tensor::relu)
        .add(nn::linear(&p / 12, 64, 4, Default::default()))
}
fn dense(p: nn::Path) -> nn::SequentialT {
    let enc = &p / "encoder";
    let head = &p / "head";
    let mut net = nn::seq_t();
    for (i, (n, m, stride)) in [
        (6, 24, 2),
        (24, 32, 1),
        (32, 40, 2),
        (40, 56, 1),
        (56, 64, 1),
        (64, 64, 1),
        (64, 64, 1),
    ]
    .into_iter()
    .enumerate()
    {
        net = net.add(block(&enc / i, n, m, stride));
    }
    net.add(block(&head / 0, 64, 48, 1))
        .add(nn::conv2d(&head / 1, 48, 4, 1, Default::default()))
}
fn precision(p: nn::Path) -> nn::SequentialT {
    let mut net = nn::seq_t();
    for (i, (n, m, stride)) in [
        (6, 24, 2),
        (24, 32, 1),
        (32, 48, 2),
        (48, 48, 1),
        (48, 64, 2),
        (64, 64, 1),
    ]
    .into_iter()
    .enumerate()
    {
        net = net.add(block(&p / i, n, m, stride));
    }
    net.add_fn(|t| t.flatten(1, -1))
        .add(nn::linear(&p / 7, 1024, 192, Default::default()))
        .add_fn(Tensor::silu)
        .add(nn::linear(&p / 9, 192, 6, Default::default()))
}
impl Model {
    pub fn new(kind: Architecture, device: Device) -> Self {
        let store = nn::VarStore::new(device);
        let net = match kind {
            Architecture::Setup => setup(store.root() / "layers"),
            Architecture::Dense => dense(store.root()),
            Architecture::Precision => precision(store.root() / "encoder"),
        };
        Self { store, kind, net }
    }
    pub fn load(kind: Architecture, path: &Path, device: Device) -> Result<Self> {
        let mut model = Self::new(kind, device);
        crate::weights::load(&mut model.store, path)?;
        Ok(model)
    }

    /// Inputs use channels-last ordering with one current/reference pair.
    /// Single-plane cameras repeat luma across each RGB group.
    pub fn forward(&self, pixels: &Tensor, train: bool) -> Result<Tensor> {
        self.evaluate(pixels, train, false)
    }

    /// Frozen penultimate activations and six raw outputs, before clamping
    /// the uncertainty channels in the normal measurement path.
    pub fn embedding(&self, pixels: &Tensor) -> Result<Tensor> {
        if self.kind != Architecture::Precision {
            return Err("the patch encoder requires a precision network".into());
        }
        let _guard = tch::no_grad_guard();
        self.evaluate(pixels, false, true)
    }

    fn evaluate(&self, pixels: &Tensor, train: bool, embedding: bool) -> Result<Tensor> {
        let (n, h, w, c) = pixels.size4()?;
        let setup = self.kind == Architecture::Setup;
        let planes = if setup { 1 } else { 2 };
        if n < 1
            || (c != planes && c != 3 * planes)
            || match self.kind {
                Architecture::Dense => h < 4 || w < 4,
                _ => h != 32 || w != 32,
            }
        {
            return Err("unexpected frame or channel dimensions".into());
        }
        let x = pixels
            .to_device(self.store.device())
            .permute([0, 3, 1, 2])
            .to_kind(Kind::Float)
            / 255.
            - 0.5;
        let x = if c == planes {
            x.repeat_interleave_self_int(3, 1, None)
        } else {
            x
        };
        let input = if setup {
            x
        } else {
            let a = x.narrow(1, 0, 3);
            let delta = &a - x.narrow(1, 3, 3);
            Tensor::cat(&[a, delta], 1)
        };
        if embedding {
            let layers = self.net.forward_all_t(&input, false, None);
            return Ok(Tensor::cat(&layers[layers.len() - 2..], 1));
        }
        let out = self.net.forward_t(&input, train);
        Ok(match self.kind {
            Architecture::Dense => out.permute([0, 2, 3, 1]),
            Architecture::Precision => Tensor::cat(
                &[out.narrow(1, 0, 3), out.narrow(1, 3, 3).clamp(-4.5, 2.)],
                1,
            ),
            Architecture::Setup => out,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn network_shapes_and_channels() -> Result<()> {
        tch::set_num_threads(2);
        for (kind, channels, size, shape) in [
            (Architecture::Setup, 1, 32, vec![2, 4]),
            (Architecture::Precision, 2, 32, vec![2, 6]),
            (Architecture::Dense, 2, 80, vec![2, 20, 20, 4]),
        ] {
            let model = Model::new(kind, Device::Cpu);
            let gray = Tensor::randint(256, [2, size, size, channels], (Kind::Uint8, Device::Cpu));
            let a = model.forward(&gray, false)?;
            let b = model.forward(&gray.repeat_interleave_self_int(3, 3, None), false)?;
            assert_eq!(a.size(), shape);
            assert!(a.allclose(&b, 1e-5, 1e-6, false));
            assert!(model.forward(&gray.narrow(0, 0, 0), false).is_err());
        }
        Ok(())
    }
}
