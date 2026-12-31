//! Hold out a single date of primary measurements. Each ablation receives
//! exactly the same complete shots, and none receives measured spin at test.
use super::{contact::forest, kernel};
use jiff::civil::Date;
use serde_json::{json, Value};
use std::{
    array::from_fn,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Pair = [f64; 2];
type Inputs = [f64; 8];
const FIELDS: [&str; 10] = [
    "ball_speed_mph",
    "launch_angle_deg",
    "launch_direction_deg",
    "club_speed_mph",
    "attack_angle_deg",
    "club_path_deg",
    "dynamic_loft_deg",
    "face_to_path_deg",
    "spin_rate_rpm",
    "spin_axis_deg",
];

struct Shot {
    x: Inputs,
    spin: Pair,
}
#[derive(Default)]
struct Cohort {
    available: usize,
    rows: Vec<Shot>,
}

fn records(path: &Path, held: Date, exclude: &BTreeSet<Date>) -> Result<[Cohort; 2]> {
    let mut reader = csv::Reader::from_path(path)?;
    let header = reader.headers()?;
    let columns: BTreeSet<_> = header.iter().collect();
    if columns.len() != header.len() {
        return Err("duplicate column in primary export".into());
    }
    for name in FIELDS.into_iter().chain([
        "activity",
        "activity_date_et",
        "shot_key",
        "reduced_accuracy",
    ]) {
        if !columns.contains(name) {
            return Err(format!("missing field {name}").into());
        }
    }
    let mut keys = BTreeSet::new();
    let mut split: [Cohort; 2] = Default::default();
    for row in reader.deserialize::<BTreeMap<String, String>>() {
        let row = row?;
        if row["activity"] != "Virtual range" {
            continue;
        }
        let day: Date = row["activity_date_et"].parse()?;
        if day > held || exclude.contains(&day) {
            continue;
        }
        let key = row["shot_key"].trim();
        if key.is_empty() || !keys.insert(key.to_owned()) {
            return Err("duplicate or missing shot key".into());
        }
        let part = &mut split[usize::from(day == held)];
        part.available += 1;
        if !matches!(row["reduced_accuracy"].as_str(), "" | "[]")
            || FIELDS.iter().any(|&k| row[k].is_empty())
        {
            continue;
        }
        let mut values = [0.; 10];
        for (v, k) in values.iter_mut().zip(FIELDS) {
            *v = row[k].trim().parse::<f64>()?;
        }
        if values
            .iter()
            .any(|v| !v.is_finite() || !(*v as f32).is_finite())
            || [0, 3, 8].iter().any(|&i| values[i] <= 0.)
        {
            return Err("invalid speed, spin or non-finite measurement".into());
        }
        part.rows.push(Shot {
            x: values[..8].try_into()?,
            spin: [values[8], values[9]],
        });
    }
    if split.iter().any(|p| p.rows.is_empty()) {
        return Err("need complete shots before and on the held date".into());
    }
    Ok(split)
}

fn launch(x: Inputs) -> [f64; 3] {
    [x[0], x[1], x[2]]
}
fn motion([s, e, h, v, a, p, _, _]: Inputs) -> [f64; 7] {
    [s, e, h, v, a, p, h - p]
}
fn face([s, e, h, v, a, p, loft, f]: Inputs) -> [f64; 10] {
    [
        s,
        e,
        h,
        v,
        a,
        p,
        loft,
        f,
        v * (loft - a).to_radians().sin(),
        v * f.to_radians().sin(),
    ]
}
fn components([rpm, axis]: Pair) -> Pair {
    let (sin, cos) = axis.to_radians().sin_cos();
    [rpm * cos, rpm * sin]
}

// Standardize each training feature, center the targets and leave the
// intercept unpenalized. The ridge penalty is one in standardized units.
fn ridge<const N: usize>(
    train: &[[f64; N]],
    targets: &[Pair],
    test: &[[f64; N]],
) -> Result<Vec<Pair>> {
    let n = train.len() as f64;
    let center: [f64; N] = from_fn(|i| train.iter().map(|v| v[i]).sum::<f64>() / n);
    let scale: [f64; N] = from_fn(|i| {
        let s = (train
            .iter()
            .map(|v| (v[i] - center[i]).powi(2))
            .sum::<f64>()
            / n)
            .sqrt();
        if s <= n * f64::EPSILON * center[i].abs() {
            1.
        } else {
            s
        }
    });
    let mean: Pair = from_fn(|i| targets.iter().map(|v| v[i]).sum::<f64>() / n);
    let standardize = |v: &[f64; N]| -> [f64; N] { from_fn(|i| (v[i] - center[i]) / scale[i]) };
    let mut gram = vec![vec![0.; N]; N];
    let mut coef = [[0.; 2]; N];
    for (j, row) in gram.iter_mut().enumerate() {
        row[j] = 1.;
    }
    for (x, y) in train.iter().map(standardize).zip(targets) {
        for (j, &u) in x.iter().enumerate() {
            for (v, w) in gram[j].iter_mut().zip(x) {
                *v += u * w;
            }
            for k in 0..2 {
                coef[j][k] += u * (y[k] - mean[k]);
            }
        }
    }
    kernel::solve(gram, &mut coef)?;
    Ok(test
        .iter()
        .map(standardize)
        .map(|row| from_fn(|k| mean[k] + row.iter().zip(&coef).map(|(v, w)| v * w[k]).sum::<f64>()))
        .collect())
}

fn errors(pred: &[Pair], test: &[Shot]) -> Value {
    let mut by_axis = [Vec::new(), Vec::new()];
    for (&[x, y], r) in pred.iter().zip(test) {
        by_axis[0].push((x.hypot(y) - r.spin[0]).abs());
        by_axis[1]
            .push(((y.atan2(x).to_degrees() - r.spin[1] + 180.).rem_euclid(360.) - 180.).abs());
    }
    let mean = by_axis
        .each_ref()
        .map(|e| e.iter().sum::<f64>() / e.len() as f64);
    let median = by_axis.map(|mut e| {
        e.sort_by(f64::total_cmp);
        (e[(e.len() - 1) / 2] + e[e.len() / 2]) / 2.
    });
    json!({"mean_absolute":mean,"median_absolute":median})
}
fn compare<const N: usize>(
    train: &[Shot],
    test: &[Shot],
    name: &str,
    features: fn(Inputs) -> [f64; N],
    result: &mut Value,
) -> Result<()> {
    let matrix = |rows: &[Shot]| rows.iter().map(|r| features(r.x)).collect::<Vec<_>>();
    let x = matrix(train);
    let held = matrix(test);
    let y: Vec<_> = train.iter().map(|r| components(r.spin)).collect();
    result[format!("trees: {name}")] = errors(&forest::spin_components(&x, &y, &held)?, test);
    result[format!("ridge: {name}")] = errors(&ridge(&x, &y, &held)?, test);
    Ok(())
}
fn study([train, test]: [Cohort; 2]) -> Result<Value> {
    let mut results = json!({});
    compare(&train.rows, &test.rows, "launch", launch, &mut results)?;
    compare(
        &train.rows,
        &test.rows,
        "launch + motion",
        motion,
        &mut results,
    )?;
    compare(
        &train.rows,
        &test.rows,
        "launch + motion + face",
        face,
        &mut results,
    )?;
    Ok(
        json!({"available":{"train":train.available,"test":test.available},"train":train.rows.len(),
        "test":test.rows.len(),"units":["rpm","deg"],"results":results}),
    )
}
pub fn run(args: &[String]) -> Result<()> {
    let [input, held, rest @ ..] = args else {
        return Err("expected spin-study PRIMARY_CSV HELD_DATE [--exclude DATE]".into());
    };
    let mut exclude = BTreeSet::new();
    for pair in rest.chunks(2) {
        if pair.len() != 2 || pair[0] != "--exclude" {
            return Err("expected --exclude DATE".into());
        }
        exclude.insert(pair[1].parse()?);
    }
    let report = study(records(input.as_ref(), held.parse()?, &exclude)?)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn time_split_and_shared_rows() -> Result<()> {
        let file = std::env::temp_dir().join(format!("spin-study-{}.csv", std::process::id()));
        let mut csv = format!(
            "shot_key,activity,activity_date_et,reduced_accuracy,{}\n",
            FIELDS.join(",")
        );
        for i in 1..=6 {
            let flag = if i == 3 { "flag" } else { "" };
            let attack = if i == 2 { "" } else { "-2" };
            csv += &format!(
                "{i},Virtual range,2026-01-0{i},{flag}, 90 ,20,0,70,{attack},0,25,1,4500,2\n"
            );
        }
        fs::write(&file, &csv)?;
        let held = "2026-01-05".parse()?;
        let report = study(records(
            &file,
            held,
            &BTreeSet::from(["2026-01-04".parse()?]),
        )?)?;
        assert_eq!(report["available"], json!({"train":3,"test":1}));
        assert_eq!(report["train"], 1);
        assert_eq!(report["test"], 1);
        let results = report["results"].as_object().unwrap();
        assert_eq!(results.len(), 6);
        for entry in results.values() {
            for value in entry["mean_absolute"].as_array().unwrap() {
                assert!(value.as_f64().unwrap() < 1e-9);
            }
        }
        assert!(records(&file, held, &BTreeSet::from([held])).is_err());
        csv += "1,Virtual range,2026-01-05,,90,20,0,70,-2,0,25,1,4500,2\n";
        fs::write(&file, csv)?;
        assert!(records(&file, held, &BTreeSet::new()).is_err());
        fs::remove_file(file)?;
        Ok(())
    }

    #[test]
    fn face_isolation_and_axis_wrap() {
        let a = [100., 20., 2., 75., -4., 1., 26., 3.];
        let b = [100., 20., 2., 75., -4., 1., 19., -3.];
        assert_eq!(launch(a), launch(b));
        assert_eq!(motion(a), motion(b));
        assert!((face(a)[8] - 37.5).abs() < 1e-10);
        assert_eq!(face(a)[9], -face(b)[9]);
        let delta = errors(
            &[components([5000., 179.])],
            &[Shot {
                x: a,
                spin: [5100., -179.],
            }],
        );
        assert!((delta["mean_absolute"][0].as_f64().unwrap() - 100.).abs() < 1e-9);
        assert!((delta["median_absolute"][1].as_f64().unwrap() - 2.).abs() < 1e-9);
    }
    #[test]
    fn ridge_leaves_intercept_unpenalized_and_shrinks_slope() -> Result<()> {
        let output = ridge(
            &[[1., 7.], [3., 7.]],
            &[[100., -6.], [400., 6.]],
            &[[2., 7.], [3., 7.]],
        )?;
        for (a, b) in output.into_iter().flatten().zip([250., 0., 350., 4.]) {
            assert!((a - b).abs() < 1e-10);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires the original primary CSV and four pre-migration spin reports"]
    fn archived_spin_reports() -> Result<()> {
        let path =
            Path::new(&std::env::var("LEAD_EVIDENCE")?).join("sources-v1/1-Trackman-Shots.csv");
        let reports = std::env::var("LEAD_SPIN_REPORTS")?;
        for day in ["2025-06-24", "2025-06-28", "2026-01-01", "2026-12-10"] {
            let reference = Path::new(&reports).join(format!("spin-old-{day}.json"));
            let expected: Value = serde_json::from_slice(&fs::read(reference)?)?;
            let actual = study(records(&path, day.parse()?, &BTreeSet::new())?)?;
            for field in ["units", "available", "train", "test"] {
                assert_eq!(actual[field], expected[field]);
            }
            let models = expected["results"].as_object().unwrap();
            assert_eq!(models.len(), 6);
            for (model, metrics) in models {
                for metric in ["mean_absolute", "median_absolute"] {
                    // Retraining randomized trees can break an equal-gain
                    // split differently at machine precision.
                    let tolerance = if model == "trees: launch + motion + face" {
                        [0.5, 0.005]
                    } else {
                        [1e-6; 2]
                    };
                    for (i, limit) in tolerance.into_iter().enumerate() {
                        let v = actual["results"][model][metric][i].as_f64().unwrap();
                        let w = metrics[metric][i].as_f64().unwrap();
                        assert!(
                            (v - w).abs() < limit,
                            "{day} {model} {metric} {i}: {v} vs {w}"
                        );
                    }
                }
            }
        }
        Ok(())
    }
}
