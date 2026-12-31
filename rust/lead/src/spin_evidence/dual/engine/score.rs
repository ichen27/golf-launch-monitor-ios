use super::{json, number, BTreeMap, BTreeSet, Result, Value};
use crate::spin_evidence::delivery::median;

pub fn score(answers: &[Value], predictions: &Value) -> Result<Value> {
    let expected = answers
        .iter()
        .map(|v| v["id"].as_str().ok_or("missing answer ID"))
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;
    let pred = predictions.as_object().ok_or("missing predictions")?;
    if answers.is_empty()
        || expected.len() != answers.len()
        || !expected.into_iter().eq(pred.keys().map(String::as_str))
    {
        return Err("expected one replay JSON per input including abstentions".into());
    }
    let (mut shots, mut reads, mut passed, mut false_launches) = (0usize, 0, 0, 0);
    let mut errors: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut sources = BTreeMap::new();
    let mut compare = |name: &str, actual: &Value, truth: &Value, scale: f64| -> Result<f64> {
        if actual.is_null() {
            return Ok(f64::INFINITY);
        }
        let diff = (actual.as_f64().ok_or("invalid prediction")?
            - truth.as_f64().ok_or("missing truth")?)
        .abs()
            * scale;
        if !diff.is_finite() {
            return Err("non-finite prediction".into());
        }
        errors.entry(name.into()).or_default().push(diff);
        Ok(diff)
    };
    for answer in answers {
        let shot = &pred[answer["id"].as_str().unwrap()];
        let launch = &shot["launch"];
        let found = launch.as_object().is_some_and(|v| !v.is_empty());
        if answer["miss"].as_bool().ok_or("missing contact status")? {
            false_launches += i32::from(found);
            continue;
        }
        shots += 1;
        if !found {
            continue;
        }
        reads += 1;
        let truth = &answer["launch"];
        let speed = compare("speedMph", &launch["mph"], &truth["speed"], 1.)?;
        let loft = compare("elevationDeg", &launch["elevation"], &truth["loft"], 1.)?;
        let direction = compare(
            "directionDeg",
            &launch["direction"],
            &truth["direction"],
            1.,
        )?;
        compare(
            "impactMs",
            &json!(number(launch, "impactSeconds")?),
            &answer["impactSeconds"],
            1000.,
        )?;
        passed += i32::from(speed <= 3. && loft <= 1.5 && direction <= 1.5);
        if shot["club"].as_object().is_some_and(|v| !v.is_empty()) {
            for (field, target, metric) in [
                ("speed", "clubSpeed", "clubMph"),
                ("path", "path", "pathDeg"),
                ("attack", "attack", "attackDeg"),
            ] {
                compare(
                    metric,
                    &shot["club"][field],
                    &answer["delivery"][target],
                    1.,
                )?;
            }
        }
        let spin = &shot["spin"];
        let source = spin["source"].as_str().unwrap_or("unavailable");
        *sources.entry(source).or_insert(0usize) += 1;
        if matches!(source, "estimated" | "optical") {
            compare(&format!("{source}Rpm"), &spin["rpm"], &truth["spin"], 1.)?;
            compare(
                &format!("{source}AxisDeg"),
                &spin["axisDegrees"],
                &truth["axis"],
                1.,
            )?;
        }
    }
    let mut stats = json!({});
    for (name, values) in errors {
        let n = values.len();
        let worst = values.iter().copied().fold(0., f64::max);
        stats[name] = json!({"n":n,"median":median(values),"worst":worst});
    }
    Ok(
        json!({"domain":"synthetic","shots":shots,"launchReads":reads,"launchWithinLimits":passed,"whiffs":answers.len()-shots,
        "falseLaunches":false_launches,"spinSourceOnRead":sources,"absoluteError":stats}),
    )
}
