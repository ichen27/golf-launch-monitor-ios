//! Compare two motion exports at matched keys of the filtered inertial take.
//! The club and fingers have no independent observations in this study.
use super::*;
use crate::video_club::NAMES;
use std::ops::Range;

const METRICS: [&str; 5] = [
    "pelvis_deg",
    "shoulders_deg",
    "spine_deg",
    "lead_deg",
    "trail_deg",
];
struct Pose {
    angles: [f64; 5],
    wrist: V,
}
impl Pose {
    fn record(&self) -> Value {
        let mut value = json!({"wrist_arm_lengths":self.wrist.to_array()});
        for (name, v) in METRICS.into_iter().zip(self.angles) {
            value[name] = json!(v);
        }
        value
    }
}

fn body_metrics(xyz: &[Body]) -> Result<Vec<Pose>> {
    if xyz.is_empty() || xyz.iter().flatten().any(|v| !v.is_finite()) {
        return Err("expected finite 21-joint poses".into());
    }
    let yaw = |i: usize, j: usize| -> Result<Vec<f64>> {
        let spans = xyz.iter().map(|p| p[i] - p[j]).collect::<Vec<_>>();
        if spans.iter().any(|v| v.x.hypot(v.z) < 1e-7) {
            return Err("undefined horizontal turn".into());
        }
        let angles = turn(&spans);
        Ok(angles.iter().map(|v| v - angles[0]).collect())
    };
    let pelvis = yaw(13, 17)?;
    let shoulders = yaw(6, 10)?;
    let mut arm = 0.;
    let mut out = Vec::with_capacity(xyz.len());
    for (k, p) in xyz.iter().enumerate() {
        let spine = (p[6] + p[10]) * 0.5 - p[0];
        if spine.z.hypot(spine.y) < 1e-7 {
            return Err("undefined spine lean".into());
        }
        let mut bend = |i: usize| -> Result<f64> {
            let upper = p[i + 1] - p[i];
            let lower = p[i + 2] - p[i + 1];
            arm += upper.length() + lower.length();
            Ok(orbit::unit(upper)?
                .dot(orbit::unit(lower)?)
                .clamp(-1., 1.)
                .acos()
                .to_degrees())
        };
        out.push(Pose {
            angles: [
                pelvis[k],
                shoulders[k],
                spine.z.atan2(spine.y).to_degrees(),
                bend(6)?,
                bend(10)?,
            ],
            wrist: (p[8] - p[6] + p[12] - p[10]) * 0.5,
        });
    }
    arm /= 2. * xyz.len() as f64;
    for p in &mut out {
        p.wrist /= arm;
    }
    Ok(out)
}

fn speeds(points: &[V], clock: &[f64], hit: usize) -> Value {
    let mut peak = -1.;
    let mut at = 0;
    let mut strike = 0.;
    for (k, span) in points.windows(3).enumerate() {
        let speed = span[2].distance(span[0]) * (FPS / 2.);
        if speed > peak {
            peak = speed;
            at = k + 1;
        }
        if k + 1 == hit {
            strike = speed;
        }
    }
    json!({"peak_mps":peak,"peak_ms_from_p7":clock[at]*1000.,"p7_mps":strike})
}

fn load_export(path: &Path, clock: &[f64], hit: usize) -> Result<(Vec<Pose>, Value)> {
    let mut csv = csv::Reader::from_path(path)?;
    let header = csv.headers()?.clone();
    let field = |key: &str| {
        header
            .iter()
            .position(|s| s == key)
            .ok_or_else(|| format!("missing column {key}"))
    };
    let key = field("key")?;
    let at = field("position")?;
    let time = field("relative_s")?;
    let mut indices = Vec::new();
    for joint in NAMES.into_iter().chain(["Clubhead"]) {
        for axis in ["x", "y", "z"] {
            indices.push(field(&format!("{joint}_{axis}_m"))?);
        }
    }
    let mut body = Vec::new();
    let mut head = Vec::new();
    for (i, row) in csv.records().enumerate() {
        let row = row?;
        if i >= clock.len() || row[key].parse::<usize>()? != i {
            return Err("expected one ordered row per source key".into());
        }
        let t = row[time].parse::<f64>()?;
        if !t.is_finite() || (t - clock[i]).abs() > 5.1e-8 {
            return Err("export clock does not match normalized take".into());
        }
        for (label, index) in [("P1", 0), ("P7", hit), ("P10", clock.len() - 1)] {
            if (&row[at] == label) != (i == index) {
                return Err(format!("expected {label} at key {index}").into());
            }
        }
        let mut xyz = [V::ZERO; 22];
        for (p, ids) in xyz.iter_mut().zip(indices.as_chunks::<3>().0) {
            for j in 0..3 {
                p[j] = row[ids[j]].parse()?;
            }
            if !p.is_finite() {
                return Err("nonfinite motion".into());
            }
        }
        body.push(from_fn(|j| xyz[j]));
        head.push(xyz[21]);
    }
    if body.len() != clock.len() {
        return Err("incomplete export".into());
    }
    let speed = |i: usize| {
        speeds(
            &body.iter().map(|j: &Body| j[i]).collect::<Vec<_>>(),
            clock,
            hit,
        )
    };
    let kinematics =
        json!({"left_wrist":speed(8),"right_wrist":speed(12),"clubhead":speeds(&head,clock,hit)});
    Ok((body_metrics(&body)?, kinematics))
}

fn errors(reference: &[Pose], actual: &[Pose], range: Range<usize>) -> Value {
    let n = range.len() as f64;
    let mut scores = json!({});
    for (j, name) in METRICS.into_iter().enumerate() {
        scores[name] = json!(
            range
                .clone()
                .map(|i| (reference[i].angles[j] - actual[i].angles[j]).abs())
                .sum::<f64>()
                / n
        );
    }
    scores["wrist_arm_lengths"] = json!(
        range
            .map(|i| reference[i].wrist.distance(actual[i].wrist))
            .sum::<f64>()
            / n
    );
    scores
}

pub fn compare(source: &Path, previous: &Path, revised: &Path) -> Result<Value> {
    let (clock, points) = source::read_track(source, "t", "xyz")?;
    let n = clock.len();
    let hit = clock
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .ok_or("missing source clock")?
        .0;
    if n < 3
        || hit == 0
        || hit == n - 1
        || clock
            .iter()
            .enumerate()
            .any(|(i, &t)| !t.is_finite() || (t - (i as f64 - hit as f64) / FPS).abs() > 1e-8)
    {
        return Err("expected normalized 240 Hz clock with interior strike key".into());
    }
    let reference = body_metrics(&points)?;
    let (old, a) = load_export(previous, &clock, hit)?;
    let (new, b) = load_export(revised, &clock, hit)?;
    let mut segments = json!({});
    for (name, span) in [
        ("all", 0..n),
        ("through_p7", 0..hit + 1),
        ("after_p7", hit + 1..n),
        ("p7", hit..hit + 1),
        ("p10", n - 1..n),
    ] {
        segments[name] = json!({"keys":span.len(),"previous":errors(&reference,&old,span.clone()),"revised":errors(&reference,&new,span)});
    }
    let mut poses = json!({});
    for (key, i) in [("p7", hit), ("p10", n - 1)] {
        poses[key] = json!({"source":reference[i].record(),"previous":old[i].record(),"revised":new[i].record()});
    }
    Ok(json!({
        "fps":FPS as u32,"impact_key":hit,
        "basis":"In-sample fit to the filtered inertial body track at matching timestamps. No independent club or finger observations. P7 is the modeled strike.",
        "metrics":"Mean absolute angle errors in degrees. Unwrapped turns relative to each track's P1. Wrist error is mean 3D distance between wrist midpoints relative to shoulder midpoints, normalized by each track's mean two-link arm length.",
        "segments":segments,"modeled_speeds_centered":{"previous":a,"revised":b},"poses":poses
    }))
}

pub fn run(args: &[String]) -> Result<()> {
    let [source, old, new, out] = args else {
        return Err(
            "usage: lead swing-fidelity SOURCE.npz PREVIOUS.csv REVISED.csv NEW.json".into(),
        );
    };
    write(
        Path::new(out),
        &compare(Path::new(source), Path::new(old), Path::new(new))?,
    )
}

#[cfg(test)]
mod tests;
