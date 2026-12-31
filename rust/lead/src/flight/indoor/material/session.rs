//! Frozen clean-contact measurement plans, independent laboratory reduction,
//! and paired comparison. Outcome availability never selects a replay input.
use super::*;
use crate::{impact::contact::forest::Mt19937, venue::omni_render::PlanFormat};
use glam::DMat3 as M;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
pub mod measurement;
mod paired;
pub use paired::compare;
#[cfg(test)]
mod tests;

fn revision() -> Result<&'static str> {
    let script = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../vision/material_replay.mjs"
    ));
    let value = script
        .lines()
        .find_map(|s| {
            s.strip_prefix("export const revision = '")
                .and_then(|s| s.strip_suffix('\''))
        })
        .ok_or("missing material bridge revision")?;
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid engine revision".into());
    }
    Ok(value)
}
fn digest(value: &Value) -> Result<String> {
    let mut data = Vec::new();
    value.serialize(&mut serde_json::Serializer::with_formatter(
        &mut data, PlanFormat,
    ))?;
    Ok(hash(&data))
}
fn text(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "expected a nonempty string".into())
}
fn list(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected an array".into())
}
fn matrix(v: &Value) -> Result<M> {
    let items: [[f64; 3]; 3] = serde_json::from_value(v.clone())?;
    let m = M::from_cols_array_2d(&items).transpose();
    if !m.is_finite() {
        return Err("invalid matrix".into());
    }
    Ok(m)
}
fn day(s: &str) -> Result<&str> {
    if s.parse::<jiff::civil::Date>()?.to_string() != s {
        return Err("expected YYYY-MM-DD".into());
    }
    Ok(s)
}
fn shuffled(order: &mut Mt19937) -> [usize; 10] {
    let mut ids = std::array::from_fn(|i| i);
    for n in (2..=10_usize).rev() {
        let bits = n.ilog2() + 1;
        let mut k = n;
        while k >= n {
            k = (order.draw() >> (32 - bits)) as usize
        }
        ids.swap(n - 1, k);
    }
    ids
}
pub fn make_plan(
    library: &[u8],
    id: &str,
    date: &str,
    seed: u64,
    speeds: &Value,
    offset: &Value,
    pilot: Option<&Value>,
) -> Result<Value> {
    let entries = equipment::registry(&parse(library)?)?.ok_or("missing assembly registrations")?;
    let setup = entries.get(id).ok_or("unknown equipment setup")?;
    let mut equipment = json!({});
    for k in ["id", "club", "headId", "shaftId", "ballId"] {
        equipment[k] = json!(text(&setup[k])?)
    }
    let rate = list(speeds)?;
    let d = number(offset)?;
    if rate.len() != 2
        || number(&rate[0])? <= 0.
        || number(&rate[1])? <= number(&rate[0])?
        || d <= 0.
    {
        return Err("expected two increasing positive speeds and a positive offset".into());
    }
    let protocol = json!({"equipment":equipment,"approachMps":speeds,"offsetMm":offset});
    let mut plan = json!({"protocol":protocol,"date":day(date)?,"seed":seed,"librarySha256":hash(library),"engineSha256":revision()?,"pilotSha256":null});
    if let Some(a) = pilot {
        let prev = &a["plan"];
        if !prev["pilotSha256"].is_null()
            || a["measured"].as_u64().unwrap_or_default() == 0
            || prev["protocol"] != protocol
            || day(text(&prev["date"])?)? >= date
            || prev["seed"] == seed
        {
            return Err(
                "follow-up needs the same protocol, a later date, a new seed and a measured pilot"
                    .into(),
            );
        }
        plan["pilotSha256"] = json!(digest(a)?);
    }
    let words = [seed as u32, (seed >> 32) as u32];
    let mut rng = Mt19937::from_words(&words[..if words[1] == 0 { 1 } else { 2 }]);
    let neg = offset.as_i64().map_or_else(|| json!(-d), |i| json!(-i));
    let sites = [
        ("center", json!(0), json!(0)),
        ("high", json!(0), offset.clone()),
        ("low", json!(0), neg.clone()),
        ("toe", offset.clone(), json!(0)),
        ("heel", neg, json!(0)),
    ];
    let mut slots = Vec::new();
    for block in 1..=4 {
        for index in shuffled(&mut rng) {
            let (site, y, z) = &sites[index / 2];
            slots.push(json!({"slot":slots.len()+1,"block":block,"site":site,"toeMm":y,"upMm":z,"approachMps":rate[index%2]}))
        }
    }
    plan["slots"] = Value::Array(slots);
    Ok(plan)
}
pub fn template(plan: &Value) -> Result<Value> {
    let entries=list(&plan["slots"])?.iter().map(|v|json!({"slot":v["slot"],"source":null,"row":null,"centerFromLocal":null,"record":null})).collect::<Vec<_>>();
    Ok(
        json!({"planSha256":digest(plan)?,"date":null,"setupId":null,"faceCenterM":null,"attempts":entries}),
    )
}
type Key = (u64, u64);
fn key(v: &Value) -> Result<Option<Key>> {
    if v["source"].is_null() && v["row"].is_null() {
        return Ok(None);
    }
    let idx = |k: &str| {
        v[k].as_u64()
            .filter(|i| *i > 0)
            .ok_or("expected positive source and row")
    };
    Ok(Some((idx("source")?, idx("row")?)))
}
fn index<'a>(plan: &Value, capture: &'a Value) -> Result<BTreeMap<u64, &'a Value>> {
    if capture["planSha256"] != digest(plan)?
        || capture["date"] != plan["date"]
        || capture["setupId"] != plan["protocol"]["equipment"]["id"]
    {
        return Err("capture and frozen plan disagree".into());
    }
    let mut by_slot = BTreeMap::new();
    let mut mapped = BTreeSet::new();
    let n = list(&plan["slots"])?.len() as u64;
    for entry in list(&capture["attempts"])? {
        let slot = entry["slot"]
            .as_u64()
            .filter(|i| (1..=n).contains(i))
            .ok_or("expected a planned slot")?;
        if by_slot.insert(slot, entry).is_some() || key(entry)?.is_some_and(|k| !mapped.insert(k)) {
            return Err("repeated slot or source row".into());
        }
    }
    Ok(by_slot)
}
fn incoming(r: &Value, basis: &Value) -> Result<(V, M, M, String)> {
    let segment = json!({"timeS":r["before"]["timeS"],"headM":r["before"]["headM"]});
    let local = measurement::rotation_input(&r["markersM"], &segment, &r["firstTouchS"])?;
    let transform = matrix(basis)?;
    if !(transform.transpose() * transform).abs_diff_eq(M::IDENTITY, 1e-6) {
        return Err("expected an orthogonal transformation into center-face axes".into());
    }
    let axial = transform * transform.determinant().signum();
    let rate = axial * point(&local["headOmegaRadS"])?;
    if !rate.is_finite() || rate.abs().max_element() > 500. {
        return Err("center-frame rate outside the solver range".into());
    }
    let heads: Vec<Vec<[f64; 3]>> = serde_json::from_value(segment["headM"].clone())?;
    Ok((rate, transform, axial, digest(&json!(heads))?))
}
fn read_slot(entry: &Value, center: V) -> Value {
    let record = &entry["record"];
    if record.is_null() {
        return json!({"preError":"Missing capture"});
    }
    let (omega, basis, axial, digest) = match incoming(record, &entry["centerFromLocal"]) {
        Ok(x) => x,
        Err(e) => return json!({"preError":e.to_string()}),
    };
    let mut result = json!({"headOmegaRadS":omega.to_array(),"trackSha256":digest});
    let measured = || -> Result<Value> {
        let mut m = measurement::measure(record)?;
        let speed = (2. * number(&m["ballTranslationJ"])? / number(&record["ballMassKg"])?).sqrt()
            / 0.44704;
        let arm = (basis * point(&record["strikeM"])? - center) * 1000.;
        let post = axial * point(&m["postHeadOmegaRadS"])?;
        if !speed.is_finite() || !arm.is_finite() || !post.is_finite() {
            return Err("invalid lab reduction".into());
        }
        m["ballSpeedMph"] = json!(speed);
        m["strikeMm"] = json!([arm.y, arm.z]);
        m["postHeadOmegaRadS"] = json!(post.to_array());
        m.as_object_mut().unwrap().remove("rotationInput");
        Ok(m)
    };
    match measured() {
        Ok(m) => result["measurement"] = m,
        Err(e) => result["measurementError"] = json!(e.to_string()),
    }
    result
}
fn stats(values: &[&Value]) -> Result<Value> {
    let mut result = json!({"n":values.len(),"mean":null,"sampleSD":null});
    let Some(first) = values.first() else {
        return Ok(result);
    };
    let n = values.len() as f64;
    let mut means = Vec::new();
    let mut dev = Vec::new();
    let width = first.as_array().map_or(1, Vec::len);
    for i in 0..width {
        let x = values
            .iter()
            .map(|v| number(if first.is_array() { &v[i] } else { v }))
            .collect::<Result<Vec<_>>>()?;
        let mean = x.iter().sum::<f64>() / n;
        means.push(mean);
        if n > 1. {
            dev.push((x.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.)).sqrt())
        }
    }
    let format = |x: Vec<f64>| {
        if first.is_array() {
            json!(x)
        } else {
            json!(x[0])
        }
    };
    result["mean"] = format(means);
    if n > 1. {
        result["sampleSD"] = format(dev)
    }
    Ok(result)
}
fn conditions(attempts: &[Value], speeds: &Value) -> Result<Value> {
    let mut output = Vec::new();
    for site in ["center", "heel", "high", "low", "toe"] {
        for speed in list(speeds)? {
            let group = attempts
                .iter()
                .filter(|v| v["site"] == site && v["approachMps"] == *speed)
                .collect::<Vec<_>>();
            let observed = group
                .iter()
                .filter_map(|v| v.get("measurement"))
                .collect::<Vec<_>>();
            let input = group
                .iter()
                .filter_map(|v| v.get("headOmegaRadS"))
                .collect::<Vec<_>>();
            let mut row = json!({"site":site,"targetApproachMps":speed,"planned":group.len(),"incomingRadS":stats(&input)?,"measured":observed.len(),"outsidePassiveRange":observed.iter().filter(|m|m["outsidePassiveRange"]==true).count()});
            for key in [
                "strikeMm",
                "ballSpeedMph",
                "approachMps",
                "normalRestitution",
                "translationFraction",
                "ballEnergyFraction",
                "contactTimeS",
                "postHeadOmegaRadS",
            ] {
                row[key] = stats(
                    &observed
                        .iter()
                        .filter_map(|m| m.get(key))
                        .collect::<Vec<_>>(),
                )?
            }
            output.push(row);
        }
    }
    Ok(Value::Array(output))
}
pub fn audit(
    library: &[u8],
    plan: &Value,
    capture: &Value,
    pilot: Option<&Value>,
) -> Result<Value> {
    let p = &plan["protocol"];
    let expected = make_plan(
        library,
        text(&p["equipment"]["id"])?,
        text(&plan["date"])?,
        plan["seed"].as_u64().ok_or("missing protocol seed")?,
        &p["approachMps"],
        &p["offsetMm"],
        pilot,
    )?;
    if digest(plan)? != digest(&expected)? {
        return Err("equipment, engine, pilot or schedule changed after freezing".into());
    }
    let entries = index(plan, capture)?;
    let center = point(&capture["faceCenterM"])?;
    let mut seen = BTreeSet::new();
    if let Some(a) = pilot {
        for v in list(&a["attempts"])? {
            if let Some(k) = v.get("trackSha256") {
                seen.insert(text(k)?.to_owned());
            }
        }
    }
    let mut attempts = Vec::new();
    let (mut incoming, mut mapped, mut measured) = (0, 0, 0);
    for slot in list(&plan["slots"])? {
        let entry = entries
            .get(&slot["slot"].as_u64().unwrap())
            .copied()
            .unwrap_or(&Value::Null);
        let mut row = slot.clone();
        row["source"] = entry["source"].clone();
        row["row"] = entry["row"].clone();
        let result = read_slot(entry, center);
        if let Some(k) = result.get("trackSha256") {
            if !seen.insert(text(k)?.to_owned()) {
                return Err("reused incoming marker track".into());
            }
            incoming += 1;
            mapped += i32::from(!entry["source"].is_null());
            measured += i32::from(result.get("measurement").is_some());
        }
        row.as_object_mut()
            .unwrap()
            .extend(result.as_object().unwrap().clone());
        attempts.push(row)
    }
    Ok(
        json!({"plan":plan,"planned":attempts.len(),"mapped":mapped,"incoming":incoming,"measured":measured,"conditions":conditions(&attempts,&p["approachMps"])?,"attempts":attempts}),
    )
}
mod command;
pub use command::run;
