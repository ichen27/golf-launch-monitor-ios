//! Native LibTorch loads a flat state dictionary from each original .pt
//! archive. Store the same plain tensors after fine tuning so existing
//! checkpoint readers can still load the result. No objects or source code
//! are serialized. The model layer supplies all parameter names and shapes.
use crate::Result;
use std::{collections::BTreeMap, fs::File, io::Write, path::Path};
use tch::{Device, Kind, Tensor};
use zip::{write::SimpleFileOptions, ZipWriter};

/// The tensor metadata uses the fixed PyTorch ZIP state-dictionary layout.
fn text(bytes: &mut Vec<u8>, s: &str) -> Result<()> {
    bytes.push(b'X');
    bytes.extend(u32::try_from(s.len())?.to_le_bytes());
    bytes.extend_from_slice(s.as_bytes());
    Ok(())
}
fn integer(bytes: &mut Vec<u8>, n: i64) -> Result<()> {
    bytes.push(b'J');
    bytes.extend(i32::try_from(n)?.to_le_bytes());
    Ok(())
}
fn shape(bytes: &mut Vec<u8>, dims: &[i64]) -> Result<()> {
    bytes.push(b'(');
    for &d in dims {
        integer(bytes, d)?;
    }
    bytes.push(b't');
    Ok(())
}
pub fn save(path: &Path, vars: BTreeMap<String, Tensor>) -> Result<()> {
    write_state(path, vars, None)
}

pub(crate) fn write_state(
    path: &Path,
    vars: BTreeMap<String, Tensor>,
    kind: Option<&str>,
) -> Result<()> {
    write_checkpoint(path, vars, kind, None)
}
pub(crate) fn save_refiner(
    path: &Path,
    store: &tch::nn::VarStore,
    name: &str,
    epoch: usize,
) -> Result<()> {
    write_checkpoint(
        path,
        store.variables().into_iter().collect(),
        Some(name),
        Some(epoch),
    )
}
fn write_checkpoint(
    path: &Path,
    vars: BTreeMap<String, Tensor>,
    kind: Option<&str>,
    epoch: Option<usize>,
) -> Result<()> {
    let mut zip = ZipWriter::new(File::create_new(path)?);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut header = b"\x80\x02}(".to_vec();
    if let Some(name) = kind {
        let ball = name == "rgb-v1";
        text(
            &mut header,
            if epoch.is_some() {
                "name"
            } else if ball {
                "proposals"
            } else {
                "kind"
            },
        )?;
        text(&mut header, name)?;
        text(
            &mut header,
            if ball || epoch.is_some() {
                "weights"
            } else {
                "state"
            },
        )?;
        header.extend_from_slice(b"}(");
    }
    for (i, (name, var)) in vars.into_iter().enumerate() {
        let x = var.detach().to_device(Device::Cpu).contiguous();
        let key = i.to_string();
        text(&mut header, &name)?;
        header.extend_from_slice(b"ctorch._utils\n_rebuild_tensor_v2\n((");
        text(&mut header, "storage")?;
        zip.start_file(format!("archive/data/{key}"), opts)?;
        match x.kind() {
            Kind::Float => {
                header.extend_from_slice(b"ctorch\nFloatStorage\n");
                let data = Vec::<f32>::try_from(x.view([-1]))?;
                if data.iter().any(|v| !v.is_finite()) {
                    return Err("nonfinite model parameter".into());
                }
                let bytes = data
                    .into_iter()
                    .flat_map(f32::to_le_bytes)
                    .collect::<Vec<_>>();
                zip.write_all(&bytes)?;
            }
            Kind::Double => {
                header.extend_from_slice(b"ctorch\nDoubleStorage\n");
                for v in Vec::<f64>::try_from(x.view([-1]))? {
                    if !v.is_finite() {
                        return Err("nonfinite model parameter".into());
                    }
                    zip.write_all(&v.to_le_bytes())?;
                }
            }
            Kind::Int64 => {
                header.extend_from_slice(b"ctorch\nLongStorage\n");
                for v in Vec::<i64>::try_from(x.view([-1]))? {
                    zip.write_all(&v.to_le_bytes())?;
                }
            }
            _ => return Err("unsupported tensor storage type".into()),
        }
        text(&mut header, &key)?;
        text(&mut header, "cpu")?;
        integer(&mut header, x.numel() as i64)?;
        header.extend_from_slice(b"tQ");
        integer(&mut header, 0)?;
        shape(&mut header, &x.size())?;
        shape(&mut header, &x.stride())?;
        header.extend_from_slice(b"\x89ccollections\nOrderedDict\n)RtR");
    }
    if kind.is_some() {
        header.push(b'u');
    }
    if let Some(epoch) = epoch {
        text(&mut header, "epoch")?;
        integer(&mut header, epoch.try_into()?)?;
    }
    header.extend_from_slice(b"u.");
    for (key, data) in [
        ("data.pkl", header.as_slice()),
        ("version", b"3\n"),
        ("byteorder", b"little"),
    ] {
        zip.start_file(format!("archive/{key}"), opts)?;
        zip.write_all(data)?;
    }
    zip.finish()?;
    Ok(())
}

#[test]
fn round_trip_tensor_storage() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("state.pt");
    let data = Tensor::arange(6, (Kind::Float, Device::Cpu))
        .view([3, 2])
        .transpose(0, 1);
    let vars = BTreeMap::from([
        ("layer.0.weight".to_owned(), data.shallow_clone()),
        ("mean".to_owned(), Tensor::from_slice(&[1.0_f64 / 3.])),
        (
            "layer.1.num_batches_tracked".to_owned(),
            Tensor::from(15_i64),
        ),
    ]);
    save(&path, vars)?;
    let loaded: BTreeMap<_, _> = Tensor::loadz_multi(&path)?.into_iter().collect();
    assert_eq!(loaded.len(), 3);
    assert_eq!(loaded["mean"].double_value(&[0]), 1.0 / 3.);
    assert!(loaded["layer.0.weight"].equal(&data));
    assert_eq!(loaded["layer.1.num_batches_tracked"].int64_value(&[]), 15);
    Ok(())
}

mod ordered;
pub use ordered::load;
pub(crate) use ordered::{load_ball, load_refiner, load_state};
