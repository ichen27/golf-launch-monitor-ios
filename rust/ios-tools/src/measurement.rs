//! Compare saved, raw or gated returns with a separately keyed roster. Every
//! attempt is accounted for. Never pool camera positions or ball categories.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap as Map, BTreeSet as Set};
pub const LAUNCH: [(&str, f64); 3] = [
    ("ball_mph", 3.),
    ("elevation_deg", 1.5),
    ("direction_deg", 1.5),
];
pub const CONTACT: [(&str, f64); 2] = [("lateral_mm", 5.), ("height_mm", 5.)];
pub const SPIN: [(&str, f64); 2] = [("spin_rpm", 300.), ("axis_deg", 5.)];
pub const GATES: [(&str, &[(&str, f64)]); 3] =
    [("launch", &LAUNCH), ("contact", &CONTACT), ("spin", &SPIN)];
pub const FIELDS: [&str; 12] = [
    "ball_mph",
    "elevation_deg",
    "direction_deg",
    "club_mph",
    "path_deg",
    "attack_deg",
    "face_deg",
    "loft_deg",
    "lateral_mm",
    "height_mm",
    "spin_rpm",
    "axis_deg",
];
const PROJECTIONS: [&str; 2] = ["projected_face_deg", "edge_mm"];
const DERIVED: [&str; 2] = ["face_to_path_deg", "smash"];
const SLICES: [&str; 3] = ["club", "scene", "shape"];
const META: [&str; 6] = ["schema", "dataset", "version", "mode", "split", "stage"];
type Key<'a> = (&'a str, &'a str);
type Fields<'a> = Map<&'a str, f64>;
struct Attempt<'a> {
    row: &'a Value,
    reference: Fields<'a>,
}
struct Reading<'a> {
    values: Fields<'a>,
    sources: Map<&'a str, &'a str>,
    triggered: Option<bool>,
    reason: Option<&'a str>,
}
fn object(row: &Value, required: &[&str], optional: &[&str]) -> Result<()> {
    let obj = row.as_object().ok_or("expected measurement object")?;
    if required.iter().any(|k| !obj.contains_key(*k))
        || obj
            .keys()
            .any(|k| !required.contains(&k.as_str()) && !optional.contains(&k.as_str()))
    {
        return Err(format!("expected {required:?}, optional {optional:?}").into());
    }
    Ok(())
}
fn text(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|x| !x.is_empty() && x.trim() == *x)
        .ok_or_else(|| "expected a nonempty trimmed string".into())
}
fn number(k: &str, v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|x| {
            x.is_finite()
                && (!matches!(k, "ball_mph" | "club_mph" | "spin_rpm") || *x >= 0.)
                && (!k.ends_with("_deg") || x.abs() <= 180.)
        })
        .ok_or_else(|| format!("invalid {k}").into())
}
fn wrap(d: f64) -> f64 {
    (d + 180.).rem_euclid(360.) - 180.
}
fn derive(values: &mut Fields<'_>) -> Result<()> {
    if let (Some(face), Some(path)) = (values.get("face_deg"), values.get("path_deg")) {
        values.insert("face_to_path_deg", wrap(face - path));
    }
    if let (Some(ball), Some(club)) = (
        values.get("ball_mph"),
        values.get("club_mph").filter(|v| **v > 0.),
    ) {
        let smash = ball / club;
        if !smash.is_finite() {
            return Err("invalid smash factor".into());
        }
        values.insert("smash", smash);
    }
    Ok(())
}
fn roster(doc: &Value) -> Result<Map<Key<'_>, Attempt<'_>>> {
    object(doc, &META, &["rows"])?;
    if doc["schema"].as_u64() != Some(1)
        || !matches!(
            doc["mode"].as_str(),
            Some("rendered" | "numeric" | "replay" | "live")
        )
        || !matches!(doc["split"].as_str(), Some("dev" | "test"))
        || !matches!(doc["stage"].as_str(), Some("raw" | "gated" | "saved"))
    {
        return Err("invalid measurement schema, mode, split or stage".into());
    }
    text(&doc["dataset"])?;
    text(&doc["version"])?;
    let mut attempts = Map::new();
    let mut events = Map::<&str, Map<&str, &Value>>::new();
    for row in doc["rows"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("empty attempt roster")?
    {
        object(
            row,
            &["event_id", "view", "family_id", "kind", "ball", "reference"],
            &SLICES,
        )?;
        let (event, view) = (text(&row["event_id"])?, text(&row["view"])?);
        text(&row["family_id"])?;
        if !matches!(view, "behind" | "trail" | "lead" | "close")
            || attempts.contains_key(&(event, view))
        {
            return Err("invalid view or duplicate attempt".into());
        }
        if !matches!(row["kind"].as_str(), Some("strike" | "control"))
            || !matches!(row["ball"].as_str(), Some("regulation" | "foam"))
        {
            return Err("invalid attempt kind or ball".into());
        }
        for field in SLICES {
            if let Some(x) = row.get(field) {
                text(x)?;
            }
        }
        object(&row["reference"], &[], &FIELDS)?;
        let reference = row["reference"].as_object().unwrap();
        if row["kind"] == "control" && !reference.is_empty() {
            return Err("controls cannot have shot references".into());
        }
        let mut values = Fields::new();
        for (k, x) in reference {
            values.insert(k, number(k, x)?);
        }
        let shared = events.entry(event).or_default();
        let attrs = ["family_id", "kind", "ball", "club", "shape"]
            .into_iter()
            .filter_map(|k| row.get(k).map(|v| (k, v)));
        for (k, x) in attrs.chain(reference.iter().map(|(k, v)| (k.as_str(), v))) {
            if let Some(prev) = shared.insert(k, x) {
                if prev != x && !(prev.is_number() && prev.as_f64() == x.as_f64()) {
                    return Err(format!("inconsistent {k} across views").into());
                }
            }
        }
        derive(&mut values)?;
        attempts.insert(
            (event, view),
            Attempt {
                row,
                reference: values,
            },
        );
    }
    Ok(attempts)
}
fn has(values: &Fields<'_>, keys: &[(&str, f64)]) -> bool {
    keys.iter().all(|(k, _)| values.contains_key(k))
}
fn reading<'a>(row: &'a Value, mode: &str) -> Result<Reading<'a>> {
    object(
        row,
        &["event_id", "view", "values"],
        &["reason", "triggered"],
    )?;
    let items = row["values"]
        .as_object()
        .ok_or("expected keyed measurement values")?;
    let mut values = Fields::new();
    let mut sources = Map::new();
    for (field, v) in items {
        let k = field.as_str();
        object(v, &["source", "value"], &[])?;
        let tag = text(&v["source"])?;
        let ok = if PROJECTIONS.contains(&k) {
            tag == "projected"
        } else {
            FIELDS.contains(&k)
                && (matches!(tag, "inferred" | "unknown")
                    || tag
                        == if SPIN.iter().any(|(s, _)| *s == k) {
                            "optical"
                        } else {
                            "image"
                        })
        };
        if !ok || (mode == "numeric" && !matches!(tag, "inferred" | "unknown")) {
            return Err(format!("invalid source for {k}").into());
        }
        values.insert(k, number(k, &v["value"])?);
        sources.insert(k, tag);
    }
    let reason = row.get("reason").map(text).transpose()?;
    if reason.is_none() && !has(&values, &LAUNCH) {
        return Err("missing launch reason".into());
    }
    let triggered = row
        .get("triggered")
        .map(|v| v.as_bool().ok_or("invalid live trigger"))
        .transpose()?;
    if triggered.is_some() && (mode != "live" || (triggered == Some(false) && !values.is_empty())) {
        return Err("invalid live trigger".into());
    }
    derive(&mut values)?;
    for k in DERIVED {
        if values.contains_key(k) {
            sources.insert(k, "derived");
        }
    }
    Ok(Reading {
        values,
        sources,
        triggered,
        reason,
    })
}
fn returns<'a>(
    doc: &'a Value,
    roster: &Value,
    attempts: &Map<Key<'_>, Attempt<'_>>,
) -> Result<Map<Key<'a>, Reading<'a>>> {
    object(doc, &META, &["rows", "run"])?;
    text(&doc["run"])?;
    if META.iter().any(|k| doc[k] != roster[k]) {
        return Err("run metadata does not match roster".into());
    }
    let mut rows = Map::new();
    for row in doc["rows"].as_array().ok_or("expected returns list")? {
        let key = (text(&row["event_id"])?, text(&row["view"])?);
        if !attempts.contains_key(&key) || rows.contains_key(&key) {
            return Err("unknown or duplicate return".into());
        }
        rows.insert(key, reading(row, text(&doc["mode"])?)?);
    }
    if rows.len() != attempts.len() {
        return Err("provide every attempt, including no-reads".into());
    }
    Ok(rows)
}
fn summary(values: &[f64]) -> Value {
    if values.is_empty() {
        return json!({"n":0});
    }
    let mut absolute: Vec<_> = values.iter().map(|x| x.abs()).collect();
    absolute.sort_unstable_by(f64::total_cmp);
    let position = (absolute.len() - 1) as f64 * 0.95;
    let (lo, hi) = (
        absolute[position.floor() as usize],
        absolute[position.ceil() as usize],
    );
    let mean = |sample: &[f64]| {
        let (mut sum, mut correction) = (0.0f64, 0.);
        for &v in sample {
            let total = sum + v;
            correction += if sum.abs() >= v.abs() {
                (sum - total) + v
            } else {
                (v - total) + sum
            };
            sum = total;
        }
        (sum + correction) / sample.len() as f64
    };
    json!({"n":values.len(),"bias":mean(values),"mae":mean(&absolute),"p95":lo+(hi-lo)*position.fract()})
}
fn error(key: &str, truth: &Fields<'_>, r: &Reading<'_>) -> Option<f64> {
    let d = r.values.get(key)? - truth.get(key)?;
    Some(if matches!(key, "axis_deg" | "face_to_path_deg") {
        wrap(d)
    } else {
        d
    })
}
struct Pair<'a> {
    attempt: &'a Attempt<'a>,
    run: &'a Reading<'a>,
    prior: Option<&'a Reading<'a>>,
}
fn field(key: &str, strikes: &[&Pair<'_>], paired: bool) -> Value {
    let mut refs = 0;
    let mut reads = 0;
    let mut errors = Vec::new();
    let (mut gained, mut lost) = (0, 0);
    let mut old = Vec::new();
    let mut new = Vec::new();
    let mut sources = Map::<&str, (usize, Vec<f64>)>::new();
    for row in strikes {
        let truth = &row.attempt.reference;
        refs += usize::from(truth.contains_key(key));
        let present = row.run.values.contains_key(key);
        let current = error(key, truth, row.run);
        if present {
            reads += 1;
            let group = sources.entry(row.run.sources[key]).or_default();
            group.0 += 1;
            if let Some(e) = current {
                errors.push(e);
                group.1.push(e);
            }
        }
        if let Some(prior) = row.prior {
            let prev = prior.values.contains_key(key);
            gained += usize::from(!prev && present);
            lost += usize::from(prev && !present);
            if let (Some(before), Some(after)) = (error(key, truth, prior), current) {
                old.push(before);
                new.push(after);
            }
        }
    }
    let mut result =
        json!({"references":refs,"reads":reads,"paired":summary(&errors),"by_source":{}});
    for (tag, (n, errors)) in sources {
        result["by_source"][tag] = json!({"reads":n,"paired":summary(&errors)});
    }
    if paired {
        result["comparison"] = json!({"gained":gained,"lost":lost,"baseline_common":summary(&old),"candidate_common":summary(&new)});
    }
    result
}
fn joint(limits: &[(&str, f64)], rows: &[&Pair<'_>], paired: bool) -> Value {
    let supported = |r: &Reading<'_>| {
        limits
            .iter()
            .all(|(k, _)| matches!(r.sources.get(k), Some(&"image" | &"optical")))
    };
    let passes = |truth: &Fields<'_>, r: &Reading<'_>| {
        limits
            .iter()
            .all(|(k, x)| error(k, truth, r).is_some_and(|e| e.abs() <= *x))
    };
    let (mut refs, mut reads, mut both, mut passed) = (0, 0, 0, 0);
    let (mut seen, mut seen_paired, mut seen_passed) = (0, 0, 0);
    let (mut old, mut gained, mut lost, mut sg, mut sl) = (0, 0, 0, 0, 0);
    for row in rows {
        let truth = &row.attempt.reference;
        let eligible = has(truth, limits);
        let present = has(&row.run.values, limits);
        let pass = passes(truth, row.run);
        let sup = supported(row.run);
        refs += usize::from(eligible);
        reads += usize::from(present);
        both += usize::from(eligible && present);
        passed += usize::from(pass);
        seen += usize::from(sup);
        seen_paired += usize::from(sup && eligible);
        seen_passed += usize::from(sup && pass);
        if let Some(prior) = row.prior {
            let previous = passes(truth, prior);
            let prior_supported = previous && supported(prior);
            old += usize::from(previous);
            gained += usize::from(!previous && pass);
            lost += usize::from(previous && !pass);
            sg += usize::from(!prior_supported && sup && pass);
            sl += usize::from(prior_supported && !(sup && pass));
        }
    }
    let mut report = json!({"references":refs,"reads":reads,"paired":both,"missing_reference":rows.len()-refs,"no_read":refs-both,"outside":both-passed,"passed":passed,"supported_reads":seen,"supported_paired":seen_paired,"supported_passed":seen_passed});
    if paired {
        report["comparison"] = json!({"baseline_passed":old,"gained":gained,"lost":lost,"supported":{"gained":sg,"lost":sl}});
    }
    report
}
fn panel(rows: &[Pair<'_>], paired: bool) -> Value {
    let (strikes, controls): (Vec<_>, Vec<_>) =
        rows.iter().partition(|r| r.attempt.row["kind"] == "strike");
    let known = |rows: &[&Pair<'_>]| rows.iter().filter(|p| p.run.triggered.is_some()).count();
    let triggered = |rows: &[&Pair<'_>]| {
        rows.iter()
            .filter(|p| p.run.triggered == Some(true))
            .count()
    };
    let mut missing = Map::<&str, usize>::new();
    for row in &strikes {
        if !has(&row.run.values, &LAUNCH) {
            *missing.entry(row.run.reason.unwrap()).or_default() += 1;
        }
    }
    let mut report = json!({"strikes":strikes.len(),"strike_triggers":{"known":known(&strikes),"triggered":triggered(&strikes)},
        "missing_launch_reasons":missing,
        "controls":{"n":controls.len(),"known":known(&controls),"triggered":triggered(&controls),
            "false_launch":controls.iter().filter(|r|has(&r.run.values,&LAUNCH)).count(),
            "false_spin":controls.iter().filter(|r|has(&r.run.values,&SPIN)).count(),
            "any_read":controls.iter().filter(|r|!r.run.values.is_empty()).count()},
        "fields":{},"joint":{}
    });
    for k in FIELDS.into_iter().chain(DERIVED).chain(PROJECTIONS) {
        report["fields"][k] = field(k, &strikes, paired);
    }
    for (k, limits) in GATES {
        report["joint"][k] = joint(limits, &strikes, paired);
    }
    report
}
fn canonical(v: &Value, bytes: &mut String) {
    match v {
        Value::Array(rows) => {
            bytes.push('[');
            for (i, x) in rows.iter().enumerate() {
                if i > 0 {
                    bytes.push_str(", ");
                }
                canonical(x, bytes);
            }
            bytes.push(']');
        }
        Value::Object(m) => {
            let mut keys: Vec<_> = m.keys().collect();
            keys.sort_unstable();
            bytes.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    bytes.push_str(", ");
                }
                canonical(&json!(k), bytes);
                bytes.push_str(": ");
                canonical(&m[k], bytes);
            }
            bytes.push('}');
        }
        Value::String(_) => {
            for code in v.to_string().encode_utf16() {
                if code < 127 {
                    bytes.push(char::from(code as u8));
                } else {
                    bytes.push_str(&format!("\\u{code:04x}"));
                }
            }
        }
        Value::Number(n) if n.is_f64() => bytes.push_str(&schema::decimal(n.as_f64().unwrap())),
        _ => bytes.push_str(&v.to_string()),
    }
}
/// Score one independently supplied attempt roster and return file. Optional
/// comparisons use exactly the same event/view set and split metadata.
pub fn score(
    doc: &Value,
    predictions: &Value,
    baseline: Option<&Value>,
    by: &[&str],
) -> Result<Value> {
    let attempts = roster(doc)?;
    let run = returns(predictions, doc, &attempts)?;
    let previous = baseline.map(|v| returns(v, doc, &attempts)).transpose()?;
    if baseline.is_some_and(|b| b["run"] == predictions["run"]) {
        return Err("choose distinct run IDs".into());
    }
    if by.iter().any(|k| !SLICES.contains(k)) || by.iter().collect::<Set<_>>().len() != by.len() {
        return Err("invalid slice".into());
    }
    let dimensions: Vec<_> = ["view", "ball"]
        .into_iter()
        .chain(by.iter().copied())
        .collect();
    let mut groups = Map::<Vec<&str>, Vec<Pair<'_>>>::new();
    for (key, attempt) in &attempts {
        let labels = dimensions
            .iter()
            .map(|k| text(&attempt.row[k]))
            .collect::<Result<Vec<_>>>()?;
        groups.entry(labels).or_default().push(Pair {
            attempt,
            run: &run[key],
            prior: previous.as_ref().map(|p| &p[key]),
        });
    }
    let mut canonical_bytes = String::new();
    canonical(doc, &mut canonical_bytes);
    let mut result = json!({"roster_sha256":format!("{:x}",Sha256::digest(canonical_bytes.as_bytes())),"run":predictions["run"],"baseline":baseline.map(|b|&b["run"]),"panels":[]});
    for key in META {
        result[key] = doc[key].clone();
    }
    for (labels, rows) in groups {
        let mut item = panel(&rows, baseline.is_some());
        for (k, name) in dimensions.iter().zip(labels) {
            item[*k] = json!(name);
        }
        result["panels"].as_array_mut().unwrap().push(item);
    }
    Ok(result)
}
pub fn command(args: &[String]) -> Result<()> {
    let [roster, predictions, opts @ ..] = args else {
        return Err("expected measurement-score ROSTER RETURNS [--baseline RETURNS] [--by club|scene|shape]".into());
    };
    let mut previous = None;
    let mut by = Vec::new();
    for item in opts.chunks(2) {
        match item {
            [key, file] if key == "--baseline" && previous.is_none() => {
                previous = Some(data::load(Path::new(file))?)
            }
            [key, name] if key == "--by" => by.push(name.as_str()),
            _ => return Err("expected --baseline FILE or --by FIELD".into()),
        }
    }
    let report = score(
        &data::load(Path::new(roster))?,
        &data::load(Path::new(predictions))?,
        previous.as_ref(),
        &by,
    )?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
#[cfg(test)]
mod tests;
