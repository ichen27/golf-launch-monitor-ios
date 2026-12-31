//! Archived detector signatures and flat network exports. Signature checks
//! catch mismatched fixture families, but don't establish Core ML validity.
use super::*;
use std::collections::BTreeSet;

pub(super) const NETWORKS: [&str; 6] = ["ball", "club", "optical", "launch", "spin", "approach"];
pub(super) const DETECTORS: [&str; 3] = ["BallNet.bin", "DenseBall.bin", "PrecisionNet.bin"];
fn span(v: &Value, n: usize) -> Result<&Vec<Value>> {
    v.as_array()
        .filter(|a| a.len() == n)
        .ok_or_else(|| "invalid vector shape".into())
}
fn nonempty(v: &Value) -> Result<&Vec<Value>> {
    v.as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| "expected nonempty array".into())
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| "expected finite value".into())
}
fn integer(v: &Value) -> Result<usize> {
    v.as_u64()
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| "expected unsigned integer".into())
}
pub(super) fn vector(v: &Value, n: usize) -> Result<Vec<f64>> {
    span(v, n)?.iter().map(number).collect()
}
fn scaled(v: &Value, n: usize) -> Result<()> {
    vector(&v["mean"], n)?;
    require(
        vector(&v["scale"], n)?.iter().all(|x| *x > 0.),
        "invalid normalization",
    )
}
pub(super) fn behind(v: &Value) -> Result<()> {
    require(
        data::keys(v, &["crop", "fusion"]),
        "expected crop and fusion heads",
    )?;
    for key in ["crop", "fusion"] {
        let head = &v[key];
        require(
            data::keys(head, &["version", "mean", "scale", "weights", "bias"])
                && head["version"] == 1,
            "invalid Behind video head",
        )?;
        number(&head["bias"])?;
        vector(&head["mean"], 8)?;
        vector(&head["weights"], 8)?;
        require(
            vector(&head["scale"], 8)?.iter().all(|x| *x >= 0.05),
            "invalid Behind video normalization",
        )?;
    }
    Ok(())
}
fn spin(v: &Value) -> Result<()> {
    let lower = vector(&v["lower"], 3)?;
    let upper = vector(&v["upper"], 3)?;
    require(
        lower.iter().zip(&upper).all(|(l, h)| l <= h),
        "invalid launch bounds",
    )?;
    let optical = &v["optical"];
    let mut n = 14;
    scaled(optical, n)?;
    for layer in span(&optical["layers"], 3)? {
        let rows = nonempty(&layer["weights"])?;
        vector(&layer["bias"], rows.len())?;
        for row in rows {
            vector(row, n)?;
        }
        n = rows.len();
    }
    require(n == 1, "expected one optical score")?;
    for tree in span(&v["trees"], 120)? {
        let nodes = nonempty(tree)?;
        for (i, node) in nodes.iter().enumerate() {
            for key in ["threshold", "back", "side"] {
                number(&node[key])?;
            }
            let f = node["feature"]
                .as_i64()
                .ok_or("invalid prior tree feature")?;
            for key in ["left", "right"] {
                let child = node[key].as_i64().ok_or("invalid prior tree child")?;
                require(
                    f == -2
                        || ((0..3).contains(&f) && child > i as i64 && child < nodes.len() as i64),
                    "invalid prior tree node",
                )?;
            }
        }
    }
    Ok(())
}
fn trail(v: &Value) -> Result<()> {
    for key in ["driver", "iron"] {
        let family = &v[key];
        require(
            (0.94..=1.06).contains(&number(&family["speedScale"])?)
                && span(&family["use"], 8)?.iter().all(Value::is_boolean),
            "invalid Trail calibration",
        )?;
        for name in ["motion", "simple"] {
            let fit = &family[name];
            let columns = nonempty(&fit["columns"])?;
            let n = columns.len();
            let mut seen = BTreeSet::new();
            for c in columns {
                let c = integer(c)?;
                require(c < 34 && seen.insert(c), "invalid regression columns")?;
            }
            vector(&fit["center"], n)?;
            require(
                fit["vector"].is_boolean() && vector(&fit["scale"], n)?.iter().all(|x| *x > 0.),
                "invalid regression scale",
            )?;
            vector(&fit["bias"], 8)?;
            for row in span(&fit["weights"], 8)? {
                vector(row, n)?;
            }
        }
    }
    Ok(())
}
fn strike(v: &Value) -> Result<()> {
    vector(&v["scaleWeights"], 6)?;
    for weights in v["clubWeights"]
        .as_object()
        .ok_or("invalid club weights")?
        .values()
    {
        vector(weights, 15)?;
    }
    for branch in nonempty(&v["branches"])? {
        let count = integer(&branch["count"])?;
        require(matches!(count, 9 | 14 | 17 | 19), "invalid strike branch")?;
        vector(&branch["rpm"], count)?;
        vector(&branch["axis"], count)?;
    }
    Ok(())
}
fn network(name: &str, v: &Value) -> Result<()> {
    let (inputs, side, outputs): (&[usize], usize, &[usize]) = match name {
        "ball" => (&[784], 28, &[4]),
        "club" => (&[3072], 32, &[7]),
        "optical" => (&[13], 0, &[1]),
        "launch" => (&[8], 0, &[1]),
        "spin" => {
            require(
                matches!(v["encoding"].as_str(), Some("direct" | "vector")),
                "invalid spin encoding",
            )?;
            (&[19], 0, &[2])
        }
        "approach" => {
            require(
                matches!(v["encoding"].as_str(), Some("standard" | "extended")),
                "invalid approach policy",
            )?;
            (&[20, 28], 0, &[2, 6])
        }
        _ => return Err("unexpected network".into()),
    };
    let (mut size, mut side, outputs_count) =
        (integer(&v["inputs"])?, side, integer(&v["outputs"])?);
    let layers = nonempty(&v["layers"])?;
    require(
        integer(&v["side"])? == side
            && inputs.contains(&size)
            && outputs.contains(&outputs_count)
            && layers.len() <= 32,
        "incompatible network shape",
    )?;
    for layer in layers {
        match layer["op"].as_str() {
            Some("relu" | "tanh" | "sigmoid") => continue,
            Some("max" | "avg") => {
                require(side >= 2, "invalid pool")?;
                size = size / (side * side) * (side / 2).pow(2);
                side /= 2;
                continue;
            }
            Some("conv") => {
                let k = integer(&layer["kernel"])?;
                let pad = integer(&layer["pad"])?;
                let step = integer(&layer["stride"])?;
                require(
                    side > 0
                        && matches!(k, 1 | 3 | 5)
                        && matches!(step, 1 | 2)
                        && (pad == 0 || pad == k / 2)
                        && side + 2 * pad >= k,
                    "invalid convolution",
                )?;
                size = size / (side * side) * k * k;
                side = (side + 2 * pad - k) / step + 1;
                require(size * side * side <= 4_194_304, "oversized convolution")?;
            }
            Some("dense") => side = 0,
            _ => return Err("unknown operator".into()),
        }
        let count = nonempty(&layer["bias"])?.len();
        vector(&layer["bias"], count)?;
        let weights = span(
            &layer["weights"],
            size.checked_mul(count).ok_or("oversized layer")?,
        )?;
        require(
            weights.iter().all(|x| number(x).is_ok()),
            "invalid layer weights",
        )?;
        size = count * (side * side).max(1);
        require(size <= 1_048_576, "oversized layer")?;
    }
    require(size == outputs_count, "invalid output size")
}
pub(super) fn signature(name: &str) -> Option<(&'static [u8], &'static [u8])> {
    match name {
        "BallNet.bin" => Some((b"patch", b"\x01\x03\x20\x20")),
        "DenseBall.bin" => Some((b"pair", b"\x01\x06\x8e\x02\xe0\x03")),
        "PrecisionNet.bin" => Some((b"pair", b"\x01\x06\x20\x20")),
        "Delivery.bin" => Some((b"track", b"\x01\x0c\x09")),
        _ => None,
    }
}
pub(super) fn check(name: &str, bytes: &[u8]) -> Result<()> {
    if let Some((input, shape)) = signature(name) {
        let output: &[u8] = if name == "Delivery.bin" {
            b"delivery"
        } else {
            b"result"
        };
        let header = &bytes[..bytes.len().min(8192)];
        return require(
            header.first() == Some(&8)
                && [input, output, shape]
                    .iter()
                    .all(|key| contains(header, key)),
            "expected the exported Core ML input and output signature",
        );
    }
    match name {
        "BehindVideo.json" => require(bytes.len() <= 8192, "oversized Behind video export")?,
        "IronCalibration.json" | "TrailFit.json" => {
            require(bytes.len() <= 512000, "oversized calibration")?
        }
        "SharedImpact.json" => require(bytes.len() <= 1_000_000, "oversized shared export")?,
        _ => require(bytes.len() < 32_000_000, "oversized network")?,
    }
    let v = data::decode(bytes)?;
    match name {
        "IronCalibration.json" => return schema::iron(&v),
        "SharedImpact.json" => return schema::shared(&v),
        "BehindVideo.json" => return behind(&v),
        _ => (),
    }
    require(
        v["version"].as_u64() == Some(if name == "TrailFit.json" { 2 } else { 1 }),
        "unsupported model version",
    )?;
    match name {
        "SpinModels.json" => spin(&v),
        "TrailFit.json" => trail(&v),
        "StrikeFit.json" => strike(&v),
        _ => network(
            name.strip_suffix(".json").ok_or("invalid model filename")?,
            &v,
        ),
    }
}
