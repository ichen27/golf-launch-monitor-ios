//! Preserve the signed decimal representation of historical exports, including
//! 1 vs 1.0, negative zero, and two-digit negative exponents.
use super::*;
use sha2::{Digest, Sha256};

pub(crate) fn decimal(x: f64) -> String {
    let mut buf = ryu::Buffer::new();
    let raw = buf.format_finite(x.abs());
    let (mantissa, extra) = raw
        .split_once('e')
        .map_or((raw, 0), |(a, b)| (a, b.parse::<i32>().unwrap()));
    let point = mantissa.find('.').unwrap_or(mantissa.len()) as i32;
    let all = mantissa.replace('.', "");
    let stripped = all.trim_start_matches('0');
    let exp = point + extra - (all.len() - stripped.len()) as i32 - 1;
    let digits = stripped.trim_end_matches('0');
    let sign = if x.is_sign_negative() { "-" } else { "" };
    if digits.is_empty() {
        format!("{sign}0.0")
    } else if !(-4..16).contains(&exp) {
        let fraction = if digits.len() == 1 {
            String::new()
        } else {
            format!(".{}", &digits[1..])
        };
        format!("{sign}{}{fraction}e{exp:+03}", &digits[..1])
    } else if exp < 0 {
        format!("{sign}0.{}{digits}", "0".repeat((-exp - 1) as usize))
    } else {
        let n = (exp + 1) as usize;
        if n >= digits.len() {
            format!("{sign}{digits}{}.0", "0".repeat(n - digits.len()))
        } else {
            format!("{sign}{}.{}", &digits[..n], &digits[n..])
        }
    }
}

fn canonical(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            out.push('{');
            let mut keys = m.keys().collect::<Vec<_>>();
            keys.sort_unstable();
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap());
                out.push(':');
                canonical(&m[key], out);
            }
            out.push('}');
        }
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonical(x, out);
            }
            out.push(']');
        }
        Value::Number(n) if n.is_f64() => out.push_str(&decimal(n.as_f64().unwrap())),
        _ => out.push_str(&v.to_string()),
    }
}
pub fn fingerprint(v: &Value) -> String {
    let mut text = String::new();
    canonical(v, &mut text);
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn vector(v: &Value, n: usize) -> bool {
    v.as_array().is_some_and(|a| {
        a.len() == n
            && a.iter()
                .all(|x| x.as_f64().is_some_and(|y| y.abs() <= 100.))
    })
}

pub fn shared(v: &Value) -> Result<()> {
    if !data::keys(v, &["version", "modelID", "delivery", "correction"]) {
        return Err("expected only model ID, version and two networks".into());
    }
    let n = match v["version"].as_u64() {
        Some(1) => 57,
        Some(2) => 67,
        _ => return Err("expected a v1 or v2 shared impact export".into()),
    };
    for (key, shape) in [
        ("delivery", [n, 64, 48, 7]),
        ("correction", [n + 12, 64, 48, 2]),
    ] {
        network(key, &v[key], shape)?;
    }
    if v["modelID"] != fingerprint(&json!({"delivery":v["delivery"],"correction":v["correction"]}))
    {
        return Err("shared impact weights do not match model ID".into());
    }
    Ok(())
}

pub(crate) fn network(key: &str, model: &Value, shape: [usize; 4]) -> Result<()> {
    let layers = model
        .as_array()
        .filter(|a| a.len() == 3)
        .ok_or("expected three shared layers")?;
    for (layer, width) in layers.iter().zip(shape.windows(2)) {
        let (input, output) = (width[0], width[1]);
        if !data::keys(layer, &["bias", "weights"])
            || !vector(&layer["bias"], output)
            || !layer["weights"]
                .as_array()
                .is_some_and(|a| a.len() == output && a.iter().all(|x| vector(x, input)))
        {
            return Err(format!("invalid {key} layer {input} to {output}").into());
        }
    }
    Ok(())
}

pub fn iron(v: &Value) -> Result<()> {
    if !data::keys(v, &["version", "modelID", "samples"]) || v["version"].as_u64() != Some(1) {
        return Err("expected v1 seven-iron calibration".into());
    }
    let samples = v["samples"]
        .as_array()
        .filter(|a| (12..=2048).contains(&a.len()))
        .ok_or("invalid calibration sample count")?;
    let bounds = [
        (-80., 80.),
        (-50., 50.),
        (-30., 30.),
        (0., 90.),
        (-10., 80.),
    ];
    for sample in samples {
        let a = sample
            .as_array()
            .filter(|a| a.len() == 7)
            .ok_or("invalid calibration row width")?;
        if !a
            .iter()
            .zip(bounds)
            .all(|(x, (lo, hi))| x.as_f64().is_some_and(|y| (lo..=hi).contains(&y)))
            || !a[5].is_null() && !a[5].as_f64().is_some_and(|y| y > 1. / 1.65 && y < 1.25)
            || !a[6].is_null() && !a[6].as_f64().is_some_and(|y| y > 0. && y < 14.)
        {
            return Err("invalid seven-iron calibration row".into());
        }
    }
    if v["modelID"] != fingerprint(&json!({"version":1,"samples":samples})) {
        return Err("seven-iron calibration does not match model ID".into());
    }
    Ok(())
}

pub fn export(input: &Path, output: &Path) -> Result<()> {
    let report = data::load(input)?;
    let bounds = [(0.12, 0.38), (0., 0.55), (0., 0.35), (0.4, 3.), (0.25, 10.)];
    let v = &report["session"]["settings"]["older_refit"];
    if !v.as_array().is_some_and(|a| {
        a.len() == 5
            && a.iter()
                .zip(bounds)
                .all(|(x, (lo, hi))| x.as_f64().is_some_and(|v| (lo..=hi).contains(&v)))
    }) {
        return Err("expected five bounded aerodynamic coefficients".into());
    }
    data::write_new(
        output,
        &json!({"kind":"primary-flight-v1","coefficients":v}),
    )
}
