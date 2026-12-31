//! Paired, frozen-arm comparisons. Resample whole attempts and keep missed
//! detections in each pass denominator. Each metric has its own common set.
use super::benchmark::{error, metric, passed};
use super::*;
pub type Panel = BTreeMap<u32, Value>;
pub fn load(path: &Path) -> Result<Panel> {
    let mut out = Panel::new();
    let mut split = String::new();
    for r in read(path)? {
        if split.is_empty() {
            split = text(&r, "split")?.to_string()
        }
        let first = start(&split, text(&r["ref"], "panel")?)?;
        let key = seed(&r)?;
        if !matches!(split.as_str(), "confirm" | "approach" | "replication")
            || r["split"] != split
            || !(first..first + 10_000).contains(&key)
            || out.insert(key, r).is_some()
        {
            return Err("expected unique confirmation seeds".into());
        }
    }
    Ok(out)
}
fn interval(v: &[f64]) -> [f64; 2] {
    let mut rng = lead::impact::contact::random::Rng::new(1216);
    let sampled = (0..5000)
        .map(|_| (0..v.len()).map(|_| v[rng.index(v.len())]).sum::<f64>() / v.len() as f64)
        .collect::<Vec<_>>();
    [0.025, 0.975].map(|f| round(quantile(&sampled, f), 3))
}
pub fn overview(rows: &[&Value]) -> Value {
    let count = |f: fn(&Value) -> bool| rows.iter().filter(|r| f(r)).count();
    let identified = |r: &Value| r["pred"].get("woodProbability").is_some();
    json!({"attempts":rows.len(),"passes":count(passed),"speed":metric(rows,"speed_mps","speed_mps"),"axis":metric(rows,"axis_deg","axis_deg"),
        "rpm":metric(rows,"spin_rpm","spin_rpm"),"carry":metric(rows,"carry_yd","carry_yd"),
        "optical":count(|r|r["pred"].get("optical_rpm").is_some()),
        "optical_accurate":count(|r|error(r,"optical_rpm","spin_rpm").is_some_and(|q|q<=250.)&&error(r,"optical_axis","axis_deg").is_some_and(|q|q<=6.)),
        "unmarked_optical":count(|r|r["pred"].get("optical_rpm").is_some()&&r["ref"]["marked"]==false),
        "calculated_rpm":metric(rows,"calculated_rpm","spin_rpm"),"calculated_axis":metric(rows,"calculated_axis","axis_deg"),
        "neural_spin":count(|r|r["pred"]["calculated_source"].as_str().is_some_and(|v|v.starts_with("Neural"))),
        "refined_ball_tracks":count(|r|number_or(&r["pred"],"ballRefinements",0.)>0.),
        "family_reads":count(identified),"family_correct":count(|r|r["pred"]["woodProbability"].as_f64().is_some_and(|x|(x>0.5)==(r["ref"]["club"]=="driver")))})
}
pub fn pair(old: &Panel, new: &Panel, keys: &[u32]) -> Value {
    let (mut before, mut after, mut common) = (0, 0, 0);
    let mut delta = Vec::new();
    for key in keys {
        let (a, b) = (&old[key], &new[key]);
        let (u, v) = (passed(a), passed(b));
        before += u as usize;
        after += v as usize;
        common += ([a, b].iter().all(|r| r["pred"].get("speed_mps").is_some())) as usize;
        delta.push(100. * (flag(v) - flag(u)));
    }
    let mut report = json!({"attempts":keys.len(),"common_reads":common,"before_passes":before,"after_passes":after,
        "gained":delta.iter().filter(|&&x|x>0.).count(),"lost":delta.iter().filter(|&&x|x<0.).count()});
    if !keys.is_empty() {
        report["delta_pass_pp"] = json!(round(mean(&delta), 3));
        report["interval95_pp"] = json!(interval(&delta))
    }
    for k in ["carry_yd", "side_yd", "spin_rpm", "axis_deg"] {
        let mut a = Vec::new();
        let mut b = Vec::new();
        let mut change = Vec::new();
        for key in keys {
            if let (Some(x), Some(y)) = (error(&old[key], k, k), error(&new[key], k, k)) {
                a.push(x);
                b.push(y);
                change.push(y - x)
            }
        }
        report[k] = if a.is_empty() {
            json!({"n":0})
        } else {
            json!({"n":a.len(),"before_mae":round(mean(&a),3),"after_mae":round(mean(&b),3),
            "delta_mae":round(mean(&change),3),"interval95":interval(&change)})
        }
    }
    report
}
fn score_panel(p: &mut Panel) -> Result<Value> {
    let mut rows = std::mem::take(p).into_values().collect::<Vec<_>>();
    let scores = benchmark::scores(&mut rows)?;
    for r in rows {
        p.insert(seed(&r)?, r);
    }
    Ok(scores)
}
pub fn compare(mut old: Panel, mut new: Panel) -> Result<Value> {
    if old.is_empty() || !old.keys().eq(new.keys()) {
        return Err("unpaired attempts".into());
    }
    for (k, a) in &old {
        let b = &new[k];
        let optical = |v: &Value| v["optical"].as_bool().unwrap_or(true);
        if optical(a) != optical(b) || ["ref", "shutter", "tilt"].iter().any(|&s| a[s] != b[s]) {
            return Err("different trial inputs".into());
        }
    }
    let mut report = json!({"prior":score_panel(&mut old)?,"candidate":score_panel(&mut new)?});
    for p in PANELS {
        let keys = old
            .keys()
            .copied()
            .filter(|k| old[k]["ref"]["panel"] == p)
            .collect::<Vec<_>>();
        if keys.is_empty() {
            return Err("missing panel".into());
        }
        if p == "whiff" {
            continue;
        }
        let changes = pair(&old, &new, &keys);
        let mut detail = json!({"gained":changes["gained"],"lost":changes["lost"],"pass_change_pp":changes["delta_pass_pp"],"interval95_pp":changes["interval95_pp"],"paired":{},"groups":{}});
        for key in METRICS.iter().filter(|k| !k.starts_with("optical")) {
            let delta = keys
                .iter()
                .filter_map(|i| Some(error(&new[i], key, key)? - error(&old[i], key, key)?))
                .collect::<Vec<_>>();
            if !delta.is_empty() {
                detail["paired"][key] = json!({"n":delta.len(),"mae_delta":round(mean(&delta),4),"interval95":interval(&delta)})
            }
        }
        for group in [
            "all",
            "driver",
            "irons_wedges",
            "marked",
            "unmarked",
            "dim",
            "bright",
        ] {
            let ids = keys
                .iter()
                .copied()
                .filter(|k| {
                    let r = &old[k]["ref"];
                    match group {
                        "driver" => r["club"] == "driver",
                        "irons_wedges" => r["club"] != "driver",
                        "marked" => r["marked"] == true,
                        "unmarked" => r["marked"] == false,
                        "dim" => r["dim"] == true,
                        "bright" => r["dim"] == false,
                        _ => true,
                    }
                })
                .collect::<Vec<_>>();
            let subset = |p: &Panel| overview(&ids.iter().map(|k| &p[k]).collect::<Vec<_>>());
            let carry = &pair(&old, &new, &ids)["carry_yd"];
            detail["groups"][group] = json!({"paired_carry_yd":if carry["n"]==0{json!({"n":0})}else{json!({"n":carry["n"],"prior":carry["before_mae"],"candidate":carry["after_mae"],"interval95":carry["interval95"]})},"prior":subset(&old),"candidate":subset(&new)})
        }
        report[p] = detail;
    }
    Ok(report)
}
pub fn seeds(split: &str, count: u32, offset: u32) -> Result<std::ops::Range<u32>> {
    let (start, limit) = match split {
        "dev" => (30_206_000, 4000),
        "heldout" => (30_600_000, 10000),
        _ => return Err("unknown paired split".into()),
    };
    if count == 0 || count > limit || offset > limit - count {
        return Err("outside paired split".into());
    }
    Ok(start + offset..start + offset + count)
}
const PATHS: [&str; 4] = [
    "v2-plain",
    "v2-marked",
    "candidate-plain",
    "candidate-marked",
];
pub fn twins(
    exe: &Path,
    fit: &Path,
    models: [&Path; 2],
    split: &str,
    count: u32,
    offset: u32,
    out: &Path,
) -> Result<()> {
    use std::io::Write;
    let seeds = seeds(split, count, offset)?;
    fs::create_dir_all(out)?;
    let paths = PATHS.map(|key| format!("{key}.jsonl"));
    if paths.iter().any(|p| out.join(p).symlink_metadata().is_ok()) {
        return Err("expected a fresh result directory".into());
    }
    let stage = tempfile::tempdir_in(out)?;
    let mut files = paths
        .iter()
        .map(|p| fs::File::create_new(stage.path().join(p)))
        .collect::<std::io::Result<Vec<_>>>()?;
    let mut systems = Vec::new();
    for path in models {
        if !fit.is_file()
            || !path
                .read_dir()?
                .filter_map(|r| r.ok())
                .any(|r| r.path().extension().is_some_and(|x| x == "json"))
        {
            return Err("missing Strike fit or network files".into());
        }
        systems.push(benchmark::Audit::open(
            exe,
            1. / 6000.,
            false,
            Some(fit),
            Some(path),
        )?)
    }
    for seed in seeds {
        let mut shot = scene::make_shot(seed, "core")?;
        for m in 0..2 {
            shot.marked = m == 1;
            for (i, pred) in benchmark::Audit::predict_many(&mut systems, &shot, 58., 1. / 6000.)?
                .into_iter()
                .enumerate()
            {
                writeln!(
                    files[i * 2 + m],
                    "{}",
                    json!({"split":split,"tilt":58,"shutter":6000,"optical":false,"ref":shot,"pred":pred})
                )?
            }
        }
    }
    for s in systems {
        s.finish()?
    }
    drop(files);
    for name in paths {
        fs::hard_link(stage.path().join(&name), out.join(name))?
    }
    Ok(())
}
pub fn score_twins(root: &Path) -> Result<Value> {
    let mut arms = Vec::<Panel>::new();
    let mut split = String::new();
    for (i, name) in PATHS.iter().enumerate() {
        let mut p = Panel::new();
        for r in read(&root.join(format!("{name}.jsonl")))? {
            let key = seed(&r)?;
            if split.is_empty() {
                split = text(&r, "split")?.into()
            }
            if r["split"] != split
                || !seeds(&split, if split == "dev" { 4000 } else { 10000 }, 0)?.contains(&key)
                || r["ref"]["panel"] != "core"
                || r["ref"]["marked"] != (i % 2 == 1)
                || r["optical"] != false
                || r["tilt"].as_f64() != Some(58.)
                || r["shutter"].as_f64() != Some(6000.)
                || r["pred"].get("optical_rpm").is_some()
            {
                return Err("unexpected audit row".into());
            }
            if i != 0 {
                let mut reference = r["ref"].clone();
                reference["marked"] = json!(false);
                if arms[0].get(&key).is_none_or(|v| v["ref"] != reference) {
                    return Err("unmatched delivery".into());
                }
            }
            if p.insert(key, r).is_some() {
                return Err("duplicate audit row".into());
            }
        }
        if p.is_empty() || (i > 0 && p.len() != arms[0].len()) {
            return Err("unpaired attempts".into());
        }
        arms.push(p)
    }
    let mut result = json!({"split":split});
    for (p, key) in arms.iter_mut().zip(PATHS) {
        result["systems"][key] = score_panel(p)?["core"].clone()
    }
    for group in ["all", "drivers", "non_drivers"] {
        let ids = arms[0]
            .keys()
            .copied()
            .filter(|k| {
                group == "all" || (arms[0][k]["ref"]["club"] == "driver") == (group == "drivers")
            })
            .collect::<Vec<_>>();
        for (key, i, j) in [
            ("v2_to_candidate_plain", 0, 2),
            ("v2_to_candidate_marked", 1, 3),
            ("plain_to_marked_v2", 0, 1),
            ("plain_to_marked_candidate", 2, 3),
        ] {
            result[group][key] = pair(&arms[i], &arms[j], &ids)
        }
    }
    Ok(result)
}
#[test]
fn paired_axis_bounds_and_missing_metadata() -> Result<()> {
    let r = json!({"speed_mps":48,"elevation_deg":19,"azimuth_deg":0,"side_yd":10,"axis_deg":179});
    let mut old = Panel::from([
        (1, json!({"ref":r,"pred":r})),
        (2, json!({"ref":r,"pred":{}})),
    ]);
    let mut new = old.clone();
    new.get_mut(&2).unwrap()["pred"] = r;
    old.get_mut(&1).unwrap()["pred"]["axis_deg"] = json!(-179);
    old.get_mut(&1).unwrap()["pred"]["side_yd"] = json!(7);
    new.get_mut(&1).unwrap()["pred"]["axis_deg"] = json!(178);
    new.get_mut(&1).unwrap()["pred"]["side_yd"] = json!(15);
    let report = pair(&old, &new, &[1, 2]);
    assert_eq!(report["common_reads"], 1);
    assert_eq!(report["gained"], 1);
    assert_eq!(report["delta_pass_pp"], 50.);
    assert_eq!(report["axis_deg"]["interval95"], json!([-1., -1.]));
    assert_eq!(report["side_yd"]["delta_mae"], 2.);
    assert_eq!(report["carry_yd"]["n"], 0);
    assert_eq!(seeds("dev", 1, 0)?.start, 30_206_000);
    assert!(seeds("heldout", 1, 10000).is_err());
    let foam = json!({"ref":{"panel":"foam"},"pred":{"carry_yd":42}});
    assert_eq!(overview(&[&foam])["carry"], json!({"n":0}));
    let d = tempfile::tempdir()?;
    let p = d.path().join("rows");
    let row = json!({"split":"confirm","ref":{"seed":30_400_000,"panel":"core"},"tilt":58,"shutter":6000,"pred":{}});
    fs::write(&p, row.to_string())?;
    let a = load(&p)?;
    let mut b = a.clone();
    b.get_mut(&30_400_000).unwrap()["tilt"] = json!(45);
    assert!(compare(a, b).is_err());
    fs::write(&p, format!("{row}\n{row}\n"))?;
    assert!(load(&p).is_err());
    Ok(())
}
