//! Compare by the frozen (source, row) export key, independent of file order.
use super::*;
type Raw = BTreeMap<String, String>;
struct Replay {
    row: Raw,
    details: Option<Value>,
}
fn field<'a>(r: &'a Raw, k: &str) -> Result<&'a str> {
    Ok(r.get(k).ok_or_else(|| format!("missing column {k}"))?)
}
fn scalar(r: &Raw, k: &str) -> Result<f64> {
    let x = field(r, k)?.parse::<f64>()?;
    if !x.is_finite() {
        return Err("non-finite replay value".into());
    }
    Ok(x)
}
fn review(
    folder: &Path,
    session: &Path,
    name: &str,
    plan: &Value,
    mapped: &BTreeMap<Key, &Value>,
) -> Result<BTreeMap<Key, Replay>> {
    let meta = read(&folder.join("Review.json"))?;
    let equipment = &plan["protocol"]["equipment"];
    let setup = text(&equipment["id"])?;
    let profile = &meta["profile"];
    if [
        "range_air_version",
        "range_air_sha256",
        "impact_response_version",
        "impact_response_sha256",
    ]
    .iter()
    .any(|k| profile.get(k).is_some())
        || meta.get("club_corrections").is_some()
    {
        return Err(
            "impact protocol does not pin range air, impact response or club corrections".into(),
        );
    }
    let sha = hash(&fs::read(session.join(format!("{name}.csv")))?);
    if meta["engine_sha256"] != plan["engineSha256"]
        || meta["base"] != "coupled-7i-1"
        || meta["face_frame"] != "strike"
        || profile["sha256"] != plan["librarySha256"]
        || profile["setup_map_sha256"] != sha
        || ["id", "headId", "shaftId", "ballId", "club"]
            .into_iter()
            .any(|k| equipment[k].is_null() || meta["equipment"][setup][k] != equipment[k])
    {
        return Err("replay engine, release, equipment or row map differs from the audit".into());
    }
    let path = folder.join("ClubContact.json");
    let mut contacts = if path.exists() {
        read(&path)?
    } else {
        json!({})
    };
    let contacts = contacts.as_object_mut().ok_or("invalid contact table")?;
    let mut indexed = BTreeMap::new();
    let mut reader = csv::Reader::from_path(folder.join("Replay.csv"))?;
    let headers = reader.headers()?;
    if headers.iter().collect::<BTreeSet<_>>().len() != headers.len() {
        return Err("repeated replay columns".into());
    }
    for row in reader.deserialize::<Raw>() {
        let row = row?;
        let key = (
            field(&row, "source")?.parse::<u64>()?,
            field(&row, "row")?.parse::<u64>()?,
        );
        let assignment = mapped.get(&key).ok_or("unknown replay row")?;
        if indexed.contains_key(&key)
            || field(&row, "setup_id")? != setup
            || field(&row, "club")? != text(&equipment["club"])?
            || field(&row, "face_frame")? != "strike"
        {
            return Err("duplicate or mismatched replay row".into());
        }
        let measured = point(&assignment["headOmegaRadS"])?;
        for (axis, value) in ["normal", "toe", "up"].into_iter().zip(measured.to_array()) {
            let k = format!("pre_{axis}_rad_s");
            if if name == "rotation" {
                scalar(&row, &k)? != value
            } else {
                !field(&row, &k)?.is_empty()
            } {
                return Err("unexpected incoming rotation in replay".into());
            }
        }
        let details = match field(&row, "club_status")? {
            "missing" | "out_of_bounds" => None,
            "available" => {
                let c = contacts
                    .remove(field(&row, "shot")?)
                    .ok_or("missing assigned contact")?;
                let event = &c["event"];
                let details = &event["contactStudy"];
                let speed = point(&event["outgoing"])?.length();
                let expected = scalar(&row, "club_speed_mph")? * 0.44704;
                if c["setupId"] != setup
                    || event["kind"] != "club"
                    || !details.is_object()
                    || (speed - expected).abs() > 1e-9 * speed.abs().max(expected.abs())
                    || (name == "rotation" && point(&details["shaft"]["initialRadS"])? != measured)
                {
                    return Err("club event does not match the assigned strike".into());
                }
                Some(details.clone())
            }
            _ => return Err("unknown club result status".into()),
        };
        indexed.insert(key, Replay { row, details });
    }
    if !contacts.is_empty() || indexed.len() != mapped.len() {
        return Err("unmatched contacts or missing replay rows".into());
    }
    Ok(indexed)
}
fn errors(row: &Raw, details: &Value, measurement: Option<&Value>) -> Result<Value> {
    let diff = |k: &str| -> Result<f64> {
        Ok(scalar(row, &format!("club_{k}_m"))? - scalar(row, &format!("tm_{k}_m"))?)
    };
    let mut e = json!({"landingYd":diff("forward")?.hypot(diff("right")?)/0.9144});
    if let Some(m) = measurement {
        let t = &details["transfer"];
        let approach = number(&t["approachMps"])?;
        let separation = number(&t["separationMps"])?;
        let translation = number(&t["ballTranslationJ"])?;
        for (k, pred) in [
            ("ballSpeedMph", scalar(row, "club_speed_mph")?),
            ("approachMps", approach),
            ("separationMps", separation),
            ("normalRestitution", separation / approach),
            (
                "translationFraction",
                translation / number(&t["headIncidentJ"])?,
            ),
            ("ballTranslationJ", translation),
            ("ballEnergyFraction", number(&t["ballToHeadRatio"])?),
        ] {
            if !pred.is_finite() {
                return Err("invalid transfer diagnostic".into());
            }
            if let Some(actual) = m.get(k) {
                e[k] = json!(pred - number(actual)?);
            }
        }
        if let Some(v) = m.get("postHeadOmegaRadS") {
            e["postHeadOmegaRadS"] =
                json!((point(&details["shaft"]["headRadS"])? - point(v)?).to_array());
        }
    }
    Ok(e)
}
pub fn compare(session: &Path, control: &Path, rotation: &Path) -> Result<Value> {
    let report = read(&session.join("audit.json"))?;
    let plan = &report["plan"];
    let mut mapped = BTreeMap::new();
    let mut order = Vec::new();
    for a in list(&report["attempts"])? {
        if a.get("headOmegaRadS").is_some() {
            if let Some(key) = key(a)? {
                if mapped.insert(key, a).is_some() {
                    return Err("repeated mapped impact".into());
                }
                order.push(key);
            }
        }
    }
    if mapped.is_empty() || report["mapped"] != mapped.len() || plan["engineSha256"] != revision()?
    {
        return Err("missing mapped rotations or unexpected engine revision".into());
    }
    let left = review(control, session, "control", plan, &mapped)?;
    let right = review(rotation, session, "rotation", plan, &mapped)?;
    let mut rows = Vec::new();
    let mut pairs = BTreeMap::<String, Vec<[Value; 2]>>::new();
    for key in order {
        let (a, b, data) = (&left[&key], &right[&key], mapped[&key]);
        if a.row.keys().chain(b.row.keys()).any(|k| {
            (k.starts_with("delivery_") || k.starts_with("tm_") || k == "shot")
                && a.row.get(k) != b.row.get(k)
        }) {
            return Err("mapped delivery or reference flight changed".into());
        }
        let mut row = json!({"slot":data["slot"],"source":key.0,"row":key.1,"controlStatus":a.row["club_status"],"rotationStatus":b.row["club_status"]});
        let m = data.get("measurement");
        if let Some(m) = m {
            row["outsidePassiveRange"] = m["outsidePassiveRange"].clone();
            let xy: [f64; 2] = serde_json::from_value(m["strikeMm"].clone())?;
            row["trackmanMinusSurveyMm"] = json!([
                scalar(&a.row, "delivery_offset_mm")? - xy[0],
                scalar(&a.row, "delivery_height_mm")? - xy[1]
            ]);
        }
        if let (Some(x), Some(y)) = (&a.details, &b.details) {
            row["control"] = errors(&a.row, x, m)?;
            row["rotation"] = errors(&b.row, y, m)?;
            for (k, val) in row["control"].as_object().unwrap() {
                pairs
                    .entry(k.clone())
                    .or_default()
                    .push([val.clone(), row["rotation"][k].clone()]);
            }
        }
        rows.push(row)
    }
    let mut metrics = json!({});
    for (key, values) in &pairs {
        let mae = |side: usize| -> Result<Value> {
            let n = values.len() as f64;
            let width = values[0][side].as_array().map_or(1, Vec::len);
            let mut result = Vec::new();
            for k in 0..width {
                let mut total = 0.;
                for pair in values {
                    let v = &pair[side];
                    total += number(if v.is_array() { &v[k] } else { v })?.abs()
                }
                result.push(total / n);
            }
            Ok(if width == 1 {
                json!(result[0])
            } else {
                json!(result)
            })
        };
        metrics[key] = json!({"n":values.len(),"controlMAE":mae(0)?,"rotationMAE":mae(1)?});
    }
    Ok(
        json!({"planSha256":digest(plan)?,"engineSha256":plan["engineSha256"],"planned":report["planned"],"incoming":report["incoming"],"measured":report["measured"],"mapped":mapped.len(),"paired":pairs.get("landingYd").map_or(0,Vec::len),"metrics":metrics,"rows":rows}),
    )
}
