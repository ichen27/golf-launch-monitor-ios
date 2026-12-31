//! Exercise the deployed reader's channel-first layout independently of LibTorch.
//! Only the seven pinned historical files are loaded here.
use super::*;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

fn scalar(spec: &Value, mut x: Vec<f32>) -> Result<Vec<f32>> {
    let mut w = spec["side"].as_u64().unwrap() as usize;
    for layer in spec["layers"].as_array().unwrap() {
        let op = layer["op"].as_str().unwrap();
        match op {
            "conv" | "dense" => {
                let weights: Vec<f32> = serde_json::from_value(layer["weights"].clone())?;
                let bias: Vec<f32> = serde_json::from_value(layer["bias"].clone())?;
                let mut out = Vec::new();
                let (k, stride, pad) = if op == "conv" {
                    let dim = |field: &str| layer[field].as_u64().unwrap() as usize;
                    (dim("kernel"), dim("stride"), dim("pad"))
                } else {
                    // A dense layer consumes the entire flattened CHW buffer.
                    w = 1;
                    (1, 1, 0)
                };
                let n = (w + 2 * pad - k) / stride + 1;
                let inputs = x.len() / (w * w) * k * k;
                assert_eq!(weights.len(), bias.len() * inputs);
                for (row, b) in weights.chunks_exact(inputs).zip(bias) {
                    for y in 0..n {
                        for col in 0..n {
                            let mut sum = 0f64;
                            for (i, weight) in row.iter().enumerate() {
                                let u = (col * stride + i % k).wrapping_sub(pad);
                                let v = (y * stride + i / k % k).wrapping_sub(pad);
                                if u < w && v < w {
                                    let index = (i / (k * k) * w + v) * w + u;
                                    sum += f64::from(x[index]) * f64::from(*weight);
                                }
                            }
                            out.push(sum as f32 + b);
                        }
                    }
                }
                x = out;
                w = n;
            }
            "avg" => {
                let mut out = Vec::new();
                for plane in x.chunks_exact(w * w) {
                    for y in 0..w / 2 {
                        for col in 0..w / 2 {
                            let i = 2 * (y * w + col);
                            out.push(
                                (plane[i] + plane[i + 1] + plane[i + w] + plane[i + w + 1]) * 0.25,
                            );
                        }
                    }
                }
                x = out;
                w /= 2;
            }
            "relu" => x.iter_mut().for_each(|v| *v = v.max(0.)),
            "tanh" => x.iter_mut().for_each(|v| *v = v.tanh()),
            "sigmoid" => x.iter_mut().for_each(|v| *v = 1. / (1. + (-*v).exp())),
            _ => return Err(format!("unknown frozen operation {op}").into()),
        }
    }
    Ok(x)
}

fn compare(net: &Network, spec: &Value) -> Result<()> {
    let size = spec["inputs"].as_u64().unwrap() as usize;
    let outputs = spec["outputs"].as_u64().unwrap() as usize;
    let probes = [
        vec![0.; size],
        (0..size)
            .map(|i| ((i * 71 + 23) % 251) as f32 / 125. - 1.)
            .collect(),
    ];
    for probe in probes {
        let x = Tensor::from_slice(&probe);
        let x = if net.side == 0 {
            x.unsqueeze(0)
        } else {
            x.reshape([1, net.channels, net.side, net.side])
        };
        let predicted = Vec::<f32>::try_from(net.predict(&x).squeeze_dim(0))?;
        let reference = scalar(spec, probe)?;
        assert_eq!(predicted.len(), outputs);
        assert_eq!(reference.len(), outputs);
        for (a, b) in predicted.iter().zip(reference) {
            assert!(
                (a - b).abs() < 2e-5 * (1. + b.abs()),
                "channel-first output {a} differs from scalar {b}"
            );
        }
    }
    Ok(())
}

#[test]
fn serialized_operator_order() -> Result<()> {
    for net in [
        Network::ball(false),
        Network::club(false),
        Network::mlp(3, &[4], 2),
    ] {
        compare(&net, &net.export()?)?;
    }
    Ok(())
}

#[test]
#[ignore = "requires the seven original private Strike files"]
fn frozen_models() -> Result<()> {
    let _guard = tch::no_grad_guard();
    let root = PathBuf::from(std::env::var("STRIKE_EXPERIMENTAL")?);
    let mut verified = std::collections::BTreeSet::new();
    for line in include_str!("../../../../../examples/strike/neural/SHA256SUMS").lines() {
        let (hash, name) = line.split_once("  ").ok_or("bad checksum line")?;
        let path = if name == "StrikeFit.json" {
            root.join(name)
        } else {
            root.join("Strike").join(name)
        };
        let bytes = std::fs::read(path)?;
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            hash,
            "changed {name}"
        );
        assert!(verified.insert(name));
        let mut spec: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(spec["version"], 1);
        let mut net = match name {
            "StrikeFit.json" => {
                let branches = spec["branches"].as_array().unwrap();
                assert_eq!(branches.len(), 4);
                for (branch, count) in branches.iter().zip([19, 17, 14, 9]) {
                    assert_eq!(branch["count"], count);
                    for key in ["rpm", "axis"] {
                        assert_eq!(branch[key].as_array().unwrap().len(), count);
                    }
                }
                continue;
            }
            "ball.json" => Network::ball(true),
            "club.json" => Network::club(false),
            "optical.json" => {
                let mut net = Network::mlp(13, &[], 1);
                net.layers.push(Layer::Sigmoid);
                net
            }
            "approach.json" => Network::mlp(28, &[24], 6),
            "spin.json" => Network::mlp(19, &[16], 2),
            "launch.json" => Network::mlp(8, &[48, 24], 1),
            _ => return Err(format!("unexpected frozen model {name}").into()),
        };
        let layers = spec["layers"].as_array_mut().unwrap();
        let mut persisted = layers.iter_mut();
        for layer in &mut net.layers {
            if matches!(layer, Layer::Flatten) {
                continue;
            }
            let archived = persisted.next().ok_or("missing layer")?;
            let mut fill = |key: &str, t: &mut Tensor| -> Result<()> {
                let values: Vec<f32> = serde_json::from_value(archived[key].take())?;
                t.f_copy_(&Tensor::from_slice(&values).f_reshape(t.size())?)?;
                // The old writer printed Float32 weights with extra decimal digits.
                archived[key] = json!(values);
                Ok(())
            };
            match layer {
                Layer::Conv { weight, bias, .. } => {
                    fill("weights", weight)?;
                    fill("bias", bias)?;
                }
                Layer::Linear(m) => {
                    fill("weights", &mut m.ws)?;
                    fill("bias", m.bs.as_mut().unwrap())?;
                }
                _ => (),
            }
        }
        spec.as_object_mut().unwrap().remove("encoding");
        // Keep private network parameters out of failure logs.
        assert!(net.export()? == spec, "changed export for {name}");
        compare(&net, &spec)?;
    }
    assert_eq!(verified.len(), 7);
    Ok(())
}
