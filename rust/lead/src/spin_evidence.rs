//! Frozen offline spin comparisons and joins for the archived camera study.
//! Keep all measured club and spin fields separate from phone inference.
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::Path,
    process::{Command, Stdio},
};

pub(crate) mod boost;
pub mod burst;
pub mod contact;
pub mod contrast;
pub mod delivery;
pub mod dual;
mod metrics;
mod model;
mod pilot;
pub mod replay;
mod session;
pub mod simulation;
mod study;
#[cfg(test)]
mod tests;
pub mod transfer;

type Result<T> = std::result::Result<T, String>;
pub type Pair = [f64; 2];
/// Speed, elevation, direction, club speed, attack, path, local loft, face,
/// toe-positive side and height. Speeds in mph, angles in degrees, strike in mm.
pub type Inputs = [f64; 10];
pub type Predictions = BTreeMap<String, Vec<Pair>>;

pub use metrics::{attribute_inputs, errors, landing_scores, paired, score};
pub use model::{blend, eight_inputs, estimate, features, Subset};
pub use pilot::{pilot, Data};
pub use session::{run_session, Session};
pub use study::{date_holdout, evaluate, Study};

/// Match the course engine's still-air defaults and first contact. Only the
/// five launch values cross the boundary into the shared JS simulator.
pub fn spin_flights(launch: &[[f64; 3]], predictions: &Predictions) -> Result<Predictions> {
    let n = launch.len();
    let mut inputs = Vec::new();
    for spin in predictions.values() {
        if spin.len() != n {
            return Err("launch and spin lengths differ".into());
        }
        for (&[s, e, d], &[rpm, axis]) in launch.iter().zip(spin) {
            let row = [s, e, d, rpm, axis];
            inputs.push(row.iter().all(|v| v.is_finite()).then_some(row));
        }
    }
    if inputs.is_empty() {
        return Ok(predictions.clone());
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../course/engine/spin-flight.js");
    let mut child = Command::new("node")
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start spin flight solver: {e}"))?;
    let input = serde_json::to_writer(child.stdin.take().ok_or("missing solver input")?, &inputs);
    let result = child.wait_with_output().map_err(|e| e.to_string())?;
    input.map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err("spin flight solver failed".into());
    }
    let rows: Vec<Option<Pair>> =
        serde_json::from_slice(&result.stdout).map_err(|e| e.to_string())?;
    if rows.len() != inputs.len() {
        return Err("incomplete flight batch".into());
    }
    Ok(predictions
        .keys()
        .cloned()
        .zip(
            rows.chunks_exact(n)
                .map(|batch| batch.iter().map(|p| p.unwrap_or([f64::NAN; 2])).collect()),
        )
        .collect())
}
