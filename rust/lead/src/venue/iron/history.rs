//! Bounded conditional prior from monitor strikes on earlier days. Each
//! column has its own available labels and effective sample size.
use super::*;
type Sample = [Option<f64>; 7];
pub(super) struct History {
    pub samples: Vec<Sample>,
    ids: BTreeSet<String>,
    through: String,
}
fn features(d: &Value, e: f64) -> Option<[f64; 5]> {
    Some([
        d["side"].as_f64()?,
        d["height"].as_f64()?,
        d["attack"].as_f64()?,
        (d["face"].as_f64()? - d["path"].as_f64()?).abs(),
        e,
    ])
}
pub(super) fn fit(rows: &[Value]) -> Result<History> {
    let mut ids = BTreeSet::new();
    let mut samples = Vec::new();
    let mut through = "";
    for r in rows {
        if !ids.insert(id(r)?.to_owned()) {
            return Err("duplicate historical event".into());
        }
        through = through.max(day(r)?);
        let launch = launch(r)?;
        let d = &r["delivery"];
        if d["club"] != "7 Iron" || !data::keys(d, &DELIVERY) {
            return Err("expected seven-iron delivery".into());
        }
        let Some([v, e]) = launch else {
            continue;
        };
        let Some([s, h, a, f, _]) = features(d, e) else {
            continue;
        };
        let ratio = d["clubSpeed"]
            .as_f64()
            .filter(|&x| x > 0. && v / x > 0.8 && v / x < 1.65)
            .map(|x| x / v);
        let delta = d["dynamicLoft"]
            .as_f64()
            .map(|x| x - e)
            .filter(|&x| x > 0. && x < 14.);
        samples.push([Some(s), Some(h), Some(a), Some(f), Some(e), ratio, delta]);
    }
    if samples.len() < 12 {
        return Err("insufficient seven-iron history".into());
    }
    Ok(History {
        samples,
        ids,
        through: through.to_owned(),
    })
}
fn prior(available: &mut [(f64, f64)]) -> (f64, f64) {
    let total = available.iter().map(|(_, w)| w).sum::<f64>();
    let effective = total * total / available.iter().map(|(_, w)| w * w).sum::<f64>();
    available.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut weight = 0.;
    let mut median = available[0].0;
    for &(v, w) in available.iter() {
        weight += w;
        median = v;
        if weight >= total * 0.5 {
            break;
        }
    }
    (effective, median)
}
pub(super) fn update(r: &Value, optical: &Value, history: &History) -> Result<Value> {
    let behind = view(r, &history.through, &history.ids)? == "behind";
    if r["id"] != optical["id"] {
        return Err("inconsistent optical evidence".into());
    }
    let d = optical.get("delivery").ok_or("missing optical delivery")?;
    let Some([v, e]) = launch(r)? else {
        return Ok(optical.clone());
    };
    if d.is_null() {
        return Ok(optical.clone());
    }
    let base = original(d).ok_or("invalid optical delivery")?;
    let target = features(d, e).ok_or("invalid optical features")?;
    let scales = [12., 7., 2.5, 5., 6.];
    let weights = history
        .samples
        .iter()
        .map(|sample| {
            let distance = (0..5)
                .map(|i| {
                    ((sample[i].unwrap() - target[i]) / scales[i])
                        .powi(2)
                        .min(9.)
                })
                .sum::<f64>();
            (-0.5 * distance).exp()
        })
        .collect::<Vec<_>>();
    let mut support = json!({});
    let mut x = base;
    for (field, column, limit) in [(0, 5, 8.), (1, 6, 4.), (3, 1, 8.)] {
        let mut values = history
            .samples
            .iter()
            .zip(&weights)
            .filter_map(|(sample, &w)| sample[column].map(|x| (x, w)))
            .collect::<Vec<_>>();
        if values.len() < 5 {
            continue;
        }
        let (n, median) = prior(&mut values);
        support[FIELDS[field]] = json!(n);
        let location = match field {
            0 => median * v,
            1 => median + e,
            _ => median,
        };
        // Behind's original delivery estimate already used ball launch.
        let amount = if behind { 0.5 } else { 2. / 3. } * (n / 10.).min(1.);
        x[field] = (base[field] + amount * (location - base[field]).clamp(-limit, limit))
            .clamp(LOW[field], HIGH[field]);
    }
    Ok(json!({"id":r["id"],"delivery":delivery(d,bounded(base,x))?,"support":support}))
}
fn past(root: &Path) -> Result<Vec<Value>> {
    let mut train = rows(root, "train")?;
    train.extend(rows(root, "dev")?);
    Ok(train)
}
pub(super) fn replay(root: &Path) -> Result<Value> {
    let history = fit(&past(root)?)?;
    let mut fitted = data::load(&root.join("frozen.json"))?;
    let optical = fitted["optics_only"]
        .as_array()
        .ok_or("missing frozen optical rows")?;
    let blind = rows(root, "blind")?;
    if optical.len() != blind.len() {
        return Err("incomplete frozen optical results".into());
    }
    let updated = blind
        .iter()
        .zip(optical)
        .map(|(r, d)| update(r, d, &history))
        .collect::<Result<Vec<_>>>()?;
    fitted["model"] = json!({"through":history.through,"n":history.samples.len()});
    fitted["combined"] = Value::Array(updated);
    Ok(fitted)
}
pub(super) fn calibration(root: &Path) -> Result<Value> {
    // The second study promoted the older dev days. Admission is governed
    // by the revised manifest, independently of those original filenames.
    let content = fs::read_to_string(root.join("historical.jsonl"))?;
    let manifest = content
        .lines()
        .map(|line| data::decode(line.as_bytes()))
        .collect::<Result<Vec<_>>>()?;
    splits::check(
        &manifest,
        &splits::Options {
            holdouts: BTreeSet::from(["session_id"]),
            ..Default::default()
        },
    )?;
    let permitted = manifest
        .iter()
        .filter(|r| r["split"] == "train" && r["modality"] == "monitor")
        .map(|r| (r["event_id"].as_str().unwrap(), r["day"].as_str().unwrap()))
        .collect::<BTreeSet<_>>();
    let future = manifest
        .iter()
        .filter(|r| {
            r["split"] != "train" && matches!(r["modality"].as_str(), Some("monitor" | "phone"))
        })
        .filter_map(|r| r["day"].as_str())
        .min()
        .ok_or("missing monitor or phone replay days")?;
    let records = past(root)?;
    let inventory = records
        .iter()
        .map(|r| Ok((id(r)?, day(r)?)))
        .collect::<Result<BTreeSet<_>>>()?;
    if inventory != permitted {
        return Err("deliveries do not match the historical inventory".into());
    }
    if inventory.iter().any(|&(_, day)| day >= future) {
        return Err("expected observations before replay".into());
    }
    let mut profile = json!({"version":1,"samples":fit(&records)?.samples});
    profile["modelID"] = json!(schema::fingerprint(&profile));
    schema::iron(&profile)?;
    Ok(profile)
}
