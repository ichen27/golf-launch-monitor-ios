//! Out-of-fold model selection. Never expose transfer dates to an optimizer.
use super::*;
use contact::random::Rng;

#[derive(Default)]
struct Trial {
    predictions: Vec<Prediction>,
    landings: Vec<Prediction>,
    unfinished: Vec<i32>,
}

type Trials = BTreeMap<String, BTreeMap<u64, Trial>>;

fn finite_mean(values: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    let values: Vec<_> = values.collect::<Option<_>>()?;
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
}

// Compute each seed loss before averaging. In particular, never average
// angles across the wraparound point, or allow coverage to vary by seed.
fn paired_days(
    stage: Stage,
    rows: &Rows<'_>,
    base: &[Prediction],
    trials: &BTreeMap<u64, Trial>,
) -> Result<Value> {
    let mut dates = BTreeMap::<_, Vec<usize>>::new();
    for (i, r) in rows.iter().enumerate() {
        if base[i].is_some() && trials.values().all(|t| t.predictions[i].is_some()) {
            dates.entry(r.date).or_default().push(i);
        }
    }
    if dates.is_empty() {
        return Ok(json!({"common":0}));
    }
    let mut change = BTreeMap::new();
    for (&day, indices) in &dates {
        let subset = indices.iter().map(|&i| rows[i]).collect::<Vec<_>>();
        let objective = |v: &[Prediction]| -> Result<f64> {
            let preds = indices.iter().map(|&i| v[i]).collect::<Vec<_>>();
            stats::objective(stage, &readings(stage, &subset, &preds, &preds)?, 1)
                .ok_or_else(|| "missing paired reads".into())
        };
        let mut value = 0.;
        for t in trials.values() {
            value += objective(&t.predictions)?;
        }
        change.insert(day, value / trials.len() as f64 - objective(base)?);
    }
    let d: Vec<_> = change.values().copied().collect();
    let mut rng = Rng::new(137);
    let mut draws: Vec<f64> = (0..5000)
        .map(|_| (0..d.len()).map(|_| d[rng.index(d.len())]).sum::<f64>() / d.len() as f64)
        .collect();
    draws.sort_by(f64::total_cmp);
    let quantile = |q: f64| {
        let u = q * (draws.len() - 1) as f64;
        draws[u.floor() as usize] * (1. - u.fract()) + draws[u.ceil() as usize] * u.fract()
    };
    Ok(
        json!({"common":dates.values().map(Vec::len).sum::<usize>(), "by_date":change,
        "better":d.iter().filter(|&&x| x < -1e-12).count(),"mean":d.iter().sum::<f64>()/d.len() as f64,
        "interval":[quantile(0.025),quantile(0.975)]}),
    )
}

fn winner(scores: &Value, landing: bool) -> Option<&str> {
    scores
        .as_object()?
        .iter()
        .filter_map(|(name, trial)| {
            if trial["finished"] != true {
                return None;
            }
            let (miss, loss) = if landing {
                let seeds = trial["seeds"].as_object()?;
                let loss = finite_mean(
                    seeds
                        .values()
                        .map(|s| s["from_club"]["landing_yd"]["mae"].as_f64()),
                )?;
                let miss = seeds
                    .values()
                    .filter_map(|s| s["from_club"]["no_reads"].as_u64())
                    .max()?;
                (miss, loss)
            } else {
                (trial["no_reads"].as_u64()?, trial["objective"].as_f64()?)
            };
            Some((miss, loss, name.as_str()))
        })
        .min_by(|a, b| a.partial_cmp(b).unwrap())
        .map(|x| x.2)
}

fn summarize(stage: Stage, rows: &Rows<'_>, trials: &Trials, architecture: bool) -> Result<Value> {
    let baseline = if architecture {
        stage.control().to_owned()
    } else {
        stage.variants(false)[0].0.clone()
    };
    let base = &trials[&baseline][&SEEDS[0]].predictions;
    let mut scores = json!({});
    let mut eligible = json!({});
    let joint: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.paired_flight().is_some())
        .map(|(i, _)| i)
        .collect();
    for (name, seeds) in trials {
        let mut results = json!({});
        for (&seed, t) in seeds {
            let reads = readings(stage, rows, base, &t.predictions)?;
            let mut s = json!({"objective":stats::objective(stage,&reads,1),
                "overall":stats::metrics(stage,&reads.iter().collect::<Vec<_>>(),1)});
            if architecture {
                s["unfinished"] = json!(t.unfinished);
                if !t.landings.is_empty() && !joint.is_empty() {
                    let pool: Vec<_> = joint.iter().map(|&i| rows[i]).collect();
                    let flights: Vec<_> = joint.iter().map(|&i| t.landings[i]).collect();
                    let values = readings(Stage::Air, &pool, &flights, &flights)?;
                    s["from_club"] =
                        stats::metrics(Stage::Air, &values.iter().collect::<Vec<_>>(), 1);
                }
            } else {
                s["unfinished_folds"] = json!(t.unfinished);
                s["paired"] = stats::paired(stage, &reads, 1)["paired"].take();
            }
            results[seed.to_string()] = s;
        }
        let values = results.as_object().unwrap();
        let loss = finite_mean(values.values().map(|x| x["objective"].as_f64()));
        let misses = values
            .values()
            .filter_map(|x| x["overall"]["no_reads"].as_u64())
            .max();
        let finished = seeds.values().all(|t| t.unfinished.is_empty());
        let summary = json!({"no_reads":misses,"finished":finished,"objective":loss});
        if architecture
            || (name != &baseline && (stage != Stage::Impact || name.starts_with("contact_")))
        {
            eligible[name] = summary.clone();
        }
        if architecture {
            scores[name] = summary;
            scores[name]["seeds"] = results;
            scores[name]["paired"] = paired_days(stage, rows, base, seeds)?;
        } else {
            scores[name] = results[SEEDS[0].to_string()].take();
        }
    }
    let choice = winner(&eligible, false).ok_or("no completed model with reads")?;
    let selected = &trials[choice][&SEEDS[0]].predictions;
    if !architecture && stage == Stage::Impact {
        let dry = &trials["unfit"][&SEEDS[0]].predictions;
        scores[choice]["paired_unfit"] =
            stats::paired(stage, &readings(stage, rows, dry, selected)?, 1)["paired"].take();
    }
    Ok(
        json!({"choice":choice,"scores":scores,"selected":report(stage,rows,base,selected)?["selected"]}),
    )
}

pub(super) fn compare(
    stage: Stage,
    rows: &Rows<'_>,
    architecture: bool,
    air_choice: &str,
) -> Result<Value> {
    if rows.iter().any(|r| r.fold < 0) {
        return Err("remove transfer dates before model selection".into());
    }
    let test = stage.pool(rows);
    let folds: BTreeSet<_> = test.iter().map(|r| r.fold).collect();
    if folds.len() < 3 {
        return Err("need three development folds with targets".into());
    }
    let mut trials = Trials::new();
    for (name, seed) in stage.variants(architecture) {
        let t = trials.entry(name).or_default().entry(seed).or_default();
        t.predictions = vec![None; test.len()];
        if architecture && stage == Stage::Impact {
            t.landings = vec![None; test.len()];
        }
    }
    for fold in folds {
        let train: Vec<_> = rows.iter().copied().filter(|r| r.fold != fold).collect();
        let positions: Vec<_> = test
            .iter()
            .enumerate()
            .filter(|(_, r)| r.fold == fold)
            .map(|(i, _)| i)
            .collect();
        let valid: Vec<_> = positions.iter().map(|&i| test[i]).collect();
        let law = if architecture || stage == Stage::Ground {
            Some(fit(Stage::Air, air_choice, SEEDS[0], &train, None)?)
        } else {
            None
        };
        for (name, seeds) in &mut trials {
            for (&seed, t) in seeds {
                let model = if architecture && stage == Stage::Air && name == air_choice {
                    law.clone().unwrap()
                } else {
                    fit(stage, name, seed, &train, law.as_ref()).map_err(|e| {
                        format!("{} fold {fold} {name} seed {seed}: {e}", stage.key())
                    })?
                };
                if model["state"]["converged"] == false {
                    t.unfinished.push(fold);
                }
                let pred = predict(stage, &model, &valid, law.as_ref())?;
                if pred.len() != positions.len() {
                    return Err("incomplete validation predictions".into());
                }
                if !t.landings.is_empty() {
                    let flights = fly(&law.as_ref().unwrap()["state"], &pred)?;
                    for (&i, v) in positions.iter().zip(flights) {
                        t.landings[i] = v.map(first);
                    }
                }
                for (&i, v) in positions.iter().zip(pred) {
                    t.predictions[i] = v;
                }
            }
        }
        eprintln!("{} fold {fold} complete", stage.key());
    }
    summarize(stage, &test, &trials, architecture)
}

pub(super) fn alternate(impact: &Value) -> Option<&str> {
    winner(&impact["scores"], true)
}

pub(super) fn bundle(
    rows: &Rows<'_>,
    choices: &Value,
    architecture: bool,
    alternate: Option<&str>,
) -> Result<Value> {
    let mut bundle = json!({"schema":if architecture{ARCH}else{HYBRID},
        "last_date":rows.iter().map(|r|r.date).max().ok_or("empty training set")?,"models":{}});
    for stage in STAGES {
        let name = choices[stage.key()].as_str().ok_or("missing choice")?;
        let law = if stage == Stage::Ground && architecture {
            Some(fit(Stage::Air, Stage::Air.control(), SEEDS[0], rows, None)?)
        } else {
            None
        };
        let fitted = fit(
            stage,
            name,
            SEEDS[0],
            rows,
            law.as_ref().or_else(|| bundle["models"].get("air")),
        )?;
        if fitted["state"]["converged"] == false {
            return Err(format!("{name} failed to converge on refit").into());
        }
        bundle["models"][stage.key()] = fitted;
    }
    if architecture {
        bundle["alternate_impact"] = if let Some(name) =
            alternate.filter(|&n| n != Stage::Impact.control() && choices["impact"] != n)
        {
            let model = fit(Stage::Impact, name, SEEDS[0], rows, None)?;
            if model["state"]["converged"] == false {
                return Err("alternate failed to converge on refit".into());
            }
            model
        } else {
            Value::Null
        };
    }
    Ok(bundle)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coverage_convergence_and_seed_averages_precede_secondary_landing() -> Result<()> {
        let data:Vec<_>=(1..4).map(|i|json!({"date":i.to_string(),"normalized":[90.,15.,0.,3000.,0.,130.,1.,55.,4.,32.,130.]})).collect();
        let plan = (1..4).map(|i| (i.to_string(), i)).collect();
        let parsed = data
            .iter()
            .map(|r| Attempt::parse(r, &plan))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let rows = parsed.iter().collect::<Vec<_>>();
        let mut trials = Trials::new();
        for (name, seed, errors) in [
            (Stage::Ground.control(), 11, [1.; 3]),
            ("miss", 11, [f64::NAN, 0., 0.]),
            ("lucky", 11, [0.; 3]),
            ("lucky", 29, [3.; 3]),
            ("failed", 11, [0.; 3]),
        ] {
            trials.entry(name.into()).or_default().insert(
                seed,
                Trial {
                    predictions: errors
                        .into_iter()
                        .map(|v| v.is_finite().then(|| scalar(v)))
                        .collect(),
                    unfinished: if name == "failed" { vec![1] } else { vec![] },
                    landings: vec![],
                },
            );
        }
        let result = summarize(Stage::Ground, &rows, &trials, true)?;
        assert_eq!(result["choice"], Stage::Ground.control());
        assert_eq!(result["scores"]["lucky"]["objective"], 0.5);
        assert_eq!(result["scores"]["miss"]["paired"]["common"], 2);
        assert_eq!(result["scores"]["miss"]["paired"]["better"], 2);
        assert!(alternate(&result).is_none());
        let score = |mae: f64, n: usize| json!({"finished":true,"seeds":{"11":{"from_club":{"landing_yd":{"mae":mae},"no_reads":n}}}});
        assert_eq!(
            alternate(&json!({"scores":{"a":score(2.,0),"b":score(1.,0),"c":score(0.2,1)}})),
            Some("b")
        );
        Ok(())
    }
}
