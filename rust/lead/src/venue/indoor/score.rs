//! Report all attempted frames, no-reads and false detections. Each paired
//! significance test conditions on discordant cases only.
use super::*;
type Counts = BTreeMap<&'static str, usize>;
pub fn upright(view: &str, x: f64, y: f64) -> Result<[f64; 2]> {
    match view {
        "behind" => Ok([(1078.5 - y) / 2., (x - 0.5) / 2.]),
        "trail" => Ok([(x - 0.5) / 2., (y - 0.5) / 2.]),
        "lead" => Ok([x, y]),
        _ => Err("unknown orientation".into()),
    }
}
pub fn timing(r: &Value, at: &Value) -> Result<&'static str> {
    let status = text(&r["status"])?;
    match status {
        "no_departure" => return Ok(if at.is_null() { "quiet" } else { "alarm" }),
        "ambiguous" | "unavailable" | "static" => return Ok("unscored"),
        "strike" => (),
        _ => return Err("missing reference status".into()),
    }
    let [a, b]: [i64; 2] = serde_json::from_value(r["bracket"].clone())?;
    if a < 0 || b <= a {
        return Err("invalid rest / departure frames".into());
    }
    Ok(if at.is_null() {
        "no_time"
    } else if num(at)? < a as f64 - 2. {
        "early"
    } else if num(at)? > b as f64 + 2. {
        "late"
    } else {
        "on_time"
    })
}
fn round(v: f64, n: usize) -> f64 {
    format!("{v:.n$}").parse().unwrap()
}
pub fn compare(a: &[bool], b: &[bool]) -> Result<Value> {
    if a.len() != b.len() {
        return Err("unpaired outcomes".into());
    }
    let gain = a.iter().zip(b).filter(|(x, y)| !**x && **y).count();
    let loss = a.iter().zip(b).filter(|(x, y)| **x && !**y).count();
    let n = loss + gain;
    let p = (n != 0).then(|| {
        // Exact dyadic probabilities keep the six-place ties-to-even case
        // (for example eight gains and no losses) on the correct side.
        if n <= 1022 {
            let mut term = 2_f64.powi(-(n as i32));
            let mut sum = term;
            for k in 1..=loss.min(gain) {
                term = term * (n - k + 1) as f64 / k as f64;
                sum += term;
            }
            return round((2. * sum).min(1.), 6);
        }
        let mut logp = -(n as f64) * std::f64::consts::LN_2;
        let mut sum = logp.exp();
        for k in 1..=loss.min(gain) {
            logp += ((n - k + 1) as f64 / k as f64).ln();
            sum += logp.exp()
        }
        round((2. * sum).min(1.), 6)
    });
    Ok(
        json!({"gain":gain,"loss":loss,"delta_pp":(!a.is_empty()).then(||round(100.*(gain as f64-loss as f64)/a.len()as f64,2)),"paired_p":p}),
    )
}
pub fn accepted(v: &Value) -> bool {
    v["score"].as_f64().is_some_and(|v| v >= 0.5)
}
fn location(v: &Value, center: &Value, use_score: bool) -> Result<(&'static str, Option<f64>)> {
    let target = if center.is_null() {
        None
    } else {
        Some(serde_json::from_value::<[f64; 2]>(center.clone())?)
    };
    if v.is_null() || use_score && !accepted(v) {
        return Ok((if target.is_none() { "quiet" } else { "miss" }, None));
    }
    let Some([x, y]) = target else {
        return Ok(("false", None));
    };
    let [u, w]: [f64; 2] = serde_json::from_value(v["point"].clone())?;
    let d = (u - x).hypot(w - y);
    Ok((if d <= 3. { "hit" } else { "wrong" }, Some(d)))
}
#[derive(Default)]
struct Outcomes {
    address: Vec<bool>,
    timed: Vec<bool>,
    joint: Vec<bool>,
    alarms: Vec<bool>,
}
pub fn summarize(refs: &Value, points: &Value, motion: &Value, indoor: bool) -> Result<Value> {
    let mut panels: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut movies = BTreeSet::new();
    for (k, r) in object(refs)? {
        panels.entry(text(&r["panel"])?).or_default().push(k);
        if text(&r["status"])? != "static" {
            movies.insert(k.as_str());
        }
    }
    if keys(refs)? != keys(points)? || movies != keys(motion)? {
        return Err("incomplete prediction or reference roster".into());
    }
    let mut report = json!({});
    for (panel, ids) in panels {
        let mut pairs = BTreeMap::new();
        let mut rows = json!({});
        let mut arms = if indoor {
            ARMS.to_vec()
        } else {
            TRANSFER.to_vec()
        };
        if indoor && ids.iter().any(|id| movies.contains(id)) {
            arms.push("loss_only")
        }
        for &arm in &arms {
            let mut loc = Counts::new();
            let mut time = Counts::new();
            let mut errors = vec![];
            let mut counts = Outcomes::default();
            let mut seeds = BTreeMap::from(SEEDS.map(|s| (s, 0_usize)));
            for &id in &ids {
                let r = &refs[id];
                let p = &points[id];
                let result = if r["address_unknown"] == true {
                    if indoor {
                        "unknown"
                    } else {
                        "unscored"
                    }
                } else {
                    let center = must(r, "center")?;
                    let (label, dist) = location(
                        must(p, if arm == "loss_only" { "indoor" } else { arm })?,
                        center,
                        true,
                    )?;
                    if let Some(v) = dist {
                        errors.push(v)
                    }
                    if !center.is_null() {
                        counts.address.push(label == "hit");
                        if !indoor {
                            for (s, n) in &mut seeds {
                                *n += usize::from(
                                    location(must(p, &format!("{arm}-{s}"))?, center, true)?.0
                                        == "hit",
                                )
                            }
                        }
                    }
                    label
                };
                *loc.entry(result).or_default() += 1;
                if !movies.contains(id) {
                    continue;
                }
                let at = must(&motion[id], arm)?;
                let frame = if indoor {
                    let f = must(at, "frame")?;
                    if !f.is_null() && arm != "loss_only" && list(&at["path"])?.len() < 3 {
                        return Err("unsupported departure".into());
                    }
                    f
                } else {
                    at
                };
                let label = timing(r, frame)?;
                *time.entry(label).or_default() += 1;
                if r["status"] == "strike" {
                    counts.timed.push(label == "on_time");
                    counts.joint.push(result == "hit" && label == "on_time")
                } else if r["status"] == "no_departure" {
                    counts.alarms.push(label == "alarm")
                }
            }
            let mut data = json!({"present":counts.address.len(),"address":loc,"median_returned_px":(!errors.is_empty()).then(||round(median(&mut errors),3)),"strikes":counts.timed.len(),"timing":time});
            if indoor {
                data["n"] = json!(ids.len());
                data["controls"] = json!(counts.alarms.len());
                data["joint"] = json!(counts.joint.iter().filter(|v| **v).count())
            }
            pairs.insert(arm, counts);
            if !indoor {
                data["frames"] = json!(ids.len());
                data["by_seed"] = json!(seeds);
                for baseline in if arm == "finished" {
                    &["phone", "raw"][..]
                } else {
                    &["phone"][..]
                } {
                    data[format!("vs_{baseline}")] =
                        compare(&pairs[baseline].address, &pairs[arm].address)?;
                    data[format!("timing_vs_{baseline}")] =
                        compare(&pairs[baseline].timed, &pairs[arm].timed)?
                }
            }
            rows[arm] = data
        }
        if indoor {
            for base in arms.into_iter().filter(|v| *v != "indoor") {
                let (a, b) = (&pairs[base], &pairs["indoor"]);
                rows["change_to_indoor"][base] = json!({"address":compare(&a.address,&b.address)?,"joint":compare(&a.joint,&b.joint)?,"alarms":compare(&a.alarms,&b.alarms)?})
            }
        }
        report[panel] = rows
    }
    Ok(report)
}
pub fn verify(root: &Path) -> Result<Value> {
    let fits = root.join("fits");
    hashes(
        &fits,
        &load(&fits.join("freeze.json"))?,
        &["inputs.json", "points.json"],
    )?;
    let info = load(&fits.join("inputs.json"))?;
    hashes(root, &info["inputs"], &[])?;
    Ok(info["frames"].clone())
}
pub fn indoor(root: &Path, key: &Path) -> Result<Value> {
    let lock = root.join("locked.json");
    let frozen = load(&lock)?;
    if object(&frozen)?.len() != LOCKED.len() {
        return Err("unexpected freeze inventory".into());
    }
    hashes(root, &frozen, &LOCKED)?;
    verify(root)?;
    let refs = load(key)?;
    let mut panels = BTreeMap::new();
    for file in ["blind-phone.json", "bays/blind.json"] {
        for r in list(&load(&root.join(file))?)? {
            if panels
                .insert(text(&r["stem"])?.to_owned(), r["panel"].clone())
                .is_some()
            {
                return Err("duplicate blind stem".into());
            }
        }
    }
    if panels.len() != object(&refs)?.len() || panels.iter().any(|(k, v)| refs[k]["panel"] != *v) {
        return Err("reference grouping differs from frozen roster".into());
    }
    let scores = summarize(
        &refs,
        &load(&root.join("fits/points.json"))?,
        &load(&root.join("motion.json"))?,
        true,
    )?;
    Ok(json!({"lock":digest(&lock)?,"references":digest(key)?,"panels":scores}))
}
pub fn transfer(root: &Path, key: &Path) -> Result<Value> {
    let required = [
        "models/blind-predictions.json",
        "departure/timed.json",
        "departure/sensitivity.json",
    ];
    hashes(root, &load(&root.join("departure/lock.json"))?, &required)?;
    let refs = load(key)?;
    let points = load(&root.join(required[0]))?;
    let alt = load(&root.join(required[2]))?;
    let mut report = summarize(&refs, &points, &load(&root.join(required[1]))?, false)?;
    let trail = object(&refs)?
        .iter()
        .filter_map(|(k, r)| (r["panel"] == "trail").then_some(k.as_str()))
        .collect::<BTreeSet<_>>();
    if trail != keys(&alt)? {
        return Err("incomplete alternate frame set".into());
    }
    for (panel, data) in [("trail_60_strikes", &points), ("trail_200_strikes", &alt)] {
        let (mut sub, mut p) = (json!({}), json!({}));
        for &id in &trail {
            if refs[id]["status"] == "strike" {
                sub[id] = refs[id].clone();
                sub[id]["panel"] = json!(panel);
                sub[id]["status"] = json!("static");
                p[id] = data[id].clone()
            }
        }
        if !object(&sub)?.is_empty() {
            report[panel] = summarize(&sub, &p, &json!({}), false)?[panel].clone()
        }
    }
    Ok(report)
}

pub fn evaluate(r: &Value, point: &Value, path: &Value) -> Result<Value> {
    let (status, error) = if r["address_unknown"] == true {
        ("unknown", None)
    } else {
        location(point, must(r, "center")?, false)?
    };
    let t = must(path, "frame")?;
    if !t.is_null() && (point.is_null() || list(&path["path"])?.len() < 3) {
        return Err("invalid motion evidence".into());
    }
    let label = timing(r, t)?;
    Ok(
        json!({"location":status,"error":error,"timing":label,"joint":status=="hit"&&label=="on_time"}),
    )
}
fn trail_summary(rows: &[Value]) -> Value {
    let mut result = json!({});
    for arm in ["previous", "base", "room"] {
        let count = |k: &str, s: &str| rows.iter().filter(|r| r[arm][k] == s).count();
        let loc = |s| count("location", s);
        let time = |s| count("timing", s);
        result[arm] = json!({"n":rows.len(),"visible":loc("hit")+loc("miss")+loc("wrong"),"hits":loc("hit"),"wrong":loc("wrong"),"miss":loc("miss"),"empty":loc("false")+loc("quiet"),"false":loc("false"),"unknown":loc("unknown"),"strikes":rows.iter().filter(|r|r["status"]=="strike").count(),"controls":rows.iter().filter(|r|r["status"]=="no_departure").count(),"alarms":time("alarm"),"unscored":time("unscored"),"on_time":time("on_time"),"joint":rows.iter().filter(|r|r[arm]["joint"]==true).count()});
        if arm != "room" {
            result[format!("{arm}_to_room")] = json!({"gain":rows.iter().filter(|r|r["room"]["joint"]==true&&r[arm]["joint"]==false).count(),"loss":rows.iter().filter(|r|r["room"]["joint"]==false&&r[arm]["joint"]==true).count()})
        }
    }
    result
}
fn sealed(root: &Path, file: &str) -> Result<Value> {
    hashes(root, &load(&root.join("lock.json"))?, &[file])?;
    load(&root.join(file))
}
pub fn trail(root: &Path, key: &Path) -> Result<Value> {
    let trials = sealed(&root.join("replay"), "predictions.json")?;
    let old = sealed(&root.join("old"), "old.json")?;
    hashes(root, &load(&root.join("replay/fit.json"))?["inputs"], &[])?;
    let movies = load(&root.join("base/movies.json"))?;
    let refs = load(key)?;
    let ids = keys(&trials)?;
    if ids != keys(&old)?
        || ids != keys(&refs)?
        || ids.len() != list(&movies)?.len()
        || ids
            != list(&movies)?
                .iter()
                .map(|m| text(&m["stem"]))
                .collect::<Result<_>>()?
    {
        return Err("incomplete key or predictions".into());
    }
    let mut panels: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    let mut rows = json!({});
    for m in list(&movies)? {
        let id = text(&m["stem"])?;
        let panel = text(&m["panel"])?;
        let r = &refs[id];
        let prior = &old[id]["point"];
        let mut row = json!({"status":r["status"],"panel":panel});
        row["previous"] = evaluate(
            r,
            if accepted(prior) { prior } else { &Value::Null },
            &old[id]["motion"],
        )?;
        for arm in ["base", "room"] {
            row[arm] = evaluate(
                r,
                must(&trials[id]["points"], arm)?,
                &trials[id]["motion"][arm],
            )?
        }
        panels.entry(panel).or_default().push(row.clone());
        rows[id] = row;
    }
    let panels = panels
        .into_iter()
        .map(|(p, rows)| (p, trail_summary(&rows)))
        .collect::<BTreeMap<_, _>>();
    Ok(
        json!({"rows":rows,"panels":panels,"key_hash":digest(key)?,"locks":{"old":digest(&root.join("old/lock.json"))?,"replay":digest(&root.join("replay/lock.json"))?}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inclusion_boundaries_and_paired_trials() -> Result<()> {
        assert_eq!(upright("behind", 0.5, 1078.5)?, [0., 0.]);
        assert_eq!(upright("trail", 1918.5, 1078.5)?, [959., 539.]);
        assert_eq!(upright("lead", 2., 4.)?, [2., 4.]);
        assert_eq!(
            compare(&[false, true, false], &[true, false, true])?,
            json!({"gain":2,"loss":1,"delta_pp":33.33,"paired_p":1.})
        );
        assert_eq!(compare(&[], &[])?["delta_pp"], Value::Null);
        let r = json!({"status":"strike","bracket":[4,5],"center":[10,10]});
        for (f, label) in [(1, "early"), (2, "on_time"), (7, "on_time"), (8, "late")] {
            assert_eq!(timing(&r, &json!(f))?, label)
        }
        let p = json!({"point":[12,10],"score":0.9});
        let path = json!({"frame":5,"path":[0,1,2]});
        assert_eq!(evaluate(&r, &p, &path)?["joint"], true);
        assert!(evaluate(&r, &Value::Null, &path).is_err());
        assert_eq!(
            evaluate(&r, &json!({"point":[16,16]}), &path)?["joint"],
            false
        );
        Ok(())
    }
    #[test]
    fn exact_probability_rounding() -> Result<()> {
        assert_eq!(compare(&[false; 8], &[true; 8])?["paired_p"], 0.007812);
        Ok(())
    }
    #[test]
    fn no_read_and_control_denominators() -> Result<()> {
        let refs = json!({"one":{"panel":"trail","center":[10,10],"status":"strike","bracket":[4,5]},"two":{"panel":"trail","center":[10,10],"status":"no_departure"},"three":{"panel":"trail","center":null,"status":"static"}});
        let mut p = json!({});
        let mut t = json!({});
        for k in ["one", "two", "three"] {
            for arm in TRANSFER {
                p[k][arm] = Value::Null;
                for seed in SEEDS {
                    p[k][format!("{arm}-{seed}")] = Value::Null
                }
                if k != "three" {
                    t[k][arm] = Value::Null
                }
            }
        }
        p["two"]["raw"] = json!({"point":[10,10],"score":0.9});
        p["three"]["finished"] = json!({"point":[21,32],"score":0.9});
        t["two"]["raw"] = json!(12);
        let a = summarize(&refs, &p, &t, false)?;
        let s = &a["trail"];
        assert_eq!(s["phone"]["present"], 2);
        assert_eq!(s["phone"]["timing"], json!({"no_time":1,"quiet":1}));
        assert_eq!(s["raw"]["timing"], json!({"no_time":1,"alarm":1}));
        assert_eq!(s["finished"]["address"], json!({"miss":2,"false":1}));
        assert_eq!(s["raw"]["vs_phone"]["delta_pp"], 50.);
        assert!(summarize(&refs, &p, &json!({}), false).is_err());
        Ok(())
    }
    #[test]
    fn verify_before_scoring() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        save(&root.join("old.json"), &json!({}))?;
        save(
            &root.join("lock.json"),
            &json!({"old.json":digest(&root.join("old.json"))?}),
        )?;
        assert!(sealed(root, "old.json").is_ok());
        fs::write(root.join("old.json"), b"[]")?;
        assert!(sealed(root, "old.json").is_err());
        assert!(safe(root, "../old.json").is_err());
        Ok(())
    }
    fn same(a: &Value, b: &Value, path: &str) -> Result<()> {
        if a == b {
            return Ok(());
        }
        match (a, b) {
            (Value::Object(x), Value::Object(y)) if x.len() == y.len() => {
                for (k, v) in x {
                    same(v, must(b, k)?, &format!("{path}/{k}"))?
                }
            }
            (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
                for (i, (v, w)) in x.iter().zip(y).enumerate() {
                    same(v, w, &format!("{path}/{i}"))?
                }
            }
            (Value::Number(_), Value::Number(_)) if (num(a)? - num(b)?).abs() < 1e-10 => (),
            _ => return Err(format!("archive mismatch at {path}: expected {b}, got {a}").into()),
        }
        Ok(())
    }
    #[test]
    fn frozen_studies() -> Result<()> {
        let Some(root) = std::env::var_os("LEAD_INDOOR_STUDIES").map(PathBuf::from) else {
            return Ok(());
        };
        let a = root.join("detection-study-20261218");
        let b = root.join("indoor-flight-20261218");
        let c = root.join("trail-orange-20261218");
        for (name, expected, actual) in [
            (
                "transfer",
                a.join("results.json"),
                transfer(&a, &a.join("keys/aligned.json"))?,
            ),
            (
                "indoor",
                b.join("scores.json"),
                indoor(&b, &b.join("keys/aligned.json"))?,
            ),
            (
                "trail",
                c.join("scores.json"),
                trail(&c, &c.join("keys.json"))?,
            ),
        ] {
            same(&actual, &load(&expected)?, name)?;
        }
        Ok(())
    }
}
