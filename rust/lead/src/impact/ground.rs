//! Longitudinal fairway response used to fit Lead generation scenes. The
//! simulator target is signed total minus carry. Only incident motion and
//! launch features enter the fitted law, shared with the 3-D scene renderer.
use super::{air, turf, Launch};
use crate::flight::{ground_features, ground_parameters, G, K, STICK};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub const NAME: &str = "conditioned_turf_soft";
const N: usize = 64;

// Planar reduction of the 3-D scene contact. Rim velocity is R * omega_y.
// Use the same signed contact impulse for momentum and angular momentum.
fn rebound([u, down, rim]: [f64; 3], damping: f64, mu: f64) -> [f64; 3] {
    let up = 0.48 * down / (1. + 0.03 * down);
    let retain = 1. / (1. + damping * down);
    let (u, rim) = (u * retain, rim * retain);
    let limit = mu * (down + up);
    let j = ((rim - u) * STICK).clamp(-limit, limit);
    [u + j, up, rim - j / K]
}

pub(super) fn rollout(mut landing: [f64; 3], [damping, mu, a, b]: [f64; 4]) -> Result<f64, String> {
    let mut distance = 0.;
    for _ in 0..16 {
        landing = rebound(landing, damping, mu);
        let [u, up, rim] = landing;
        if up * up < 0.002 * G {
            let j = (rim - u) * STICK;
            distance += (u + 0.5 * j) * j.abs() / (mu * G);
            let speed = u + j;
            distance += speed.signum() * (b / a * speed.powi(2)).ln_1p() / (2. * b);
            return Ok(distance / 0.9144);
        }
        distance += u * 2. * up / G;
    }
    Err("invalid ground state or excessive rebounds".into())
}

pub(super) struct Contact {
    pub(super) landing: [f64; 3],
    pub(super) basis: [f64; 20],
}

impl Contact {
    pub(super) fn new(shot: Launch, hang: f64, angle: f64, terminal: f64) -> Option<Self> {
        if !air::valid_launch(shot)
            || !(hang > 0. && hang <= 20.)
            || !(0.0..=90.).contains(&angle)
            || !terminal.is_finite()
            || terminal < 0.
        {
            return None;
        }
        let (sin, cos) = angle.to_radians().sin_cos();
        let (rim, basis) = ground_features(shot, hang, angle, terminal);
        Some(Self {
            landing: [terminal * cos, terminal * sin, rim],
            basis,
        })
    }

    fn predict(&self, w: &[f64]) -> Result<f64, String> {
        rollout(self.landing, ground_parameters(&self.basis, w)?)
    }
}

/// Predict signed rollout in yards. Terminal speed is supplied by the air
/// solver. The other incident quantities are seconds and degrees down.
pub fn predict(
    state: &Value,
    shot: Launch,
    hang: f64,
    angle: f64,
    terminal: f64,
) -> Result<Option<f64>, String> {
    let weights = Vec::<f64>::deserialize(&state["weights"]).map_err(|e| e.to_string())?;
    let n = match state["name"].as_str() {
        Some(NAME) if state["converged"] == true => N,
        Some("fairway") => 4,
        _ => return Err("unsupported or unconverged ground state".into()),
    };
    if weights.len() != n || weights.iter().any(|x| !x.is_finite()) {
        return Err("invalid ground weights".into());
    }
    Contact::new(shot, hang, angle, terminal)
        .map(|r| r.predict(&weights))
        .transpose()
}

/// Fit normalized history already restricted to the requested training dates.
/// The supplied frozen air law sees only the first five launch measurements.
pub fn fit(rows: &[Value], law: &air::Model) -> Result<Value, String> {
    let mut dates = Vec::new();
    let mut data = vec![];
    let mut targets = vec![];
    for row in rows {
        let values = &row["normalized"];
        if values.is_null() {
            continue;
        }
        if values.as_array().is_none_or(|x| x.len() != 11) {
            return Err("expected normalized launch and flight plus total".into());
        }
        if values[10].is_null() {
            continue;
        }
        let mut v = <[f64; 11]>::deserialize(values).map_err(|e| e.to_string())?;
        let shot = [v[0], v[1], v[2], v[3], v[4]];
        let Some((_, terminal)) = air::predict_with_speed(law, shot)? else {
            continue;
        };
        if Contact::new(shot, v[8], v[9], terminal).is_none() {
            continue;
        }
        let date = row["date"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("missing date")?;
        let target = v[10] - v[5];
        if !target.is_finite() {
            return Err("invalid rollout target".into());
        }
        dates.push(date.to_owned());
        v[10] = terminal;
        data.push(v);
        targets.push(target);
    }
    let days: BTreeSet<_> = dates.iter().collect();
    if days.len() < 2 {
        return Err("ground needs more supported training dates".into());
    }
    let state = turf::fit(NAME, 0, &data, &targets, &dates)?;
    if state["converged"] != true {
        return Err("conditioned turf fit did not converge".into());
    }
    Ok(json!({"variant":NAME,"rows":data.len(),"dates":days, "state":state}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight::GROUND_PRIOR;

    #[test]
    #[ignore = "requires private LEAD_EVIDENCE with lead-fit-02 and original normalized sources"]
    fn archived_ground_refit() {
        use crate::impact::study::{digest, join};
        use std::{env, fs, path::PathBuf};
        let root = PathBuf::from(env::var_os("LEAD_EVIDENCE").expect("set LEAD_EVIDENCE"));
        let checked = |path: &str, pin: &str| {
            let bytes = fs::read(root.join(path)).unwrap();
            assert_eq!(digest(&bytes), pin);
            bytes
        };
        let manifest: Value = serde_json::from_slice(&checked(
            "runs/dec29-04/manifest.json",
            "6c00192854a26f871ecaed902903c8ac2486f60942af8d1d38a6a11495e3f850",
        ))
        .unwrap();
        let archive: Value = serde_json::from_slice(&checked(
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
        let flight = &archive["flight"];
        let through = flight["through"].as_str().unwrap();
        rows.retain(|r| r["date"].as_str().unwrap() <= through);
        // Hold the archived air solver fixed to isolate the turf optimizer.
        let law = air::Model::deserialize(&flight["air"]["state"]).unwrap();
        let old = &flight["ground"];
        let fresh = fit(&rows, &law).unwrap();
        assert_eq!(old["dates"], fresh["dates"]);
        assert_eq!(old["rows"], fresh["rows"]);
        let mut count = 0;
        let mut worst = 0_f64;
        for row in rows {
            let v = &row["normalized"];
            if v[10].is_null() {
                continue;
            }
            let shot = std::array::from_fn(|i| v[i].as_f64().unwrap());
            let Some((_, speed)) = air::predict_with_speed(&law, shot).unwrap() else {
                continue;
            };
            let evaluate = |m: &Value| {
                predict(
                    &m["state"],
                    shot,
                    v[8].as_f64().unwrap(),
                    v[9].as_f64().unwrap(),
                    speed,
                )
                .unwrap()
            };
            let (a, b) = (evaluate(old), evaluate(&fresh));
            assert_eq!(a.is_some(), b.is_some());
            if let (Some(a), Some(b)) = (a, b) {
                assert!(a.is_finite() && b.is_finite());
                worst = worst.max((a - b).abs());
                count += 1;
            }
        }
        eprintln!("Ground refit on {count} landings, maximum rollout difference {worst} yd, {} evaluations",fresh["state"]["evaluations"]);
        assert_eq!(count, 553);
        assert!(worst < 0.01, "maximum rollout difference {worst} yd");
    }

    #[test]
    fn fairway_rebound_signed_skid_and_roll() {
        let samples = [
            (
                [24., 17., -9.],
                [9.649952696310311, 5.403973509933775, 9.649952696310315],
            ),
            (
                [4., 27., -12.],
                [-0.3157063930544597, 7.160220994475138, -0.315706393054459],
            ),
            (
                [44., 3., -7.],
                [38.81137614678899, 1.3211009174311925, -2.5330275229357784],
            ),
        ];
        for (src, want) in samples {
            let got = rebound(src, GROUND_PRIOR[0], GROUND_PRIOR[1]);
            for (a, b) in got.into_iter().zip(want) {
                assert!((a - b).abs() < 1e-12)
            }
        }
        assert!(rollout(samples[1].0, GROUND_PRIOR).unwrap() < 0.);
        let rolling = (0.025_f64 * 100. / 1.55).ln_1p() / 0.05;
        let skid = 12. * 4. / (0.36 * G);
        for (src, want) in [
            ([10., 0., 10.], rolling),
            ([14., 0., 0.], rolling + skid),
            ([0.; 3], 0.),
        ] {
            assert!((rollout(src, GROUND_PRIOR).unwrap() * 0.9144 - want).abs() < 1e-10);
        }
    }

    #[test]
    fn conserved_impulse_and_dissipation() {
        for i in 0..1024 {
            let f = |p| f64::from((p * i) % 1024) / 1024.;
            let raw = [100. * f(17) - 50., 50. * f(197), 70. * f(29) - 35.];
            let [u, d, rim] = raw;
            let damping = 0.001 + 0.179 * f(71);
            let mu = 0.15 + 0.8 * f(31);
            let [v, up, wheel] = rebound(raw, damping, mu);
            let keep = 1. / (1. + damping * d);
            let j = v - u * keep;
            assert!(v * v + up * up + K * wheel * wheel <= u * u + d * d + K * rim * rim + 1e-11);
            assert!((j + K * (wheel - rim * keep)).abs() < 1e-12);
            assert!(j.abs() <= mu * (up + d) + 1e-12);
            assert!((v - wheel) * (u - rim) >= -1e-11);
        }
    }

    #[test]
    fn training_roundtrip_excludes_missing_totals_and_ignores_apex() {
        let law = air::Model::physics();
        let mut rows = vec![];
        let shots = [
            ([150., 12., 0., 2700., 2.], 6., 32.),
            ([100., 22., 3., 5400., -10.], 5., 41.),
            ([80., 34., -2., 8800., 0.], 4., 53.),
            ([70., 8., 0., 500., 20.], 1., 12.),
        ];
        let mut examples = vec![];
        for (i, (shot, t, a)) in shots.into_iter().enumerate() {
            let (_, speed) = air::predict_with_speed(&law, shot).unwrap().unwrap();
            let control = Contact::new(shot, t, a, speed)
                .unwrap()
                .predict(&[0.; 4])
                .unwrap();
            let target = 0.7 * control;
            let mut normalized = shot.to_vec();
            normalized.extend([100., 0., 12., t, a, 100. + target]);
            rows.push(json!({"date":format!("2026-01-0{}",i+1),"normalized":normalized}));
            examples.push((shot, t, a, speed, control, target));
        }
        rows.push(json!({"date":"2026-01-06","normalized":null}));
        let mut missing = rows[0].clone();
        missing["normalized"][10] = Value::Null;
        rows.push(missing);
        let out = fit(&rows, &law).unwrap();
        assert_eq!(out["rows"], 4);
        assert_eq!(out["dates"].as_array().unwrap().len(), 4);
        let state: Value = serde_json::from_str(&out["state"].to_string()).unwrap();
        let mut gains = 0.;
        for (shot, t, a, speed, control, target) in examples {
            let pred = predict(&state, shot, t, a, speed).unwrap().unwrap();
            gains += (control - target).abs() - (pred - target).abs();
            assert!(predict(&state, shot, 0., a, speed).unwrap().is_none());
        }
        assert!(gains > 0.);
        rows[1]["normalized"][7] = json!(999.);
        rows[1]["normalized"][6] = json!(-30.);
        assert_eq!(fit(&rows, &law).unwrap(), out);
        assert!(fit(&rows[..1], &law).is_err());
    }
}
