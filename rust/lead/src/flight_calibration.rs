//! Historical virtual-range transfer. The course engine always sees only
//! launch and settings, with dates held out in their entirety during fitting.
use crate::{
    impact::{evaluation, fit_reference, kernel},
    launch::{self, Shot, INITIAL, RADIUS},
    npz::{Reader, Writer},
    spin_evidence::Session,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

pub mod chronology;
pub mod portrait;
pub(crate) mod report;
pub use report::run;
#[cfg(test)]
mod tests;
type Result<T> = std::result::Result<T, String>;
type Pair = [f64; 2];
type Landing = [f64; 3];
type Predictions = BTreeMap<&'static str, Vec<Landing>>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Run the same JS integrator used by the course. Each row has either two
/// percentage scales or five coefficients. A no-read stays in the batch.
pub fn engine<const N: usize>(shots: &[Shot], settings: &[[f64; N]]) -> Result<Vec<Landing>> {
    engine_at(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .as_path(),
        shots,
        settings,
    )
}
fn engine_at<const N: usize>(
    root: &Path,
    shots: &[Shot],
    settings: &[[f64; N]],
) -> Result<Vec<Landing>> {
    if !matches!(N, 2 | 5) || settings.len() != shots.len() {
        return Err("expected one air setting per launch".into());
    }
    let rows: Vec<_> = shots
        .iter()
        .zip(settings)
        .map(|(a, b)| {
            let row: Vec<_> = a.iter().chain(b).copied().collect();
            row.iter().all(|x| x.is_finite()).then_some(row)
        })
        .collect();
    let mut child = Command::new("node")
        .arg(root.join("course/engine/calibration-batch.js"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let send = serde_json::to_writer(child.stdin.take().ok_or("no course input")?, &rows);
    let output = child.wait_with_output().map_err(err)?;
    send.map_err(err)?;
    if !output.status.success() {
        return Err("course calibration engine failed".into());
    }
    let results: Vec<Option<Landing>> = serde_json::from_slice(&output.stdout).map_err(err)?;
    if results.len() != shots.len() {
        return Err("missing course predictions".into());
    }
    Ok(results
        .into_iter()
        .map(|r| r.unwrap_or([f64::NAN; 3]))
        .collect())
}

fn basis([mph, _, _, rpm, _]: Shot) -> [f64; 4] {
    let u = ((mph - 50.) / 100.).clamp(0., 1.);
    let v = (RADIUS * (std::f64::consts::PI / 30.) * rpm / (mph * 0.44704).max(1e-8) / 0.6)
        .clamp(0., 1.);
    [(1. - u) * (1. - v), (1. - u) * v, u * (1. - v), u * v]
}
pub fn cartesian([carry, side]: Pair) -> Result<Pair> {
    if carry <= 0. || side.abs() > carry {
        return Err("invalid first landing".into());
    }
    Ok([(carry * carry - side * side).sqrt(), side])
}

fn apply(weights: &[f64], pars: &[Pair]) -> Pair {
    std::array::from_fn(|j| weights.iter().zip(pars).map(|(w, p)| w * p[j]).sum())
}

// Solve the small box-constrained least-squares subproblem. Pin the first
// blocking face along the step, then free any face violating stationarity.
fn bounded(a: &[Vec<f64>], b: &[f64], mut x: Vec<f64>) -> Result<Vec<f64>> {
    let n = x.len();
    let mut fixed = vec![false; n];
    for _ in 0..128 {
        let free: Vec<_> = (0..n).filter(|&i| !fixed[i]).collect();
        if !free.is_empty() {
            let matrix = free
                .iter()
                .map(|&i| free.iter().map(|&j| a[i][j]).collect())
                .collect();
            let mut rhs: Vec<_> = free
                .iter()
                .map(|&i| {
                    [b[i]
                        - (0..n)
                            .filter(|&j| fixed[j])
                            .map(|j| a[i][j] * x[j])
                            .sum::<f64>()]
                })
                .collect();
            kernel::solve(matrix, &mut rhs)?;
            let mut alpha = 1.;
            let mut blocking = None;
            for (&j, &[v]) in free.iter().zip(&rhs) {
                if !(75.0..=125.).contains(&v) {
                    let end = v.clamp(75., 125.);
                    let step = (end - x[j]) / (v - x[j]);
                    if step <= alpha {
                        alpha = step;
                        blocking = Some((j, end));
                    }
                }
            }
            for (&j, &[v]) in free.iter().zip(&rhs) {
                x[j] = (x[j] + alpha * (v - x[j])).clamp(75., 125.);
            }
            if let Some((j, end)) = blocking {
                x[j] = end;
                fixed[j] = true;
                continue;
            }
        }
        let wrong = (0..n)
            .filter(|&i| fixed[i])
            .map(|i| {
                let g = a[i].iter().zip(&x).map(|(c, v)| c * v).sum::<f64>() - b[i];
                (i, if x[i] == 75. { -g } else { g })
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, v)) = wrong.filter(|(_, v)| *v > 1e-9) {
            debug_assert!(v > 0.);
            fixed[i] = false;
        } else {
            return Ok(x);
        }
    }
    Err("bounded air fit did not converge".into())
}

fn fit(x: &[Shot], landing: &[Pair], adaptive: bool) -> Result<Vec<Pair>> {
    if x.len() < 20
        || x.len() != landing.len()
        || x.iter()
            .flatten()
            .chain(landing.iter().flatten())
            .any(|v| !v.is_finite())
    {
        return Err("need at least 20 finite training pairs".into());
    }
    let targets = landing
        .iter()
        .copied()
        .map(cartesian)
        .collect::<Result<Vec<_>>>()?;
    let weights: Vec<_> = x
        .iter()
        .map(|&s| {
            if adaptive {
                basis(s).to_vec()
            } else {
                vec![1.]
            }
        })
        .collect();
    let mut p = vec![[100.; 2]; if adaptive { 4 } else { 1 }];
    let n = p.len() * 2;
    let shots = x.repeat(3);
    const H: f64 = 0.25;
    for _ in 0..6 {
        let scales: Vec<_> = weights.iter().map(|w| apply(w, &p)).collect();
        let mut grid = scales.clone();
        grid.extend(scales.iter().map(|&[d, l]| [d + H, l]));
        grid.extend(scales.iter().map(|&[d, l]| [d, l + H]));
        let outputs = engine(&shots, &grid)?;
        if !outputs.iter().flatten().all(|x| x.is_finite()) {
            return Err("unsupported calibration flight".into());
        }
        let mut a = vec![vec![0.; n]; n];
        let mut b = vec![0.; n];
        for (i, (&goal, w)) in targets.iter().zip(&weights).enumerate() {
            let [_, forward, right] = outputs[i];
            let residual = [forward - goal[0], right - goal[1]];
            let alpha = (8. / residual[0].hypot(residual[1]).max(8.)).sqrt();
            for (axis, r) in residual.into_iter().enumerate() {
                let derivative =
                    [1, 2].map(|k| (outputs[i + k * x.len()][axis + 1] - outputs[i][axis + 1]) / H);
                let jac: Vec<_> = w
                    .iter()
                    .flat_map(|weight| derivative.map(|g| g * weight * alpha))
                    .collect();
                let rhs = jac
                    .iter()
                    .zip(p.as_flattened())
                    .map(|(a, b)| a * b)
                    .sum::<f64>()
                    - r * alpha;
                for (j, &v) in jac.iter().enumerate() {
                    b[j] += v * rhs;
                    for (cell, &u) in a[j].iter_mut().zip(&jac) {
                        *cell += u * v;
                    }
                }
            }
        }
        // One yard of residual per ten percentage points away from defaults.
        if adaptive {
            for i in 0..n {
                a[i][i] += 0.01;
                b[i] += 1.;
            }
        }
        let next = bounded(&a, &b, p.as_flattened().to_vec())?;
        let change = next
            .iter()
            .zip(p.as_flattened())
            .map(|(x, y)| (x - y).powi(2))
            .sum::<f64>()
            .sqrt();
        p.as_flattened_mut().copy_from_slice(&next);
        if change < 0.01 {
            break;
        }
    }
    for v in p.as_flattened_mut() {
        *v = (*v * 1000.).round_ties_even() / 1000.;
    }
    Ok(p)
}

#[derive(Serialize)]
struct Settings {
    constant: Vec<Pair>,
    adaptive: Vec<Pair>,
    older_landing: Shot,
    older_refit: Shot,
}
impl Settings {
    fn fit(x: &[Shot], y: &[Shot]) -> Result<Self> {
        let goals: Vec<_> = y.iter().map(|v| [v[0], v[1]]).collect();
        Ok(Self {
            constant: fit(x, &goals, false)?,
            adaptive: fit(x, &goals, true)?,
            older_landing: fit_reference::fit(x, y, true)?,
            older_refit: fit_reference::fit(x, y, false)?,
        })
    }
    fn predict(&self, x: &[Shot]) -> Result<Predictions> {
        let mut models = BTreeMap::new();
        let mut settings = vec![[100.; 2]; x.len()];
        settings.extend(vec![self.constant[0]; x.len()]);
        settings.extend(x.iter().map(|&s| apply(&basis(s), &self.adaptive)));
        let rows = engine(&x.repeat(3), &settings)?;
        for (i, k) in ["default", "constant", "adaptive"].into_iter().enumerate() {
            models.insert(k, rows[i * x.len()..(i + 1) * x.len()].to_vec());
        }
        for (name, coeff) in [
            ("older_default", INITIAL),
            ("older_landing", self.older_landing),
            ("older_refit", self.older_refit),
        ] {
            models.insert(name, legacy(x, coeff)?);
        }
        models.insert("shared_refit", engine(x, &vec![self.older_refit; x.len()])?);
        Ok(models)
    }
}
fn legacy(x: &[Shot], coeff: Shot) -> Result<Vec<Landing>> {
    x.iter()
        .map(|&s| {
            if !launch::valid_launch(s) || s[0] < 1. {
                return Ok([f64::NAN; 3]);
            }
            let p = launch::simulate(s, launch::Air::Regulation(coeff), 0.01, 0., None)?;
            Ok([p.landing[0], p.forward, p.landing[1]])
        })
        .collect()
}
