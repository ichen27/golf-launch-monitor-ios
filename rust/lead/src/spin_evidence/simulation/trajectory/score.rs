use super::{measure, Detections, Lens, Result};
use crate::{
    npz::Reader,
    spin_evidence::{
        dual::study::percentile,
        simulation::curriculum::{self, MIN_VIDEO},
    },
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path};
const LIMITS: [f64; 3] = [3., 1.5, 1.5];
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn interval(k: usize, n: usize) -> Option<[f64; 2]> {
    if n == 0 || k > n {
        return None;
    }
    let n = n as f64;
    let p = k as f64 / n;
    let z = 1.959963984540054;
    let mid = (p + z * z / (2. * n)) / (1. + z * z / n);
    let half = z * ((p * (1. - p) + z * z / (4. * n)) / n).sqrt() / (1. + z * z / n);
    Some([(mid - half).max(0.), (mid + half).min(1.)])
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .ok_or_else(|| "expected numeric measurement".into())
}
pub fn score(m: &Value, detections: &Detections, scale: f64, limit: usize) -> Result<Value> {
    if m["empirical"] != false
        || m["private_plate"] == true
        || m["crop"] != json!([0, 0, 960, 540])
        || !(0.8..=1.2).contains(&scale)
        || !matches!(limit, 21 | 33)
    {
        return Err("wrong evaluation input".into());
    }
    let mut camera = Lens::parse(&m["camera"])?;
    camera.camera.focal *= scale;
    let count = limit.min(detections.len());
    let foam = m["foam"].as_bool().ok_or("missing ball type")?;
    let miss = m["miss"].as_bool().ok_or("missing control state")?;
    // The identifier, club, mass and simulated outcome stay outside the fit.
    let (track, est) = measure(&camera, &detections[..count], foam.then_some(7.))?;
    let kind = if miss {
        "control"
    } else if foam {
        "foam"
    } else {
        "regulation"
    };
    let estimate = est.map(|e| [e[0], e[1], e[2]]);
    let mut row = json!({"kind":kind,"shot_type":m["kind"],"frames":count,"long":number(&m["exposure"])? > 0.00135,"points":track.points.len(),"estimate":estimate});
    for f in [
        "seed", "club", "venue", "net", "ground", "light", "color", "clutter", "tempo",
    ] {
        row[f] = m[f].clone();
    }
    if kind == "foam" {
        let mass = number(&m["grams"])?;
        row["mass_group"] = json!(if mass < 6. {
            "under_6g"
        } else if mass < 8. {
            "6_to_under_8g"
        } else {
            "8g_and_up"
        });
    }
    if !miss {
        let v = &m["shot"];
        let reference = [number(&v[0])?, number(&v[1])?, number(&v[2])?];
        let error =
            estimate.map(|e| std::array::from_fn::<_, 3, _>(|i| (e[i] - reference[i]).abs()));
        row["reference"] = json!(reference);
        row["error"] = json!(error);
        row["passed"] =
            json!(error.is_some_and(|v| v.into_iter().zip(LIMITS).all(|(x, limit)| x <= limit)));
    }
    Ok(row)
}
fn group(rows: &[&Value]) -> Result<Value> {
    let n = rows.len();
    let k = rows.iter().filter(|r| r["passed"] == true).count();
    let errors = rows
        .iter()
        .filter(|r| !r["error"].is_null())
        .map(|r| serde_json::from_value::<[f64; 3]>(r["error"].clone()).map_err(err))
        .collect::<Result<Vec<_>>>()?;
    let mut out = json!({"strikes":n,"passed":k,"pass_rate":(n>0).then(||k as f64/n as f64),"wilson95":interval(k,n),"no_read":n-errors.len(),"mae":null,"p90":null});
    if !errors.is_empty() {
        let mut means = [0.; 3];
        let mut q = [0.; 3];
        for i in 0..3 {
            let column = errors.iter().map(|v| v[i]).collect::<Vec<_>>();
            means[i] = column.iter().sum::<f64>() / errors.len() as f64;
            q[i] = percentile(column, 0.9)?;
        }
        out["mae"] = json!(means);
        out["p90"] = json!(q);
    }
    Ok(out)
}
pub fn summarize(rows: &[Value]) -> Result<Value> {
    let subset = |kind: &str| {
        rows.iter()
            .filter(|r| r["kind"] == kind)
            .collect::<Vec<_>>()
    };
    let reg = subset("regulation");
    let foam = subset("foam");
    let controls = subset("control");
    let mut stats = json!({"all":group(&reg)?,"controls":controls.len(),"false_launches":controls.iter().filter(|r|!r["estimate"].is_null()).count(),
        "foam":foam.len(),"foam_tracks":foam.iter().filter(|r|r["points"].as_u64().unwrap_or_default()>=4).count()});
    for (name, long) in [("long", true), ("short", false)] {
        stats[name] = group(
            &reg.iter()
                .copied()
                .filter(|r| r["long"] == long)
                .collect::<Vec<_>>(),
        )?;
    }
    if !rows.is_empty() && rows.iter().all(|r| r.get("club").is_some()) {
        for (key, set) in [("regulation_launch", reg), ("foam_launch", foam)] {
            let mut g = json!({"all":group(&set)?});
            for f in [
                "club",
                "shot_type",
                "venue",
                "net",
                "ground",
                "light",
                "color",
                "clutter",
                "tempo",
                "mass_group",
            ] {
                if f == "mass_group" && key == "regulation_launch" {
                    continue;
                }
                let mut buckets: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
                for row in &set {
                    let label = match &row[f] {
                        Value::String(s) => s.clone(),
                        Value::Bool(true) => "True".into(),
                        Value::Bool(false) => "False".into(),
                        v => v.to_string(),
                    };
                    buckets.entry(label).or_default().push(*row);
                }
                g[f] = json!({});
                for (k, grouped) in buckets {
                    g[f][k] = group(&grouped)?;
                }
            }
            stats[key] = g;
        }
    }
    Ok(stats)
}
pub fn seeds(split: &str) -> Result<std::ops::Range<u32>> {
    let n = match split {
        "development" => 960,
        "holdout" => 1000,
        "crop" => 6240,
        "training" => 2400,
        _ => return Err("unknown trajectory partition".into()),
    };
    let start = curriculum::VIDEO
        .iter()
        .find(|p| p.0 == split)
        .ok_or("missing trajectory partition")?
        .1;
    Ok(start..start + n)
}
pub fn evaluate(
    root: &Path,
    split: &str,
    dir: &Path,
    scale: f64,
    limit: usize,
    workers: usize,
) -> Result<Value> {
    evaluate_revision(
        root,
        split,
        dir,
        scale,
        limit,
        workers,
        curriculum::Revision::BagV3,
    )
}
pub(super) fn evaluate_revision(
    root: &Path,
    split: &str,
    dir: &Path,
    scale: f64,
    limit: usize,
    workers: usize,
    revision: curriculum::Revision,
) -> Result<Value> {
    if !matches!(split, "holdout" | "development") || workers == 0 {
        return Err("expected a held-out split and positive worker count".into());
    }
    let seeds = seeds(split)?;
    let first = seeds.start;
    let blocks = (0..seeds.len().div_ceil(MIN_VIDEO))
        .map(|i| revision.block(split, i))
        .collect::<Result<Vec<_>>>()?;
    let workers = workers.min(std::thread::available_parallelism().map_err(err)?.get());
    let mut rows = std::thread::scope(|scope| -> Result<Vec<Value>> {
        let mut tasks = vec![];
        for i in 0..workers {
            let blocks = &blocks;
            let seq = seeds.clone().skip(i).step_by(workers);
            tasks.push(scope.spawn(move || {
                seq.map(|seed| {
                    let n = (seed - first) as usize;
                    let mut archive = Reader::open(&root.join(split).join(format!("{seed}.npz")))?;
                    let m = serde_json::from_str(&archive.string("info")?).map_err(err)?;
                    revision.verify(&blocks[n / MIN_VIDEO][n % MIN_VIDEO], &m, split, seed)?;
                    let detections: Detections = serde_json::from_slice(
                        &fs::read(dir.join(format!("{seed}.json"))).map_err(err)?,
                    )
                    .map_err(err)?;
                    if detections.len() != archive.integers("sizes")?.len() {
                        return Err(format!("frame count mismatch {seed}"));
                    }
                    score(&m, &detections, scale, limit)
                })
                .collect::<Result<Vec<_>>>()
            }));
        }
        let mut rows = vec![];
        for task in tasks {
            rows.extend(task.join().map_err(|_| "trajectory scorer stopped")??);
        }
        Ok(rows)
    })?;
    rows.sort_by_key(|r| r["seed"].as_u64());
    Ok(
        json!({"split":split,"synthetic":true,"foam_setup_grams":7.0,"focal_scale":scale,"frame_limit":limit,"limits":LIMITS,"summary":summarize(&rows)?,"shots":rows}),
    )
}
pub fn run(args: &[String]) -> Result<()> {
    let [root, split, dir, out, rest @ ..] = args else {
        return Err("expected trajectory-score ROOT SPLIT DETECTIONS OUTPUT [--workers N] [--frame-limit N] [--focal-scale SCALE]".into());
    };
    let mut workers = 4;
    let mut scale = 1.;
    let mut limit = 33;
    for pair in rest.chunks(2) {
        let [k, v] = pair else {
            return Err("missing argument".into());
        };
        match k.as_str() {
            "--workers" => workers = v.parse().map_err(err)?,
            "--frame-limit" => limit = v.parse().map_err(err)?,
            "--focal-scale" => scale = v.parse().map_err(err)?,
            _ => return Err(format!("unknown option {k}")),
        }
    }
    let report = evaluate(
        Path::new(root),
        split,
        Path::new(dir),
        scale,
        limit,
        workers,
    )?;
    println!("{:#}", report["summary"]);
    use std::io::Write;
    writeln!(fs::File::create_new(out).map_err(err)?, "{report:#}").map_err(err)
}
