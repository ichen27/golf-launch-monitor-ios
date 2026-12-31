//! Earlier eight-input spin transfer benchmark. Shots with an exceptional
//! contact normal are classified separately from centered impact.
use super::{
    attribute_inputs,
    boost::{Boost, Loss},
    eight_inputs, json, score,
    simulation::{direction, simulated},
    study::selected,
    Data, Inputs, Pair, Path, Result, Session, Value,
};
use crate::{impact::contact::random::Rng, npz::Reader};
use glam::DVec3 as V;
use std::f64::consts::PI;

pub fn geometry(x: [f64; 8]) -> Result<(Pair, [f64; 19])> {
    let [mph, elevation, yaw, head, attack, path, loft, relative] = x;
    if !x.iter().all(|v| v.is_finite()) || mph <= 0. || head <= 0. || elevation.abs() >= 90. {
        return Err(
            "expected eight finite measurements, positive speeds and elevation within 90 degrees"
                .into(),
        );
    }
    let ball = direction(yaw, elevation);
    let club = direction(path, attack);
    let normal = direction(path + relative, loft);
    let right = V::Z.cross(ball).normalize();
    let up = ball.cross(right);
    let rpm = ball.cross(normal).length() * mph * 0.44704 * 2.5 / 0.021335 * 30. / PI;
    let plane = club.cross(ball);
    let axis = plane.dot(up).atan2(-plane.dot(right)).to_degrees();
    let sine = plane.length();
    let mut f = [0.; 19];
    f[..8].copy_from_slice(&x);
    f[8..].copy_from_slice(&[
        sine,
        head * sine,
        mph * sine,
        elevation - attack,
        yaw - path,
        loft - elevation,
        mph / head,
        rpm,
        axis,
        head * (loft - attack).to_radians().sin(),
        head * relative.to_radians().sin(),
    ]);
    Ok(([rpm, axis], f))
}

pub struct Hybrid {
    gate: Boost<19>,
    fallback: Boost<19>,
}

impl Hybrid {
    pub fn fit(x: &[[f64; 8]], y: &[Pair]) -> Result<Self> {
        if x.len() != y.len() || y.iter().flatten().any(|v| !v.is_finite()) {
            return Err("expected a spin magnitude and axis for each shot".into());
        }
        let (mut features, mut unusual, mut fallback, mut rates) = (
            Vec::with_capacity(x.len()),
            Vec::with_capacity(x.len()),
            vec![],
            vec![],
        );
        for (&v, &[truth, _]) in x.iter().zip(y) {
            let ([rpm, _], f) = geometry(v)?;
            features.push(f);
            let odd = (rpm - truth).abs() > 1.;
            unusual.push(f64::from(odd));
            if odd {
                fallback.push(f);
                rates.push(truth);
            }
        }
        if fallback.is_empty() || fallback.len() == x.len() {
            return Err("need both centered and unusual contacts".into());
        }
        Ok(Self {
            gate: Boost::fit(&features, &unusual, Loss::Binary, 100, 31, 20)?,
            fallback: Boost::fit(&fallback, &rates, Loss::Squared, 160, 31, 20)?,
        })
    }

    pub fn frozen() -> Result<Self> {
        let train = simulated(217500, 74101)?;
        Self::fit(&train.x, &train.y)
    }

    pub fn predict(&self, x: &[[f64; 8]]) -> Result<Vec<Pair>> {
        x.iter()
            .map(|&v| {
                let (mut spin, f) = geometry(v)?;
                if self.gate.predict(&f) > 0. {
                    spin[0] = self.fallback.predict(&f).max(0.);
                }
                Ok(spin)
            })
            .collect()
    }

    fn estimate(&self, x: &[Inputs]) -> Result<Vec<Pair>> {
        let mut out = vec![[f64::NAN; 2]; x.len()];
        for (i, &row) in x.iter().enumerate() {
            let v = eight_inputs(row);
            if v.iter().all(|x| x.is_finite()) && v[0] > 0. && v[3] > 0. && v[1].abs() < 90. {
                out[i] = self.predict(&[v])?[0];
            }
        }
        Ok(out)
    }

    pub fn previous_model(
        &self,
        session: &Session,
        check: &Data,
        extra: Option<&Path>,
    ) -> Result<(Vec<Pair>, Value)> {
        session.validate()?;
        let reference = self.estimate(&session.reference)?;
        let phone = self.estimate(&session.phone)?;
        let mask = reference
            .iter()
            .zip(&phone)
            .map(|(a, b)| a.iter().chain(b).all(|v| v.is_finite()))
            .collect::<Vec<_>>();
        let truth = selected(&session.truth, &mask);
        let mut report = json!({
            "phone":score(&phone,&session.truth)?,
            "reference":score(&reference,&session.truth)?,
            "common_phone":score(&selected(&phone,&mask),&truth)?,
            "common_reference":score(&selected(&reference,&mask),&truth)?,
            "simulated":score(&self.estimate(&check.x)?,&check.y)?,
            "replacements":attribute_inputs(&selected(&session.phone,&mask),&selected(&session.reference,&mask),&truth,|x|self.estimate(x))?
        });
        if let Some(path) = extra {
            let mut archive = Reader::open(path)?;
            report["archive"] = score(&self.predict(&archive.rows("x")?)?, &archive.rows("y")?)?;
        }
        Ok((phone, report))
    }
}

fn motion_features([s, a, b, v, attack, path]: [f64; 6]) -> [f64; 13] {
    [
        s,
        a,
        b,
        v,
        attack,
        path,
        s * a.to_radians().sin(),
        s * a.to_radians().cos(),
        s / v,
        a - attack,
        b - path,
        v * (a - attack).to_radians().sin(),
        v * (b - path).to_radians().sin(),
    ]
}

fn validate(x: &[[f64; 6]]) -> Result<()> {
    if x.is_empty()
        || x.iter()
            .any(|v| v[0] <= 0. || v[3] <= 0. || !v.iter().all(|x| x.is_finite()))
    {
        return Err("expected six finite measurements with positive ball and club speeds".into());
    }
    Ok(())
}

pub struct MotionSpin([Boost<13>; 2]);

impl MotionSpin {
    pub fn fit(x: &[[f64; 6]], y: &[Pair], copies: usize, perturb: bool) -> Result<Self> {
        validate(x)?;
        if copies == 0
            || x.len() != y.len()
            || y.iter()
                .any(|v| v[0] < 0. || !v.iter().all(|x| x.is_finite()))
        {
            return Err("need a positive copy count and complete spin labels".into());
        }
        let n = x
            .len()
            .checked_mul(copies)
            .ok_or("too many motion copies")?;
        let mut rng = Rng::new(101);
        let mut features = Vec::with_capacity(n);
        let mut a = Vec::with_capacity(n);
        let mut b = Vec::with_capacity(n);
        for _ in 0..copies {
            for (&row, &[rpm, axis]) in x.iter().zip(y) {
                let mut v = row;
                if perturb {
                    for (p, scale) in v.iter_mut().zip([5., 2., 3., 5., 2., 3.5]) {
                        *p += scale * rng.normal();
                    }
                    v[3] = v[3].max(3.);
                }
                features.push(motion_features(v));
                let (s, c) = axis.to_radians().sin_cos();
                a.push(rpm * c);
                b.push(rpm * s);
            }
        }
        Ok(Self([
            Boost::fit(&features, &a, Loss::Squared, 100, 15, 10)?,
            Boost::fit(&features, &b, Loss::Squared, 100, 15, 10)?,
        ]))
    }

    pub fn predict(&self, x: &[[f64; 6]]) -> Result<Vec<Pair>> {
        validate(x)?;
        Ok(x.iter()
            .map(|&v| {
                let row = motion_features(v);
                let a = self.0[0].predict(&row);
                let b = self.0[1].predict(&row);
                [a.hypot(b), b.atan2(a).to_degrees()]
            })
            .collect())
    }
}

pub fn summary(pred: &[Pair], truth: &[Pair]) -> Result<Value> {
    let s = score(pred, truth)?;
    if truth.is_empty() || s["reads"] != truth.len() {
        return Err("need complete predictions and references".into());
    }
    Ok(json!({"n":truth.len(),"mae":s["mae"],"p90":s["p90"],"both":s["joint"]}))
}

pub fn benchmark(model: &Hybrid, count: usize, seed: u32) -> Result<Value> {
    let data = simulated(count, seed)?;
    let pred = model.predict(&data.x)?;
    let mut report = json!({"ideal":summary(&pred,&data.y)?});
    for name in ["thin", "shank"] {
        let mask = data.kinds.iter().map(|&k| k == name).collect::<Vec<_>>();
        report[name] = summary(&selected(&pred, &mask), &selected(&data.y, &mask))?;
    }
    let mut rng = Rng::new(3120);
    let noise = (0..count)
        .map(|_| [3., 1.5, 1.5, 3., 2., 2., 2., 2.].map(|v| v * rng.normal()))
        .collect::<Vec<_>>();
    for (name, factor) in [("noise_0.05", 0.05), ("noise_0.1", 0.1), ("noise_1.0", 1.)] {
        let observed = data
            .x
            .iter()
            .zip(&noise)
            .map(|(x, z)| {
                let mut row = std::array::from_fn(|i| x[i] + factor * z[i]);
                row[0] = row[0].max(0.1);
                row[3] = row[3].max(0.1);
                row
            })
            .collect::<Vec<_>>();
        report[name] = summary(&model.predict(&observed)?, &data.y)?;
    }
    Ok(report)
}

/// Reproduce the earlier diagnostic report without exposing a deprecated
/// model-selection command. Evaluation archives never enter the synthetic fit.
pub fn transfer_report(reference: Option<&Path>, motion: Option<&Path>) -> Result<Value> {
    let train = simulated(217500, 74101)?;
    let model = Hybrid::fit(&train.x, &train.y)?;
    let mut report = json!({});
    for (name, n, seed) in [
        ("development", 17400, 74151),
        ("spin_prior", 870, 74102),
        ("transfer", 43500, 75101),
        ("fresh", 43500, 74191),
    ] {
        report[name] = benchmark(&model, n, seed)?;
    }
    if let Some(path) = reference {
        let mut data = Reader::open(path)?;
        report["reference"] = summary(&model.predict(&data.rows("x")?)?, &data.rows("y")?)?;
    }
    let six = |rows: &[[f64; 8]]| {
        rows.iter()
            .map(|x| std::array::from_fn(|i| x[i]))
            .collect::<Vec<[f64; 6]>>()
    };
    let fresh = simulated(43500, 74191)?;
    let mut checks = vec![("fresh", six(&fresh.x), fresh.y)];
    let mut history = vec![];
    let mut targets = vec![];
    if let Some(path) = motion {
        let mut data = Reader::open(path)?;
        history = data.rows("train_x")?;
        targets = data.rows("train_y")?;
        checks.push(("reference", data.rows("test_x")?, data.rows("test_y")?));
    }
    let evaluate = |model: &MotionSpin| -> Result<Value> {
        let mut scores = json!({});
        for (name, x, y) in &checks {
            scores[*name] = summary(&model.predict(x)?, y)?;
        }
        Ok(scores)
    };
    let mut inputs = six(&train.x);
    let mut labels = train.y;
    report["motion_clean"] = evaluate(&MotionSpin::fit(&inputs, &labels, 1, false)?)?;
    report["motion_noisy"] = evaluate(&MotionSpin::fit(&inputs, &labels, 1, true)?)?;
    if motion.is_some() {
        let measured = MotionSpin::fit(&history, &targets, 20, true)?;
        report["motion_history"] = evaluate(&measured)?;
        let repeats =
            ((inputs.len() as f64 / history.len() as f64).round_ties_even() as usize).max(1);
        for _ in 0..repeats {
            inputs.extend_from_slice(&history);
            labels.extend_from_slice(&targets);
        }
        let mixed = MotionSpin::fit(&inputs, &labels, 1, true)?;
        report["motion_mixed"] = evaluate(&mixed)?;
        for (name, x, y) in &checks {
            let p = measured
                .predict(x)?
                .into_iter()
                .zip(mixed.predict(x)?)
                .map(|(a, b)| [a[0], b[1]])
                .collect::<Vec<_>>();
            report["motion_split"][*name] = summary(&p, y)?;
        }
    }
    Ok(report)
}
