//! Still-air response study. Preserve the reference integrator's coarse
//! training steps and quadratic first-landing interpolation. The live scene
//! renderer uses its own ground crossing, wind and elevation conventions.
use super::{kernel, Launch, MPH, RADIUS, RPM, V3};
use crate::flight::{air_acceleration, air_features as features};
use crate::launch;
pub(super) use crate::launch::{valid_launch, ResultAtGround};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, rc::Rc};

pub type Landing = [f64; 5];
pub(super) type Profile = [f64; 7];
pub(super) type Sample = (Launch, Landing);
const CONTROL: Profile = [0.21, 0.18, 0.10, 1.6, 3., 0., 0.];
const LOW: Profile = [0.08, 0., 0., 0.4, 0.25, 0., 0.];
const HIGH: Profile = [0.38, 1.9, 0.4, 5., 12., 6., 5.75];
const REG: Profile = [0.12, 0.5, 0.15, 1.5, 4., 2., 2.];
const UNITS: Landing = [0.6, 0.4, 1., 0.06, 0.75];
const H: f64 = 1e-5;
const FEATURES: usize = 90;
pub const NAMES: [&str; 6] = [
    "physics",
    "global",
    "rbf_ridge",
    "rbf_robust",
    "rbf_balanced",
    "rbf_dynamic",
];

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Model {
    pub name: String,
    pub profile: Profile,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weights: Vec<Vec<f64>>,
}

pub(super) fn spin_ratio(x: Launch) -> f64 {
    RADIUS / RPM * x[3] / (x[0] * MPH)
}

struct Flight {
    profile: Profile,
    axis: V3,
    rim: f64,
    logs: [f64; 4],
}
impl Flight {
    fn acceleration(&self, v: V3, t: f64) -> V3 {
        let speed = v.length().max(1e-7);
        let ratio = (self.rim * (-0.04 * t).exp() / speed).min(0.6);
        let phase = ((speed - 40.) / 20.).clamp(-1., 1.);
        let scale = |i: usize| {
            (self.logs[i] + phase * self.logs[i + 2])
                .clamp(-0.06, 0.06)
                .exp()
        };
        air_acceleration(
            v,
            self.axis,
            self.profile,
            [scale(0), scale(1)],
            speed,
            ratio,
        )
    }
}

/// Coarser control used by the standalone ground study without observed terminal speed.
pub fn fallback_speed(x: Launch) -> Result<Option<f64>, String> {
    if !valid_launch(x) {
        return Ok(None);
    }
    Ok(Some(simulate(x, CONTROL, [0.; 4], 0.04)?.speed))
}

pub(super) fn simulate(
    x: Launch,
    profile: Profile,
    logs: [f64; 4],
    dt: f64,
) -> Result<ResultAtGround, String> {
    let start = launch::initial(x);
    let flight = Flight {
        profile,
        axis: start.axis,
        rim: start.rim,
        logs,
    };
    launch::integrate(start.velocity, dt, 0., None, |v, t| {
        flight.acceleration(v, t)
    })
}
impl Model {
    pub fn physics() -> Self {
        Self {
            name: "physics".into(),
            profile: CONTROL,
            weights: vec![],
        }
    }
    pub(super) fn validate(&self) -> Result<(), String> {
        let n = if self.name == "rbf_dynamic" { 4 } else { 2 };
        let valid = if self.name.starts_with("rbf_") {
            self.weights.len() == FEATURES
                && self
                    .weights
                    .iter()
                    .all(|row| row.len() == n && row.iter().all(|x| x.is_finite()))
        } else {
            self.weights.is_empty()
        };
        if !NAMES.contains(&self.name.as_str()) || !valid || !valid_profile(self.profile) {
            return Err("invalid air model".into());
        }
        Ok(())
    }
    pub(super) fn evaluate(&self, x: Launch) -> Result<Option<ResultAtGround>, String> {
        if !valid_launch(x) {
            return Ok(None);
        }
        let mut logs = [0.; 4];
        if !self.weights.is_empty() {
            for (a, w) in features(x).into_iter().zip(&self.weights) {
                for (v, c) in logs.iter_mut().zip(w) {
                    *v += a * c;
                }
            }
            if logs.iter().any(|v| !v.is_finite()) {
                return Err("nonfinite air correction".into());
            }
            if self.name != "rbf_dynamic" {
                logs = logs.map(|v| v.clamp(-0.04, 0.04));
            }
        }
        let result = simulate(x, self.profile, logs, 0.01)?;
        Ok((result.forward >= 0.).then_some(result))
    }
}

pub(super) fn valid_profile(profile: Profile) -> bool {
    (0..7).all(|i| (LOW[i]..=HIGH[i]).contains(&profile[i]))
}

/// Output order is radial carry and lateral travel in yards, peak height in feet,
/// time in seconds and landing angle in degrees. Unsupported launches stay missing.
pub fn predict(model: &Model, rows: &[Option<Launch>]) -> Result<Vec<Option<Landing>>, String> {
    model.validate()?;
    rows.iter()
        .map(|row| match row {
            Some(x) => Ok(model.evaluate(*x)?.map(|r| r.landing)),
            None => Ok(None),
        })
        .collect()
}

/// First-contact velocity magnitude in m/s for downstream turf fitting.
pub fn predict_with_speed(model: &Model, x: Launch) -> Result<Option<(Landing, f64)>, String> {
    model.validate()?;
    Ok(model.evaluate(x)?.map(|r| (r.landing, r.speed)))
}

fn residual(samples: &[Sample], p: Profile) -> Result<Vec<f64>, String> {
    let mut out = Vec::with_capacity(samples.len() * 5 + 7);
    for &(x, y) in samples {
        let pred = simulate(x, p, [0.; 4], 0.04)?.landing;
        let w = if spin_ratio(x) < 0.07 { 2. } else { 1. };
        for i in 0..5 {
            out.push(if y[i].is_finite() {
                (pred[i] - y[i]) * w / UNITS[i]
            } else {
                0.
            });
        }
    }
    out.extend((0..7).map(|i| (p[i] - CONTROL[i]) / REG[i]));
    Ok(out)
}

fn global(samples: &[Sample]) -> Result<Profile, String> {
    let mut start = CONTROL;
    start[5] = 1.;
    start[6] = 2.;
    super::trust::Bounded {
        low: LOW,
        high: HIGH,
        units: REG,
        delta: Some(H),
        ftol: 1e-5,
    }
    .fit(start, |p| residual(samples, p))
}

pub(super) struct Sensitivity {
    pub(super) jac: [[f64; 4]; 5],
    pub(super) rhs: Landing,
}

pub(super) struct Calibration {
    samples: Vec<Sample>,
    pub(super) profile: Profile,
    local: Vec<Sensitivity>,
}

impl Calibration {
    fn new(samples: &[Sample]) -> Result<Self, String> {
        let profile = global(samples)?;
        let mut local = Vec::with_capacity(samples.len());
        for &(x, y) in samples {
            let base = simulate(x, profile, [0.; 4], 0.018)?.landing;
            let mut jac = [[0.; 4]; 5];
            for j in 0..4 {
                let mut perturb = [0.; 4];
                perturb[j] = H;
                let probe = simulate(x, profile, perturb, 0.018)?.landing;
                for i in 0..5 {
                    if y[i].is_finite() {
                        jac[i][j] = (probe[i] - base[i]) / H;
                    }
                }
            }
            let rhs = std::array::from_fn(|i| if y[i].is_finite() { y[i] - base[i] } else { 0. });
            local.push(Sensitivity { jac, rhs });
        }
        Ok(Self {
            samples: samples.to_vec(),
            profile,
            local,
        })
    }

    pub(super) fn scaled(&self, name: &str) -> Vec<Sensitivity> {
        let units = match name {
            "rbf_balanced" => UNITS,
            "rbf_dynamic" | "spline_dynamic" | "neural_ode" | "gated_ode" => {
                [0.45, 0.35, 1.2, 0.07, 1.2]
            }
            _ => [0.45, 0.35, 6., 0.35, 6.],
        };
        self.local
            .iter()
            .map(|row| Sensitivity {
                jac: std::array::from_fn(|i| row.jac[i].map(|x| x / units[i])),
                rhs: std::array::from_fn(|i| row.rhs[i] / units[i]),
            })
            .collect()
    }

    fn matches(&self, rows: &[Sample]) -> bool {
        self.samples.len() == rows.len()
            && self.samples.iter().zip(rows).all(|((a, b), (x, y))| {
                a.map(f64::to_bits) == x.map(f64::to_bits)
                    && b.map(f64::to_bits) == y.map(f64::to_bits)
            })
    }
}

// The same fold is fitted with several feature maps. Only reuse a calibration
// when the launch, labels, missing values and order are bit-identical.
pub(super) fn calibration(samples: &[Sample]) -> Result<Rc<Calibration>, String> {
    thread_local! {
        static CACHE: RefCell<Vec<Rc<Calibration>>> = const { RefCell::new(Vec::new()) };
    }
    CACHE.with(|cache| {
        let mut recent = cache.borrow_mut();
        let value = if let Some(i) = recent.iter().position(|v| v.matches(samples)) {
            recent.remove(i)
        } else {
            Rc::new(Calibration::new(samples)?)
        };
        recent.insert(0, Rc::clone(&value));
        recent.truncate(2);
        Ok(value)
    })
}

pub(super) type Matrix = Vec<Vec<f64>>;

// Ridge on the integrated response to log drag and lift. Keep a single
// bounded-size Gram matrix instead of materializing the full design.
pub(super) fn output_layer(
    data: &[Sensitivity],
    basis: &[Vec<f64>],
    weights: &[f64],
    ridge: &[f64],
) -> Result<(Matrix, f64), String> {
    let features = basis[0].len();
    let channels = ridge.len();
    let n = channels * features;
    let mut gram: Vec<_> = (0..n)
        .map(|i| {
            let mut row = vec![0.; i + 1];
            row[i] = ridge[i / features].powi(2);
            row
        })
        .collect();
    let mut rhs = vec![[0.]; n];
    for ((row, f), &weight) in data.iter().zip(basis).zip(weights) {
        // Factor each five-target outer product by aerodynamic channel.
        for a in 0..channels {
            let v = weight
                * row
                    .jac
                    .iter()
                    .zip(row.rhs)
                    .map(|(j, y)| j[a] * y)
                    .sum::<f64>();
            for (i, &x) in f.iter().enumerate() {
                rhs[a * features + i][0] += v * x;
            }
            for b in 0..=a {
                let cross = weight * row.jac.iter().map(|j| j[a] * j[b]).sum::<f64>();
                for (i, &x) in f.iter().enumerate() {
                    if x == 0. {
                        continue;
                    }
                    let factor = cross * x;
                    let block = &mut gram[a * features + i][b * features..];
                    for (cell, z) in block.iter_mut().zip(f) {
                        *cell += factor * z;
                    }
                }
            }
        }
    }
    kernel::solve(gram, &mut rhs)?;
    let mut answer = vec![vec![0.; channels]; features];
    let mut penalty = 0.;
    for (i, output) in answer.iter_mut().enumerate() {
        for (c, w) in output.iter_mut().enumerate() {
            *w = rhs[c * features + i][0];
            penalty += (*w * ridge[c]).powi(2);
        }
    }
    Ok((answer, penalty))
}

pub(super) fn correction(f: &[f64], weights: &[Vec<f64>]) -> [f64; 4] {
    let mut v = [0.; 4];
    for (x, row) in f.iter().zip(weights) {
        for (target, w) in v.iter_mut().zip(row) {
            *target += x * w;
        }
    }
    v
}

impl Sensitivity {
    pub(super) fn error(&self, v: [f64; 4]) -> Landing {
        std::array::from_fn(|i| {
            self.jac[i].iter().zip(v).map(|(u, x)| u * x).sum::<f64>() - self.rhs[i]
        })
    }
}

fn adapt(name: &str, fit: &Calibration) -> Result<Matrix, String> {
    let channels = if name == "rbf_dynamic" { 4 } else { 2 };
    let ridge = &[5., 5., 15., 15.][..channels];
    let data = fit.scaled(name);
    let basis: Vec<_> = fit
        .samples
        .iter()
        .map(|&(x, _)| features(x).to_vec())
        .collect();
    let mut weights = vec![1.; data.len()];
    let mut answer = output_layer(&data, &basis, &weights, ridge)?.0;
    if name != "rbf_ridge" {
        for _ in 0..2 {
            for ((w, row), f) in weights.iter_mut().zip(&data).zip(&basis) {
                let e = row.error(correction(f, &answer));
                let error = e.iter().map(|x| x * x).sum::<f64>();
                *w = (1. + error / 2.25).sqrt().recip();
            }
            answer = output_layer(&data, &basis, &weights, ridge)?.0;
        }
    }
    Ok(answer)
}

/// Train the study's default ridge model on the supplied development rows.
pub fn fit(rows: &[Launch], labels: &[Landing]) -> Result<Model, String> {
    fit_named("rbf_ridge", rows, labels)
}

pub fn fit_named(name: &str, rows: &[Launch], labels: &[Landing]) -> Result<Model, String> {
    if !NAMES.contains(&name) || rows.len() != labels.len() {
        return Err("invalid air variant or mismatched rows".into());
    }
    if name == "physics" {
        return Ok(Model::physics());
    }
    let samples: Vec<_> = rows
        .iter()
        .copied()
        .zip(labels.iter().copied())
        .filter(|(x, y)| valid_launch(*x) && y[..2].iter().all(|v| v.is_finite()))
        .collect();
    if samples.is_empty() {
        return Err("no usable launch and landing pairs".into());
    }
    let fit = calibration(&samples)?;
    let weights = if name == "global" {
        vec![]
    } else {
        adapt(name, &fit)?
    };
    let result = Model {
        name: name.into(),
        profile: fit.profile,
        weights,
    };
    result.validate()?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires pinned private normalized evidence and the archived generation fit"]
    fn archived_air_refit() {
        use crate::impact::study::{digest, join};
        use serde_json::Value;
        use std::{env, fs, path::PathBuf};
        let root = PathBuf::from(env::var_os("LEAD_EVIDENCE").expect("set LEAD_EVIDENCE"));
        let checked = |path: &str, expected: &str| {
            let bytes = fs::read(root.join(path)).unwrap();
            assert_eq!(digest(&bytes), expected);
            bytes
        };
        let manifest: Value = serde_json::from_slice(&checked(
            "runs/dec29-04/manifest.json",
            "6c00192854a26f871ecaed902903c8ac2486f60942af8d1d38a6a11495e3f850",
        ))
        .unwrap();
        let snapshot: Value = serde_json::from_slice(&checked(
            "runs/lead-fit-02/fit.json",
            "c7372396aaf13ec0f7622cd799fed558d9b4f966d2d7320146a5a6d7ab51f802",
        ))
        .unwrap();
        let raw = checked(
            "evidence-v1/shots.jsonl",
            manifest["shots_sha256"].as_str().unwrap(),
        );
        let mut rows: Vec<Value> = serde_json::Deserializer::from_slice(&raw)
            .into_iter()
            .collect::<Result<_, _>>()
            .unwrap();
        join(
            &mut rows,
            &root.join("evidence-v1/paths.txt"),
            &manifest["sources_sha256"],
        )
        .unwrap();
        let flight = &snapshot["flight"];
        let through = flight["through"].as_str().unwrap();
        let archived = Model::deserialize(&flight["air"]["state"]).unwrap();
        let mut dates = std::collections::BTreeSet::new();
        let mut inputs = Vec::new();
        let mut targets = Vec::new();
        for row in &rows {
            let date = row["date"].as_str().unwrap();
            let data = &row["normalized"];
            if date > through || data.is_null() {
                continue;
            }
            let x = std::array::from_fn(|i| data[i].as_f64().unwrap());
            if !valid_launch(x) {
                continue;
            }
            dates.insert(date);
            inputs.push(x);
            targets.push(std::array::from_fn(|i| data[i + 5].as_f64().unwrap()));
        }
        assert_eq!(flight["air"]["dates"], serde_json::json!(dates));
        assert_eq!(flight["air"]["rows"], inputs.len());
        assert_eq!(inputs.len(), 553);
        let fresh = fit(&inputs, &targets).unwrap();
        assert_eq!(archived.name, fresh.name);
        // Compare integrated predictions, not just converged coefficients.
        // This is a numerical regression check on the same fitted rows.
        let mut worst = [0_f64; 6];
        for x in inputs {
            let (a, v) = predict_with_speed(&archived, x).unwrap().unwrap();
            let (b, w) = predict_with_speed(&fresh, x).unwrap().unwrap();
            for (max, (old, new)) in worst
                .iter_mut()
                .zip(a.into_iter().chain([v]).zip(b.into_iter().chain([w])))
            {
                assert!(old.is_finite() && new.is_finite());
                *max = max.max((old - new).abs());
            }
        }
        eprintln!("Air refit maximum difference [carry yd, side yd, peak ft, time s, angle deg, speed m/s] {worst:?}");
        for (difference, limit) in worst
            .into_iter()
            .zip([0.01, 0.01, 0.01, 0.001, 0.01, 0.001])
        {
            assert!(difference < limit, "air refit differences {worst:?}");
        }
    }

    #[test]
    fn vacuum_energy_landing_and_no_reads() {
        let model = Model::physics();
        let x = [115., 18., 2., 3900., 8.];
        let speed = x[0] * MPH;
        let vacuum = simulate(x, [0.; 7], [0.; 4], 0.01).unwrap();
        let time = 2. * speed * x[1].to_radians().sin() / 9.80665;
        assert!((vacuum.speed - speed).abs() < 1e-9);
        assert!((vacuum.landing[3] - time).abs() < 1e-9);
        assert!((vacuum.landing[0] * 0.9144 - time * speed * x[1].to_radians().cos()).abs() < 1e-9);
        let (y, end) = predict_with_speed(&model, x).unwrap().unwrap();
        assert!(end < speed);
        let rows = [
            Some(x),
            None,
            Some([96., -1., 0., 3600., 0.]),
            Some([100., 15., 0., f64::NAN, 0.]),
        ];
        assert_eq!(predict(&model, &rows).unwrap(), [Some(y), None, None, None]);
        assert!(fit(&[x], &[[f64::NAN; 5]]).is_err());
        assert!(fit_named("unknown", &[], &[]).is_err());
        assert!(predict(
            &Model {
                profile: [-1.; 7],
                ..model
            },
            &rows
        )
        .is_err());
        assert!(predict(
            &Model {
                name: "rbf_dynamic".into(),
                ..Model::physics()
            },
            &rows
        )
        .is_err());
    }

    #[test]
    fn dynamic_bounds_and_dissipation() {
        for i in 0..=10 {
            let speed = 10. + 7.5 * i as f64;
            let v = V3::X * speed;
            let ratio = i as f64 * 0.06;
            let flight = Flight {
                profile: CONTROL,
                axis: -V3::Y,
                rim: speed * ratio,
                logs: [1e4; 4],
            };
            let baseline = air_acceleration(v, flight.axis, CONTROL, [1.; 2], speed, ratio);
            let force = flight.acceleration(v, 0.) + 9.80665 * V3::Z;
            let limit = (baseline + 9.80665 * V3::Z) * 0.06f64.exp();
            assert!(force.dot(v) < 0. && force.x >= limit.x - 1e-10);
            assert!(force.z >= 0. && force.z <= limit.z + 1e-10);
            if i == 0 {
                assert_eq!(force.z, 0.);
            }
        }
    }

    #[test]
    fn fit_learns_with_masked_targets_and_preserves_symmetry() {
        let mut rows = Vec::new();
        let mut labels = Vec::new();
        for mph in [70., 115., 150.] {
            for (angle, rpm) in [(11., 1800.), (18., 3900.), (32., 6800.)] {
                for axis in [-32., 8., 21.] {
                    let x = [mph, angle, 2., rpm, axis];
                    let mut y = simulate(x, [0.17, 0.32, 0.07, 1.9, 4., 0., 0.], [0.; 4], 0.01)
                        .unwrap()
                        .landing;
                    if axis == -32. {
                        y[2..].fill(f64::NAN);
                    }
                    rows.push(x);
                    labels.push(y);
                }
            }
        }
        let batch = rows.iter().copied().map(Some).collect::<Vec<_>>();
        let mut control = 0.;
        for name in NAMES {
            let state = fit_named(name, &rows, &labels).unwrap();
            let replay: Model =
                serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
            let pred = predict(&replay, &batch).unwrap();
            let mut miss = 0.;
            for (row, y) in pred.into_iter().zip(&labels) {
                let p = row.unwrap();
                assert!(p.iter().all(|v| v.is_finite()));
                miss += (p[0] - y[0]).abs() + (p[1] - y[1]).abs();
            }
            if name == "physics" {
                control = miss;
            } else {
                assert!(miss < control, "{name} missed by {miss} vs {control}");
            }
            let probes = [
                [110., 15., -8., 3100., -24.],
                [110., 15., 8., 3100., 24.],
                [120., 15., 0., 0., 0.],
                [120., 15., 0., 0., 84.],
            ];
            let [mut left, right, flat, tilted] =
                probes.map(|x| replay.evaluate(x).unwrap().unwrap().landing);
            left[1] = -left[1];
            assert_eq!(flat[1], 0.);
            for (a, b) in left
                .into_iter()
                .zip(right)
                .chain(flat.into_iter().zip(tilted))
            {
                assert!((a - b).abs() < 1e-10);
            }
        }
    }
}
