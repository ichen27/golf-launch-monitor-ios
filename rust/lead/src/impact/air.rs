//! Still-air response study. Preserve the reference integrator's coarse
//! training steps and quadratic first-landing interpolation. The live scene
//! renderer uses its own ground crossing, wind and elevation conventions.
use super::{kernel, unit, Launch, MPH, RADIUS, RPM, V3};
use crate::flight::{air_acceleration, air_features as features};
use serde::{Deserialize, Serialize};

pub type Landing = [f64; 5];
type Profile = [f64; 7];
type Sample = (Launch, Landing);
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

pub(super) fn valid_launch(launch: Launch) -> bool {
    let [speed, elevation, heading, rpm, tilt] = launch;
    launch.iter().all(|x| x.is_finite())
        && speed > 0.
        && speed <= 230.
        && elevation > 0.
        && elevation < 90.
        && heading.abs() < 90.
        && (0.0..=16000.).contains(&rpm)
        && tilt.abs() <= 180.
}

fn spin_ratio(x: Launch) -> f64 {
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

struct ResultAtGround {
    landing: Landing,
    forward: f64,
    speed: f64,
}

fn simulate(
    x: Launch,
    profile: Profile,
    logs: [f64; 4],
    dt: f64,
) -> Result<ResultAtGround, String> {
    let forward = unit(x[2], x[1]);
    let (sb, cb) = x[2].to_radians().sin_cos();
    let right = V3::new(-sb, cb, 0.);
    let (sa, ca) = x[4].to_radians().sin_cos();
    let flight = Flight {
        profile,
        axis: -ca * right + sa * forward.cross(right),
        rim: x[3] / RPM * RADIUS,
        logs,
    };
    let mut p = V3::ZERO;
    let mut v = forward * (x[0] * MPH);
    let mut peak = 0.0_f64;
    for i in 0..(20. / dt).ceil() as usize {
        let t = i as f64 * dt;
        let mid = v + (dt * 0.5) * flight.acceleration(v, t);
        let q = p + dt * mid;
        let w = v + dt * flight.acceleration(mid, t + dt * 0.5);
        peak = peak.max(q.z);
        if q.z <= 0. {
            let az = (w.z - v.z) / dt;
            let terminal = (v.z * v.z - 2. * az * p.z).max(0.).sqrt();
            let h = if v.z > 0. {
                (v.z + terminal) / (-az).max(1e-10)
            } else {
                2. * p.z / (terminal - v.z).max(1e-10)
            }
            .clamp(0., dt);
            let delta = (h / dt) * (w - v);
            let end = p + h * (v + 0.5 * delta);
            let speed = v + delta;
            let horizontal = speed.x.hypot(speed.y);
            return Ok(ResultAtGround {
                landing: [
                    end.x.hypot(end.y) / 0.9144,
                    end.y / 0.9144,
                    peak / 0.3048,
                    t + h,
                    (-speed.z).atan2(horizontal).to_degrees(),
                ],
                forward: end.x / 0.9144,
                speed: horizontal.hypot(speed.z),
            });
        }
        p = q;
        v = w;
    }
    Err("no aerodynamic landing within twenty seconds".into())
}

impl Model {
    pub fn physics() -> Self {
        Self {
            name: "physics".into(),
            profile: CONTROL,
            weights: vec![],
        }
    }
    fn validate(&self) -> Result<(), String> {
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
        if !NAMES.contains(&self.name.as_str())
            || !valid
            || (0..7).any(|i| !(LOW[i]..=HIGH[i]).contains(&self.profile[i]))
        {
            return Err("invalid air model".into());
        }
        Ok(())
    }
    fn evaluate(&self, x: Launch) -> Result<Option<ResultAtGround>, String> {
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

fn objective(r: &[f64]) -> f64 {
    r.iter().map(|x| x.hypot(1.) - 1.).sum()
}

// Soft-L1 trust-region Gauss-Newton, scaled by distance to the active
// parameter bounds. The numerical Jacobian differentiates the actual
// integrator, including its first-contact interpolation and peak search.
fn global(samples: &[Sample]) -> Result<Profile, String> {
    let mut p = CONTROL;
    p[5] = 1.;
    p[6] = 2.;
    let mut r = residual(samples, p)?;
    let mut cost = objective(&r);
    let mut radius = 5.;
    let mut evaluations = 1;
    const MAX_EVALUATIONS: usize = 96;
    while evaluations < MAX_EVALUATIONS {
        let mut jac = Vec::with_capacity(7);
        for i in 0..7 {
            let mut probe = p;
            probe[i] += H;
            let mut values = residual(samples, probe)?;
            for (v, b) in values.iter_mut().zip(&r) {
                *v = (*v - b) / H;
            }
            jac.push(values);
        }
        let mut normal = [[0.; 7]; 7];
        let mut gradient = [0.; 7];
        for (k, &e) in r.iter().enumerate() {
            let w = e.hypot(1.).recip();
            let curvature = w.powi(3);
            for i in 0..7 {
                gradient[i] += e * w * jac[i][k];
                for j in 0..=i {
                    normal[i][j] += curvature * jac[i][k] * jac[j][k];
                }
            }
        }
        let scale: Profile = std::array::from_fn(|i| {
            let distance = if gradient[i] < 0. {
                HIGH[i] - p[i]
            } else {
                p[i] - LOW[i]
            };
            (REG[i] * distance.max(1e-14)).sqrt()
        });
        let g: Profile = std::array::from_fn(|i| scale[i] * gradient[i]);
        let mut h: Vec<_> = (0..7)
            .map(|i| {
                (0..=i)
                    .map(|j| scale[i] * normal[i][j] * scale[j])
                    .collect::<Vec<_>>()
            })
            .collect();
        for i in 0..7 {
            h[i][i] += gradient[i].abs() * REG[i];
        }
        loop {
            // Solve the trust-region subproblem to the boundary. A coarse
            // doubling of damping can leave a good step too short to trigger
            // expansion, effectively freezing the radius after a rejected step.
            let mut lo = 0.;
            let mut hi = g.iter().map(|v| v * v).sum::<f64>().sqrt() / radius;
            let mut damping = 0.;
            let mut iteration = 0;
            let d = loop {
                let mut system = h.clone();
                let mut d = g.map(|v| [-v]);
                for (i, row) in system.iter_mut().enumerate() {
                    row[i] += damping;
                }
                kernel::solve(system, &mut d)?;
                let length = d.iter().map(|a| a[0] * a[0]).sum::<f64>().sqrt();
                if iteration >= 55 {
                    break d;
                } else if length > radius * 1.001 {
                    lo = damping;
                } else if damping > 0. && length < radius * 0.999 {
                    hi = damping;
                } else {
                    break d;
                }
                damping = if iteration == 54 { hi } else { (lo + hi) * 0.5 };
                iteration += 1;
            };
            let candidate: Profile =
                std::array::from_fn(|i| (p[i] + scale[i] * d[i][0]).clamp(LOW[i], HIGH[i]));
            let step: Profile = std::array::from_fn(|i| (candidate[i] - p[i]) / scale[i]);
            let size = step.iter().map(|v| v * v).sum::<f64>().sqrt();
            if size < 1e-9 {
                return Ok(p);
            }
            let mut reduction = 0.;
            for i in 0..7 {
                reduction -= step[i] * (g[i] + 0.5 * h[i][i] * step[i]);
                for j in 0..i {
                    reduction -= step[i] * h[i][j] * step[j];
                }
            }
            if reduction <= 0. {
                radius = size * 0.25;
                continue;
            }
            let next = residual(samples, candidate)?;
            evaluations += 1;
            let updated = objective(&next);
            let gain = cost - updated;
            let ratio = gain / reduction;
            if ratio < 0.25 {
                radius = 0.25 * size;
            } else if ratio > 0.75 && size > 0.95 * radius {
                radius *= 2.;
            }
            if gain > 0. {
                p = candidate;
                if gain < 1e-5 * cost && ratio > 0.25 {
                    return Ok(p);
                }
                cost = updated;
                r = next;
                break;
            }
            if evaluations >= MAX_EVALUATIONS {
                break;
            }
        }
    }
    Err("air coefficient fit exhausted its evaluation budget".into())
}

struct Sensitivity {
    basis: [f64; FEATURES],
    jac: [[f64; 4]; 5],
    rhs: Landing,
}

fn sensitivities(
    name: &str,
    p: Profile,
    samples: &[Sample],
    channels: usize,
) -> Result<Vec<Sensitivity>, String> {
    let units = match name {
        "rbf_balanced" => UNITS,
        "rbf_dynamic" => [0.45, 0.35, 1.2, 0.07, 1.2],
        _ => [0.45, 0.35, 6., 0.35, 6.],
    };
    samples
        .iter()
        .map(|&(x, y)| {
            let base = simulate(x, p, [0.; 4], 0.018)?.landing;
            let mut jac = [[0.; 4]; 5];
            for j in 0..channels {
                let mut perturb = [0.; 4];
                perturb[j] = H;
                let probe = simulate(x, p, perturb, 0.018)?.landing;
                for i in 0..5 {
                    if y[i].is_finite() {
                        jac[i][j] = (probe[i] - base[i]) / H / units[i];
                    }
                }
            }
            let rhs = std::array::from_fn(|i| {
                if y[i].is_finite() {
                    (y[i] - base[i]) / units[i]
                } else {
                    0.
                }
            });
            Ok(Sensitivity {
                basis: features(x),
                jac,
                rhs,
            })
        })
        .collect()
}

// Ridge on the integrated response to log drag and lift. Keep a single
// bounded-size Gram matrix instead of materializing the full design.
fn adapt(name: &str, p: Profile, samples: &[Sample]) -> Result<Vec<Vec<f64>>, String> {
    let channels = if name == "rbf_dynamic" { 4 } else { 2 };
    let n = channels * FEATURES;
    let data = sensitivities(name, p, samples, channels)?;
    let mut weights = vec![1.; data.len()];
    let mut answer = vec![vec![0.; channels]; FEATURES];
    let passes = if name == "rbf_ridge" { 1 } else { 3 };
    for pass in 0..passes {
        let mut gram: Vec<_> = (0..n)
            .map(|i| {
                let mut row = vec![0.; i + 1];
                row[i] = if i >= 2 * FEATURES { 225. } else { 25. };
                row
            })
            .collect();
        let mut rhs = vec![[0.]; n];
        for (row, &weight) in data.iter().zip(&weights) {
            // Factor each five-target outer product by aerodynamic channel.
            for a in 0..channels {
                let v = weight
                    * row
                        .jac
                        .iter()
                        .zip(row.rhs)
                        .map(|(j, y)| j[a] * y)
                        .sum::<f64>();
                for (i, &f) in row.basis.iter().enumerate() {
                    rhs[a * FEATURES + i][0] += v * f;
                }
                for b in 0..=a {
                    let cross = weight * row.jac.iter().map(|j| j[a] * j[b]).sum::<f64>();
                    for (i, &f) in row.basis.iter().enumerate() {
                        let factor = cross * f;
                        let block = &mut gram[a * FEATURES + i][b * FEATURES..];
                        for (cell, x) in block.iter_mut().zip(&row.basis) {
                            *cell += factor * x;
                        }
                    }
                }
            }
        }
        kernel::solve(gram, &mut rhs)?;
        for (i, output) in answer.iter_mut().enumerate() {
            for (c, w) in output.iter_mut().enumerate() {
                *w = rhs[c * FEATURES + i][0];
            }
        }
        if pass + 1 < passes {
            for (w, row) in weights.iter_mut().zip(&data) {
                let mut v = [0.; 4];
                for (f, coef) in row.basis.iter().zip(&answer) {
                    for (target, value) in v.iter_mut().zip(coef) {
                        *target += f * value;
                    }
                }
                let error = row
                    .jac
                    .iter()
                    .zip(row.rhs)
                    .map(|(j, y)| (j.iter().zip(v).map(|(u, x)| u * x).sum::<f64>() - y).powi(2))
                    .sum::<f64>();
                *w = (1. + error / 2.25).sqrt().recip();
            }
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
    let profile = global(&samples)?;
    let weights = if name == "global" {
        vec![]
    } else {
        adapt(name, profile, &samples)?
    };
    let result = Model {
        name: name.into(),
        profile,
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
