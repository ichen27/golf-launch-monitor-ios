//! Release-v1 scoring only. Model submissions are checked before they can
//! contribute to any score, including per-cell coverage and paired changes.
use super::{
    digest, error, json, lock, locked, map, parse, read, same_keys, BTreeMap, BTreeSet, Path,
    Result, Value,
};
use crate::{
    flight_calibration::portrait::benchmark::bootstrap::binomial, impact::contact::random::Rng,
    spin_evidence::dual::study::percentile,
};
use std::array::from_fn;

pub const LIMITS: [f64; 3] = [3., 1.5, 1.5];
pub const GROUPS: [&str; 4] = ["core", "stress", "foam", "control"];

type Rows<'a> = Vec<(&'a str, &'a Value)>;

pub fn validate<'a>(report: &'a Value, answers: &Value, hash: &Value) -> Result<&'a Value> {
    if !hash.is_string() || report["inputs_sha256"] != *hash {
        return Err("prediction manifest does not match this split".into());
    }
    let pred = &report["predictions"];
    if !same_keys(pred, answers)? {
        return Err("return every ID exactly once including null no-reads".into());
    }
    for v in map(pred)?.values() {
        parse::<Option<[f64; 3]>>(v)?;
    }
    Ok(pred)
}
fn errors(row: &Value, estimate: &Value) -> Result<Option<[f64; 3]>> {
    if estimate.is_null() {
        return Ok(None);
    }
    let a: [f64; 3] = parse(&row["reference"])?;
    let b: [f64; 3] = parse(estimate)?;
    Ok(Some(from_fn(|i| (a[i] - b[i]).abs())))
}
pub fn passed(row: &Value, estimate: &Value) -> Result<bool> {
    if row["group"] == "control" {
        return Ok(estimate.is_null());
    }
    Ok(errors(row, estimate)?.is_some_and(|d| d.iter().zip(LIMITS).all(|(a, b)| *a <= b)))
}

fn wilson(k: usize, n: usize) -> [f64; 2] {
    let n = n as f64;
    let p = k as f64 / n;
    let z = 1.959963984540054;
    let mid = (p + z * z / (2. * n)) / (1. + z * z / n);
    let half = z * ((p * (1. - p) + z * z / (4. * n)) / n).sqrt() / (1. + z * z / n);
    [(mid - half).max(0.), (mid + half).min(1.)]
}

pub(super) fn summary(rows: &Rows<'_>, pred: &Value) -> Result<Value> {
    let n = rows.len();
    let controls = rows.first().ok_or("empty benchmark group")?.1["group"] == "control";
    let mut successes = 0;
    let mut err = vec![];
    for &(id, row) in rows {
        successes += usize::from(passed(row, &pred[id])?);
        if !controls {
            if let Some(d) = errors(row, &pred[id])? {
                err.push(d);
            }
        }
    }
    let rate = |k: usize| k as f64 / n as f64;
    if controls {
        let count = n - successes;
        return Ok(
            json!({"whiffs":n,"false_launches":count,"false_rate":rate(count),"wilson95":wilson(count,n)}),
        );
    }
    let mut result = json!({"attempts":n,"passed":successes,"rate":rate(successes),"wilson95":wilson(successes,n),
        "no_reads":n-err.len(),"inaccurate_reads":err.len()-successes,"mae":null,"p90":null,"worst":null});
    if !err.is_empty() {
        let mut mae = [0.; 3];
        let mut p90 = [0.; 3];
        let mut worst = [0.; 3];
        for i in 0..3 {
            let col: Vec<_> = err.iter().map(|x| x[i]).collect();
            mae[i] = col.iter().sum::<f64>() / col.len() as f64;
            worst[i] = col.iter().copied().fold(0., f64::max);
            p90[i] = percentile(col, 0.9)?;
        }
        result["mae"] = json!(mae);
        result["worst"] = json!(worst);
        result["p90"] = json!(p90);
    }
    Ok(result)
}

pub(super) fn compare(rows: &Rows<'_>, pred: &Value, baseline: &Value) -> Result<Value> {
    let mut cells = BTreeMap::new();
    let (mut gains, mut losses) = (0usize, 0usize);
    for &(id, r) in rows {
        let k = (
            r["environment"].as_str().ok_or("missing environment")?,
            r["stratum"].as_str().ok_or("missing stratum")?,
        );
        let outcome =
            1 + usize::from(passed(r, &pred[id])?) - usize::from(passed(r, &baseline[id])?);
        cells.entry(k).or_insert([0usize; 3])[outcome] += 1;
    }
    let mut rng = Rng::new(2741);
    let mut deltas = vec![0.; 10000];
    for [l, t, g] in cells.into_values() {
        let n = l + t + g;
        let loss = l as f64 / n as f64;
        let tie = if n == l {
            0.
        } else {
            (t as f64 / n as f64 / (1. - loss)).min(1.)
        };
        losses += l;
        gains += g;
        // The three multinomial outcomes are loss, tie and gain, in that
        // order. Keep the original conditioning and the stream across cells.
        for d in &mut deltas {
            let bad = binomial(&mut rng, n, loss);
            let same = binomial(&mut rng, n - bad, tie);
            *d += (n - bad - same) as f64 - bad as f64;
        }
    }
    let count = rows.len() as f64;
    for d in &mut deltas {
        *d /= count;
    }
    let bounds = [
        percentile(deltas.clone(), 0.025)?,
        percentile(deltas, 0.975)?,
    ];
    Ok(
        json!({"gains":gains,"losses":losses,"delta":(gains as f64-losses as f64)/count,"paired95":bounds}),
    )
}

pub(super) fn speed_bin(speed: f64) -> usize {
    [15., 30., 60., 100., 130., 150., 205.].partition_point(|&v| v <= speed)
}
fn slices(row: &Value) -> Result<Vec<(&'static str, String)>> {
    let angle: f64 = parse(&row["angle"])?;
    let exp: f64 = parse(&row["exposure_ms"])?;
    let text = |name: &str| {
        row[name]
            .as_str()
            .map(str::to_owned)
            .ok_or("missing benchmark slice")
    };
    let mut items = vec![
        ("environment", text("environment")?),
        ("stratum", text("stratum")?),
        ("exposure", if exp > 1.35 { "long" } else { "short" }.into()),
        ("color", text("color")?),
        ("lighting", text("light")?),
        (
            "view",
            if angle <= 15. {
                "0-15"
            } else if angle <= 45. {
                "16-45"
            } else {
                "46+"
            }
            .into(),
        ),
    ];
    if row["group"] == "foam" {
        items.push(("grams", row["grams"].to_string()));
    }
    if !row["reference"].is_null() {
        let bin = speed_bin(parse(&row["reference"][0])?);
        items.push((
            "speed",
            [
                "under15", "15-30", "30-60", "60-100", "100-130", "130-150", "150-205", "205+",
            ][bin]
                .into(),
        ));
    }
    Ok(items)
}

fn group_rows<'a>(answers: &'a Value, group: &str) -> Result<Rows<'a>> {
    Ok(map(answers)?
        .iter()
        .filter(|(_, r)| r["group"] == group)
        .map(|(id, r)| (id.as_str(), r))
        .collect())
}
pub fn score_launch(answers: &Value, pred: &Value, base: Option<&Value>) -> Result<Value> {
    if !same_keys(answers, pred)? || base.is_some_and(|b| !same_keys(answers, b).unwrap_or(false)) {
        return Err("incomplete submissions".into());
    }
    let mut output = json!({});
    for group in GROUPS {
        let rows = group_rows(answers, group)?;
        let mut item = summary(&rows, pred)?;
        if let Some(baseline) = base {
            item["paired_success"] = compare(&rows, pred, baseline)?;
        }
        let mut parts: BTreeMap<_, Rows<'_>> = BTreeMap::new();
        for &(id, row) in &rows {
            for key in slices(row)? {
                parts.entry(key).or_default().push((id, row));
            }
        }
        for ((category, name), points) in parts {
            item["slices"][category][name] = summary(&points, pred)?;
        }
        output[group] = item;
    }
    Ok(output)
}

pub fn report(folder: &Path, split: &str, answers: &Path, frozen: &Path) -> Result<Value> {
    let cfg = lock(split)?;
    let truth = locked(answers, &cfg["answers_sha256"])?;
    let mut arms: BTreeSet<String> = map(&read(frozen)?["models"])?.keys().cloned().collect();
    arms.extend(["original".to_owned(), "baseline".to_owned()]);
    let mut files = BTreeSet::new();
    for entry in std::fs::read_dir(folder).map_err(error)? {
        let path = entry.map_err(error)?.path();
        if path.extension().is_some_and(|e| e == "json") {
            files.insert(
                path.file_stem()
                    .and_then(|v| v.to_str())
                    .ok_or("invalid frozen filename")?
                    .to_owned(),
            );
        }
    }
    if files != arms {
        return Err("require a complete frozen round".into());
    }
    let sha = digest(frozen)?;
    let mut values = BTreeMap::new();
    for name in arms {
        let row = read(&folder.join(format!("{name}.json")))?;
        if row["freeze_sha256"] != sha || row["model"] != name {
            return Err("submission mismatch".into());
        }
        values.insert(name, validate(&row, &truth, &cfg["inputs_sha256"])?.clone());
    }
    let mut summaries = json!({});
    let mut paired = json!({});
    for (name, pred) in &values {
        let mut scores = score_launch(&truth, pred, Some(&values["baseline"]))?;
        for category in ["environment", "stratum", "exposure"] {
            scores[format!("core_{category}")] = scores["core"]["slices"][category].clone();
        }
        for group in GROUPS {
            scores[group]
                .as_object_mut()
                .ok_or("missing group")?
                .remove("slices");
        }
        summaries[name] = scores;
        if let [kind @ ("hybrid" | "transformer" | "tcn"), "96000", seed] =
            name.split('-').collect::<Vec<_>>()[..]
        {
            let mut units = vec![format!("{kind}-4000-{seed}")];
            if kind == "transformer" {
                units.extend([format!("tcn-96000-{seed}"), format!("hybrid-96000-{seed}")]);
            }
            for other in units {
                let baseline = values.get(&other).ok_or("missing paired model")?;
                for group in GROUPS {
                    paired[format!("{name} vs {other}")][group] =
                        compare(&group_rows(&truth, group)?, pred, baseline)?;
                }
            }
        }
    }
    Ok(json!({"split":split,"freeze_sha256":sha,"scores":summaries,"paired":paired}))
}

pub fn run(args: &[String], comparison: bool) -> Result<()> {
    let value = if comparison {
        let [dir, split, answers, frozen] = args else {
            return Err("launch-comparison FOLDER SPLIT ANSWERS FROZEN".into());
        };
        report(Path::new(dir), split, Path::new(answers), Path::new(frozen))?
    } else {
        let [split, answers, predictions, options @ ..] = args else {
            return Err("benchmark-score SPLIT ANSWERS PREDICTIONS [--baseline FILE]".into());
        };
        let cfg = lock(split)?;
        let truth = locked(Path::new(answers), &cfg["answers_sha256"])?;
        let open = |file: &str| -> Result<Value> {
            Ok(validate(&read(Path::new(file))?, &truth, &cfg["inputs_sha256"])?.clone())
        };
        let baseline = match options {
            [] => None,
            [flag, path] if flag == "--baseline" => Some(open(path)?),
            _ => return Err("expected --baseline FILE".into()),
        };
        let scores = score_launch(&truth, &open(predictions)?, baseline.as_ref())?;
        json!({"split":split,"inputs_sha256":cfg["inputs_sha256"],"scores":scores})
    };
    println!("{}", serde_json::to_string_pretty(&value).map_err(error)?);
    Ok(())
}
