//! Original checkpoints put nested ordered state dictionaries before the
//! normalizer and baseline. Recognize those two fixed *schemas*, then read
//! only the numeric ZIP payloads. The tensor values are not in the header.
use super::*;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Read};
use zip::ZipArchive;

type Values = BTreeMap<String, Tensor>;
const CLUB: &str = "a59a946ac7052ea33d8e046588730bcddaabb1d140f52e49758a02bcbbcf27ff";
const SPIN: &str = "78e8349a1aacec76f9603d990b95ac680ad09387eb4245730435905081b76a7b";
fn keys(club: bool) -> Vec<String> {
    let mut keys = vec![];
    if club {
        for k in [0, 3, 6, 9] {
            keys.push(format!("net.{k}.weight"));
            for name in [
                "weight",
                "bias",
                "running_mean",
                "running_var",
                "num_batches_tracked",
            ] {
                keys.push(format!("net.{}.{name}", k + 1));
            }
        }
        keys.extend(["net.12.weight", "net.12.bias"].map(String::from));
    }
    for i in [0, 2, 4] {
        let group = if club { "reg" } else { "rank" };
        keys.extend(["weight", "bias"].map(|name| format!("{group}.{i}.{name}")));
    }
    keys.extend(["mean", "scale", "baseline"].map(String::from));
    keys
}
fn read(path: &Path, club: bool) -> Result<Values> {
    let mut zip = ZipArchive::new(fs::File::open(path)?)?;
    let prefix = {
        let mut entries = zip.file_names().filter_map(|s| s.strip_suffix("/data.pkl"));
        let prefix = entries
            .next()
            .ok_or("missing motion archive metadata")?
            .to_owned();
        if entries.next().is_some() {
            return Err("ambiguous motion archive metadata".into());
        }
        prefix
    };
    let mut header = vec![];
    zip.by_name(&format!("{prefix}/data.pkl"))?
        .take(1 << 20)
        .read_to_end(&mut header)?;
    if header.starts_with(b"\x80\x02}(") && header.windows(14).any(|v| v == b"motion.version") {
        let mut state: Values = Tensor::loadz_multi_with_device(path, Device::Cpu)?
            .into_iter()
            .collect();
        let version = state
            .remove("motion.version")
            .ok_or("missing motion version")?
            .int64_value(&[]);
        if version != if club { 1 } else { 2 } {
            return Err("incorrect motion model".into());
        }
        return Ok(state);
    }
    if format!("{:x}", Sha256::digest(&header)) != if club { CLUB } else { SPIN } {
        return Err("unsupported nested motion checkpoint layout".into());
    }
    let mut state = Values::new();
    for (i, k) in keys(club).into_iter().enumerate() {
        let mut blob = zip.by_name(&format!("{prefix}/data/{i}"))?;
        if blob.size() > 1 << 20 {
            return Err("oversize motion tensor".into());
        }
        let mut bytes = Vec::new();
        blob.read_to_end(&mut bytes)?;
        if k.ends_with("num_batches_tracked") {
            if bytes.len() != 8 {
                return Err("invalid batch counter".into());
            }
            continue;
        }
        let tensor = if k.contains('.') {
            let (data, tail) = bytes.as_chunks::<4>();
            if !tail.is_empty() {
                return Err("invalid parameter length".into());
            }
            Tensor::from_slice(
                &data
                    .iter()
                    .map(|&v| f32::from_le_bytes(v))
                    .collect::<Vec<_>>(),
            )
        } else {
            let (data, tail) = bytes.as_chunks::<8>();
            if !tail.is_empty() {
                return Err("invalid standardizer length".into());
            }
            Tensor::from_slice(
                &data
                    .iter()
                    .map(|&v| f64::from_le_bytes(v))
                    .collect::<Vec<_>>(),
            )
        };
        state.insert(k, tensor);
    }
    Ok(state)
}

pub(super) fn save<const N: usize, const D: usize>(
    path: &Path,
    store: &nn::VarStore,
    stats: &Stats<N, D>,
) -> Result<()> {
    let mut state: Values = store.variables().into_iter().collect();
    state.insert(
        "motion.version".into(),
        Tensor::from(if D == 3 { 1_i64 } else { 2 }),
    );
    for (key, row) in [
        ("mean", &stats.mean[..]),
        ("scale", &stats.scale[..]),
        ("baseline", &stats.baseline[..]),
    ] {
        state.insert(key.into(), Tensor::from_slice(row));
    }
    crate::weights::save(path, state)
}
pub(super) fn load<const N: usize, const D: usize>(
    path: &Path,
    store: &nn::VarStore,
) -> Result<Stats<N, D>> {
    let _guard = tch::no_grad_guard();
    let mut state = read(path, D == 3)?;
    for (key, mut dst) in store.variables() {
        let src = state
            .remove(&key)
            .ok_or_else(|| format!("missing tensor {key}"))?;
        if src.numel() != dst.numel()
            || src.kind() != dst.kind()
            || src.isfinite().all().int64_value(&[]) == 0
        {
            return Err(format!("invalid motion parameter {key}").into());
        }
        dst.f_copy_(&src.view(dst.size().as_slice()))?;
    }
    let mut field = |key: &str| -> Result<Vec<f64>> {
        let v = state.remove(key).ok_or("missing normalization field")?;
        if v.kind() != Kind::Double || v.isfinite().all().int64_value(&[]) == 0 {
            return Err("invalid motion statistics".into());
        }
        Ok(Vec::<f64>::try_from(v)?)
    };
    let stats = Stats {
        mean: field("mean")?.try_into().map_err(|_| "invalid mean")?,
        scale: field("scale")?.try_into().map_err(|_| "invalid scale")?,
        baseline: field("baseline")?
            .try_into()
            .map_err(|_| "invalid baseline")?,
    };
    if !state.is_empty() || stats.scale.iter().any(|&x| x <= 0.) {
        return Err("unexpected motion checkpoint data".into());
    }
    Ok(stats)
}
