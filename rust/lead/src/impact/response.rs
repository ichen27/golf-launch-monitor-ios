//! Calibrate the joint speed and spin response. Training and frozen inference
//! share Shot::mechanics, the local residual kernels and recoil projection.
use super::*;

pub type Model = Response;
pub const VARIANTS: [&str; 10] = [
    "combined",
    "squared",
    "load",
    "axis",
    "shrink",
    "joint",
    "normal",
    "residual",
    "residual_half",
    "residual_load",
];
type Parameters = [f64; 14];

// Mobility, grip, coupling, rebound surface and load-dependent grip slopes.
const CENTER: Parameters = [0.75, 0.75, 1., 1., 0., 0.8, 0., 0., 0., 0., 0., 0., 0., 0.];
const SCALE: Parameters = [
    0.4, 0.4, 0.22, 0.22, 0.06, 0.06, 0.04, 0.035, 0.035, 0.025, 0.025, 0.025, 0.2, 0.2,
];
pub(super) const BOUNDS: [(f64, f64); 14] = [
    (0., 1.),
    (0., 1.),
    (0.4, 1.6),
    (0.4, 1.6),
    (-0.18, 0.18),
    (0.45, 0.95),
    (-0.18, 0.18),
    (-0.18, 0.18),
    (-0.18, 0.18),
    (-0.18, 0.18),
    (-0.18, 0.18),
    (-0.18, 0.18),
    (-0.3, 0.3),
    (-0.3, 0.3),
];

struct Observation {
    shot: Shot,
    ratio: f64,
    spin: V2,
    direction: V2,
    confidence: f64,
}

impl Observation {
    fn new(shot: Shot, y: Launch) -> Result<Self, String> {
        if y[0] <= 0. || y[3] < 0. || y.iter().any(|x| !x.is_finite()) {
            return Err("need positive speed, nonnegative spin and finite launch".into());
        }
        let speed = shot.delivery[0];
        let (sin, cos) = y[4].to_radians().sin_cos();
        let spin = V2::new(sin, cos) * (RADIUS * y[3] / (2.5 * RPM * MPH * speed));
        let size = spin.length();
        Ok(Self {
            shot,
            ratio: y[0] / speed,
            spin,
            direction: spin / size.max(1e-10),
            confidence: (size / 0.035).min(1.),
        })
    }

    fn residual(&self, head: &Head, p: &Parameters) -> Launch {
        let m = head.mobility(self.shot.offset, [p[0], p[1]]);
        let (ratio, spin) = self.shot.mechanics(m, p);
        let direction = spin / spin.length().max(1e-10);
        let chord = (direction - self.direction) * (self.confidence / 0.2);
        let diff = (spin - self.spin) / 0.009;
        [
            (ratio - self.ratio) / 0.04,
            diff.x,
            diff.y,
            chord.x,
            chord.y,
        ]
    }
}

// Minimize the local damped quadratic in scaled coordinates. Each coordinate
// update solves its one-dimensional bounded problem exactly. Updating on
// the box avoids discarding the motion of free variables at an active bound.
fn step(
    p: &Parameters,
    gradient: &Parameters,
    hessian: &[Parameters; 14],
    active: usize,
    damping: f64,
) -> Parameters {
    let mut d = [0.; 14];
    for _ in 0..100 {
        let mut change = 0_f64;
        for i in 0..active {
            let row = &hessian[i];
            let rate =
                gradient[i] + row.iter().zip(d).map(|(a, b)| a * b).sum::<f64>() + damping * d[i];
            let (lo, hi) = BOUNDS[i];
            let next = (d[i] - rate / (row[i] + damping))
                .clamp((lo - p[i]) / SCALE[i], (hi - p[i]) / SCALE[i]);
            change = change.max((next - d[i]).abs());
            d[i] = next;
        }
        if change < 1e-10 {
            break;
        }
    }
    std::array::from_fn(|i| (p[i] + SCALE[i] * d[i]).clamp(BOUNDS[i].0, BOUNDS[i].1))
}

fn estimate(head: &Head, data: &[Observation], variant: &str) -> Result<Parameters, String> {
    let active = if matches!(variant, "load" | "residual_load") {
        14
    } else {
        12
    };
    let squared = variant == "squared";
    let residual = |p: &Parameters| {
        let mut out = Vec::with_capacity(5 * data.len() + active);
        for obs in data {
            out.extend(obs.residual(head, p));
        }
        out.extend((0..active).map(|i| (p[i] - CENTER[i]) / SCALE[i]));
        out
    };
    let loss = |r: &[f64]| {
        r.iter()
            .map(|x| {
                if squared {
                    0.5 * x * x
                } else {
                    x.hypot(1.) - 1.
                }
            })
            .sum::<f64>()
    };
    let mut p = CENTER;
    let mut r = residual(&p);
    let mut damping = 1e-3;
    let mut evaluations = 1;
    while evaluations < 150 {
        let old = loss(&r);
        if !old.is_finite() {
            return Err("nonfinite contact response loss".into());
        }
        // One-sided differences stay inside the admissible region at limits.
        let columns: Vec<_> = (0..active)
            .map(|i| {
                let h = if p[i] + 1e-7 > BOUNDS[i].1 {
                    -1e-7
                } else {
                    1e-7
                };
                let mut q = p;
                q[i] += h;
                let mut column = residual(&q);
                for (v, y) in column.iter_mut().zip(&r) {
                    *v = (*v - y) * SCALE[i] / h;
                }
                column
            })
            .collect();
        let mut g = [0.; 14];
        let mut h = [[0.; 14]; 14];
        for (k, v) in r.iter().copied().enumerate() {
            // Derivatives of sqrt(1+r²)-1 or half the squared residual.
            let w = if squared { 1. } else { 1. / v.hypot(1.) };
            let curvature = w.powi(3);
            for (i, column) in columns.iter().enumerate() {
                let j = column[k];
                g[i] += j * v * w;
                for (l, other) in columns[..=i].iter().enumerate() {
                    h[i][l] += j * other[k] * curvature;
                }
            }
        }
        for i in 0..active {
            let (upper, lower) = h.split_at_mut(i);
            for (row, &entry) in upper.iter_mut().zip(&lower[0]) {
                row[i] = entry;
            }
        }
        loop {
            let next = step(&p, &g, &h, active, damping);
            if next.iter().any(|x| !x.is_finite()) {
                return Err("nonfinite contact response step".into());
            }
            if next.iter().zip(p).all(|(x, y)| (x - y).abs() < 1e-10) {
                return Ok(p);
            }
            let candidate = residual(&next);
            evaluations += 1;
            let cost = loss(&candidate);
            if cost < old {
                p = next;
                r = candidate;
                damping = (damping * 0.25).max(1e-8);
                if old - cost < 1e-10 * (1. + old) {
                    return Ok(p);
                }
                break;
            }
            damping *= 10.;
            if evaluations >= 150 {
                break;
            }
        }
    }
    Err("joint contact response did not converge".into())
}

fn calibrate(
    key: &str,
    variant: &str,
    rows: &[Value],
    labels: &[Launch],
) -> Result<Parameters, String> {
    let club = clubhead::target(key, "speed")?;
    let mut selected = vec![];
    for (row, &y) in rows.iter().zip(labels) {
        if let Some(r) = clubhead::read(row).filter(|r| r.club == club) {
            selected.push(Observation::new(r.shot, y)?);
        }
    }
    if selected.is_empty() {
        return Err("need supported training examples of this club".into());
    }
    estimate(&Head::from_key(key)?, &selected, variant)
}

fn spin_residual(rows: &[Value], labels: &[Launch]) -> Result<Kernel, String> {
    let mut inputs = vec![];
    let mut delta = vec![];
    for (row, &y) in rows.iter().zip(labels) {
        let Some(r) = clubhead::read(row) else {
            continue;
        };
        let b = r.nominal();
        let mut prior = b.contact([0.; 5])?;
        // Keep vertical gear in the prior. Estimate horizontal gear from data.
        prior[3] = (prior[3] - 17.5 * r.shot.offset.y).max(0.);
        let a = b.encode(y);
        let c = b.encode(prior);
        inputs.push((r.shot.delivery, r.family));
        delta.push(std::array::from_fn(|i| a[i] - c[i]));
    }
    kernel::fit("contact_robust", &inputs, &delta)
}

fn base(key: &str, rows: &[Value], labels: &[Launch]) -> Result<Base, String> {
    let fitted = clubhead::fit(key, "speed", rows, labels)?;
    Ok(Base {
        key: fitted.key,
        variant: fitted.variant,
        fractions: fitted.fractions,
        residual: fitted.residual,
        control: fitted.control.ok_or("missing speed control")?,
    })
}

/// Fit the speed control and shared kernels on the whole training fold.
/// Only swings of the requested club enter the mechanical calibration.
pub fn fit(key: &str, variant: &str, rows: &[Value], labels: &[Launch]) -> Result<Model, String> {
    if !VARIANTS.contains(&variant) {
        return Err("unknown contact response".into());
    }
    let base = base(key, rows, labels)?;
    let parameters = calibrate(key, variant, rows, labels)?;
    let spin = variant
        .starts_with("residual")
        .then(|| spin_residual(rows, labels))
        .transpose()?;
    Ok(Response {
        variant: variant.into(),
        base,
        parameters,
        spin,
    })
}

/// Reuse the two kernel fits and the three distinct parameter surfaces when
/// scoring an entire fold. Output order follows VARIANTS.
pub fn fit_all(key: &str, rows: &[Value], labels: &[Launch]) -> Result<Vec<Model>, String> {
    let base = base(key, rows, labels)?;
    let spin = spin_residual(rows, labels)?;
    let combined = calibrate(key, "combined", rows, labels)?;
    let squared = calibrate(key, "squared", rows, labels)?;
    let load = calibrate(key, "load", rows, labels)?;
    Ok(VARIANTS
        .into_iter()
        .map(|variant| Response {
            variant: variant.into(),
            base: base.clone(),
            parameters: match variant {
                "squared" => squared,
                "load" | "residual_load" => load,
                _ => combined,
            },
            spin: variant.starts_with("residual").then(|| spin.clone()),
        })
        .collect())
}

/// Replay with the same implementation used by the frozen generation model.
pub fn predict(model: &Model, rows: &[Value]) -> Result<Vec<Option<Launch>>, String> {
    let club = clubhead::target(&model.base.key, "speed")?;
    if !VARIANTS.contains(&model.variant.as_str())
        || model.base.variant != "speed"
        || model
            .parameters
            .iter()
            .zip(BOUNDS)
            .any(|(v, (lo, hi))| !(lo..=hi).contains(v))
        || model.base.fractions.iter().any(|v| !(0.0..=1.).contains(v))
        || model.base.control.name != "contact_gear"
        || model.base.residual.name != "contact_gear"
        || (model.variant.starts_with("residual")
            && model
                .spin
                .as_ref()
                .is_none_or(|k| k.name != "contact_robust"))
    {
        return Err("invalid fitted response".into());
    }
    rows.iter()
        .map(|row| {
            let Some(r) = clubhead::read(row).filter(|r| r.club == club) else {
                return Ok(None);
            };
            match model.predict(r.shot, Head::from_key(&model.base.key)?) {
                Ok(launch) => Ok(Some(launch)),
                Err(e)
                    if matches!(
                        e.as_str(),
                        "infeasible recoil"
                            | "no closing impulse"
                            | "invalid impulse"
                            | "invalid angular impulse"
                            | "invalid launch"
                    ) =>
                {
                    Ok(None)
                }
                Err(e) => Err(e),
            }
        })
        .collect()
}

#[cfg(test)]
const FIELDS: [&str; 5] = [
    "speed_mph",
    "elevation_deg",
    "direction_deg",
    "spin_rpm",
    "axis_deg",
];

#[cfg(test)]
fn archive(file: &str, digest: &str) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::PathBuf};
    let runs = PathBuf::from(env::var_os("LEAD_RUNS").expect("set LEAD_RUNS"));
    let bytes = fs::read(runs.join(file)).unwrap();
    assert_eq!(format!("{:x}", Sha256::digest(&bytes)), digest);
    bytes
}

#[cfg(test)]
fn study(file: &str, digest: &str) -> Value {
    serde_json::from_slice(&archive(file, digest)).unwrap()
}

#[cfg(test)]
fn archive_rows(test_club: Option<&str>) -> (Vec<Value>, Vec<Launch>) {
    let folds = study(
        "response-01/folds.json",
        "f352eeb42b5652b591315c6a088305d08e4aec9f93557c87c006aec21229489c",
    );
    let bytes = archive(
        "../evidence-v1/shots.jsonl",
        "a51fa8723083877ae52fffaccd8d398e080110b0eb2cc2c054d0096b2ba0fa4a",
    );
    let mut inputs = vec![];
    let mut labels = vec![];
    for line in std::str::from_utf8(&bytes).unwrap().lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        let split = &folds[row["key"].as_str().unwrap()];
        assert_eq!(row["date"], split[0]);
        let keep = match test_club {
            None => split[1].as_i64().unwrap() >= 0,
            Some(club) => split[1] == -1 && row["club"] == club,
        };
        if keep && row["impact_full_candidate"] == true {
            inputs.push(serde_json::json!({"delivery":row["delivery"],"hand":row["hand"],"club":row["club"]}));
            labels.push(FIELDS.map(|field| row["launch"][field].as_f64().unwrap()));
        }
    }
    (inputs, labels)
}

#[cfg(test)]
fn frozen_response(fit: &Value, variant: &str) -> Model {
    let family = match variant {
        "squared" => "squared",
        "load" | "residual_load" => "load",
        _ => "combined",
    };
    Response {
        variant: variant.into(),
        base: Base::deserialize(&fit["base"]).unwrap(),
        parameters: Parameters::deserialize(&fit["maps"][family]).unwrap(),
        spin: variant
            .starts_with("residual")
            .then(|| Kernel::deserialize(&fit["spin"]).unwrap()),
    }
}

#[cfg(test)]
const FROZEN_RESPONSE: &str = "5508ec1c11ec5f1bc5d83cb900269ecbf967afbec5916ca4b12007f605d8a288";

#[cfg(test)]
#[test]
#[ignore = "requires the frozen response-01 study and evidence-v1 under LEAD_RUNS/.."]
fn archived_response_transfer() {
    let frozen = study("response-01/frozen.json", FROZEN_RESPONSE);
    let transfer = study(
        "response-01/transfer.json",
        "1dd738fd69b1b621f406ad8f3a218e4ac9e904f691701106216616acb66c1222",
    );
    let mut cases = 0;
    for key in ["tsi3", "stealth_plus", "pro241"] {
        let club = clubhead::target(key, "speed").unwrap();
        let (inputs, labels) = archive_rows(Some(club));
        for variant in VARIANTS {
            let state = frozen_response(&frozen[key], variant);
            let pred = predict(&state, &inputs).unwrap();
            let score = &transfer["heads"][key]["impact"][variant]["overall"];
            let n = pred.iter().flatten().count();
            assert_eq!(score["n"], inputs.len());
            assert_eq!(score["reads"], n);
            cases += n;
            for (i, field) in FIELDS.iter().enumerate() {
                let signed: Vec<_> = pred
                    .iter()
                    .zip(&labels)
                    .filter_map(|(p, y)| {
                        let v = p.as_ref()?[i] - y[i];
                        Some(if matches!(i, 2 | 4) {
                            (v + 180.).rem_euclid(360.) - 180.
                        } else {
                            v
                        })
                    })
                    .collect();
                let bias = signed.iter().sum::<f64>() / n as f64;
                let mae = signed.iter().map(|x| x.abs()).sum::<f64>() / n as f64;
                for (stat, actual) in [("bias", bias), ("mae", mae)] {
                    let expected = score[field][stat].as_f64().unwrap();
                    let tol = if i == 3 { 1e-6 } else { 1e-8 };
                    assert!(
                        (actual - expected).abs() < tol,
                        "{key} {variant} {field} {stat}: {actual} vs {expected}"
                    );
                }
            }
        }
    }
    assert_eq!(cases, 720);
}

#[cfg(test)]
#[test]
#[ignore = "release refit on private response-01, scan-04 and evidence-v1"]
fn archived_refits() {
    let (train, labels) = archive_rows(None);
    assert_eq!(train.iter().filter_map(clubhead::read).count(), 275);
    let responses = study("response-01/frozen.json", FROZEN_RESPONSE);
    let scans = study(
        "scan-04/frozen.json",
        "635cf22fff2fa5d865ea7012c20f7fba7f0a775064b8913f5a70a3a3df0db201",
    );
    // Independent optimizers have different stopping criteria. Compare in
    // physical units and verify the mask on every held-out swing.
    let limits = [0.01, 0.01, 0.01, 1., 0.02];
    let mut cases = [0usize; 2];
    let mut maximum = [[0_f64; 5]; 2];
    let mut compare = |kind: usize,
                       key: &str,
                       name: &str,
                       archive: Vec<Option<Launch>>,
                       native: Vec<Option<Launch>>| {
        assert_eq!(archive.len(), native.len());
        let mut worst = [0_f64; 5];
        for (a, b) in archive.into_iter().zip(native) {
            assert_eq!(a.is_some(), b.is_some(), "{key} {name} coverage");
            if let (Some(a), Some(b)) = (a, b) {
                cases[kind] += 1;
                for i in 0..5 {
                    let e = a[i] - b[i];
                    let d = if matches!(i, 2 | 4) {
                        (e + 180.).rem_euclid(360.) - 180.
                    } else {
                        e
                    };
                    assert!(d.is_finite());
                    worst[i] = worst[i].max(d.abs());
                    maximum[kind][i] = maximum[kind][i].max(d.abs());
                }
            }
        }
        eprintln!("{key} {name} maximum difference {worst:?}");
    };
    for key in ["tsi3", "stealth_plus", "pro241"] {
        let club = clubhead::target(key, "speed").unwrap();
        let (test, _) = archive_rows(Some(club));
        for model in fit_all(key, &train, &labels).unwrap() {
            let old = frozen_response(&responses[key], &model.variant);
            compare(
                0,
                key,
                &model.variant,
                predict(&old, &test).unwrap(),
                predict(&model, &test).unwrap(),
            );
        }
        for variant in clubhead::VARIANTS {
            let old = clubhead::Model::deserialize(&scans[key][variant]).unwrap();
            let model = clubhead::fit(key, variant, &train, &labels).unwrap();
            compare(
                1,
                key,
                variant,
                clubhead::predict(&old, &test).unwrap(),
                clubhead::predict(&model, &test).unwrap(),
            );
        }
    }
    eprintln!("Response and head refit comparisons {cases:?}, maximum difference {maximum:?}");
    assert_eq!(cases, [720, 792]);
    for worst in maximum {
        assert!(
            worst.iter().zip(limits).all(|(&value, tol)| value <= tol),
            "{worst:?}"
        );
    }
}

#[cfg(test)]
#[path = "response_tests.rs"]
mod tests;
