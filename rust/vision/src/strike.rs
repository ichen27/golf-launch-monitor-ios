//! Historical front-side Strike experiments. The 58° camera and synthetic
//! delivery distributions are separate from the released horizontal capture.
use crate::Result;
use serde_json::{json, Value};
pub mod approach;
pub mod ball;
pub mod benchmark;
pub mod club;
pub mod comparison;
pub mod delivery;
pub mod network;
pub mod optical;
pub mod scene;
pub mod spin_trial;
pub const PANELS: [&str; 4] = ["core", "stress", "foam", "whiff"];
pub const METRICS: [&str; 13] = [
    "speed_mps",
    "elevation_deg",
    "azimuth_deg",
    "club_mps",
    "path_deg",
    "face_deg",
    "lateral_mm",
    "spin_rpm",
    "axis_deg",
    "optical_rpm",
    "optical_axis",
    "carry_yd",
    "side_yd",
];
pub fn base(split: &str) -> Result<u32> {
    Ok(match split {
        "train" => 30_100_000,
        "dev" => 30_200_000,
        "test" => 30_300_000,
        "confirm" => 30_400_000,
        "approach" => 30_500_000,
        "replication" => 30_700_000,
        _ => return Err("unknown Strike split".into()),
    })
}
pub fn angle_error(deg: f64) -> f64 {
    ((deg + 180.).rem_euclid(360.) - 180.).abs()
}
fn number(v: &Value, k: &str) -> Result<f64> {
    v[k].as_f64()
        .ok_or_else(|| format!("missing numeric field {k}").into())
}
fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .ok_or_else(|| format!("missing text field {k}").into())
}

use std::{collections::BTreeMap, fs, path::Path};
fn read(path: &Path) -> Result<Vec<Value>> {
    fs::read_to_string(path)?
        .lines()
        .map(|s| Ok(serde_json::from_str(s)?))
        .collect()
}
fn number_or(v: &Value, k: &str, default: f64) -> f64 {
    v[k].as_f64().unwrap_or(default)
}
fn series(v: &Value, k: &str) -> Result<Vec<f64>> {
    Ok(serde_json::from_value(v[k].clone())?)
}
fn flag(v: bool) -> f64 {
    if v {
        1.
    } else {
        0.
    }
}
fn seed(row: &Value) -> Result<u32> {
    Ok(u32::try_from(
        row["ref"]["seed"].as_u64().ok_or("missing seed")?,
    )?)
}
fn start(split: &str, panel: &str) -> Result<u32> {
    Ok(base(split)?
        + 10000
            * PANELS
                .iter()
                .position(|&p| p == panel)
                .ok_or("unknown panel")? as u32)
}
fn check_split(split: &str) -> Result<()> {
    if !matches!(split, "train" | "dev") {
        return Err("expected train or dev only".into());
    }
    Ok(())
}
fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}
fn quantile(v: &[f64], f: f64) -> f64 {
    let mut q = v.to_vec();
    q.sort_by(f64::total_cmp);
    let x = (q.len() - 1) as f64 * f;
    let i = x.floor() as usize;
    q[i] + (q[x.ceil() as usize] - q[i]) * x.fract()
}
fn round(v: f64, n: usize) -> f64 {
    format!("{v:.n$}").parse().unwrap()
}
fn launch(v: &Value) -> Result<[f64; 5]> {
    Ok([
        number(v, "speed_mps")? / 0.44704,
        number(v, "elevation_deg")?,
        number(v, "azimuth_deg")?,
        number_or(v, "spin_rpm", 0.),
        number_or(v, "axis_deg", 0.),
    ])
}
fn landing(x: [f64; 5]) -> Result<[f64; 2]> {
    let [c, s, ..] =
        lead::launch::simulate(x, lead::launch::Air::default(), 0.01, 0., None)?.landing;
    Ok([c, s])
}
fn ridge(x: &[Vec<f64>], y: &[f64], alpha: f64, intercept: bool) -> Result<Vec<f64>> {
    let n = x.first().ok_or("empty design")?.len();
    if n == 0 || x.len() != y.len() || x.iter().any(|v| v.len() != n) {
        return Err("unexpected design shape".into());
    }
    let mut gram = vec![0.; n * n];
    let mut rhs = vec![0.; n];
    for (row, &target) in x.iter().zip(y) {
        for (j, &v) in row.iter().enumerate() {
            for (i, &u) in row.iter().enumerate() {
                gram[j * n + i] += u * v
            }
            rhs[j] += v * target
        }
    }
    for i in usize::from(intercept)..n {
        gram[i * n + i] += alpha
    }
    let a = tch::Tensor::from_slice(&gram).reshape([n as i64, n as i64]);
    let b = tch::Tensor::from_slice(&rhs);
    Ok(Vec::<f64>::try_from(tch::Tensor::f_linalg_solve(
        &a, &b, true,
    )?)?)
}

#[cfg(test)]
mod archive {
    use super::*;
    fn get(name: &str) -> Result<Value> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/strike")
            .join(format!("{name}.json"));
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    }
    #[test]
    fn archived_image_and_delivery_shapes_match() -> Result<()> {
        let c = get("neural/club-dev")?;
        let b = get("neural/ball-dev")?;
        let n = |model: network::Network| {
            model
                .store
                .trainable_variables()
                .iter()
                .map(tch::Tensor::numel)
                .sum::<usize>()
        };
        for large in [false, true] {
            let key = if large { "large" } else { "small" };
            assert_eq!(
                c["candidates"][key]["parameters"],
                n(network::Network::club(large))
            );
            let key = if large { "deep" } else { "light" };
            assert_eq!(
                b["models"][key]["parameters"],
                n(network::Network::ball(large))
            );
        }
        let a = get("neural/stack-dev")?;
        for (k, d, y) in [("launch", 8, 1), ("spin", 19, 2)] {
            for item in &a[k]["candidates"].as_array().unwrap()[1..] {
                let widths = text(item, "name")?
                    .split('-')
                    .filter_map(|s| s.parse::<i64>().ok())
                    .collect::<Vec<_>>();
                assert_eq!(item["params"], n(network::Network::mlp(d, &widths, y)));
                let (mid, loss) = delivery::rank(item["seeds"].as_array().unwrap())?;
                assert_eq!(item["seed"], item["seeds"][mid]["seed"]);
                assert!((number(item, "mean_score")? - loss).abs() < 1e-8)
            }
        }
        let approach = get("neural/approach-dev")?;
        for candidate in approach["models"].as_array().unwrap() {
            let (mid, loss) = delivery::rank(candidate["runs"].as_array().unwrap())?;
            assert_eq!(candidate["median_seed"], candidate["runs"][mid]["seed"]);
            assert!((number(candidate, "mean")? - loss).abs() < 1e-8)
        }
        Ok(())
    }
    #[test]
    fn archived_panel_denominators() -> Result<()> {
        let first = get("synthetic-results")?;
        for name in ["approach", "calculated-only", "confirmation", "replication"] {
            let v = get(&format!("neural/{name}"))?;
            for p in PANELS {
                let n = if p == "core" { 480 } else { 120 };
                assert_eq!(first["main_58deg_6000"][p]["attempts"], n);
                for k in ["prior", "candidate"] {
                    assert_eq!(v[k][p]["attempts"], n)
                }
            }
        }
        let optical = get("neural/optical-dev")?;
        for v in optical["comparison"].as_object().unwrap().values() {
            let s = &v["overall"];
            assert_eq!(number(s, "reads")? + number(s, "no_read")?, 280.);
        }
        let twins = get("neural/twins")?;
        assert_eq!(twins["all"].as_object().unwrap().len(), 4);
        Ok(())
    }
}
