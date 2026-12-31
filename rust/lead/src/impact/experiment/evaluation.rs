//! Frozen replay and transfer scoring. For historical diagnostics only, the
//! caller may supply the separate development partition to fit alternatives.
use super::*;

fn chain(rows: &Rows<'_>, systems: &[(String, Value)], architecture: bool) -> Result<Value> {
    let pool = rows
        .iter()
        .copied()
        .filter(|r| r.impact.is_some() && r.ground)
        .collect::<Vec<_>>();
    let joint = pool
        .iter()
        .copied()
        .filter(|r| r.paired_flight().is_some())
        .collect::<Vec<_>>();
    let mut result = json!({"same_launch":joint.len()});
    if !architecture {
        result["joint"] = json!(pool.len());
    }
    if joint.is_empty() {
        return Ok(result);
    }
    let x = inputs(&joint);
    let mut baseline = None;
    for (name, model) in systems {
        let shots = pipeline(model, &x)?;
        let flights: Vec<_> = shots.iter().map(|s| s.flight).collect();
        let totals: Vec<_> = shots.iter().map(|s| s.total().map(scalar)).collect();
        let (base_air, base_total) =
            baseline.get_or_insert_with(|| (flights.clone(), totals.clone()));
        for (stage, base, trial) in [
            (Stage::Air, &*base_air, &flights),
            (Stage::Total, &*base_total, &totals),
        ] {
            let mut summary = report(stage, &joint, base, trial)?;
            result[name][stage.key()] = summary["selected"].take();
            result[name][format!("paired_{}", stage.key())] = summary["paired"].take();
        }
    }
    Ok(result)
}

fn substitute(bundle: &Value, stage: Stage, model: &Value) -> Value {
    let mut result = bundle.clone();
    result["models"][stage.key()] = model.clone();
    result
}

fn velocity(
    rows: &Rows<'_>,
    systems: &[(String, Value)],
    architecture: bool,
) -> Result<Option<Value>> {
    let stage = Stage::Velocity;
    let pool = stage.pool(rows);
    if pool.is_empty() {
        return Ok(None);
    }
    let mut result = json!({});
    let mut baseline = None;
    for (name, system) in systems {
        if !matches!(
            name.as_str(),
            "control" | "selected" | "landing_comparator" | "hybrid"
        ) {
            continue;
        }
        let pred = predict(stage, &system["models"]["impact"], &pool, None)?;
        let base = baseline.get_or_insert_with(|| pred.clone());
        let mut stats = report(stage, &pool, base, &pred)?;
        if architecture {
            result[name] = stats["selected"].take();
        } else if name == "hybrid" {
            result["selected"] = stats["selected"].take();
            result["paired"] = stats["paired"].take();
        }
    }
    Ok(Some(result))
}

fn hybrid(rows: &Rows<'_>, candidate: &Value) -> Result<Value> {
    let mut result = json!({});
    let base = physics();
    let models = &candidate["models"];
    let law = Some(&models["air"]);
    for stage in STAGES {
        let k = stage.key();
        let pool = stage.pool(rows);
        if pool.is_empty() {
            result[k] = json!({"n":0});
            continue;
        }
        let b = predict(stage, &base["models"][k], &pool, law)?;
        let v = predict(stage, &models[k], &pool, law)?;
        result[k] = report(stage, &pool, &b, &v)?;
        if stage == Stage::Impact {
            let unfit = predict(stage, &json!({"state":{"name":"unfit"}}), &pool, None)?;
            result[k]["paired_unfit"] =
                stats::paired(stage, &readings(stage, &pool, &unfit, &v)?, 1)["paired"].take();
        }
    }
    let systems = [
        ("control".into(), base.clone()),
        (
            "impact_only".into(),
            substitute(&base, Stage::Impact, &models["impact"]),
        ),
        (
            "downstream_only".into(),
            substitute(candidate, Stage::Impact, &base["models"]["impact"]),
        ),
        ("hybrid".into(), candidate.clone()),
    ];
    if let Some(v) = velocity(rows, &systems, false)? {
        result["velocity_only"] = v;
    }
    result["chain"] = chain(rows, &systems, false)?;
    Ok(result)
}

fn architecture(
    rows: &Rows<'_>,
    control: &Value,
    candidate: &Value,
    train: Option<&Rows<'_>>,
) -> Result<Value> {
    let mut result = json!({});
    let mut systems = vec![
        ("control".into(), control.clone()),
        ("selected".into(), candidate.clone()),
    ];
    let law = Some(&control["models"]["air"]);
    for stage in STAGES {
        let k = stage.key();
        let pool = stage.pool(rows);
        if pool.is_empty() {
            result[k] = json!({"n":0});
            continue;
        }
        let base = &control["models"][k];
        let chosen = &candidate["models"][k];
        let reference = predict(stage, base, &pool, law)?;
        let mut models = BTreeMap::new();
        for model in [base, chosen] {
            models.insert(
                model["variant"]
                    .as_str()
                    .ok_or("missing variant")?
                    .to_owned(),
                model.clone(),
            );
        }
        let extra = &candidate["alternate_impact"];
        if stage == Stage::Impact && !extra.is_null() {
            models.insert(
                extra["variant"]
                    .as_str()
                    .ok_or("missing alternate")?
                    .to_owned(),
                extra.clone(),
            );
            systems.push((
                "landing_comparator".into(),
                substitute(candidate, stage, extra),
            ));
        }
        if let Some(train) = train {
            for (name, seed) in stage.variants(true) {
                if let std::collections::btree_map::Entry::Vacant(entry) = models.entry(name) {
                    let model = fit(stage, entry.key(), seed, train, law)?;
                    entry.insert(model);
                }
            }
        }
        for (name, model) in models {
            let pred = predict(stage, &model, &pool, law)?;
            let reads = readings(stage, &pool, &reference, &pred)?;
            let mut score = json!({
                "overall":stats::metrics(stage,&reads.iter().collect::<Vec<_>>(),1),
                "paired":stats::paired(stage,&reads,1)["paired"],
                "objective":stats::objective(stage,&reads,1),
                "finished":model["state"]["converged"]!=false,
            });
            if chosen["variant"] == name {
                score["groups"] =
                    report(stage, &pool, &reference, &pred)?["selected"]["groups"].take();
            }
            if base["variant"] != name {
                systems.push((name.clone(), substitute(control, stage, &model)));
            }
            result[k][name] = score;
        }
    }
    if let Some(v) = velocity(rows, &systems, true)? {
        result["velocity_only"] = v;
    }
    result["chain"] = chain(rows, &systems, true)?;
    Ok(result)
}

pub(super) fn evaluate(
    rows: &Rows<'_>,
    candidate: &Value,
    control: Option<&Value>,
    train: Option<&Rows<'_>>,
) -> Result<Value> {
    if rows.is_empty() {
        return Err("no attempts supplied".into());
    }
    for bundle in [Some(candidate), control].into_iter().flatten() {
        let cutoff = bundle["last_date"]
            .as_str()
            .ok_or("missing training cutoff")?
            .parse::<jiff::civil::Date>()?;
        for r in rows {
            if r.date.parse::<jiff::civil::Date>()? <= cutoff || r.fold != -1 {
                return Err("use only dates after the last fit".into());
            }
        }
    }
    if let Some(dev) = train {
        if dev
            .iter()
            .any(|r| r.fold < 0 || rows.iter().any(|v| v.date <= r.date))
        {
            return Err("overlapping training and transfer sets".into());
        }
    }
    match control {
        Some(c) => architecture(rows, c, candidate, train),
        None => hybrid(rows, candidate),
    }
}
