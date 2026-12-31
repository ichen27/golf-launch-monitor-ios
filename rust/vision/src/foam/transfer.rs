//! Same-shot evaluation of legacy exports on the chosen numerical panel.
//! Frozen reports retain their original curriculum, including its denominators.
use super::*;
use lead::spin_evidence::simulation::{curriculum::NAMES, KINDS};
use std::{fs, path::PathBuf};

type Predictions = Vec<(Shot, bool)>;
fn stats(values: impl Iterator<Item = Option<f64>>) -> Value {
    let (mut n, mut valid, mut within, mut total) = (0, 0, 0, 0.);
    for v in values {
        n += 1;
        if let Some(x) = v {
            total += x;
            valid += 1;
            within += usize::from(x <= 10.);
        }
    }
    let mean = (valid > 0).then(|| ((total / valid as f64) * 100.).round_ties_even() / 100.);
    json!({"attempts":n,"returned":valid,"within_10yd":within,"mae_yd":mean})
}
fn flight(s: Shot) -> Result<f64> {
    Ok(launch::simulate(s, Air::default(), 0.025, 0., None)?.landing[0])
}
fn record(
    name: &str,
    version: &str,
    rows: &[Trial],
    predictions: &Predictions,
    targets: &[f64],
) -> Result<Value> {
    let errors = predictions
        .iter()
        .zip(targets)
        .map(|((s, ok), target)| {
            if *ok {
                Ok(Some((flight(*s)? - target).abs()))
            } else {
                Ok(None)
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let mut result = json!({"model":name,"curriculum":version,"all":stats(errors.iter().copied()),"club":{},"shot":{}});
    let subset = |f: &dyn Fn(&Trial) -> bool| {
        stats(
            rows.iter()
                .zip(&errors)
                .filter(|(r, _)| f(r))
                .map(|(_, v)| *v),
        )
    };
    for (i, c) in NAMES.iter().enumerate() {
        result["club"][c] = subset(&|r| r.assignment.club == i);
    }
    for k in KINDS {
        result["shot"][k] = subset(&|r| r.assignment.kind == k);
    }
    result["soft_EVA_7i"] = subset(&|r| {
        NAMES[r.assignment.club] == "7i"
            && r.assignment.material == 1
            && (r.grams - 7.).abs() <= 1.
            && (50.0..=65.).contains(&r.observation[0])
            && (28.0..=36.).contains(&r.observation[1])
    });
    Ok(result)
}
struct Group {
    version: String,
    base: Option<(Model, Predictions)>,
    wide: Option<Predictions>,
}
fn outside(m: &Model, r: &Trial) -> bool {
    (0..3).any(|j| !(m.lower[j]..=m.upper[j]).contains(&r.observation[j]))
}
pub fn compare_archived(paths: &[PathBuf]) -> Result<Value> {
    let (_, n, seed, extended) = PAIRS.into_iter().find(|x| x.0 == "transfer-test").unwrap();
    let rows = generate(
        n,
        seed,
        Options {
            extended,
            ..Options::default()
        },
    )?;
    let targets = rows
        .iter()
        .map(|r| flight(r.regulation))
        .collect::<Result<Vec<_>>>()?;
    let mut results = vec![];
    let mut groups: Vec<Group> = vec![];
    for path in paths {
        let model: Model = serde_json::from_slice(&fs::read(path)?)?;
        let pred = model.estimate(&rows, false)?;
        let version = model.curriculum.as_deref().unwrap_or("legacy");
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("Invalid model file")?;
        results.push(record(name, version, &rows, &pred, &targets)?);
        let i = groups
            .iter()
            .position(|g| g.version == version)
            .unwrap_or_else(|| {
                groups.push(Group {
                    version: version.into(),
                    base: None,
                    wide: None,
                });
                groups.len() - 1
            });
        let g = &mut groups[i];
        match model.version {
            1 if g.base.is_none() => g.base = Some((model, pred)),
            2 if g.wide.is_none() => g.wide = Some(pred),
            _ => return Err("Supply one standard and one extended export per generation".into()),
        }
    }
    for Group {
        version,
        base,
        wide,
    } in groups
    {
        if let (Some((model, mut pred)), Some(wide)) = (base, wide) {
            for ((row, standard), fallback) in rows.iter().zip(&mut pred).zip(wide) {
                if outside(&model, row) {
                    *standard = fallback;
                }
            }
            results.push(record(
                "standard_with_fallback",
                &version,
                &rows,
                &pred,
                &targets,
            )?);
        }
    }
    Ok(json!({"seed":seed,"synthetic":true,"optical":false,"flight":"INITIAL","results":results}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeSet, path::Path};
    fn fields(v: &Value) -> BTreeSet<&str> {
        v.as_object().unwrap().keys().map(String::as_str).collect()
    }
    fn totals(rows: &Value, keys: &[&str]) {
        for key in keys {
            for group in ["club", "shot"] {
                assert_eq!(
                    rows["all"][key].as_u64().unwrap(),
                    rows[group]
                        .as_object()
                        .unwrap()
                        .values()
                        .map(|v| v[key].as_u64().unwrap())
                        .sum::<u64>()
                )
            }
        }
    }
    #[test]
    fn prior_reports_use_their_own_panels() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/coverage");
        let read = |key: &str| -> Result<Value> {
            Ok(serde_json::from_slice(&fs::read(root.join(key))?)?)
        };
        let frozen = read("coverage.json")?;
        let transfer = read("transfer.json")?;
        assert_eq!(frozen["curriculum"], "bag-v2");
        let (_, n, seed, _) = PAIRS.into_iter().find(|x| x.0 == "transfer-test").unwrap();
        assert_eq!(transfer["seed"], seed);
        let results = transfer["results"].as_array().unwrap();
        assert_eq!(
            results
                .iter()
                .map(|r| r["curriculum"].as_str().unwrap())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["legacy", "bag-v2"])
        );
        for row in results {
            assert_eq!(row["all"]["attempts"], n);
            assert_eq!(
                row["soft_EVA_7i"]["attempts"],
                frozen["paired_sets"]["transfer-test"]["soft_iron_EVA"]["7i"]
            );
            assert_eq!(fields(&row["club"]), BTreeSet::from(NAMES));
            assert_eq!(fields(&row["shot"]), BTreeSet::from(KINDS));
            totals(row, &["attempts", "returned", "within_10yd"]);
        }
        let report = read("evaluation.json")?;
        for (name, n) in [("development", 960), ("holdout", 1000)] {
            let s = &report[name]["summary"];
            assert_eq!(
                n,
                s["controls"].as_u64().unwrap()
                    + s["foam"].as_u64().unwrap()
                    + s["all"]["strikes"].as_u64().unwrap()
            );
            for label in ["regulation_launch", "foam_launch"] {
                let stats = &s[label];
                assert_eq!(fields(&stats["club"]), BTreeSet::from(NAMES));
                assert_eq!(fields(&stats["shot_type"]), BTreeSet::from(KINDS));
                for (axis, breakdown) in stats.as_object().unwrap() {
                    if axis == "all" {
                        continue;
                    }
                    for key in ["strikes", "passed", "no_read"] {
                        assert_eq!(
                            stats["all"][key].as_u64().unwrap(),
                            breakdown
                                .as_object()
                                .unwrap()
                                .values()
                                .map(|v| v[key].as_u64().unwrap())
                                .sum::<u64>()
                        )
                    }
                }
            }
        }
        assert_eq!(stats([None, None].into_iter())["mae_yd"], Value::Null);
        Ok(())
    }
    #[test]
    #[ignore = "private model exports and 43500 historical deliveries"]
    fn common_panel_and_only_outside_fallback() -> Result<()> {
        let root = PathBuf::from(std::env::var("LEAD_FOAM_MODELS")?);
        let paths = ["FoamModel.json", "FoamExtended.json"].map(|name| root.join(name));
        let data = compare_archived(&paths)?;
        let results = data["results"].as_array().unwrap();
        assert_eq!(results.len(), 3);
        assert_eq!(results[2]["model"], "standard_with_fallback");
        for row in results {
            assert_eq!(row["all"]["attempts"], 43500);
            totals(row, &["attempts", "returned", "within_10yd"]);
        }
        assert!(results[2]["all"]["returned"].as_u64() >= results[0]["all"]["returned"].as_u64());
        Ok(())
    }
}
