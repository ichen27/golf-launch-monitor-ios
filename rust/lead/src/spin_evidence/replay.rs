//! Chronological replay of frozen strike, rotation and flight cues. Target
//! labels only determine training residuals and the later error summaries.
use super::{
    burst::tilt, delivery::wrap, json, simulation::direction, BTreeMap, Path, Result, Value,
};
use crate::{impact::kernel, npz::Reader};
use std::array::from_fn;

pub type Row = [f64; 4];
pub type Pose = [f64; 18];
pub type Prediction = BTreeMap<&'static str, Vec<Row>>;
pub type Split = (Vec<usize>, Vec<usize>);
type Mask = [bool; 4];
type Launch = [f64; 3];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Blocks,
    LastThird,
    Rolling,
}

impl Protocol {
    fn splits(self, n: usize) -> Result<(Vec<usize>, Vec<Split>)> {
        if n < 15 {
            return Err("expected at least 15 aligned attempts".into());
        }
        let mut folds = vec![];
        let first = match self {
            Self::Blocks => {
                let mut start = 0;
                for i in 0..5 {
                    let end = start + n / 5 + usize::from(i < n % 5);
                    folds.push(((0..start).chain(end..n).collect(), (start..end).collect()));
                    start = end;
                }
                0
            }
            Self::LastThird => {
                let k = n * 2 / 3;
                folds.push(((0..k).collect(), (k..n).collect()));
                k
            }
            Self::Rolling => {
                if n <= 15 {
                    return Err("rolling evaluation requires more than 15 shots".into());
                }
                for i in (15..n).step_by(6) {
                    folds.push(((0..i).collect(), (i..n.min(i + 6)).collect()));
                }
                15
            }
        };
        Ok(((first..n).collect(), folds))
    }
}

fn valid<const N: usize>(rows: &[[f64; N]], length: usize) -> bool {
    rows.len() == length && rows.iter().flatten().all(|v| !v.is_infinite())
}

fn check(base: &[Row], truth: &[Row]) -> Result<()> {
    if !valid(base, truth.len())
        || !valid(truth, base.len())
        || base.iter().chain(truth).any(|v| v[2] < 0.)
    {
        return Err("expected aligned rows, nonnegative spin and NaN for missing data".into());
    }
    Ok(())
}

fn finite<const N: usize>(row: &[f64; N]) -> bool {
    row.iter().all(|v| v.is_finite())
}
fn complete<const N: usize>(v: &[[f64; N]]) -> Vec<[f64; N]> {
    v.iter()
        .map(|x| if finite(x) { *x } else { [f64::NAN; N] })
        .collect()
}

pub fn residual(truth: Row, base: Row) -> Row {
    let mut d = from_fn(|i| truth[i] - base[i]);
    d[3] = wrap(d[3]);
    d
}

/// The centered ridge correction has no intercept. Each target has its own
/// training mask. A missing cue or missing original estimate is never filled.
pub fn adjust<const N: usize>(
    base: &[Row],
    truth: &[Row],
    features: &[[f64; N]],
    folds: &[Split],
) -> Result<(Vec<Row>, Vec<Mask>)> {
    check(base, truth)?;
    let n = base.len();
    if !valid(features, n) || N == 0 {
        return Err("invalid cue matrix".into());
    }
    let mut result = base.to_vec();
    let mut applied = vec![[false; 4]; n];
    for (pool, held) in folds {
        if pool.iter().chain(held).any(|&i| i >= n) || pool.iter().any(|i| held.contains(i)) {
            return Err("invalid or overlapping training and held indices".into());
        }
        for j in 0..4 {
            let train = pool
                .iter()
                .copied()
                .filter(|&i| {
                    finite(&features[i]) && truth[i][j].is_finite() && base[i][j].is_finite()
                })
                .collect::<Vec<_>>();
            if train.len() < 10 {
                continue;
            }
            let mean: [f64; N] = from_fn(|k| {
                train.iter().map(|&i| features[i][k]).sum::<f64>() / train.len() as f64
            });
            let scale: [f64; N] = from_fn(|k| {
                let sd = (train
                    .iter()
                    .map(|&i| (features[i][k] - mean[k]).powi(2))
                    .sum::<f64>()
                    / train.len() as f64)
                    .sqrt();
                if sd < 1e-6 {
                    1.
                } else {
                    sd
                }
            });
            let z = |i: usize| from_fn::<_, N, _>(|k| (features[i][k] - mean[k]) / scale[k]);
            let mut gram = vec![vec![0.; N]; N];
            let mut weights = [[0.; 1]; N];
            for i in train {
                let values = z(i);
                let d = residual(truth[i], base[i])[j];
                for (k, &x) in values.iter().enumerate() {
                    weights[k][0] += x * d;
                    for (a, b) in gram[k].iter_mut().zip(values) {
                        *a += x * b;
                    }
                }
            }
            for (k, row) in gram.iter_mut().enumerate() {
                row[k] += 20.;
            }
            kernel::solve(gram, &mut weights)?;
            for &i in held {
                if finite(&features[i]) && base[i][j].is_finite() {
                    result[i][j] += z(i)
                        .iter()
                        .zip(weights)
                        .map(|(v, w)| v.clamp(-3., 3.) * w[0])
                        .sum::<f64>();
                    applied[i][j] = true;
                }
            }
        }
    }
    for (v, mask) in result.iter_mut().zip(&applied) {
        if v[2] < 0. {
            v[2] = 0.;
        }
        if mask[3] {
            v[3] = wrap(v[3]);
        }
    }
    Ok((result, applied))
}

fn report(pred: &[Row], truth: &[Row], mask: &[Mask]) -> Value {
    let mut n = [0usize; 4];
    let mut total = [0.; 4];
    let mut joint = 0;
    for ((&guess, &target), m) in pred.iter().zip(truth).zip(mask) {
        let d = residual(target, guess).map(f64::abs);
        for j in 0..4 {
            if m[j] && d[j].is_finite() {
                n[j] += 1;
                total[j] += d[j];
            }
        }
        joint += i32::from(m[2] && m[3] && d[2] < 100. && d[3] < 1.);
    }
    let mae = from_fn::<_, 4, _>(|j| (n[j] > 0).then(|| total[j] / n[j] as f64));
    json!({"n":n,"mae":mae,"joint_spin_passes":joint})
}

fn mask(rows: &[usize], n: usize) -> Vec<Mask> {
    let mut m = vec![[false; 4]; n];
    for &i in rows {
        m[i] = [true; 4];
    }
    m
}

pub fn rotation(base: &[Row], truth: &[Row], cue: &[Row], protocol: Protocol) -> Result<Value> {
    let n = base.len();
    if !valid(cue, n) {
        return Err("expected aligned rotation cues".into());
    }
    let (rows, folds) = protocol.splits(n)?;
    let mask = mask(&rows, n);
    let cue = complete(cue);
    let mut out = json!({});
    let pair = |start: usize| {
        cue.iter()
            .map(|c| [c[start], c[start + 1]])
            .collect::<Vec<_>>()
    };
    for (name, (pred, applied)) in [
        ("before", adjust(base, truth, &pair(0), &folds)?),
        ("change", adjust(base, truth, &pair(2), &folds)?),
        ("both", adjust(base, truth, &cue, &folds)?),
    ] {
        out[name] = json!({"all_shots":report(&pred,truth,&mask),"before_adjustment":report(base,truth,&applied),"after_adjustment":report(&pred,truth,&applied)});
    }
    Ok(
        json!({"attempts":rows.len(),"cue_reads":rows.iter().filter(|&&i|finite(&cue[i])).count(),"baseline":report(base,truth,&mask),"models":out}),
    )
}

pub fn delivery_axis(launch: Launch, pose: &Pose) -> f64 {
    let [speed, elevation, yaw] = launch;
    let (attack, path) = (pose[6], pose[7]);
    if speed > 0.
        && finite(pose)
        && direction(yaw, elevation)
            .cross(direction(path, attack))
            .length()
            > 1e-6
    {
        tilt(launch, attack, path)
    } else {
        f64::NAN
    }
}

#[derive(Clone)]
pub struct Replay {
    pub base: Vec<Row>,
    pub truth: Vec<Row>,
    pub pose: Vec<Pose>,
    pub flight: Vec<Row>,
    pub difference: Option<Vec<Pose>>,
    pub launch: Option<Vec<Launch>>,
    pub wood: Option<Vec<f64>>,
}

impl Replay {
    pub fn load(path: &Path) -> Result<Self> {
        let mut reader = Reader::open(path)?;
        Ok(Self {
            base: reader.rows("base")?,
            truth: reader.rows("truth")?,
            pose: reader.rows("pose")?,
            flight: reader.rows("flight")?,
            difference: reader
                .contains("difference")
                .then(|| reader.rows("difference"))
                .transpose()?,
            launch: reader
                .contains("launch")
                .then(|| reader.rows("launch"))
                .transpose()?,
            wood: reader
                .contains("wood")
                .then(|| reader.vector("wood"))
                .transpose()?,
        })
    }

    pub fn predictions(&self, protocol: Protocol) -> Result<(Vec<usize>, Prediction)> {
        let base = &self.base;
        let truth = &self.truth;
        let n = base.len();
        let (rows, folds) = protocol.splits(n)?;
        check(base, truth)?;
        if !valid(&self.pose, n)
            || !valid(&self.flight, n)
            || self.difference.as_ref().is_some_and(|d| !valid(d, n))
            || self.launch.as_ref().is_some_and(|v| {
                !valid(v, n) || self.difference.is_none() || v.iter().any(|r| r[0] <= 0.)
            })
            || self.wood.as_ref().is_some_and(|v| {
                v.len() != n
                    || self.launch.is_none()
                    || v.iter().any(|x| !x.is_nan() && !matches!(*x, 0. | 1.))
            })
        {
            return Err(
                "expected aligned pose, cues, positive launch and dependent wood flags".into(),
            );
        }
        let q = complete(&self.pose);
        let f = complete(&self.flight);
        let mut out = Prediction::new();
        out.insert("baseline", base.clone());
        let mut direct = base.clone();
        for &i in &rows {
            for j in 0..2 {
                if direct[i][j].is_finite() && q[i][j].is_finite() {
                    direct[i][j] = 1000. * q[i][j];
                }
            }
        }
        let combined_cues = |poses: &[Pose]| {
            poses
                .iter()
                .zip(&f)
                .map(|(p, v)| [v[0], v[1], p[14], p[15]])
                .collect::<Vec<_>>()
        };
        let pose = q
            .iter()
            .map(|p| [p[0], p[1], p[11], p[12], p[13], p[14], p[15]])
            .collect::<Vec<_>>();
        let recoil = q.iter().map(|p| [p[14], p[15]]).collect::<Vec<_>>();
        let pairs = |k: usize| f.iter().map(|v| [v[k], v[k + 1]]).collect::<Vec<_>>();
        out.insert("pose", adjust(base, truth, &pose, &folds)?.0);
        out.insert("recoil", adjust(base, truth, &recoil, &folds)?.0);
        out.insert("anchored", adjust(base, truth, &pairs(0), &folds)?.0);
        out.insert("free", adjust(base, truth, &pairs(2), &folds)?.0);
        out.insert(
            "flight_recoil",
            adjust(base, truth, &combined_cues(&q), &folds)?.0,
        );
        let mut combined = out["pose"].clone();
        for i in 0..n {
            combined[i][0] = direct[i][0];
            combined[i][2] = out["flight_recoil"][i][2];
        }
        out.insert("direct", direct);
        out.insert("combined", combined.clone());
        if let Some(d) = &self.difference {
            let other = complete(d);
            let mut mixed = combined;
            let fitted = adjust(base, truth, &combined_cues(&other), &folds)?.0;
            for i in 0..n {
                mixed[i][1] = base[i][1];
                mixed[i][2] = fitted[i][2];
            }
            for &i in &rows {
                if other[i][1].is_finite() && base[i][1].is_finite() {
                    mixed[i][1] = 1000. * other[i][1];
                }
            }
            out.insert("dual", mixed.clone());
            if let Some(launch) = &self.launch {
                let axis = |poses: &[Pose]| {
                    launch
                        .iter()
                        .zip(poses)
                        .map(|(&l, p)| delivery_axis(l, p))
                        .collect::<Vec<_>>()
                };
                let a = axis(&q);
                let d = axis(&other);
                for (name, joint_name) in [("plane", "dual_plane"), ("blend", "dual_blend")] {
                    let mut plain = base.clone();
                    let mut joint = mixed.clone();
                    for &i in &rows {
                        let axis = base[i][3];
                        let mid = d[i] + 0.5 * wrap(a[i] - d[i]);
                        let candidate = if name == "plane" {
                            d[i]
                        } else {
                            axis + 0.5 * wrap(mid - axis)
                        };
                        if axis.is_finite() && candidate.is_finite() {
                            plain[i][3] = wrap(candidate);
                        }
                        joint[i][3] = plain[i][3];
                    }
                    out.insert(name, plain);
                    out.insert(joint_name, joint);
                }
                if let Some(woods) = &self.wood {
                    let mut plain = mixed.clone();
                    for (p, b) in plain.iter_mut().zip(base) {
                        p[2..].copy_from_slice(&b[2..]);
                    }
                    let mut joint = mixed;
                    for &i in &rows {
                        if [base[i][3], woods[i], d[i], q[i][0]]
                            .iter()
                            .all(|v| v.is_finite())
                        {
                            plain[i][3] = wrap(
                                d[i] - 1000. * q[i][0] * if woods[i] == 1. { 0.5 } else { 0.12 },
                            );
                        }
                        if other[i][1].is_finite() && base[i][2].is_finite() {
                            plain[i][2] = (base[i][2] - 35000. * other[i][1]).max(0.);
                        }
                        joint[i][3] = plain[i][3];
                    }
                    out.insert("gear", plain);
                    out.insert("dual_gear", joint);
                }
            }
        }
        Ok((rows, out))
    }

    pub fn compare(&self, protocol: Protocol) -> Result<Value> {
        let (rows, pred) = self.predictions(protocol)?;
        let held = mask(&rows, self.base.len());
        let mut models = json!({});
        for (name, p) in pred {
            models[name] = report(&p, &self.truth, &held);
        }
        Ok(
            json!({"attempts":rows.len(),"pose_reads":rows.iter().filter(|&&i|finite(&self.pose[i])).count(),
            "flight_reads":rows.iter().filter(|&&i|finite(&self.flight[i])).count(),
            "difference_reads":self.difference.as_ref().map(|d|rows.iter().filter(|&&i|finite(&d[i])).count()),
            "models":models}),
        )
    }

    pub fn reports(&self) -> Result<Value> {
        let mut reports = json!({"blocks":self.compare(Protocol::Blocks)?,"last_third":self.compare(Protocol::LastThird)?});
        if self.base.len() > 15 {
            reports["rolling"] = self.compare(Protocol::Rolling)?;
        }
        Ok(reports)
    }
}

pub fn run(args: &[String], use_pose: bool) -> Result<()> {
    let [file] = args else {
        return Err("expected one chronological replay NPZ".into());
    };
    let path = Path::new(file);
    let report = if use_pose {
        Replay::load(path)?.reports()?
    } else {
        let mut r = Reader::open(path)?;
        let (base, truth, cue) = (r.rows("base")?, r.rows("truth")?, r.rows("cue")?);
        json!({"blocks":rotation(&base,&truth,&cue,Protocol::Blocks)?,
            "last_third":rotation(&base,&truth,&cue,Protocol::LastThird)?})
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
    );
    Ok(())
}

#[cfg(test)]
mod tests;
