//! Historical two-network shared impact export. The contact calculation
//! stays in the caller between the two networks. This is independent of the
//! camera detector and the installed model set.
use super::{msg, wire::Message};
use crate::Result;
use dimple_ios_tools::{data, schema};
use lead::impact::contact::random::Rng;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, path::Path};

#[derive(Deserialize)]
struct Layer {
    weights: Vec<Vec<f64>>,
    bias: Vec<f64>,
}
struct Network<'a> {
    name: &'a str,
    fingerprint: &'a str,
    version: String,
    layers: Vec<Layer>,
}
fn feature(name: &str, n: usize) -> Message {
    let array = msg().ints(1, &[n]).int(2, 65568);
    msg()
        .data(1, name.as_bytes())
        .message(3, msg().message(5, array))
}
fn operation(name: &str, input: &str, output: &str, tag: usize, params: Message) -> Message {
    msg()
        .data(1, name.as_bytes())
        .data(2, input.as_bytes())
        .data(3, output.as_bytes())
        .message(tag, params)
}
impl<'a> Network<'a> {
    fn new(model: &'a Value, name: &'a str) -> Result<Self> {
        Ok(Self {
            name,
            fingerprint: model["modelID"].as_str().ok_or("missing shared model ID")?,
            version: model["version"].to_string(),
            layers: serde_json::from_value(model[name].clone())?,
        })
    }
    fn input(&self) -> usize {
        self.layers[0].weights[0].len()
    }
    fn output(&self) -> usize {
        self.layers.last().unwrap().bias.len()
    }
    fn encode(&self) -> Vec<u8> {
        let mut metadata = msg();
        for (k, v) in [
            ("modelID", self.fingerprint),
            ("network", self.name),
            ("impactVersion", &self.version),
        ] {
            metadata = metadata.message(100, msg().data(1, k.as_bytes()).data(2, v.as_bytes()));
        }
        let description = msg()
            .message(1, feature("features", self.input()))
            .message(10, feature("result", self.output()))
            .message(100, metadata);
        let mut network = msg();
        let mut input = "features".to_string();
        for (i, layer) in self.layers.iter().enumerate() {
            let last = i + 1 == self.layers.len();
            let out = if last {
                "result".to_string()
            } else {
                format!("linear{i}")
            };
            let weights = layer
                .weights
                .iter()
                .flatten()
                .map(|&v| v as f32)
                .collect::<Vec<_>>();
            let bias = layer.bias.iter().map(|&v| v as f32).collect::<Vec<_>>();
            let dense = msg()
                .int(1, layer.weights[0].len())
                .int(2, bias.len())
                .int(10, 1)
                .floats(20, &weights)
                .floats(21, &bias);
            network = network.message(1, operation(&format!("dense{i}"), &input, &out, 140, dense));
            if !last {
                input = format!("hidden{i}");
                network = network.message(
                    1,
                    operation(
                        &format!("relu{i}"),
                        &out,
                        &input,
                        130,
                        msg().message(10, msg()),
                    ),
                );
            }
        }
        msg()
            .int(1, 4)
            .message(2, description)
            .message(500, network.int(5, 1).int(6, 1))
            .0
    }
    fn expected(&self, input: &[f32]) -> Vec<f64> {
        let mut x: Vec<_> = input.iter().copied().map(f64::from).collect();
        for (i, layer) in self.layers.iter().enumerate() {
            x = layer
                .weights
                .iter()
                .zip(&layer.bias)
                .map(|(w, b)| {
                    let y = b + w.iter().zip(&x).map(|(a, b)| a * b).sum::<f64>();
                    if i + 1 == self.layers.len() {
                        y
                    } else {
                        y.max(0.)
                    }
                })
                .collect();
        }
        x
    }
    fn probes(&self) -> Vec<Vec<f32>> {
        let n = self.input();
        let mut rows = vec![vec![0.; n]];
        for sign in [1., -1.] {
            for i in 0..n {
                let mut x = vec![0.; n];
                x[i] = sign;
                rows.push(x);
            }
        }
        let mut rng = Rng::new(84);
        rows.extend((0..32).map(|_| (0..n).map(|_| rng.normal() as f32).collect()));
        rows
    }
    fn reload(&self, bytes: &[u8]) -> Result<Vec<Dense>> {
        // This reader accepts only the deterministic wire format emitted by
        // this exporter. Validate every metadata byte and operation first.
        if bytes != self.encode() {
            return Err("serialized network does not match source".into());
        }
        let ops = fields(one(bytes, 500)?, 1)?;
        if ops.len() != 2 * self.layers.len() - 1 {
            return Err("wrong operation count".into());
        }
        let mut dense = vec![];
        let mut input = &b"features"[..];
        for (i, op) in ops.iter().enumerate() {
            if one(op, 2)? != input {
                return Err("disconnected shared network".into());
            }
            input = one(op, 3)?;
            if i % 2 == 1 {
                one(one(op, 130)?, 10)?;
            } else {
                let layer = one(op, 140)?;
                let read = |tag| -> Result<Vec<f32>> {
                    let bytes = one(one(layer, tag)?, 1)?;
                    if !bytes.len().is_multiple_of(4) {
                        return Err("invalid model float storage".into());
                    }
                    Ok(bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .copied()
                        .map(f32::from_le_bytes)
                        .collect())
                };
                let expected = &self.layers[i / 2];
                let w = read(20)?;
                let b = read(21)?;
                if !w
                    .iter()
                    .copied()
                    .eq(expected.weights.iter().flatten().map(|&x| x as f32))
                    || !b
                        .iter()
                        .copied()
                        .eq(expected.bias.iter().map(|&x| x as f32))
                {
                    return Err("wrong serialized weight or bias".into());
                }
                dense.push(Dense { w, b });
            }
        }
        if input != b"result" {
            return Err("missing result".into());
        }
        Ok(dense)
    }
}

struct Dense {
    w: Vec<f32>,
    b: Vec<f32>,
}
fn forward(layers: &[Dense], row: &[f32]) -> Vec<f32> {
    let mut x = row.to_vec();
    for (i, layer) in layers.iter().enumerate() {
        x = layer
            .w
            .chunks_exact(x.len())
            .zip(&layer.b)
            .map(|(w, b)| {
                let y = b + w.iter().zip(&x).map(|(a, b)| a * b).sum::<f32>();
                if i + 1 == layers.len() {
                    y
                } else {
                    y.max(0.)
                }
            })
            .collect();
    }
    x
}
fn number(data: &mut &[u8]) -> Result<usize> {
    let mut out = 0;
    for i in (0..usize::BITS).step_by(7) {
        let (&b, rest) = data.split_first().ok_or("truncated integer")?;
        *data = rest;
        out |= usize::from(b & 127) << i;
        if b < 128 {
            return Ok(out);
        }
    }
    Err("malformed integer".into())
}
fn fields(mut bytes: &[u8], tag: usize) -> Result<Vec<&[u8]>> {
    let mut found = vec![];
    while !bytes.is_empty() {
        let n = number(&mut bytes)?;
        match n & 7 {
            0 => {
                number(&mut bytes)?;
            }
            2 => {
                let len = number(&mut bytes)?;
                let (child, remaining) = bytes.split_at_checked(len).ok_or("truncated field")?;
                if n >> 3 == tag {
                    found.push(child);
                }
                bytes = remaining;
            }
            _ => return Err("unsupported field type".into()),
        }
    }
    Ok(found)
}
fn one(bytes: &[u8], tag: usize) -> Result<&[u8]> {
    match fields(bytes, tag)?.as_slice() {
        [x] => Ok(x),
        _ => Err("expected one model field".into()),
    }
}
fn peak(outputs: &[Vec<f32>], expected: &[Vec<f64>]) -> Result<f64> {
    if outputs.len() != expected.len() {
        return Err("missing shared probes".into());
    }
    let mut max = 0f64;
    for (y, r) in outputs.iter().zip(expected) {
        if y.len() != r.len() {
            return Err("unexpected output width".into());
        }
        for (&a, &b) in y.iter().zip(r) {
            let err = (f64::from(a) - b).abs();
            if !err.is_finite() || err > 2e-5 + 2e-5 * b.abs() {
                return Err(format!("shared model error {err}").into());
            }
            max = max.max(err);
        }
    }
    Ok(max)
}
#[cfg(target_os = "macos")]
fn native(
    exe: &Path,
    file: &Path,
    model: &Network<'_>,
    rows: &[Vec<f32>],
) -> Result<Vec<Vec<f32>>> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(exe)
        .arg(file)
        .arg(model.input().to_string())
        .arg(model.output().to_string())
        .arg(model.name)
        .arg(model.fingerprint)
        .arg(&model.version)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let sent = serde_json::to_writer(child.stdin.take().unwrap(), rows);
    let output = child.wait_with_output()?;
    sent?;
    if !output.status.success() {
        return Err("native shared impact verification failed".into());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

/// Validate and publish the two archived vector networks together. No app
/// bundle, active checkpoint or installed model is modified.
pub fn export_archived(source: &Path, output: &Path) -> Result<Value> {
    if output.try_exists()? || output.is_symlink() {
        return Err("choose a new output folder".into());
    }
    let model = data::load(source)?;
    schema::shared(&model)?;
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let scratch = tempfile::tempdir_in(parent)?;
    let pair = scratch.path().join("models");
    fs::create_dir(&pair)?;
    #[cfg(target_os = "macos")]
    let exe = {
        let file = scratch.path().join("verify.swift");
        let exe = scratch.path().join("verify");
        fs::write(&file, include_str!("shared/verify.swift"))?;
        if !std::process::Command::new("swiftc")
            .arg(file)
            .arg("-o")
            .arg(&exe)
            .status()?
            .success()
        {
            return Err("could not build vector model verifier".into());
        }
        exe
    };
    let mut report = json!({"native":cfg!(target_os="macos")});
    for name in ["delivery", "correction"] {
        let net = Network::new(&model, name)?;
        let file = pair.join(format!("{name}.mlmodel"));
        fs::write(&file, net.encode())?;
        let layers = net.reload(&fs::read(&file)?)?;
        let rows = net.probes();
        let expected = rows.iter().map(|x| net.expected(x)).collect::<Vec<_>>();
        let actual = rows.iter().map(|x| forward(&layers, x)).collect::<Vec<_>>();
        report[name] = json!({"probes":rows.len(),"wire_error":peak(&actual,&expected)?});
        #[cfg(target_os = "macos")]
        {
            report[name]["cpu_error"] = json!(peak(&native(&exe, &file, &net, &rows)?, &expected)?);
        }
    }
    if output.try_exists()? || output.is_symlink() {
        return Err("output already exists".into());
    }
    fs::rename(pair, output)?;
    Ok(report)
}
#[cfg(test)]
mod tests;
