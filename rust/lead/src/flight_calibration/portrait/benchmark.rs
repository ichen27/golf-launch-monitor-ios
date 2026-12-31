//! Frozen synthetic portrait comparison. Family exclusion is enforced before
//! pairing, and every strike stays in the pass-rate denominator.
use super::*;
use sha2::{Digest, Sha256};
pub(crate) mod bootstrap;
pub(crate) use bootstrap::paired_interval;

type Truth = BTreeMap<String, Option<[f64; 14]>>;
type Readings = BTreeMap<String, Option<[Estimate; 2]>>;
const FIELDS: [&str; 15] = [
    "speed",
    "loft",
    "direction",
    "clubSpeed",
    "dynamicLoft",
    "path",
    "face",
    "attack",
    "side",
    "height",
    "spin",
    "axis",
    "carry",
    "offline",
    "landingYards",
];

fn references(dir: &Path, excluded: &mut BTreeSet<String>) -> Result<Truth> {
    #[derive(Deserialize)]
    struct Answer {
        family: String,
        miss: bool,
        values: Option<[f64; 14]>,
    }
    let mut families = BTreeSet::new();
    let mut truth = Truth::new();
    for entry in fs::read_dir(dir).map_err(err)? {
        let path = entry.map_err(err)?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let key = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("invalid event name")?;
        let Answer {
            family,
            miss,
            values,
        } = serde_json::from_slice(&fs::read(&path).map_err(err)?).map_err(err)?;
        if family.is_empty() || excluded.contains(&family) || !families.insert((family, miss)) {
            return Err("repeated or overlapping event family".into());
        }
        if miss != values.is_none() || values.is_some_and(|v| v[12] < v[13].abs()) {
            return Err("invalid whiff or reference landing".into());
        }
        truth.insert(key.to_owned(), values);
    }
    if truth.values().all(Option::is_none) {
        return Err("expected at least one strike".into());
    }
    excluded.extend(families.into_iter().map(|(key, _)| key));
    Ok(truth)
}

fn pair(input: &str, truth: &Truth) -> Result<Readings> {
    let mut rows = Readings::new();
    for line in input.lines() {
        let row: Value = serde_json::from_str(line).map_err(err)?;
        let key = row["id"].as_str().ok_or("missing prediction id")?;
        if !truth.contains_key(key) || rows.contains_key(key) {
            return Err("unknown or duplicate prediction".into());
        }
        let station = row.get("station").ok_or("missing station")?;
        let values = row.get("values").ok_or("missing values")?;
        let reading = if station.is_null() && values.is_null() {
            None
        } else {
            let data = Vec::<f64>::deserialize(station).map_err(err)?;
            if data.len() != 128 {
                return Err("expected 128 station fields".into());
            }
            Some([
                std::array::from_fn(|i| data[i]),
                Estimate::deserialize(values).map_err(err)?,
            ])
        };
        rows.insert(key.to_owned(), reading);
    }
    if rows.len() != truth.len() {
        return Err("include every strike, no-read and whiff".into());
    }
    Ok(rows)
}

fn panel(
    truth: &Truth,
    rows: &Readings,
    which: usize,
    air: launch::Air,
) -> Result<(Value, BTreeSet<String>)> {
    let mut pass = BTreeSet::new();
    let mut reads = 0;
    let mut false_launch = 0;
    let mut sums = [0.; 15];
    for (key, target) in truth {
        let Some(pred) = rows[key] else { continue };
        let x = pred[which];
        let shot = subset(&x);
        if !launch::valid_launch(shot) {
            return Err("invalid launch in native output".into());
        }
        let Some(t) = target else {
            false_launch += 1;
            continue;
        };
        let p = launch::simulate(shot, air, 0.01, 0., None)?;
        let mut delta = [0.; 15];
        for i in 0..12 {
            delta[i] = (x[i] - t[i]).abs();
        }
        delta[11] = angle(x[11] - t[11]).abs();
        delta[12] = (p.landing[0] - t[12]).abs();
        delta[13] = (p.landing[1] - t[13]).abs();
        delta[14] = (p.forward - (t[12].powi(2) - t[13].powi(2)).max(0.).sqrt()).hypot(delta[13]);
        if delta[0] <= 3. && delta[1] <= 1.5 && delta[2] <= 1.5 {
            pass.insert(key.clone());
        }
        reads += 1;
        for i in 0..15 {
            sums[i] += delta[i];
        }
    }
    let attempts = truth.values().flatten().count();
    let mut mae = json!({});
    if reads > 0 {
        for (key, sum) in FIELDS.into_iter().zip(sums) {
            if !sum.is_finite() {
                return Err("nonfinite measurement error".into());
            }
            mae[key] = json!(sum / reads as f64);
        }
    }
    Ok((
        json!({"attempts":attempts,"reads":reads,"noReads":attempts-reads,"passed":pass.len(),"passRate":pass.len() as f64/attempts as f64,"whiffs":truth.len()-attempts,"falseLaunches":false_launch,"mae":mae}),
        pass,
    ))
}
fn score(prediction: &Path, answers: &Path, flight: &Path, exclusions: &[&Path]) -> Result<Value> {
    let profile = fs::read(flight).map_err(err)?;
    let [drag, lift] = scales(&serde_json::from_slice(&profile).map_err(err)?)?;
    let mut c = INITIAL;
    for v in &mut c[..3] {
        *v *= drag / 100.;
    }
    c[3] *= lift / 100.;
    let air = launch::Air::Regulation(c);
    let mut excluded = BTreeSet::new();
    for dir in exclusions {
        references(dir, &mut excluded)?;
    }
    let truth = references(answers, &mut excluded)?;
    let input = fs::read_to_string(prediction).map_err(err)?;
    let rows = pair(&input, &truth)?;
    let (baseline, old) = panel(&truth, &rows, 0, air)?;
    let (current, new) = panel(&truth, &rows, 1, air)?;
    let gains = new.difference(&old).count();
    let losses = old.difference(&new).count();
    let n = truth.values().flatten().count();
    Ok(
        json!({"baseline":baseline,"current":current,"gains":gains,"losses":losses,"passRateDifference":(gains as f64-losses as f64)/n as f64,"paired95":paired_interval(gains,losses,n),"flightSHA256":format!("{:x}",Sha256::digest(profile)),"predictionSHA256":format!("{:x}",Sha256::digest(input))}),
    )
}

pub fn run(args: &[String]) -> Result<()> {
    let mut options = BTreeMap::new();
    let mut exclude = vec![];
    for pair in args.chunks(2) {
        let [key, path] = pair else {
            return Err("missing benchmark option value".into());
        };
        let path = Path::new(path);
        if key == "--exclude-answers" {
            exclude.push(path);
        } else if !matches!(
            key.as_str(),
            "--prediction" | "--answers" | "--flight" | "--output"
        ) || options.insert(key.as_str(), path).is_some()
        {
            return Err(format!("unknown or duplicate option {key}"));
        }
    }
    let get = |key: &str| {
        options
            .get(key)
            .copied()
            .ok_or_else(|| format!("missing {key}"))
    };
    let output = get("--output")?;
    let report = score(
        get("--prediction")?,
        get("--answers")?,
        get("--flight")?,
        &exclude,
    )?;
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent).map_err(err)?;
    }
    let text = serde_json::to_string_pretty(&report).map_err(err)?;
    writeln!(fs::File::create_new(output).map_err(err)?, "{text}").map_err(err)?;
    println!("{text}");
    Ok(())
}
#[cfg(test)]
mod tests;
