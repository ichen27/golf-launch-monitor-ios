//! Reproduction of the paired optical and field studies. Refitting is
//! library-only. Original training and prediction commands remain retired.
use super::{point, read, P, RADIUS, V};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    path::Path,
    process::{Command, Stdio},
};

pub mod archive;
pub mod bearings;
pub mod continuous;
pub mod expansion;
pub mod field;
pub mod movie;
pub mod optics;
pub mod recorded;
pub mod report;
pub mod residual;
pub mod response;
pub mod score;
pub mod splits;
pub mod validation;
pub mod velocity;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const DETECTOR: std::ops::Range<u32> = 24_501_000..24_501_240;
pub const CORRECTION: std::ops::Range<u32> = 24_502_000..24_502_240;
pub const DEVELOPMENT: std::ops::Range<u32> = 24_505_000..24_505_060;
pub const ORIGINAL: u32 = 24_504_000;
pub const VIEWS: [&str; 3] = ["behind", "trail", "lead"];
pub const ARMS: [&str; 4] = ["day", "mixed", "auto", "short"];
const LIGHTS: [&str; 4] = ["day", "dim", "dark", "lit"];
const RELEASE: &str = "coupled-7i-1";

pub fn write(path: &Path, value: &Value) -> Result<()> {
    let mut out = io::BufWriter::new(fs::File::create_new(path)?);
    serde_json::to_writer_pretty(&mut out, value)?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}

pub fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn string(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| "expected text".into())
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| "expected finite number".into())
}
fn list(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected array".into())
}

pub fn inventory() -> Vec<Value> {
    let mut rows = Vec::new();
    for (dataset, split, seeds) in [
        ("patch", "train", DETECTOR),
        ("velocity", "train", CORRECTION),
        ("sensor", "dev", DEVELOPMENT),
        ("divot", "dev", ORIGINAL..ORIGINAL + 1),
    ] {
        for seed in seeds {
            let event = if seed == ORIGINAL {
                RELEASE.to_string()
            } else {
                format!("optical-{seed}")
            };
            let variants: &[&str] = match dataset {
                "patch" => &LIGHTS[..3],
                "velocity" => std::slice::from_ref(&LIGHTS[(seed % 3) as usize]),
                "sensor" => &LIGHTS,
                _ => &["original", "day", "dim", "dark"],
            };
            for view in VIEWS {
                for variant in variants {
                    rows.push(json!({"dataset":dataset,"version":"v2","event_id":event,"family_id":event,"seed":seed,
                        "split":split,"modality":"rendered","variant":variant,"view":view}));
                }
            }
        }
    }
    rows
}

fn validate_outputs(requests: &[Value], outputs: &[Value]) -> Result<()> {
    if outputs.len() != requests.len()
        || requests
            .iter()
            .zip(outputs)
            .any(|(a, b)| a.get("id").is_none() || a["id"] != b["id"])
    {
        return Err("missing or reordered solver output".into());
    }
    Ok(())
}

/// AirborneTrack remains the pinned native Swift application control.
/// Drain its output concurrently to avoid blocking on a full pipe.
pub fn geometry(binary: &Path, requests: &[Value]) -> Result<Vec<Value>> {
    let mut payload = Vec::new();
    for r in requests {
        serde_json::to_writer(&mut payload, r)?;
        payload.push(b'\n');
    }
    let mut cmd = Command::new(binary.canonicalize()?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdin = cmd.stdin.take().ok_or("solver input unavailable")?;
    let worker = std::thread::spawn(move || stdin.write_all(&payload));
    let result = cmd.wait_with_output()?;
    let sent = worker.join().map_err(|_| "solver pipe failed")?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).into_owned().into());
    }
    sent?;
    let outputs = std::str::from_utf8(&result.stdout)?
        .lines()
        .map(serde_json::from_str)
        .collect::<serde_json::Result<Vec<_>>>()?;
    validate_outputs(requests, &outputs)?;
    Ok(outputs)
}

pub fn run(args: &[String]) -> Result<()> {
    let [cmd, out] = args else {
        return Err("retired training command. Use flight-study inventory NEW_OUTPUT to reproduce the development split".into());
    };
    if cmd != "inventory" {
        return Err("only the archived inventory is available".into());
    }
    let rows = inventory();
    let audit = splits::check(
        &rows,
        &splits::Options {
            three_views: true,
            ..Default::default()
        },
    )?;
    let path = Path::new(out);
    fs::create_dir(path)?;
    splits::save(&path.join("inventory.jsonl"), &rows)?;
    write(&path.join("split.json"), &audit)
}

#[cfg(test)]
fn compare(a: &Value, b: &Value, path: &str) {
    match b {
        Value::Object(obj) => {
            assert_eq!(a.as_object().unwrap().len(), obj.len(), "{path}");
            for (k, v) in obj {
                compare(&a[k], v, &format!("{path}/{k}"));
            }
        }
        Value::Array(arr) => {
            assert_eq!(a.as_array().unwrap().len(), arr.len(), "{path}");
            for (i, v) in arr.iter().enumerate() {
                compare(&a[i], v, &format!("{path}/{i}"));
            }
        }
        Value::Number(num) => assert!(
            (a.as_f64().unwrap() - num.as_f64().unwrap()).abs() < 1e-8,
            "{path} got {a} expected {b}"
        ),
        _ => assert_eq!(a, b, "{path}"),
    }
}

#[cfg(test)]
mod tests;
