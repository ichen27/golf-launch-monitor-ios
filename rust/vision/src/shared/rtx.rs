//! Out-of-family SharedImpact v1 comparison on the aligned historical RGB
//! clips. Only exact club profiles participate. No live app entry point.
use super::{fit_network, json, Result, Samples, Value};
use dimple_ios_tools::{
    data::load,
    shared::study::video::{self, OUTPUT, PROFILES},
};
use lead::venue::{
    flight_study::{digest, movie::rtx},
    rtx_metrics::{self as metrics, Folds, Truth, VIEWS},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub(crate) const ARTIFACTS: [&str; 5] = [
    "shared/training.json",
    "shared/model.json",
    "shared/predictions.json",
    "metrics/predictions.json",
    "settings/test.json",
];
fn list(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected list".into())
}
fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| "expected text".into())
}
fn key(r: &Value) -> Result<(&str, &str)> {
    Ok((text(&r["event_id"])?, text(&r["view"])?))
}
fn supported(r: &Value) -> bool {
    r["club"].as_str().is_some_and(|v| PROFILES.contains(&v))
}
fn fit_rows(
    records: &[Value],
    truth: &Truth,
    folds: &Folds,
    fit: impl FnMut(&Samples, usize, i64) -> Result<Value>,
) -> Result<(Value, Value)> {
    let mut rows = vec![];
    let mut y = vec![];
    let mut correction = vec![];
    let mut paired = BTreeSet::new();
    let mut owners = BTreeMap::new();
    for r in records {
        let (id, view) = key(r)?;
        let label = truth.get(id).ok_or("missing training row")?;
        let family = text(&label["family"])?;
        let fold = *folds.get(id).ok_or("missing assignment")?;
        if r["club"] != label["club"]
            || !VIEWS.contains(&view)
            || !paired.insert((id, view))
            || fold > 3
            || owners.insert(family, fold).is_some_and(|f| f != fold)
        {
            return Err("misaligned training folds".into());
        }
        if !supported(r) || r["values"].is_null() {
            continue;
        }
        rows.push(r);
        let v = metrics::targets(label)?;
        y.push([v[5], v[6], v[7], v[8], v[9], v[10], v[11], v[3], v[4]]);
        correction.push(fold == 3);
    }
    let (model, accepted) = video::fit(&rows, &y, &correction, fit)?;
    let counts = |indexes: &[usize]| -> Result<Value> {
        let mut ids = BTreeSet::new();
        let mut families = BTreeSet::new();
        let mut views = BTreeMap::new();
        let mut clubs = BTreeMap::new();
        for &i in indexes {
            let r = rows[i];
            let (id, v) = key(r)?;
            ids.insert(id);
            families.insert(text(&truth[id]["family"])?);
            *views.entry(v).or_insert(0usize) += 1;
            *clubs.entry(text(&r["club"])?).or_insert(0usize) += 1;
        }
        Ok(
            json!({"rows":indexes.len(),"strikes":ids.len(),"families":families.len(),"by_view":views,"by_club":clubs}),
        )
    };
    let report = json!({"delivery":counts(&accepted.delivery)?,"correction":counts(&accepted.correction)?,
        "correction_rejected":accepted.rejected,"invalid_inputs":accepted.invalid});
    Ok((model, report))
}
/// Recover the two disjoint training stages from the saved out-of-fold RGB
/// inputs. The dated network is never overwritten by this reproduction.
pub fn reproduce(root: &Path) -> Result<(Value, Value)> {
    let dir = root.join("shared");
    let manifest = load(&dir.join("training.json"))?;
    for k in ["out_of_fold.json", "folds.json", "model.json"] {
        if manifest["files"][k] != digest(&dir.join(k))? {
            return Err("changed training input".into());
        }
    }
    let truth = rtx::labels(root, "train")?;
    let folds = metrics::partition(&truth, &PROFILES)?;
    if json!(folds) != load(&dir.join("folds.json"))? {
        return Err("changed family folds".into());
    }
    let records = load(&dir.join("out_of_fold.json"))?;
    fit_rows(list(&records)?, &truth, &folds, fit_network)
}
fn infer(
    params: &Value,
    records: &[Value],
    predict: impl FnOnce(&[&Value]) -> Result<Vec<Option<[f64; 9]>>>,
) -> Result<Vec<Value>> {
    let mut expected: BTreeSet<_> = params
        .as_object()
        .ok_or("missing operator settings")?
        .keys()
        .flat_map(|id| VIEWS.map(|v| (id.as_str(), v)))
        .collect();
    let mut selected = vec![];
    let mut results = vec![];
    for r in records {
        let (id, v) = key(r)?;
        if !expected.remove(&(id, v)) || params[id]["club"] != r["club"] {
            return Err("unpaired video estimates".into());
        }
        let reason = if !supported(r) {
            Some("unsupported_club")
        } else if r["values"].is_null() {
            Some("missing_video")
        } else {
            selected.push(r);
            None
        };
        results
            .push(json!({"event_id":id,"view":v,"club":r["club"],"values":null,"reason":reason}));
    }
    if !expected.is_empty() {
        return Err("incomplete video estimates".into());
    }
    if !selected.is_empty() {
        let predicted = predict(&selected)?;
        if predicted.len() != selected.len() {
            return Err("missing shared output".into());
        }
        for (r, output) in results
            .iter_mut()
            .filter(|r| r["reason"].is_null())
            .zip(predicted)
        {
            if let Some(y) = output.filter(|x| x.iter().all(|v| v.is_finite())) {
                for (k, v) in OUTPUT.into_iter().zip(y) {
                    r["values"][k] = json!(v);
                }
            } else {
                r["reason"] = json!("shared_rejection");
            }
        }
    }
    Ok(results)
}
/// Frozen inference reads only the operator settings, camera estimates and
/// signed model. Reference data is confined to the scoring path below.
pub fn replay(root: &Path) -> Result<Vec<Value>> {
    let file = root.join("shared/model.json");
    if load(&root.join("shared/training.json"))?["files"]["model.json"] != digest(&file)? {
        return Err("changed shared model".into());
    }
    let model = load(&file)?;
    let upstream = load(&root.join("metrics/predictions.json"))?;
    infer(&rtx::settings(root, "test")?, list(&upstream)?, |rows| {
        video::predict(&model, rows)
    })
}
fn panel(rows: &[&Value], intervals: bool) -> Result<Value> {
    let mut result = metrics::summary(rows, intervals)?;
    result["metrics"]
        .as_object_mut()
        .ok_or("missing metric table")?
        .retain(|k, _| OUTPUT.contains(&k.as_str()));
    let mut strikes = 0;
    let mut count = 0;
    let mut reasons = BTreeMap::new();
    for &r in rows {
        if !r["reference"].is_null() {
            strikes += 1;
            count += usize::from(supported(r));
            if r["values"].is_null() {
                *reasons.entry(text(&r["reason"])?).or_insert(0usize) += 1;
            }
        }
    }
    result["supported_strikes"] = json!(count);
    result["unsupported_strikes"] = json!(strikes - count);
    result["supported_coverage"] =
        json!((count > 0).then(|| result["reads"].as_f64().unwrap() / count as f64));
    result["missing"] = json!(reasons);
    Ok(result)
}
fn summarize(truth: &Truth, upstream: &[Value], results: &[Value]) -> Result<Value> {
    let mut original = BTreeMap::new();
    for r in upstream {
        let k = key(r)?;
        if !truth.contains_key(k.0) || !VIEWS.contains(&k.1) || original.insert(k, r).is_some() {
            return Err("unaligned video estimates".into());
        }
    }
    if original.len() != truth.len() * 3 {
        return Err("incomplete original video returns".into());
    }
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for r in results {
        let k = key(r)?;
        let rgb = original
            .remove(&k)
            .ok_or("unknown or duplicate shared return")?;
        let label = &truth[k.0];
        if label["club"] != r["club"] || rgb["club"] != r["club"] {
            return Err("changed club".into());
        }
        let baseline = &rgb["values"];
        let mut combined = Value::Null;
        if !r["values"].is_null() {
            if !supported(r)
                || !baseline.is_object()
                || !dimple_ios_tools::data::keys(&r["values"], &OUTPUT)
            {
                return Err("invalid shared output".into());
            }
            combined = baseline.clone();
            for k in OUTPUT {
                combined[k] = r["values"][k].clone();
            }
        }
        let reference = if label["kind"] == "strike" {
            metrics::values(metrics::targets(label)?)
        } else {
            Value::Null
        };
        groups.entry(k.1).or_default().push(
            json!({"club":r["club"],"family":label["family"],"reference":reference,
            "baseline":baseline,"values":combined,"reason":r["reason"]}),
        );
    }
    if !original.is_empty() {
        return Err("missing shared returns".into());
    }
    let mut by_view = json!({});
    for (view, rows) in groups {
        let mut clubs = BTreeMap::<_, Vec<_>>::new();
        for r in &rows {
            clubs.entry(text(&r["club"])?).or_default().push(r);
        }
        let mut data = panel(&rows.iter().collect::<Vec<_>>(), true)?;
        for (k, group) in clubs {
            data["by_club"][k] = panel(&group, false)?;
        }
        by_view[view] = data;
    }
    let unsupported = truth
        .values()
        .filter(|r| !supported(r))
        .map(|r| text(&r["club"]))
        .collect::<Result<BTreeSet<_>>>()?;
    let comparison=concat!("SharedImpact v1 versus each original RGB and settings estimate on common strike reads. ",
        "Positive MAE gain favors SharedImpact. Paired 95% intervals use 2000 whole-family resamples. ",
        "Coverage includes all strikes. Supported coverage uses only exact club matches.");
    Ok(
        json!({"scope":metrics::SCOPE,"events":truth.len(),"supported_clubs":PROFILES,
        "unsupported_clubs":unsupported,"comparison":comparison,"by_view":by_view}),
    )
}
pub fn score(root: &Path) -> Result<Value> {
    let receipt = load(&root.join("shared/receipt.json"))?;
    for k in ARTIFACTS {
        if receipt[k] != digest(&root.join(k))? {
            return Err("changed frozen shared inputs or predictions".into());
        }
    }
    if load(&root.join("metrics/receipt.json"))?["predictions.json"]
        != receipt["metrics/predictions.json"]
    {
        return Err("upstream predictions changed".into());
    }
    let upstream = load(&root.join("metrics/predictions.json"))?;
    let results = load(&root.join("shared/predictions.json"))?;
    summarize(
        &rtx::labels(root, "test")?,
        list(&upstream)?,
        list(&results)?,
    )
}
#[cfg(test)]
mod tests;
