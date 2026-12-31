//! Anonymous synthetic geometry diagnostics for the fixed 252-row roster.
//! The two variants share the same engine pose at every instant.
use super::super::{contact, lie};
use super::*;
use std::{collections::BTreeMap, path::Path};
fn counts(rows: &[&Value], alternative: bool) -> Value {
    let count = |key: &str| rows.iter().filter(|r| r[key] == true).count();
    let passed = count("ground_ok");
    let n = rows.len();
    if alternative {
        let profile = count("profile_ok");
        return json!({"total":n,"original_pass":count("before_ok"),"profile_pass":profile,
            "alternative_pass":passed as i64-profile as i64,"combined_pass":passed,"rejected":n-passed});
    }
    let mut by_response = BTreeMap::<&str, usize>::new();
    for r in rows {
        *by_response
            .entry(r["response"].as_str().unwrap())
            .or_default() += 1
    }
    json!({"total":n,"passed":passed,"rejected":n-passed,"clipped":count("clipped"),"by_response":by_response})
}
fn summarize(rows: Vec<Value>, alternative: bool) -> Value {
    let all = rows.iter().collect::<Vec<_>>();
    let mut report = json!({"version":1,"scope":"synthetic-ground-only","motion_profile_7i":"measured","summary":counts(&all,alternative)});
    for key in ["ground", "split", "response"] {
        if alternative && key == "response" {
            continue;
        }
        let mut groups = BTreeMap::<&str, Vec<&Value>>::new();
        for row in &rows {
            groups
                .entry(row[key].as_str().unwrap())
                .or_default()
                .push(row)
        }
        for (name, group) in groups {
            report[format!("by_{key}")][name] = counts(&group, alternative)
        }
    }
    if !alternative {
        for (key, control) in [("strikes", false), ("whiffs", true)] {
            report[key] = counts(
                &rows
                    .iter()
                    .filter(|r| r["control"] == control)
                    .collect::<Vec<_>>(),
                false,
            )
        }
    }
    let mut exclusions = BTreeMap::<&str, usize>::new();
    for r in &rows {
        for key in r["exclusions"].as_array().unwrap() {
            *exclusions.entry(key.as_str().unwrap()).or_default() += 1
        }
    }
    report["exclusions"] = json!(exclusions);
    report["rows"] = Value::Array(rows);
    report
}
fn mm(x: &Value) -> Result<f64> {
    Ok(format!("{:.4}", 1000. * value(x)?).parse()?)
}
fn diagnostic(i: usize, row: &Value, response: &Value, insert: Option<&Value>) -> Result<Value> {
    let mut q = json!({"row":i,"split":row["split"],"ground":row["scene"]["ground"],"club":row["club"],"control":row["control"],
        "response":response["kind"],"ground_ok":response["training_ok"],"exclusions":response["exclusions"]});
    if let Some(lie) = insert {
        q["variant"] = lie["variant"].clone();
        q["recess_mm"] = json!((value(&lie["recess_m"])? * 1000.).round_ties_even() as i64);
        q["before_mm"] = json!(mm(&lie["original_overlap_m"])?);
        q["profile_mm"] = json!(mm(&lie["profile_overlap_m"])?);
        q["profile_ok"] = json!(lie["profile_exclusions"] == json!([]));
        q["before_ok"] = json!(lie["original_exclusions"] == json!([]));
        q["after_mm"] = json!(mm(&response["overlap"])?);
    } else {
        q["environment"] = row["scene"]["environment"].clone();
        q["shape"] = row["shape"].clone();
        q["onset_ms"] = if response["onset"].is_null() {
            Value::Null
        } else {
            json!(mm(&response["onset"])?)
        };
        q["overlap_mm"] = json!(mm(&response["overlap"])?);
        q["clipped"] = response["clipped"].clone();
    }
    Ok(q)
}
pub fn audit(events: &[Value], arc: &Path) -> Result<(Value, Value)> {
    let rows = assignments(events)?;
    if rows.len() != 252 || rows != roster()? {
        return Err("expected all 252 published assignments".into());
    }
    let (mut original, mut fitted) = (Vec::new(), Vec::new());
    for (i, row) in rows.iter().enumerate() {
        let event = events
            .iter()
            .find(|e| e["id"] == row["event"])
            .ok_or("missing source event")?;
        let (mut swing, _) = setup(event, row, arc)?;
        let equipment = swing.equip()?;
        if row["club"] == "7i" {
            swing.drive("measured")?
        }
        let volume = equipment["volume_cc"].as_f64();
        let pose = |t| {
            let p = swing.pose(t);
            (p.head, p.face)
        };
        let before = contact::interaction(row, volume, false, pose)?;
        let (support, after) = lie::fit(row, volume, pose)?;
        original.push(diagnostic(i, row, &before, None)?);
        fitted.push(diagnostic(i, row, &after, Some(&support))?);
    }
    Ok((summarize(original, false), summarize(fitted, true)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_controls_and_preserve_exclusions() -> Result<()> {
        let rows = roster()?;
        let mut data = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let miss = r["control"] == true;
            let response = json!({"kind":if miss{"brush"}else{"none"},"onset":if miss{Some(-0.0025)}else{None},"overlap":if miss{0.00235}else{0.},
                "clipped":miss,"training_ok":!miss,"exclusions":if miss{vec!["contact_window_clipped"]}else{vec![]}});
            data.push(diagnostic(i, r, &response, None)?)
        }
        let report = summarize(data, false);
        assert_eq!(report["summary"]["passed"], 216);
        assert_eq!(report["summary"]["clipped"], 36);
        assert_eq!(report["whiffs"]["rejected"], 36);
        assert_eq!(report["exclusions"], json!({"contact_window_clipped":36}));
        assert_eq!(report["by_split"]["dev"]["passed"], 36);
        assert_eq!(report["by_ground"]["mat"]["total"], 140);
        assert_eq!(report["by_response"]["brush"]["rejected"], 36);
        for (i, r) in report["rows"].as_array().unwrap().iter().enumerate() {
            assert_eq!(r["row"], i);
            for k in ["event", "family", "seed", "golfer", "camera", "path"] {
                assert!(r.get(k).is_none())
            }
            if r["control"] == true {
                assert_eq!(r["onset_ms"], -2.5);
                assert_eq!(r["overlap_mm"], 2.35)
            }
        }
        assert!(audit(&[], Path::new(".")).is_err());
        Ok(())
    }
    #[test]
    fn all_published_sweeps_and_lies() -> Result<()> {
        if std::env::var_os("LEAD_GROUND_AUDIT").is_none() {
            return Ok(());
        }
        let arc = std::env::var_os("ARC_LAB_ROOT").ok_or("ARC_LAB_ROOT required")?;
        let (before, after) = audit(&events()?, Path::new(&arc))?;
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/omniverse");
        for (name, result) in [
            ("fidelity/ground-audit.json", before),
            ("rtx/lie-audit.json", after),
        ] {
            let original = serde_json::from_slice(&std::fs::read(base.join(name))?)?;
            crate::venue::camera_study::compare(&result, &original, name)?;
            eprintln!("{name} {}", result["summary"]);
        }
        Ok(())
    }
}
