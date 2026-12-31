//! Resolve only pre-impact equipment identifiers and head rotation.
//! Measured launch, carry and finish cannot participate in this routing.
use super::*;
use std::collections::BTreeMap;
pub type Setups = BTreeMap<String, Value>;
pub fn registry(value: &Value) -> Result<Option<Setups>> {
    let Some(items) = value.get("setups") else {
        return Ok(None);
    };
    let rows = items
        .as_array()
        .filter(|v| !v.is_empty() && value.as_object().is_some_and(|o| o.len() == 1))
        .ok_or("expected a nonempty equipment study")?;
    let mut setups = Setups::new();
    for row in rows {
        let id = row["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("expected equipment ID")?;
        if !row["club"].is_string() || setups.insert(id.to_owned(), row.clone()).is_some() {
            return Err("expected unique equipment IDs and club names".into());
        }
    }
    Ok(Some(setups))
}
pub fn metadata(setup: &Value) -> Result<Value> {
    let mut result = json!({});
    for key in ["id", "club", "headId", "ballId", "shaftId", "evidence"] {
        result[key] = setup
            .get(key)
            .ok_or_else(|| format!("missing {key}"))?
            .clone();
    }
    Ok(result)
}
type Assignments = BTreeMap<(usize, usize), (String, Option<[f64; 3]>)>;
fn read_map(path: &Path) -> Result<(Assignments, String)> {
    let raw = fs::read(path)?;
    let mut csv = csv::Reader::from_reader(raw.as_slice());
    let headings = csv.headers()?.iter().collect::<Vec<_>>();
    let names = [
        "source",
        "row",
        "setup_id",
        "normal_rad_s",
        "toe_rad_s",
        "up_rad_s",
    ];
    if headings != names && headings != names[..3] {
        return Err("unexpected equipment map columns".into());
    }
    let mut result = Assignments::new();
    for row in csv.records() {
        let row = row?;
        let key = (
            row[0].trim().parse::<usize>()?,
            row[1].trim().parse::<usize>()?,
        );
        if key.0 == 0 || key.1 == 0 || row[2].is_empty() || result.contains_key(&key) {
            return Err("expected a unique positive source and row, and a setup ID".into());
        }
        let omega = if row.iter().skip(3).any(|v| !v.is_empty()) {
            let mut w = [0.; 3];
            for (i, x) in w.iter_mut().enumerate() {
                *x = row[i + 3].trim().parse::<f64>()?;
                if !x.is_finite() || x.abs() > 500. {
                    return Err("invalid pre-impact head rotation".into());
                }
            }
            Some(w)
        } else {
            None
        };
        result.insert(key, (row[2].to_owned(), omega));
    }
    Ok((result, hash(&raw)))
}
pub fn assign(
    records: &[Value],
    setups: Option<&Setups>,
    path: Option<&Path>,
    subset: bool,
) -> Result<(Vec<Value>, Option<String>)> {
    let mut output = records.to_vec();
    let Some(setups) = setups else {
        if path.is_some() || records.iter().any(|r| r.get("setupId").is_some()) {
            return Err("equipment assignment requires a setup study".into());
        }
        return Ok((output, None));
    };
    let mut mapping = path.map(read_map).transpose()?;
    for row in &mut output {
        if !row["reason"].is_null() {
            continue;
        }
        let club = row["club"]
            .as_str()
            .or_else(|| row["delivery"]["club"].as_str())
            .unwrap_or("")
            .to_owned();
        if !row["delivery"].is_null() && row["delivery"]["club"] != club {
            return Err("equipment and delivery clubs disagree".into());
        }
        if let Some((map, _)) = &mut mapping {
            if row.get("setupId").is_some() {
                return Err("choose a row assignment or equipment map".into());
            }
            let key = (
                row["source"].as_u64().ok_or("missing source")? as usize,
                row["row"].as_u64().ok_or("missing row")? as usize,
            );
            let Some((selected, omega)) = map.remove(&key) else {
                row["reason"] = json!("no_setup_assignment");
                continue;
            };
            row["setupId"] = json!(selected);
            if let Some(rate) = omega {
                if !row["delivery"].is_object() || row["delivery"].get("headOmegaRadS").is_some() {
                    return Err("rotation needs one complete unassigned delivery".into());
                }
                row["delivery"]["headOmegaRadS"] = json!(rate);
            }
        }
        if row.get("setupId").is_none() {
            let mut matches = setups.values().filter(|r| r["club"] == club);
            let first = matches.next();
            if first.is_none() && subset {
                row["reason"] = json!("unsupported_setup_club");
                continue;
            }
            let selected = first
                .filter(|_| matches.next().is_none())
                .ok_or("supply one matching setup ID for this club")?;
            row["setupId"] = selected["id"].clone();
        }
        if row["setupId"]
            .as_str()
            .and_then(|id| setups.get(id))
            .is_none_or(|s| s["club"] != club)
        {
            return Err("unknown or mismatched equipment assignment".into());
        }
    }
    if mapping.as_ref().is_some_and(|(map, _)| !map.is_empty()) {
        return Err("equipment map references absent or ineligible source rows".into());
    }
    Ok((output, mapping.map(|(_, digest)| digest)))
}
