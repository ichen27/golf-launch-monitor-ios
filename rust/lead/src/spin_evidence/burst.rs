//! Earlier burst-camera spin prior and optional Swift motion-forest export.
use super::{
    boost::{Boost, Loss},
    delivery::{median, plane, wrap},
    json,
    simulation::direction,
    study::history,
    Pair, Path, Result, Value,
};
use crate::impact::contact::{
    forest::{ForestSpec, Regression},
    random::Rng,
};
use jiff::civil::Date;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
};

type Launch = [f64; 3];
type Motion = [f64; 6];

pub fn tilt([_, elevation, yaw]: Launch, attack: f64, path: f64) -> f64 {
    let ball = direction(yaw, elevation);
    let right = direction(yaw + 90., 0.);
    let plane = direction(path, attack).cross(ball);
    if plane.length() < 1e-6 {
        return 0.;
    }
    plane
        .dot(ball.cross(right))
        .atan2(-plane.dot(right))
        .to_degrees()
}

fn detailed(x: Launch) -> [f64; 7] {
    let [s, e, b] = x;
    [
        s,
        e,
        b,
        b.abs(),
        s * e.to_radians().sin(),
        s * b.to_radians().sin(),
        tilt(x, -3., 0.),
    ]
}
fn simple([s, e, b]: Launch) -> [f64; 4] {
    [s, e, b, b.abs()]
}

fn features([s, e, b, _, attack, path]: Motion) -> [f64; 8] {
    let axis = tilt([s, e, b], attack, path);
    [
        s,
        e,
        b,
        b.abs(),
        b - path,
        (b - path).abs(),
        axis,
        axis.abs(),
    ]
}

fn valid<const N: usize>(x: &[[f64; N]], y: &[Pair]) -> Result<()> {
    if x.is_empty()
        || x.len() != y.len()
        || x.iter()
            .any(|r| r[0] <= 0. || r.iter().any(|v| !v.is_finite()))
        || y.iter()
            .any(|p| p[0] < 0. || !p[0].is_finite() || !p[1].is_finite())
    {
        return Err("need complete training inputs and spin labels".into());
    }
    Ok(())
}

fn forest<const N: usize>(x: &[[f64; N]], y: &[Pair]) -> Result<Regression<2>> {
    ForestSpec {
        size: 70,
        seed: 100,
        leaf_size: 4,
        depth: x.len(),
        candidates: N,
    }
    .fit(x, y)
}

fn fit_motion(x: &[Motion], y: &[Pair]) -> Result<Regression<2>> {
    valid(x, y)?;
    let a = x.iter().copied().map(features).collect::<Vec<_>>();
    let b = y
        .iter()
        .map(|&[rpm, axis]| [rpm / 100., axis])
        .collect::<Vec<_>>();
    forest(&a, &b)
}

pub struct BurstSpin {
    launch: Boost<7>,
    mirror: Boost<7>,
    basic: Boost<4>,
    simple_components: Regression<2>,
    detailed_components: Regression<2>,
    motion: Regression<2>,
}

impl BurstSpin {
    pub fn fit(
        launch: &[Launch],
        spin: &[Pair],
        motion: &[Motion],
        motion_spin: &[Pair],
    ) -> Result<Self> {
        valid(launch, spin)?;
        let motion = fit_motion(motion, motion_spin)?;
        let mut mirrored = launch.to_vec();
        mirrored.extend(launch.iter().map(|&[s, e, b]| [s, e, -b]));
        let mut labels = spin.to_vec();
        labels.extend(spin.iter().map(|&[rpm, axis]| [rpm, -axis]));
        let rates = labels.iter().map(|p| p[0] / 100.).collect::<Vec<_>>();
        let full = mirrored.iter().copied().map(detailed).collect::<Vec<_>>();
        let reduced = mirrored.iter().copied().map(simple).collect::<Vec<_>>();
        let mut rng = Rng::new(925);
        let mut rows = mirrored.repeat(6);
        for x in &mut rows {
            for (v, w) in x.iter_mut().zip([1.6, 0.8, 0.6]) {
                *v += w * rng.normal();
            }
        }
        let components = labels
            .iter()
            .map(|&[rpm, axis]| {
                let (s, c) = axis.to_radians().sin_cos();
                [rpm * c, rpm * s]
            })
            .collect::<Vec<_>>()
            .repeat(6);
        let noisy = rows.iter().copied().map(detailed).collect::<Vec<_>>();
        let plain = rows.iter().copied().map(simple).collect::<Vec<_>>();
        let n = launch.len();
        Ok(Self {
            launch: Boost::fit(&full[..n], &rates[..n], Loss::Absolute, 65, 10, 15)?,
            mirror: Boost::fit(&full, &rates, Loss::Absolute, 65, 10, 15)?,
            basic: Boost::fit(&reduced, &rates, Loss::Absolute, 65, 10, 15)?,
            simple_components: forest(&plain, &components)?,
            detailed_components: forest(&noisy, &components)?,
            motion,
        })
    }

    fn fallback(&self, x: Launch) -> Result<f64> {
        let a = detailed(x);
        let b = simple(x);
        let [u, v] = self.simple_components.predict(&b)?;
        let [s, t] = self.detailed_components.predict(&a)?;
        Ok(median(vec![
            100. * self.launch.predict(&a),
            100. * self.mirror.predict(&a),
            100. * self.basic.predict(&b),
            u.hypot(v),
            s.hypot(t),
        ])
        .unwrap()
        .max(0.))
    }

    /// Each call starts a fresh history. Only earlier complete readings enter
    /// the angle prior, so later swings cannot influence previous predictions.
    pub fn predict(&self, launch: &[Launch], delivery: &[Launch]) -> Result<Vec<Pair>> {
        if launch.is_empty()
            || launch.len() != delivery.len()
            || launch
                .iter()
                .any(|r| r[0] <= 0. || r.iter().any(|v| !v.is_finite()))
            || delivery.iter().flatten().any(|v| v.is_infinite())
        {
            return Err("expected complete positive launches and aligned club readings".into());
        }
        let mut history: Vec<Pair> = vec![];
        let mut out = Vec::with_capacity(launch.len());
        for (&x, &row) in launch.iter().zip(delivery) {
            let mut angles = if history.len() < 4 {
                [-3., 0.]
            } else {
                std::array::from_fn(|j| median(history.iter().map(|v| v[j]).collect()).unwrap())
            };
            let rate = if row.iter().all(|v| v.is_finite()) {
                for j in 0..2 {
                    angles[j] = (row[j + 1] + angles[j]) * 0.5;
                }
                history.push([row[1], row[2]]);
                100. * self
                    .motion
                    .predict(&features([x[0], x[1], x[2], row[0], row[1], row[2]]))?[0]
            } else {
                self.fallback(x)?
            };
            out.push([rate, tilt(x, angles[0], angles[1])]);
        }
        Ok(out)
    }
}

pub fn export(path: &Path, before: Date, exclude: &BTreeSet<Date>) -> Result<Value> {
    const FIELDS: [&str; 8] = [
        "ball_speed_mph",
        "launch_angle_deg",
        "launch_direction_deg",
        "club_speed_mph",
        "attack_angle_deg",
        "club_path_deg",
        "spin_rate_rpm",
        "spin_axis_deg",
    ];
    let mut csv = csv::Reader::from_path(path).map_err(|e| e.to_string())?;
    let (mut x, mut y) = (Vec::new(), Vec::new());
    // Preserve the wider camera cohort for motion. The strike residual below
    // uses earlier complete primary measurements only.
    for r in csv.deserialize::<BTreeMap<String, String>>() {
        let row = r.map_err(|e| e.to_string())?;
        let field = |s: &str| {
            row.get(s)
                .map(String::as_str)
                .ok_or_else(|| format!("missing {s}"))
        };
        let day = field("activity_date_et")?
            .parse::<Date>()
            .map_err(|_| "invalid date")?;
        if day >= before
            || exclude.contains(&day)
            || !matches!(field("reduced_accuracy")?, "" | "[]")
            || !matches!(
                row.get("measurement_kind").map_or("", String::as_str),
                "" | "Measurement"
            )
        {
            continue;
        }
        let mut values = [0.; 8];
        let mut complete = true;
        for (v, name) in values.iter_mut().zip(FIELDS) {
            let raw = field(name)?.trim();
            if raw.is_empty() {
                complete = false;
                break;
            }
            *v = raw.parse().map_err(|_| format!("invalid {name}"))?;
        }
        if !complete {
            continue;
        }
        if values[3] <= 0. || values[6] <= 0. {
            return Err("expected positive club speed and spin".into());
        }
        x.push(std::array::from_fn(|i| values[i]));
        y.push([values[6], values[7]]);
    }
    let (days, train) = history(path, &before.to_string(), true)?;
    let kept = days
        .iter()
        .filter(|d| !exclude.contains(d))
        .collect::<BTreeSet<_>>();
    if x.len() < 8 || kept.len() < 2 {
        return Err("need eight motion examples and two primary contact dates".into());
    }
    let (mut sum, mut norm) = (0., 0.);
    for ((d, row), spin) in days.iter().zip(&train.x).zip(&train.y) {
        let residual = wrap(spin[1] - plane(row, false));
        if !exclude.contains(d) && residual.is_finite() {
            sum += row[8] * residual;
            norm += row[8] * row[8];
        }
    }
    if norm <= 0. {
        return Err("need a valid motion plane and off-center contacts".into());
    }
    let model = fit_motion(&x, &y)?;
    let trees=model.trees().map(|nodes|nodes.map(|n|json!({
        "feature":n.feature,"threshold":n.threshold,"left":n.left,"right":n.right,"rpm":n.values[0]*100.
    })).collect::<Vec<_>>()).collect::<Vec<_>>();
    Ok(json!({"version":1,"degreesPerMM":sum/(norm+1.),"trees":trees}))
}

pub fn run(args: &[String]) -> Result<()> {
    let [history, before, output, rest @ ..] = args else {
        return Err(
            "expected export-study-spin HISTORY_CSV BEFORE NEW_JSON [--exclude DATE]".into(),
        );
    };
    let mut exclude = BTreeSet::new();
    for pair in rest.chunks(2) {
        if pair.len() != 2 || pair[0] != "--exclude" {
            return Err("expected --exclude DATE".into());
        }
        exclude.insert(pair[1].parse().map_err(|_| "invalid excluded date")?);
    }
    let payload = export(
        Path::new(history),
        before.parse().map_err(|_| "invalid cutoff date")?,
        &exclude,
    )?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(output).map_err(|e| e.to_string())?;
    writeln!(file, "{payload}").map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        impact::contact::random::Rng,
        spin_evidence::tests::{close, compare_fields},
    };
    use std::path::PathBuf;

    #[test]
    fn chronological_delivery_prior_and_missing_fallback() -> Result<()> {
        let mut rng = Rng::new(142);
        let (lo, hi) = ([60., 10., -5., 60., -5., -5.], [105., 30., 5., 85., 5., 5.]);
        let motion: Vec<Motion> = (0..64)
            .map(|_| std::array::from_fn(|j| lo[j] + rng.uniform() * (hi[j] - lo[j])))
            .collect();
        let y = (0..64)
            .map(|_| [1500. + 5000. * rng.uniform(), -30. + 60. * rng.uniform()])
            .collect::<Vec<_>>();
        let launch = motion
            .iter()
            .map(|x| [x[0], x[1], x[2]])
            .collect::<Vec<_>>();
        let model = BurstSpin::fit(&launch, &y, &motion, &y)?;
        let mut delivery = motion
            .iter()
            .take(10)
            .map(|v| [v[3], v[4], v[5]])
            .collect::<Vec<_>>();
        delivery[5] = [f64::NAN; 3];
        let p = model.predict(&launch[..10], &delivery)?;
        assert!(p
            .iter()
            .all(|v| v[0] >= 0. && v.iter().all(|v| v.is_finite())));
        close(
            &p[..6],
            &model.predict(&launch[..6], &delivery[..6])?,
            1e-10,
        );
        let mirrored = |x: &[Launch]| x.iter().map(|r| [r[0], r[1], -r[2]]).collect::<Vec<_>>();
        let q = model.predict(&mirrored(&launch[..10]), &mirrored(&delivery))?;
        for (a, b) in p.iter().zip(&q) {
            assert!((a[1] + b[1]).abs() < 1e-9);
        }
        for row in launch {
            assert_eq!(tilt(row, row[1], row[2]), 0.);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires the private Swift motion forest and primary measurements"]
    fn archived_swift_export() -> Result<()> {
        let csv = PathBuf::from(std::env::var_os("LEAD_EVIDENCE").ok_or("set LEAD_EVIDENCE")?)
            .join("sources-v1/1-Trackman-Shots.csv");
        let path = if let Some(path) = std::env::var_os("LEAD_SPIN_SWIFT") {
            PathBuf::from(path)
        } else {
            crate::portrait::archive_root()?
                .ancestors()
                .nth(2)
                .ok_or("set LEAD_SPIN_SWIFT")?
                .join("models/dimple-integration-v1/app/StudySpin.json")
        };
        let expected = serde_json::from_reader(fs::File::open(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let model = export(&csv, "2026-12-14".parse().unwrap(), &BTreeSet::new())?;
        compare_fields("study_spin", &model, &expected, 1e-8);
        Ok(())
    }
}
