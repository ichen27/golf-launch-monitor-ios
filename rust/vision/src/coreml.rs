//! The archived detector reads grayscale directly. Replicate the single
//! plane or current/difference pair before the first learned convolution.
//! A release is staged only after the native runtime checks all three nets.
pub mod camera;
pub mod club;
pub mod delivery;
pub mod joint;
pub mod shared;
mod wire;
pub mod zones;
use crate::{
    model::{Architecture, Model},
    training::digest,
    Result,
};
use serde_json::Value;
use std::{collections::HashMap, fs, path::Path};
use tch::{Device, Tensor};
use wire::Message;

fn msg() -> Message {
    Message::default()
}
struct Network {
    vars: HashMap<String, Tensor>,
    layers: Message,
}
fn border(pad: usize) -> Message {
    let pair = if pad > 0 {
        msg().int(1, pad).int(2, pad)
    } else {
        msg()
    };
    msg().message(1, msg().data(10, &pair.0).message(10, pair))
}
impl Network {
    fn layer(&mut self, inputs: &[&str], out: &str, tag: usize, params: Message) {
        let mut layer = msg().data(1, out.as_bytes());
        for key in inputs {
            layer = layer.data(2, key.as_bytes());
        }
        layer = layer.data(3, out.as_bytes()).message(tag, params);
        self.layers = std::mem::take(&mut self.layers).message(1, layer);
    }
    fn silu(&mut self, key: &str, out: &str) {
        let activation = format!("{out}_sigmoid");
        self.layer(&[key], &activation, 130, msg().message(40, msg()));
        self.layer(&[key, &activation], out, 231, msg());
    }
    fn relu(&mut self, key: &str, out: &str) {
        self.layer(&[key], out, 130, msg().message(10, msg()));
    }
    fn input(&mut self, key: &str, channels: usize) {
        // A scale and offset on each pixel followed by a channel slice
        // preserves batch rank. The recorder supplies NCHW float32 values.
        self.layer(
            &[key],
            if channels == 3 { "rgb" } else { "normalized" },
            130,
            msg().message(5, msg().float(1, 1. / 255.).float(2, -0.5)),
        );
        if channels == 1 {
            self.layer(&["normalized"; 3], "rgb", 320, msg());
        } else if channels != 3 {
            let split = channels / 2;
            self.layer(&["normalized"], "now", 350, msg().int(2, split).int(3, 1));
            self.layer(
                &["normalized"],
                "reference",
                350,
                msg().int(1, split).int(2, channels).int(3, 1),
            );
            self.layer(
                &["reference"],
                "negative",
                130,
                msg().message(5, msg().float(1, -1.)),
            );
            self.layer(&["now", "negative"], "difference", 230, msg());
            if split == 3 {
                self.layer(&["now", "difference"], "rgb", 320, msg());
                return;
            }
            self.layer(
                &[
                    "now",
                    "now",
                    "now",
                    "difference",
                    "difference",
                    "difference",
                ],
                "rgb",
                320,
                msg(),
            );
        }
    }
    fn get(&self, prefix: &str, field: &str) -> Result<&Tensor> {
        let key = format!("{prefix}.{field}");
        self.vars
            .get(&key)
            .ok_or_else(|| format!("missing tensor {key}").into())
    }
    fn values(t: &Tensor) -> Result<Vec<f32>> {
        let v = Vec::<f32>::try_from(t.flatten(0, -1))?;
        if !v.iter().all(|x| x.is_finite()) {
            return Err("invalid model coefficient".into());
        }
        Ok(v)
    }
    fn convolution(
        &mut self,
        from: &str,
        to: &str,
        prefix: &str,
        stride: usize,
        fold: bool,
    ) -> Result<()> {
        let (weight, bias) = if fold {
            let bn = &format!("{prefix}.1");
            let ratio = self.get(bn, "weight")? / (self.get(bn, "running_var")? + 1e-5).sqrt();
            let kernel = self.get(&format!("{prefix}.0"), "weight")? * ratio.view([-1, 1, 1, 1]);
            let offset = self.get(bn, "bias")? - self.get(bn, "running_mean")? * ratio;
            (kernel, offset)
        } else {
            (
                self.get(prefix, "weight")?.shallow_clone(),
                self.get(prefix, "bias")?.shallow_clone(),
            )
        };
        let (n_out, n_in, k, w) = weight.size4()?;
        if k != w || ![1, 3].contains(&k) || bias.size() != [n_out] {
            return Err("invalid detector convolution".into());
        }
        let kernel = k as usize;
        let params = msg()
            .int(1, n_out as usize)
            .int(2, n_in as usize)
            .int(10, 1)
            .ints(20, &[kernel; 2])
            .ints(30, &[stride; 2])
            .ints(40, &[1; 2])
            .message(50, border(kernel / 2))
            .int(70, 1)
            .floats(90, &Self::values(&weight)?)
            .floats(91, &Self::values(&bias)?);
        self.layer(&[from], to, 100, params);
        Ok(())
    }
    fn linear(&mut self, from: &str, to: &str, prefix: &str) -> Result<()> {
        let weight = self.get(prefix, "weight")?;
        let bias = self.get(prefix, "bias")?;
        let (output, input) = weight.size2()?;
        if bias.size() != [output] {
            return Err("invalid affine layer".into());
        }
        let params = msg()
            .int(1, input as usize)
            .int(2, output as usize)
            .int(10, 1)
            .floats(20, &Self::values(weight)?)
            .floats(21, &Self::values(bias)?);
        self.layer(&[from], to, 140, params);
        Ok(())
    }
    fn setup(&mut self) -> Result<()> {
        let mut prev = "rgb".to_owned();
        for i in [0, 3, 6] {
            let conv = format!("conv{i}");
            let activated = format!("activated{i}");
            let pooled = format!("pool{i}");
            self.convolution(&prev, &conv, &format!("layers.{i}"), 1, false)?;
            self.relu(&conv, &activated);
            self.layer(
                &[&activated],
                &pooled,
                120,
                msg()
                    .ints(10, &[2, 2])
                    .ints(20, &[2, 2])
                    .message(30, border(0))
                    .int(50, 1),
            );
            prev = pooled;
        }
        self.layer(&[&prev], "flat", 1140, msg().ints(1, &[1, 384]));
        self.linear("flat", "hidden", "layers.10")?;
        self.relu("hidden", "activation");
        self.linear("activation", "result", "layers.12")
    }
    fn paired(&mut self, dense: bool) -> Result<()> {
        let strides: &[usize] = if dense {
            &[2, 1, 2, 1, 1, 1, 1, 1]
        } else {
            &[2, 1, 2, 1, 2, 1]
        };
        let mut prev = "rgb".to_owned();
        for (i, &stride) in strides.iter().enumerate() {
            let conv = format!("conv{i}");
            let activated = format!("activated{i}");
            let prefix = if i == 7 {
                "head.0".to_owned()
            } else {
                format!("encoder.{i}")
            };
            self.convolution(&prev, &conv, &prefix, stride, true)?;
            self.silu(&conv, &activated);
            prev = activated;
        }
        if dense {
            self.convolution(&prev, "result", "head.1", 1, false)
        } else {
            self.layer(&[&prev], "flat", 1140, msg().ints(1, &[1, 1024]));
            self.linear("flat", "hidden", "encoder.7")?;
            self.silu("hidden", "activation");
            self.linear("activation", "result", "encoder.9")
        }
    }
}
fn shape(kind: Architecture) -> [usize; 4] {
    match kind {
        Architecture::Dense => [1, 2, 96, 232],
        Architecture::Precision => [1, 2, 32, 32],
        Architecture::Setup => [1, 1, 32, 32],
    }
}
pub fn encode(model: &Model) -> Result<Vec<u8>> {
    encode_shape(model, "pixels", shape(model.kind))
}
fn encode_shape(model: &Model, name: &str, dims: [usize; 4]) -> Result<Vec<u8>> {
    encode_camera(model, name, dims, &[])
}
fn encode_camera(
    model: &Model,
    name: &str,
    dims: [usize; 4],
    labels: &[(&str, &str)],
) -> Result<Vec<u8>> {
    let valid = match model.kind {
        Architecture::Setup => matches!(dims, [1, 1 | 3, 32, 32]),
        Architecture::Precision => matches!(dims, [1, 2 | 6, 32, 32]),
        Architecture::Dense => matches!(dims, [1, 2 | 6, h, w] if h >= 4 && w >= 4),
    };
    if !valid {
        return Err("invalid Core ML image tensor".into());
    }
    let _guard = tch::no_grad_guard();
    let mut graph = Network {
        vars: model.store.variables(),
        layers: msg(),
    };
    graph.input(name, dims[1]);
    match model.kind {
        Architecture::Setup => graph.setup()?,
        other => graph.paired(other == Architecture::Dense)?,
    }
    Ok(wire::tagged(name, &dims, "result", graph.layers, labels))
}

fn checked_checkpoint(
    root: &Path,
    folder: &str,
    name: &str,
    report: &Value,
    kind: Architecture,
) -> Result<Model> {
    let path = root.join(folder).join(name);
    if report["sha256"] != digest(&path)? {
        return Err(format!("changed checkpoint {name}").into());
    }
    Model::load(kind, &path, Device::Cpu)
}

#[cfg(target_os = "macos")]
fn verify(
    model: &Model,
    file: &Path,
    exe: &Path,
    key: &str,
    dims: [usize; 4],
    constant: Option<u8>,
) -> Result<f32> {
    use tch::Kind;
    let _guard = tch::no_grad_guard();
    let shape = dims.map(|s| s as i64);
    let opts = (Kind::Uint8, Device::Cpu);
    let pixels = match constant {
        Some(value) => Tensor::full(shape, i64::from(value), opts),
        None => Tensor::randint(256, shape, opts),
    };
    let rgb = pixels.permute([0, 2, 3, 1]);
    let rgb = if dims[1] < 3 {
        rgb.repeat_interleave_self_int(3, 3, None)
    } else {
        rgb
    };
    let mut reference = model.forward(&rgb, false)?;
    if model.kind == Architecture::Dense {
        reference = reference.permute([0, 3, 1, 2]);
    }
    verify_prediction(
        file,
        exe,
        key,
        &pixels,
        &reference,
        model.kind == Architecture::Precision,
    )
}

#[cfg(target_os = "macos")]
fn verify_prediction(
    file: &Path,
    exe: &Path,
    key: &str,
    pixels: &Tensor,
    reference: &Tensor,
    clamp_precision: bool,
) -> Result<f32> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let expected = Network::values(reference)?;
    let mut child = Command::new(exe)
        .arg(file)
        .arg(key)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let input = if key == "track" {
        Network::values(pixels)?
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect()
    } else {
        Vec::<u8>::try_from(pixels.flatten(0, -1))?
    };
    let sent = child.stdin.take().unwrap().write_all(&input);
    let output = child.wait_with_output()?;
    sent?;
    if !output.status.success() {
        return Err("native Core ML check failed".into());
    }
    let mut values: Vec<f32> = serde_json::from_slice(&output.stdout)?;
    if values.len() != expected.len() {
        return Err("unexpected native output size".into());
    }
    if clamp_precision {
        for x in &mut values[3..] {
            *x = x.clamp(-4.5, 2.);
        }
    }
    let peak = values
        .iter()
        .zip(expected)
        .map(|(a, b)| (a - b).abs())
        .fold(0f32, f32::max);
    if peak > 0.001 {
        return Err(format!("Core ML {key} peak mismatch {peak}").into());
    }
    Ok(peak)
}

fn checkpoints(models: &Path) -> Result<[(&'static str, Model); 3]> {
    let report = |folder: &str| -> Result<Value> {
        Ok(serde_json::from_slice(&fs::read(
            models.join(folder).join("training.json"),
        )?)?)
    };
    let setup = report("setup")?;
    let ball = report("ball")?;
    if ball["mode"] != "portrait"
        || !setup["ordered_ids_sha256"].is_string()
        || ball["ordered_ids_sha256"] != setup["ordered_ids_sha256"]
    {
        return Err("setup and flight checkpoints need the same portrait schedule".into());
    }
    let load =
        |name: &str, kind| checked_checkpoint(models, "ball", name, &ball["models"][name], kind);
    Ok([
        ("PortraitDense", load("dense-15.pt", Architecture::Dense)?),
        (
            "PortraitPrecision",
            load("precision.pt", Architecture::Precision)?,
        ),
        (
            "PortraitSetup",
            checked_checkpoint(models, "setup", "setup.pt", &setup, Architecture::Setup)?,
        ),
    ])
}

pub fn export_archived(models: &Path, directory: &Path) -> Result<Value> {
    tch::manual_seed(844);
    tch::set_num_threads(2);
    let all = checkpoints(models)?;
    publish(all, directory)
}
#[cfg(not(target_os = "macos"))]
fn publish(_all: [(&str, Model); 3], _directory: &Path) -> Result<Value> {
    Err("Core ML exports require the macOS runtime for native verification".into())
}
#[cfg(target_os = "macos")]
fn verifier(path: &Path) -> Result<std::path::PathBuf> {
    let exe = path.join("verify");
    let source = path.join("verify.swift");
    fs::write(&source, include_str!("coreml/verify.swift"))?;
    if !std::process::Command::new("swiftc")
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .status()?
        .success()
    {
        return Err("could not build Core ML verifier".into());
    }
    Ok(exe)
}
#[cfg(target_os = "macos")]
fn publish(all: [(&str, Model); 3], directory: &Path) -> Result<Value> {
    use serde_json::json;
    fs::create_dir_all(directory)?;
    let temp = tempfile::tempdir_in(directory)?;
    let exe = verifier(temp.path())?;
    let mut report = json!({});
    for (name, model) in &all {
        let file = temp.path().join(format!("{name}.mlmodel"));
        fs::write(&file, encode(model)?)?;
        let peak = verify(model, &file, &exe, "pixels", shape(model.kind), None)?;
        report[*name] = json!({"sha256":digest(&file)?,"maxAbsoluteError":peak});
    }
    for (name, _) in all {
        fs::rename(
            temp.path().join(format!("{name}.mlmodel")),
            directory.join(format!("{name}.bin")),
        )?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_hash_and_same_event_schedule_before_export() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for key in ["setup", "ball"] {
            fs::create_dir(root.join(key))?;
            fs::write(
                root.join(key).join("training.json"),
                serde_json::json!({"mode":"portrait","ordered_ids_sha256":key}).to_string(),
            )?;
        }
        assert!(checkpoints(root).is_err());
        fs::write(root.join("setup/setup.pt"), "changed")?;
        assert!(checked_checkpoint(
            root,
            "setup",
            "setup.pt",
            &serde_json::json!({"sha256":"bad"}),
            Architecture::Setup
        )
        .is_err());
        Ok(())
    }
    #[test]
    fn fixed_shapes_and_finite_weights() -> Result<()> {
        tch::set_num_threads(2);
        for kind in [
            Architecture::Dense,
            Architecture::Precision,
            Architecture::Setup,
        ] {
            let model = Model::new(kind, Device::Cpu);
            let bytes = encode(&model)?;
            assert!(bytes.len() > 125000);
            assert!(
                bytes.windows(6).any(|w| w == b"pixels")
                    && bytes.windows(6).any(|w| w == b"result")
            );
            let _guard = tch::no_grad_guard();
            let mut v = model.store.trainable_variables().pop().unwrap();
            let _ = v.fill_(f64::NAN);
            assert!(encode(&model).is_err());
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires the original three trained networks and Apple Core ML"]
    fn native_export_prediction_parity() -> Result<()> {
        let root =
            std::path::PathBuf::from(std::env::var_os("LEAD_PORTRAIT").ok_or("set LEAD_PORTRAIT")?);
        let models = root.join("../../models/dimple-portrait-v2/portrait/models");
        let temp = tempfile::tempdir()?;
        let report = export_archived(&models, temp.path())?;
        eprintln!("paired Core ML outputs {report}");
        for name in ["PortraitSetup", "PortraitPrecision", "PortraitDense"] {
            assert_eq!(
                digest(&temp.path().join(format!("{name}.bin")))?,
                report[name]["sha256"]
            );
        }
        Ok(())
    }
}
