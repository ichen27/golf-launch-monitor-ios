use super::*;

fn errors(row: &Value, k: &str) -> Result<Target> {
    let mut result = [0.; 14];
    for (i, field) in FIELDS.iter().enumerate() {
        let d = number(&row[k][field])? - number(&row["reference"][field])?;
        result[i] = if *field == "axis_deg" {
            (d + 180.).rem_euclid(360.) - 180.
        } else {
            d
        };
    }
    Ok(result)
}
fn intervals(groups: &BTreeMap<&str, (usize, Target)>) -> Option<[[f64; 2]; 14]> {
    if groups.len() < 10 {
        return None;
    }
    let family: Vec<_> = groups.values().collect();
    let mut draws: [Vec<f64>; 14] = std::array::from_fn(|_| Vec::with_capacity(2000));
    let mut rng = Rng::new(SEED as u64);
    for _ in 0..2000 {
        let mut count = 0usize;
        let mut sum = [0.; 14];
        for _ in 0..family.len() {
            let (n, total) = family[rng.index(family.len())];
            count += n;
            for (x, y) in sum.iter_mut().zip(total) {
                *x += y;
            }
        }
        for (x, y) in draws.iter_mut().zip(sum) {
            x.push(y / count as f64);
        }
    }
    Some(std::array::from_fn(|j| {
        [0.025, 0.975].map(|p| percentile(draws[j].clone(), p))
    }))
}
/// Score joint strike reads, keeping unsupported settings and control windows
/// in their own denominators. Whole families are pooled before resampling.
pub fn summary(rows: &[&Value], with_intervals: bool) -> Result<Value> {
    let mut strikes = 0usize;
    let mut controls = 0usize;
    let mut signed = vec![];
    let mut base = vec![];
    let mut groups = BTreeMap::<_, (usize, Target)>::new();
    for row in rows {
        let read = !row["values"].is_null();
        if row["reference"].is_null() {
            controls += usize::from(read);
            continue;
        }
        strikes += 1;
        if !read {
            continue;
        }
        let a = errors(row, "values")?;
        let b = errors(row, "baseline")?;
        signed.push(a);
        base.push(b);
        let entry = groups.entry(text(&row["family"])?).or_default();
        entry.0 += 1;
        for (j, value) in entry.1.iter_mut().enumerate() {
            *value += b[j].abs() - a[j].abs();
        }
    }
    let n = signed.len();
    let mut out = json!({"strikes":strikes,"controls":rows.len()-strikes,"control_outputs":controls,"reads":n,
        "no_reads":strikes-n,"read_families":groups.len(),"coverage":(strikes>0).then(||n as f64/strikes as f64),"metrics":{}});
    let ci = if with_intervals {
        intervals(&groups)
    } else {
        None
    };
    for (j, k) in FIELDS.iter().enumerate() {
        out["metrics"][k] = if n == 0 {
            json!({"n":0,"mae":null,"p95":null,"bias":null,"baseline_mae":null,"baseline_p95":null})
        } else {
            let abs = |v: &[Target]| v.iter().map(|x| x[j].abs()).collect::<Vec<_>>();
            let mean = |v: &[f64]| v.iter().sum::<f64>() / n as f64;
            let a = abs(&signed);
            let b = abs(&base);
            json!({"n":n,"mae":mean(&a),"p95":percentile(a,0.95),"bias":signed.iter().map(|x|x[j]).sum::<f64>()/n as f64,
                "baseline_mae":mean(&b),"baseline_p95":percentile(b,0.95),"mae_gain_95":ci.map(|v|v[j])})
        };
    }
    Ok(out)
}
fn standard(rows: &[Value]) -> Result<Value> {
    let meta = json!({"schema":1,"dataset":"continuous","version":"refit","mode":"rendered","stage":"raw","split":"test","rows":[]});
    let mut roster = meta.clone();
    let mut candidate = meta.clone();
    candidate["run"] = json!("rgb-forest");
    let mut baseline = meta;
    baseline["run"] = json!("club-median");
    for r in rows {
        let mut input = json!({"event_id":r["event_id"],"view":r["view"],"club":r["club"],"family_id":r["family"],
            "kind":if r["reference"].is_null(){"control"}else{"strike"},"ball":"regulation","reference":{}});
        if !r["reference"].is_null() {
            for k in measurement::FIELDS {
                input["reference"][k] = r["reference"][k].clone();
            }
        }
        roster["rows"].as_array_mut().unwrap().push(input);
        for (dest, name) in [(&mut candidate, "values"), (&mut baseline, "baseline")] {
            let mut row = json!({"event_id":r["event_id"],"view":r["view"],"values":{}});
            if r[name].is_null() {
                row["reason"] = json!("No resting ball or moving region");
            } else {
                for k in measurement::FIELDS {
                    row["values"][k] = json!({"value":r[name][k],"source":"inferred"});
                }
            }
            dest["rows"].as_array_mut().unwrap().push(row);
        }
    }
    measurement::score(&roster, &candidate, Some(&baseline), &[])
}
fn by_club(rows: &[&Value]) -> Result<Value> {
    let mut clubs = BTreeMap::<_, Vec<_>>::new();
    for &r in rows {
        clubs.entry(text(&r["club"])?).or_default().push(r);
    }
    let mut result = json!({});
    for (club, group) in clubs {
        result[club] = summary(&group, false)?;
    }
    Ok(result)
}
pub fn summarize(truth: &Truth, predictions: &[Value], views: &[&str]) -> Result<Value> {
    let mut pending: BTreeSet<_> = truth
        .keys()
        .flat_map(|id| views.iter().map(move |&v| (id.as_str(), v)))
        .collect();
    let mut rows = vec![];
    for p in predictions {
        let key = (text(&p["event_id"])?, text(&p["view"])?);
        if !pending.remove(&key) {
            return Err("duplicate or unknown prediction".into());
        }
        let label = &truth[key.0];
        if p["club"] != label["club"]
            || !matches!(text(&label["kind"])?, "strike" | "practice" | "whiff")
        {
            return Err("wrong club or unknown attempt type".into());
        }
        let mut row = p.clone();
        row["reference"] = if label["kind"] == "strike" {
            values(targets(label)?)
        } else {
            Value::Null
        };
        row["family"] = label["family"].clone();
        rows.push(row);
    }
    if !pending.is_empty() {
        return Err("missing return including no-reads".into());
    }
    let mut by_view = json!({});
    for &v in views {
        let subset: Vec<_> = rows.iter().filter(|r| r["view"] == v).collect();
        let mut panel = summary(&subset, true)?;
        panel["by_club"] = by_club(&subset)?;
        by_view[v] = panel;
    }
    let all: Vec<_> = rows.iter().collect();
    let comparison=concat!("Per-camera primary results. Errors in field units on common strike reads. ",
        "Positive gain favors RGB over training club medians. Paired 95% intervals use 2000 family resamples. ",
        "Overall and by_club are descriptive camera counts with repeated views of the same swings.");
    Ok(
        json!({"scope":SCOPE,"events":truth.len(),"by_view":by_view,"comparison":comparison,
        "overall":summary(&all,false)?,"by_club":by_club(&all)?,"measurement":standard(&rows)?}),
    )
}
