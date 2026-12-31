//! Historical upright approach windows and archived delivery models.
//! The detector sees only the calibrated setup and five pre-contact frames.
use super::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, BufReader},
};
pub mod score;
pub type Rows = BTreeMap<String, Value>;
pub const DELIVERY: [&str; 7] = [
    "clubSpeed",
    "dynamicLoft",
    "path",
    "face",
    "attack",
    "side",
    "height",
];
pub fn rows(path: &Path) -> Result<Rows> {
    let mut out = Rows::new();
    for line in BufReader::new(fs::File::open(path).map_err(error)?).lines() {
        let row: Value = serde_json::from_str(&line.map_err(error)?).map_err(error)?;
        let key = text(&row["id"])?;
        if key.is_empty() || out.insert(key.to_owned(), row).is_some() {
            return Err("duplicate prediction or missing ID".into());
        }
    }
    if out.is_empty() {
        return Err("missing trace rows".into());
    }
    Ok(out)
}
fn keys(folder: &Path, extension: &str) -> Result<BTreeSet<String>> {
    let mut result = BTreeSet::new();
    for entry in fs::read_dir(folder).map_err(error)? {
        let f = entry.map_err(error)?.path();
        if f.extension().is_some_and(|e| e == extension) {
            let stem = f
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or("invalid input identifier")?;
            result.insert(stem.to_string());
        }
    }
    Ok(result)
}
fn miss(row: &Value) -> Result<bool> {
    row["miss"]
        .as_bool()
        .ok_or_else(|| "missing whiff label".to_string())
}
fn trace_points(trace: &Value) -> Result<[P; 5]> {
    let mut out = [P::ZERO; 5];
    let values = list(&trace["points"])?;
    if values.len() != 5 {
        return Err("expected five pre-contact positions".into());
    }
    for (p, v) in out.iter_mut().zip(values) {
        *p = P::new(number(&v["x"])?, number(&v["y"])?);
    }
    Ok(out)
}
fn centers(row: &Value, missing: P) -> Result<[P; 5]> {
    let mut out = [missing; 5];
    let values = list(&row["centers"])?;
    if values.len() != 5 {
        return Err("expected five pre-contact labels".into());
    }
    for (p, v) in out.iter_mut().zip(values) {
        if !v.is_null() {
            *p = point(v)?
        }
    }
    Ok(out)
}
pub mod data;
fn diameter(meta: &Value) -> Result<f64> {
    let dist = vector(&meta["eye"])?.length();
    let focal = number(&meta["focal"])?;
    if dist <= 0. || !dist.is_finite() || focal <= 0. || focal >= 1e5 {
        return Err("invalid camera".into());
    }
    Ok(0.04267 * focal / dist)
}
/// Solve a five-by-three least-squares system with Householder QR. The
/// design uses true frame times to retain the handheld readout correction.
fn quadratic(times: [f64; 5], pts: [P; 5]) -> Result<[P; 3]> {
    let mut a =
        std::array::from_fn::<_, 5, _>(|i| [times[i] * times[i], times[i], 1., pts[i].x, pts[i].y]);
    for k in 0..3 {
        let mut v = a.map(|r| r[k]);
        let norm = v[k..].iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm < 1e-12 {
            return Err("degenerate sample timing".into());
        }
        v[k] += norm.copysign(v[k]);
        let scale = 2. / v[k..].iter().map(|x| x * x).sum::<f64>();
        for j in [0, 1, 2, 3, 4].into_iter().skip(k) {
            let f = scale * (k..5).map(|i| v[i] * a[i][j]).sum::<f64>();
            for i in k..5 {
                a[i][j] -= f * v[i];
            }
        }
    }
    let mut out = [P::ZERO; 3];
    for k in (0..3).rev() {
        let fitted = (k + 1..3).map(|i| out[i] * a[k][i]).sum::<P>();
        out[k] = (P::new(a[k][3], a[k][4]) - fitted) / a[k][k];
    }
    Ok(out)
}
pub mod approach;
pub mod delivery;
pub mod replay;
#[cfg(test)]
mod tests;
