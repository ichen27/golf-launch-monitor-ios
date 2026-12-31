//! Reference equipment experiments from docs/EQUIPMENT-IMPACT.md. The
//! selected club determines a hypothetical construction group. It does
//! not establish the physical head or ball used on a recorded swing.
use super::clubhead::{read, Row};
use super::*;
use std::ops::Range;

pub const VARIANTS: [&str; 8] = [
    "specimen",
    "generic_response",
    "reference_response",
    "reference_rebound",
    "reference_grip",
    "pooled_response",
    "pooled_rebound",
    "pooled_grip",
];
const NAME: &str = "contact_gear";
const QI10: &str = "2024 Qi10";
const IRON: &str = "2025 P790";
const WEDGE: &str = "SM10";
const FAMILIES: [&str; 5] = ["driver", "wood", "hybrid", "iron", "wedge"];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Ball {
    name: &'static str,
    kg: f64,
    radius_m: f64,
}

const PRO_V1: Ball = Ball {
    name: "2025 Pro V1",
    kg: 1.6091 * 0.028349523125,
    radius_m: 1.6805 * 0.0254 / 2.,
};

fn ball(variant: &str) -> Ball {
    if variant == "generic_response" {
        Ball {
            name: "generic",
            kg: BALL,
            radius_m: RADIUS,
        }
    } else {
        PRO_V1
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Specimen {
    name: &'static str,
    structure: &'static str,
    surface: &'static str,
    kg: Option<f64>,
    yaw_kg_m2: Option<f64>,
}

fn head(club: &str) -> Option<Specimen> {
    let (name, structure, surface) = match club {
        "Driver" => (QI10, "driver", "coated-carbon"),
        "3Wood" => (QI10, "fairway", "C300"),
        "5Wood" => (QI10, "fairway", "450SS"),
        "3Hybrid" | "4Hybrid" | "5Hybrid" | "6Hybrid" | "7Hybrid" => (QI10, "rescue", "450SS"),
        "4Iron" | "5Iron" | "6Iron" | "7Iron" => (IRON, "tungsten", "4340M"),
        "8Iron" | "9Iron" | "PitchingWedge" => (IRON, "short", "4140"),
        "48Wedge" | "50Wedge" | "52Wedge" => (WEDGE, "lower", "narrow"),
        "54Wedge" => (WEDGE, "higher", "narrow"),
        "56Wedge" | "58Wedge" | "60Wedge" | "62Wedge" => (WEDGE, "higher", "wide"),
        _ => return None,
    };
    Some(Specimen {
        name,
        structure,
        surface,
        kg: match club {
            "Driver" => Some(0.2005),
            "6Iron" => Some(0.2558),
            _ => None,
        },
        yaw_kg_m2: (club == "Driver").then_some(5242e-7),
    })
}

fn specimen(row: &Row<'_>, variant: &str) -> Option<Specimen> {
    if variant == "generic_response" {
        None
    } else {
        head(row.club)
    }
}

fn effective_mass(row: &Row<'_>, variant: &str) -> f64 {
    let h = specimen(row, variant);
    let mass = h.and_then(|s| s.kg).unwrap_or(row.mass);
    let yaw = h
        .and_then(|s| s.yaw_kg_m2)
        .unwrap_or(mass * 0.050f64.powi(2));
    let pitch = mass * 0.038f64.powi(2);
    let [toe, high] = (row.shot.offset / 1000.).to_array();
    (mass.recip() + toe * toe / yaw + high * high / pitch).recip()
}

fn groups(row: &Row<'_>, variant: &str) -> [String; 2] {
    match specimen(row, variant) {
        Some(h) => [h.structure, h.surface].map(|suffix| format!("{}/{suffix}", h.name)),
        None => std::array::from_fn(|_| FAMILIES[row.family].to_owned()),
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, Deserialize)]
struct Curve {
    levels: Vec<String>,
    coef: Vec<f64>,
    pooled: bool,
}

#[derive(Clone, Debug, serde::Serialize, Deserialize)]
pub struct Model {
    pub variant: String,
    curves: Vec<Option<Curve>>,
    local: Kernel,
}

struct Terms {
    speed: f64,
    closing: f64,
    stick: V3,
    inverse_mass: f64,
}

fn terms(row: &Row<'_>, variant: &str) -> Terms {
    let s = &row.shot;
    let normal = s.axes.x_axis;
    let approach = s.incoming.dot(normal);
    let ratio = ball(variant).kg / effective_mass(row, variant);
    Terms {
        speed: s.delivery[0] * MPH * approach,
        closing: approach / (1. + ratio),
        stick: (s.incoming - approach * normal) / (3.5 + ratio),
        // Preserve the ball-to-head ratio in the shared contact solver.
        inverse_mass: ratio / BALL,
    }
}

fn design(levels: &[String], group: &str, speed: f64, pooled: bool) -> Vec<f64> {
    let z = (speed - 35.) / 15.;
    let n = levels.len();
    let known = levels.binary_search_by(|s| s.as_str().cmp(group));
    if pooled {
        // Unseen construction groups receive the original dry response.
        let mut a = vec![0.; 2 * n];
        if let Ok(i) = known {
            a[i] = 1.;
            a[i + n] = z;
        }
        a
    } else {
        let mut a = vec![0.; n + 2];
        a[0] = 1.;
        a[1] = z;
        if let Ok(i) = known {
            a[i + 2] = 1.;
        }
        a
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

// Damped Newton for soft-L1 loss on normalized impulse measurements and
// shrinkage observations. Either one global slope is bounded, or each
// independently fitted two-parameter group has its own bounded slope.
fn optimize(
    data: &[(Vec<f64>, f64)],
    slopes: Range<usize>,
    lower: f64,
) -> Result<Vec<f64>, String> {
    let n = data[0].0.len();
    let mut beta = vec![0.; n];
    beta[slopes.clone()].fill(-0.01);
    let loss = |b: &[f64]| {
        data.iter()
            .map(|(a, t)| (dot(a, b) - t).hypot(1.) - 1.)
            .sum::<f64>()
    };
    for _ in 0..100 {
        let mut h: Vec<_> = (1..=n).map(|i| vec![0.; i]).collect();
        let mut rhs = vec![[0.]; n];
        for (a, t) in data {
            let residual = dot(a, &beta) - t;
            let w = residual.hypot(1.).recip();
            let curvature = w.powi(3);
            for (j, &x) in a.iter().enumerate() {
                if x == 0. {
                    continue;
                }
                rhs[j][0] -= x * residual * w;
                for (hj, &y) in h[j].iter_mut().zip(a) {
                    *hj += curvature * x * y;
                }
            }
        }
        let mut step = rhs.clone();
        kernel::solve(h.clone(), &mut step)?;
        let mut constrained = false;
        for j in slopes.clone() {
            let next = beta[j] + step[j][0];
            if (lower..=0.).contains(&next) {
                continue;
            }
            let fixed = next.clamp(lower, 0.) - beta[j];
            // Eliminate the active coordinate and re-solve the free ones.
            for (i, v) in rhs.iter_mut().enumerate() {
                let entry = &mut h[i.max(j)][i.min(j)];
                v[0] -= *entry * fixed;
                *entry = 0.;
            }
            h[j][j] = 1.;
            rhs[j][0] = fixed;
            constrained = true;
        }
        if constrained {
            kernel::solve(h, &mut rhs)?;
            step = rhs;
        }
        let old = loss(&beta);
        let mut alpha = 1.;
        loop {
            let mut next: Vec<_> = beta
                .iter()
                .zip(&step)
                .map(|(b, d)| b + alpha * d[0])
                .collect();
            for j in slopes.clone() {
                next[j] = next[j].clamp(lower, 0.);
            }
            if step.iter().all(|d| alpha * d[0].abs() < 1e-11) {
                return Ok(beta);
            }
            if loss(&next) < old {
                beta = next;
                break;
            }
            alpha *= 0.5;
        }
    }
    Err("equipment response did not converge".into())
}

fn fit_curve(
    rows: &[(&str, f64, f64, f64)],
    channel: usize,
    pooled: bool,
) -> Result<Curve, String> {
    if rows.is_empty() || channel > 1 {
        return Err("invalid equipment response observations".into());
    }
    let mut levels: Vec<_> = rows.iter().map(|r| r.0.to_owned()).collect();
    levels.sort();
    levels.dedup();
    let n = levels.len();
    let (prior, scale) = if channel == 0 {
        (0.80, 0.04)
    } else {
        (0.78, 0.015)
    };
    let mut data = Vec::with_capacity(rows.len() + 2 * n + 2);
    for &(g, speed, magnitude, target) in rows {
        let mut a = design(&levels, g, speed, pooled);
        for x in &mut a {
            *x *= magnitude / scale;
        }
        data.push((a, (target - magnitude * prior) / scale));
    }
    let p = data[0].0.len();
    for i in 0..p {
        let base = if pooled {
            0.02
        } else {
            match i {
                0 => 0.10,
                1 => 0.06,
                _ => 0.04,
            }
        };
        let mut a = vec![0.; p];
        a[i] = 1. / (base * if channel == 0 { 1. } else { 3. });
        data.push((a, 0.));
    }
    let slopes = if channel == 1 {
        0..0
    } else if pooled {
        n..p
    } else {
        1..2
    };
    let coef = optimize(
        &data,
        slopes,
        if pooled { -0.05 } else { f64::NEG_INFINITY },
    )?;
    Ok(Curve {
        levels,
        coef,
        pooled,
    })
}

fn response(data: &[(Row<'_>, Launch)], variant: &str) -> Result<Vec<Option<Curve>>, String> {
    if variant == "specimen" {
        return Ok(vec![]);
    }
    let pooled = variant.starts_with("pooled_");
    let mut samples = Vec::with_capacity(data.len());
    for (row, y) in data {
        let t = terms(row, variant);
        let normal = row.shot.axes.x_axis;
        let speed = row.shot.delivery[0];
        let dir = unit(y[2], y[1]);
        let observed = dir.dot(normal) * y[0] / speed;
        let f = frame(dir);
        let (sin, cos) = y[4].to_radians().sin_cos();
        let rotation = -cos * f.y_axis + sin * f.z_axis;
        let spin = y[3] * RADIUS / (RPM * 2.5 * speed * MPH);
        let w = t.stick.cross(normal);
        let size = w.length();
        let along = w.dot(rotation) * spin / size.max(EPS);
        samples.push((
            groups(row, variant),
            t.speed,
            [(t.closing, observed - t.closing), (size, along)],
        ));
    }
    let mut curves = vec![None, None];
    for (i, c) in curves.iter_mut().enumerate() {
        if (i == 0 && variant.ends_with("_grip")) || (i == 1 && variant.ends_with("_rebound")) {
            continue;
        }
        let points: Vec<_> = samples
            .iter()
            .map(|(group, speed, pair)| (group[i].as_str(), *speed, pair[i].0, pair[i].1))
            .collect();
        *c = Some(fit_curve(&points, i, pooled)?);
    }
    Ok(curves)
}

fn basis<'a>(
    row: &'a Row<'_>,
    variant: &str,
    curves: &[Option<Curve>],
) -> Result<Basis<'a>, String> {
    let t = terms(row, variant);
    let labels = groups(row, variant);
    let mut gains = [0.8, 0.78];
    for (i, c) in curves.iter().enumerate() {
        let Some(c) = c else {
            continue;
        };
        let a = design(&c.levels, &labels[i], t.speed, c.pooled);
        if a.len() != c.coef.len() || c.coef.iter().any(|x| !x.is_finite()) {
            return Err("invalid equipment coefficients".into());
        }
        gains[i] += dot(&a, &c.coef);
    }
    let gain = t.closing * (1. + gains[0].clamp(0., 1.));
    let limit = 0.23 * gain.max(0.) / t.stick.length().max(EPS);
    let prior = gain * row.shot.axes.x_axis + gains[1].clamp(0., 2.).min(limit) * t.stick;
    Ok(Basis {
        shot: &row.shot,
        prior,
        mobility: Mat::IDENTITY * t.inverse_mass,
    })
}

/// Fit the response and residual only on supported rows in the supplied fold.
/// Observed spin is converted once to preserve R × angular velocity.
pub fn fit(variant: &str, rows: &[Value], labels: &[Launch]) -> Result<Model, String> {
    if !VARIANTS.contains(&variant) || rows.len() != labels.len() {
        return Err("invalid equipment experiment or mismatched labels".into());
    }
    let scale = ball(variant).radius_m / RADIUS;
    let data: Vec<_> = rows
        .iter()
        .zip(labels)
        .filter_map(|(v, &label)| {
            let mut y = label;
            y[3] *= scale;
            Some((read(v)?, y))
        })
        .collect();
    if data.is_empty() || data.iter().any(|(_, y)| y.iter().any(|v| !v.is_finite())) {
        return Err("expected supported deliveries with complete impact targets".into());
    }
    let curves = response(&data, variant)?;
    let mut inputs = Vec::with_capacity(data.len());
    let mut delta = Vec::with_capacity(data.len());
    for (row, y) in &data {
        let encoded = basis(row, variant, &curves)?.encode(*y);
        let gear = row.gear()?;
        delta.push(std::array::from_fn(|i| encoded[i] - gear[i]));
        inputs.push((row.shot.delivery, row.family));
    }
    Ok(Model {
        variant: variant.into(),
        curves,
        local: kernel::fit(NAME, &inputs, &delta)?,
    })
}

/// Return speed in mph, two launch angles in degrees, rpm and axis degrees.
/// Unsupported rows and physically inadmissible impulses keep their positions.
pub fn predict(model: &Model, rows: &[Value]) -> Result<Vec<Option<Launch>>, String> {
    let variant = model.variant.as_str();
    let valid = match model.curves.as_slice() {
        [] => variant == "specimen",
        [normal, grip] => {
            variant != "specimen"
                && normal.is_none() == variant.ends_with("_grip")
                && grip.is_none() == variant.ends_with("_rebound")
                && model.curves.iter().flatten().all(|c| {
                    !c.levels.is_empty()
                        && c.levels.windows(2).all(|a| a[0] < a[1])
                        && c.pooled == variant.starts_with("pooled_")
                })
        }
        _ => false,
    };
    if !VARIANTS.contains(&variant) || model.local.name != NAME || !valid {
        return Err("invalid equipment model".into());
    }
    rows.iter()
        .map(|v| {
            let Some(row) = read(v) else { return Ok(None) };
            let b = basis(&row, variant, &model.curves)?;
            let mut d = kernel::predict(&model.local, row.shot.delivery, row.family)?;
            for (v, g) in d.iter_mut().zip(row.gear()?) {
                *v += g;
            }
            Ok(b.contact(d).ok().map(|mut y| {
                y[3] *= RADIUS / ball(variant).radius_m;
                y
            }))
        })
        .collect()
}

/// Replay the development-only fitted states on the untouched transfer rows,
/// then compare each result to a fresh native fit using development rows only.
/// The checksums identify the archive without exposing field measurements.
#[test]
#[ignore = "requires the private equipment study and evidence under LEAD_RUNS and LEAD_EVIDENCE"]
fn frozen_equipment_parity() {
    use crate::score::Metric;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use std::{env, fs, path::PathBuf};
    let run = PathBuf::from(env::var_os("LEAD_RUNS").expect("set LEAD_RUNS")).join("equipment-03");
    let evidence = PathBuf::from(env::var_os("LEAD_EVIDENCE").expect("set LEAD_EVIDENCE"))
        .join("evidence-v1/shots.jsonl");
    let checked = |p: PathBuf, pin: &str| {
        let data = fs::read(p).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&data)), pin);
        data
    };
    let manifest: Value = serde_json::from_slice(&checked(
        run.join("manifest.json"),
        "72bc2e68c44d2a4cff683766d7fe38f4ecbb7ecc94d964450c5305fffd75106f",
    ))
    .unwrap();
    let load = |file: &str| -> Value {
        serde_json::from_slice(&checked(
            run.join(file),
            manifest["outputs"][file].as_str().unwrap(),
        ))
        .unwrap()
    };
    let states = load("frozen.json");
    let report = load("transfer.json");
    let folds = load("folds.json");
    let fields = [
        "speed_mph",
        "elevation_deg",
        "direction_deg",
        "spin_rpm",
        "axis_deg",
    ];
    let mut rows = Vec::new();
    let mut labels = Vec::new();
    let mut training = Vec::new();
    let mut training_labels = Vec::new();
    for line in String::from_utf8(checked(
        evidence,
        manifest["shots_sha256"].as_str().unwrap(),
    ))
    .unwrap()
    .lines()
    {
        let row: Value = serde_json::from_str(line).unwrap();
        let split = &folds[row["key"].as_str().unwrap()];
        assert_eq!(split[0], row["date"]);
        if row["impact_full_candidate"] != true {
            continue;
        }
        let input = json!({"club":row["club"],"hand":row["hand"],"delivery":row["delivery"]});
        let target = fields.map(|field| row["launch"][field].as_f64().unwrap());
        if split[1] == -1 {
            rows.push(input);
            labels.push(target);
        } else {
            assert!(split[1].as_u64().is_some());
            training.push(input);
            training_labels.push(target);
        }
    }
    assert!(!rows.is_empty());
    for name in VARIANTS {
        let state: Model = Model::deserialize(&states[name]).unwrap();
        assert_eq!(state.variant, name);
        let predictions = predict(&state, &rows).unwrap();
        let native = fit(name, &training, &training_labels).unwrap();
        let refitted = predict(&native, &rows).unwrap();
        assert_eq!(refitted.len(), predictions.len());
        // The archive used a different bounded optimizer. Keep a tighter
        // threshold on the frozen coefficients below than on an independent fit.
        let tolerances = [0.01, 0.01, 0.01, 1., 0.02];
        for (a, b) in refitted.iter().zip(&predictions) {
            assert_eq!(a.is_some(), b.is_some());
            if let (Some(a), Some(b)) = (a, b) {
                for (i, limit) in tolerances.into_iter().enumerate() {
                    let d = (a[i] - b[i]).abs();
                    assert!(d <= limit, "{name} refit {} difference {d}", fields[i]);
                }
            }
        }
        let expected = &report["impact"][name]["overall"];
        assert_eq!(expected["n"], predictions.len());
        assert_eq!(
            expected["no_reads"],
            predictions.iter().filter(|v| v.is_none()).count()
        );
        for (i, field) in fields.into_iter().enumerate() {
            let mut summary = Metric::default();
            for (pred, target) in predictions.iter().zip(&labels) {
                let error = pred.map(|p| {
                    let d = p[i] - target[i];
                    if i == 2 || i == 4 {
                        (d + 180.).rem_euclid(360.) - 180.
                    } else {
                        d
                    }
                });
                summary.add(error, Some(0.));
            }
            let got = summary.report(None);
            assert_eq!(expected["reads"], got["n"]);
            for metric in ["bias", "mae", "p90", "median"] {
                let diff =
                    got[metric].as_f64().unwrap() - expected[field][metric].as_f64().unwrap();
                assert!(
                    diff.abs() < 1e-7,
                    "{name} {field} {metric} difference {diff}"
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "equipment_tests.rs"]
mod tests;
