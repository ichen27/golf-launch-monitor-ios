//! Localization metrics over every attempt. A track succeeds only when
//! every one of its five estimates is within six working pixels.
use super::*;
pub fn camera_point(row: &Value) -> Result<P> {
    let p = P::new(number(&row["x"])?, number(&row["y"])?);
    if !(0.0..464.).contains(&p.x) || !(0.0..256.).contains(&p.y) {
        return Err("annotation outside the camera crop".into());
    }
    Ok(p)
}
pub fn annotations(path: &Path) -> Result<BTreeMap<String, [P; 5]>> {
    let mut result: BTreeMap<String, [Option<P>; 5]> = BTreeMap::new();
    for row in read_csv(path)? {
        let k = index(&row["k"])?;
        let id = text(&row["id"])?;
        let track = result.entry(id.to_string()).or_default();
        if k >= 5 || track[k].is_some() || row["extended_visible"] != "1" {
            return Err("expected one visible label per observation".into());
        }
        track[k] = Some(camera_point(&row)?);
    }
    if result.is_empty() || result.values().flatten().any(Option::is_none) {
        return Err("incomplete manual centers".into());
    }
    Ok(result
        .into_iter()
        .map(|(id, row)| (id, row.map(Option::unwrap)))
        .collect())
}
pub fn controls(path: &Path) -> Result<BTreeSet<String>> {
    let mut extra = BTreeSet::new();
    for line in fs::read_to_string(path).map_err(error)?.lines() {
        if line.is_empty() || !extra.insert(line.to_string()) {
            return Err("duplicate or empty control".into());
        }
    }
    Ok(extra)
}
pub fn distances(trace: &Value, truth: &[P; 5]) -> Result<[f64; 5]> {
    if trace.is_null() {
        return Ok([f64::INFINITY; 5]);
    }
    let points = trace_points(trace)?;
    Ok(std::array::from_fn(|i| points[i].distance(truth[i])))
}
const METHODS: [&str; 3] = ["legacy", "learned", "combined"];
fn methods(row: &Value) -> [&Value; 3] {
    let legacy = &row["legacy"];
    let learned = &row["learned"];
    [
        legacy,
        learned,
        if learned.is_null() { legacy } else { learned },
    ]
}
fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}
pub fn summarize(cases: &[(&Value, [P; 5])]) -> Result<Value> {
    if cases.is_empty() {
        return Err("no evaluation cases".into());
    }
    let mut totals = [(0usize, 0usize, 0usize); 3];
    let mut finite: [Vec<f64>; 3] = Default::default();
    let mut overlap: [Vec<f64>; 3] = Default::default();
    let (mut common, mut gains, mut losses) = (0usize, 0usize, 0usize);
    for &(row, truth) in cases {
        let traces = methods(row);
        let shared = !traces[0].is_null() && !traces[1].is_null();
        common += usize::from(shared);
        let mut good = [false; 3];
        for (i, trace) in traces.into_iter().enumerate() {
            let d = distances(trace, &truth)?;
            let hits = d.iter().filter(|&&x| x < 6.).count();
            good[i] = hits == 5;
            totals[i].0 += usize::from(!trace.is_null());
            totals[i].1 += usize::from(good[i]);
            totals[i].2 += hits;
            finite[i].extend(d.into_iter().filter(|x| x.is_finite()));
            if shared {
                overlap[i].extend(d.into_iter().filter(|x| x.is_finite()))
            }
        }
        gains += usize::from(good[1] && !good[0]);
        losses += usize::from(good[0] && !good[1]);
    }
    let mut out = json!({"attempts":cases.len(),"common":common,"gains":gains,"losses":losses,"commonErrors":overlap.map(|v|mean(&v))});
    for (i, err) in finite.into_iter().enumerate() {
        let (reads, good, within) = totals[i];
        let m = mean(&err);
        let p95 = if err.is_empty() {
            None
        } else {
            Some(percentile(err, 0.95)?)
        };
        out[METHODS[i]] = json!({"reads":reads,"good":good,"within6":within,"total":cases.len()*5,"mean":m,"p95":p95});
    }
    Ok(out)
}
pub fn synthetic(data: &Rows, answers: &Path, fit: &Path) -> Result<Value> {
    let seen: BTreeSet<String> = parse(&read(fit)?["families"])?;
    if !keys(answers, "json")?.iter().eq(data.keys()) {
        return Err("unmatched holdout predictions".into());
    }
    let mut groups: BTreeMap<String, Vec<_>> = BTreeMap::new();
    for (key, row) in data {
        let label = read(&answers.join(format!("{key}.json")))?;
        if seen.contains(text(&label["family"])?) {
            return Err("test family seen in training or development".into());
        }
        let view = if miss(&label)? {
            "whiff"
        } else {
            text(&label["view"])?
        };
        let centers = centers(&label, P::NAN)?;
        groups
            .entry(view.to_owned())
            .or_default()
            .push((row, centers));
    }
    let mut out = json!({});
    for (view, cases) in groups {
        out[&view] = summarize(&cases)?;
    }
    Ok(out)
}
pub fn phone(data: &Rows, labels: &Path, extra: &BTreeSet<String>) -> Result<Value> {
    let points = annotations(labels)?;
    if points.len() + extra.len() != data.len()
        || data
            .keys()
            .any(|k| points.contains_key(k) == extra.contains(k))
    {
        return Err("unmatched labels or controls".into());
    }
    let cases: Vec<_> = points
        .into_iter()
        .map(|(id, pts)| (&data[&id], pts))
        .collect();
    let mut out = summarize(&cases)?;
    out["controls"] = json!(extra.len());
    for (i, name) in METHODS.into_iter().enumerate() {
        out[name]["controlTracks"] = json!(extra
            .iter()
            .filter(|id| !methods(&data[*id])[i].is_null())
            .count());
    }
    Ok(out)
}
pub fn run(args: &[String]) -> Result<()> {
    let [pred, labels, kind, file] = args else {
        return Err("portrait-club-score PREDICTIONS LABELS (--fit FIT | --controls IDS)".into());
    };
    let data = rows(Path::new(pred))?;
    let labels = Path::new(labels);
    let path = Path::new(file);
    let out = match kind.as_str() {
        "--fit" => synthetic(&data, labels, path)?,
        "--controls" => phone(&data, labels, &controls(path)?)?,
        _ => return Err("expected --fit or --controls".into()),
    };
    println!("{}", serde_json::to_string_pretty(&out).map_err(error)?);
    Ok(())
}
