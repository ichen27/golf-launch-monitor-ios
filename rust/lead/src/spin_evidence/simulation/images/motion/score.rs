//! Include every attempt, and reject club windows that could include contact.
use super::*;
use crate::spin_evidence::dual::study::percentile;
use std::collections::BTreeMap;
#[derive(Clone, Copy)]
struct Attempt<'a> {
    reference: &'a Value,
    predicted: &'a Value,
    indoor: bool,
    idle: bool,
}

fn errors<const N: usize>(rows: &[Attempt], key: &str, limits: &[f64]) -> Result<(Vec<bool>, Value)>
where
    [f64; N]: serde::de::DeserializeOwned,
{
    let mut passed = Vec::with_capacity(rows.len());
    let mut values = Vec::new();
    for row in rows {
        let reference: [f64; N] = serde_json::from_value(
            row.reference[if key == "club" { "club" } else { "spin" }].clone(),
        )
        .map_err(err)?;
        if row.predicted[key].is_null() {
            passed.push(false);
            continue;
        }
        let y: [f64; N] = serde_json::from_value(row.predicted[key].clone()).map_err(err)?;
        let delta: [f64; N] = std::array::from_fn(|i| (y[i] - reference[i]).abs());
        passed.push(delta.iter().zip(limits).all(|(v, t)| v <= t));
        values.push(delta);
    }
    let mut report = json!({"passed":passed.iter().filter(|&&ok|ok).count(),"reads":values.len(),"mae":null,"p90":null,"worst":null});
    if !values.is_empty() {
        let round = |x: f64| (100. * x).round_ties_even() / 100.;
        let stats = (0..N)
            .map(|j| {
                let v: Vec<f64> = values.iter().map(|r| r[j]).collect();
                Ok([
                    round(v.iter().sum::<f64>() / v.len() as f64),
                    round(percentile(v.clone(), 0.9)?),
                    round(v.iter().copied().fold(0., f64::max)),
                ])
            })
            .collect::<Result<Vec<_>>>()?;
        for (i, k) in ["mae", "p90", "worst"].into_iter().enumerate() {
            report[k] = json!(stats.iter().map(|s| s[i]).collect::<Vec<_>>());
        }
    }
    Ok((passed, report))
}
fn summarize(rows: &[Attempt]) -> Result<Value> {
    let active: Vec<_> = rows.iter().copied().filter(|r| !r.idle).collect();
    if active.is_empty() {
        return Err("at least one strike is required for scoring".into());
    }
    let (speed, club) = errors::<3>(&active, "club", &[3.])?;
    let evaluate = |k| errors::<2>(&active, k, &[300., 5.]);
    let (rotation, spin) = evaluate("spin")?;
    let (_, first) = evaluate("first")?;
    let (_, pooled) = evaluate("pooled")?;
    let positive = rows
        .iter()
        .filter(|a| a.idle && (!a.predicted["club"].is_null() || !a.predicted["spin"].is_null()))
        .count();
    let joint = speed
        .into_iter()
        .zip(rotation)
        .filter(|(a, b)| *a && *b)
        .count();
    Ok(
        json!({"strikes":active.len(),"idle":rows.len()-active.len(),"false_triggers":positive,
        "club":club,"first_window":first,"pooled":pooled,"spin":spin,"all_passed":joint}),
    )
}
pub fn score(key: &Value, predictions: &Value) -> Result<Value> {
    let reference = key.as_object().ok_or("expected reference map")?;
    let results = predictions.as_object().ok_or("expected predictions map")?;
    if reference.keys().ne(results.keys()) || reference.is_empty() {
        return Err("every attempt needs one result, including misses".into());
    }
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (name, y) in reference {
        let (_, view) = name.split_once('-').ok_or("missing camera view")?;
        let predicted = &results[name];
        let idle = y["idle"].as_bool().ok_or("missing idle")?;
        let indoor = y["indoor"].as_bool().ok_or("missing indoor")?;
        if predicted.get("club").is_none() || predicted.get("spin").is_none() {
            return Err("missing observation or explicit no-read".into());
        }
        let last = predicted
            .get("last")
            .map(|v| v.as_f64().ok_or("invalid window index"))
            .transpose()?
            .unwrap_or(-1.);
        if !idle && last + 0.285 >= number(y, "impact")? {
            return Err("club window could include contact".into());
        }
        groups.entry(view).or_default().push(Attempt {
            reference: y,
            predicted,
            indoor,
            idle,
        });
    }
    let mut result = json!({});
    for (view, rows) in groups {
        result[view] = summarize(&rows)?;
        for indoor in [true, false] {
            let part: Vec<_> = rows
                .iter()
                .copied()
                .filter(|a| a.indoor == indoor)
                .collect();
            if part.iter().any(|a| !a.idle) {
                result[format!("{view}/{}", if indoor { "indoor" } else { "outdoor" })] =
                    summarize(&part)?;
            }
        }
    }
    Ok(result)
}
// The published 60- and 100-swing studies predate the checked split
// manifest. Never apply their exception to caller-supplied label paths.
fn published(split: &str) -> Result<Value> {
    if !matches!(split, "confirm" | "stress") {
        return Err("unknown published motion panel".into());
    }
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/analytics/trials");
    let load = |kind: &str| -> Result<Value> {
        let bytes = fs::read(directory.join(format!("motion-{split}-{kind}.json"))).map_err(err)?;
        serde_json::from_slice(&bytes).map_err(err)
    };
    score(&load("labels")?, &load("predictions")?)
}
pub fn run(args: &[String]) -> Result<()> {
    let [labels, predictions, report] = args else {
        return Err("motion-score LABELS.json PREDICTIONS.json REPORT.json or motion-score --published confirm|stress REPORT.json".into());
    };
    let result = if labels == "--published" {
        published(predictions)?
    } else {
        let key = checked_key(Path::new(labels))?;
        score(
            &key,
            &serde_json::from_slice(&fs::read(predictions).map_err(err)?).map_err(err)?,
        )?
    };
    fs::write(report, format!("{result:#}\n")).map_err(err)?;
    println!("{result:#}");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_reads_and_late_windows() -> Result<()> {
        let goal =
            json!({"indoor":false,"club":[80,1,2],"spin":[3000,4],"impact":8.1,"idle":false});
        let mut key = json!({"000-45":goal,"001-45":goal,"002-45":goal});
        key["002-45"]["idle"] = json!(true);
        let blank = json!({"club":null,"spin":null});
        let mut pred = json!({"000-45":{"club":[81,0,1],"spin":[3100,7],"last":7},"001-45":blank,"002-45":blank});
        let result = score(&key, &pred)?;
        let r = &result["45"];
        assert_eq!(r["strikes"], 2);
        assert_eq!(r["all_passed"], 1);
        assert_eq!(r["idle"], 1);
        assert_eq!(r["club"]["mae"], json!([1., 1., 1.]));
        assert!(r["first_window"]["mae"].is_null());
        assert!(score(&key, &json!({})).is_err());
        pred["000-45"]["last"] = json!(8);
        assert!(score(&key, &pred).is_err());
        Ok(())
    }
    #[test]
    fn public_study_counts() -> Result<()> {
        assert!(published("../not-a-panel").is_err());
        for (split, report) in [("confirm", "results"), ("stress", "varied")] {
            let bytes = fs::read(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("../../examples/motion/{report}.json")),
            )
            .map_err(err)?;
            assert_eq!(
                published(split)?,
                serde_json::from_slice::<Value>(&bytes).map_err(err)?
            );
        }
        let report: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/motion/results.json"
        )))
        .map_err(err)?;
        for view in ["30", "45", "45-high"] {
            let r = &report[view];
            assert_eq!(r["strikes"], 54);
            assert_eq!(r["idle"], 6);
            for k in ["club", "spin", "first_window"] {
                let n = number(&r[k], "passed")?;
                if k != "first_window" {
                    assert!(number(r, "all_passed")? <= n);
                }
                assert!(n <= number(&r[k], "reads")? && number(&r[k], "reads")? <= 54.);
                assert_eq!(
                    n,
                    number(&report[format!("{view}/indoor")][k], "passed")?
                        + number(&report[format!("{view}/outdoor")][k], "passed")?
                );
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "private pre-curriculum archives under LEAD_MOTION"]
    fn archived_confirm_and_stress() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var("LEAD_MOTION").map_err(err)?);
        let read = |path: &Path| {
            serde_json::from_slice::<Value>(&fs::read(path).map_err(err)?).map_err(err)
        };
        for (folder, predictions, report) in [
            ("confirm", "final", "results"),
            ("stress", "stress", "varied"),
        ] {
            let key = read(&root.join(folder).join("labels.json"))?;
            let pred = read(&root.join(format!("{predictions}.json")))?;
            let expected = read(
                &Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("../../examples/motion/{report}.json")),
            )?;
            let actual = score(&key, &pred)?;
            assert_eq!(actual, expected);
        }
        Ok(())
    }
}
