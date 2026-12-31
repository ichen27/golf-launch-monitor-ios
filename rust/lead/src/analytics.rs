//! Recompute the archived analytics and motion scorecards in tests only.
//! This historical fallback predates the app's range gates.
use crate::impact::evaluation::{estimate_spin, normalized_history};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Spin = [f64; 2];
type Labels = BTreeMap<String, Goal>;
type Predictions = BTreeMap<String, Prediction>;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load<T: DeserializeOwned>(file: impl AsRef<Path>) -> Result<T> {
    Ok(serde_json::from_slice(&fs::read(file)?)?)
}

fn example(name: &str) -> Result<Value> {
    load(root().join("examples").join(name))
}

#[derive(Deserialize, Clone)]
struct Goal {
    idle: bool,
    indoor: bool,
    club: [f64; 3],
    spin: Spin,
    impact: f64,
}

#[derive(Deserialize, Clone, Default)]
struct Prediction {
    launch: Option<[f64; 4]>,
    spin: Option<Spin>,
    club: Option<[f64; 3]>,
    first: Option<Spin>,
    pooled: Option<Spin>,
    last: Option<f64>,
}

fn attempts(labels: &Labels, predictions: &Predictions) -> Result<()> {
    if labels.is_empty() || labels.keys().ne(predictions.keys()) {
        return Err("Expected one prediction per attempt, including misses".into());
    }
    Ok(())
}

fn round(n: f64) -> f64 {
    (n * 100.).round_ties_even() / 100.
}

fn errors<const N: usize>(pred: [f64; N], goal: [f64; N]) -> [f64; N] {
    std::array::from_fn(|i| (pred[i] - goal[i]).abs())
}

fn mae<const N: usize>(rows: &[[f64; N]]) -> [f64; N] {
    std::array::from_fn(|i| round(rows.iter().map(|x| x[i]).sum::<f64>() / rows.len() as f64))
}

fn passes_spin([rate, axis]: Spin) -> bool {
    rate <= 300. && axis <= 5.
}

fn spin_counts(rows: &[Spin]) -> Value {
    if rows.is_empty() {
        return json!({"reads":0});
    }
    json!({
        "reads":rows.len(),
        "mae_rpm_deg":mae(rows),
        "within_rate":rows.iter().filter(|r| r[0] <= 300.).count(),
        "within_axis":rows.iter().filter(|r| r[1] <= 5.).count(),
        "within_both":rows.iter().copied().filter(|r| passes_spin(*r)).count(),
    })
}

fn fallback(train: &[[f64; 5]], labels: &Labels, predictions: &Predictions) -> Result<Value> {
    attempts(labels, predictions)?;
    let (mut idle, mut triggered, mut missed) = (0, 0, 0);
    let (mut optical, mut launches, mut goals) = (vec![], vec![], vec![]);
    for (name, goal) in labels {
        let p = &predictions[name];
        if goal.idle {
            idle += 1;
            triggered += usize::from(p.launch.is_some() || p.spin.is_some());
        } else if let Some([speed, elevation, direction, _]) = p.launch {
            if let Some(spin) = p.spin {
                optical.push(errors(spin, goal.spin));
            } else {
                launches.push([speed, elevation, direction]);
                goals.push(goal.spin);
            }
        } else {
            missed += 1;
        }
    }
    let estimated: Vec<_> = if launches.is_empty() {
        vec![]
    } else {
        estimate_spin(train, &launches)?
            .iter()
            .zip(goals)
            .map(|(r, goal)| errors([r[3], r[4]], goal))
            .collect()
    };
    Ok(json!({
        "strikes":labels.len()-idle, "no_launch":missed, "controls":idle,
        "false_triggers":triggered, "optical":spin_counts(&optical), "estimated":spin_counts(&estimated)
    }))
}

// Only public aggregate fields may leave the private archive.
fn export(dir: &Path, records: &Path, out: &Path) -> Result<()> {
    let model: Value = load(dir.join("model.json"))?;
    let train = normalized_history(records)?
        .into_iter()
        .map(|r| r.values[..5].try_into().unwrap())
        .collect::<Vec<_>>();
    if model["shots"] != train.len() {
        return Err("Model and records have different sample counts".into());
    }
    let flight = json!({
        "shots":train.len(), "date_groups":model["folds"].as_array().ok_or("missing folds")?.len(),
        "pooled":model["pooled"]
    });
    let mut camera = json!({});
    for label in ["base", "wide"] {
        let mut file = dir.join(label).join("camera.json");
        // The original base run is stored at the root on some snapshots.
        if label == "base" && !file.exists() {
            file = dir.join("camera.json");
        }
        let report: Value = load(file)?;
        for key in ["unique_launches", "scenarios", "common_tracks"] {
            camera[label][key] = report.get(key).ok_or("missing camera summary")?.clone();
        }
    }
    let spins = fallback(
        &train,
        &load(dir.join("motion/stress/labels.json"))?,
        &load(dir.join("motion/stress.json"))?,
    )?;
    fs::create_dir(out)?;
    for (name, data) in [("flight", flight), ("camera", camera), ("fallback", spins)] {
        fs::write(
            out.join(format!("{name}.json")),
            serde_json::to_string_pretty(&data)? + "\n",
        )?;
    }
    Ok(())
}

fn metrics<const N: usize>(rows: &[[f64; N]], passed: usize) -> Value {
    if rows.is_empty() {
        return json!({"reads":0,"passed":0,"mae":null,"p90":null,"worst":null});
    }
    let (mut p90, mut worst) = (vec![], vec![]);
    for j in 0..N {
        let mut column: Vec<_> = rows.iter().map(|x| x[j]).collect();
        column.sort_by(f64::total_cmp);
        let index = (column.len() - 1) as f64 * 0.9;
        let (a, b) = (
            column[index.floor() as usize],
            column[index.ceil() as usize],
        );
        p90.push(round(a + (b - a) * index.fract()));
        worst.push(round(*column.last().unwrap()));
    }
    json!({"reads":rows.len(),"passed":passed,"mae":mae(rows).as_slice(),"p90":p90,"worst":worst})
}

fn summarize(rows: &[(&Goal, &Prediction)]) -> Result<Value> {
    let (mut idle, mut triggers, mut all) = (0, 0, 0);
    let (mut clubs, mut spins, mut first, mut pooled) = (vec![], vec![], vec![], vec![]);
    for (g, p) in rows {
        if g.idle {
            idle += 1;
            triggers += usize::from(p.club.is_some() || p.spin.is_some());
            continue;
        }
        let club = p.club.map(|x| errors(x, g.club));
        let spin = p.spin.map(|x| errors(x, g.spin));
        all += usize::from(club.is_some_and(|d| d[0] <= 3.) && spin.is_some_and(passes_spin));
        clubs.extend(club);
        spins.extend(spin);
        first.extend(p.first.map(|x| errors(x, g.spin)));
        pooled.extend(p.pooled.map(|x| errors(x, g.spin)));
    }
    if idle == rows.len() {
        return Err("At least one strike is required".into());
    }
    let spin_stats =
        |data: &[Spin]| metrics(data, data.iter().filter(|d| passes_spin(**d)).count());
    Ok(json!({
        "strikes":rows.len() - idle, "idle":idle, "false_triggers":triggers, "all_passed":all,
        "club":metrics(&clubs,clubs.iter().filter(|x| x[0] <= 3.).count()),
        "spin":spin_stats(&spins), "first_window":spin_stats(&first), "pooled":spin_stats(&pooled)
    }))
}

fn score(labels: &Labels, predictions: &Predictions) -> Result<Value> {
    attempts(labels, predictions)?;
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (name, g) in labels {
        let p = &predictions[name];
        if !g.idle && p.last.unwrap_or(-1.) + 0.285 >= g.impact {
            return Err("Club window could include contact".into());
        }
        let view = name.split_once('-').ok_or("missing camera view")?.1;
        groups.entry(view).or_default().push((g, p));
    }
    let mut result = json!({});
    for (view, group) in groups {
        result[view] = summarize(&group)?;
        for (indoor, label) in [(false, "outdoor"), (true, "indoor")] {
            let part: Vec<_> = group
                .iter()
                .copied()
                .filter(|(g, _)| g.indoor == indoor)
                .collect();
            if part.iter().any(|(g, _)| !g.idle) {
                result[format!("{view}/{label}")] = summarize(&part)?;
            }
        }
    }
    Ok(result)
}

#[test]
fn predictions_match_archived_motion_scores() -> Result<()> {
    for (split, report) in [("confirm", "results"), ("stress", "varied")] {
        let path = root().join("examples/analytics/trials");
        let labels = load(path.join(format!("motion-{split}-labels.json")))?;
        let predictions = load(path.join(format!("motion-{split}-predictions.json")))?;
        let cards = score(&labels, &predictions)?;
        assert_eq!(cards, example(&format!("motion/{report}.json"))?);
        assert!(fallback(&[], &labels, &Predictions::new()).is_err());
        if split == "confirm" {
            for view in ["30", "45", "45-high"] {
                let row = &cards[view];
                assert_eq!(row["strikes"], 54);
                assert_eq!(row["idle"], 6);
                for key in ["club", "spin", "first_window"] {
                    let passed = row[key]["passed"].as_u64().unwrap();
                    let reads = row[key]["reads"].as_u64().unwrap();
                    assert!(passed <= reads && reads <= 54);
                    let parts: u64 = ["indoor", "outdoor"]
                        .iter()
                        .map(|side| {
                            cards[format!("{view}/{side}")][key]["passed"]
                                .as_u64()
                                .unwrap()
                        })
                        .sum();
                    assert_eq!(passed, parts);
                    if key != "first_window" {
                        assert!(row["all_passed"].as_u64().unwrap() <= passed);
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn misses_controls_thresholds_and_late_windows() -> Result<()> {
    let goal = Goal {
        idle: false,
        indoor: false,
        club: [80., 1., 2.],
        spin: [3000., 4.],
        impact: 8.1,
    };
    let hit = Prediction {
        club: Some([81., 0., 1.]),
        spin: Some([3300., 9.]),
        last: Some(7.),
        launch: Some([125., 15., 0., 8.]),
        ..Prediction::default()
    };
    let labels = Labels::from([
        ("000-45".into(), goal.clone()),
        ("001-45".into(), goal.clone()),
        ("002-45".into(), Goal { idle: true, ..goal }),
    ]);
    let mut predictions = Predictions::from([
        ("000-45".into(), hit.clone()),
        ("001-45".into(), Prediction::default()),
        ("002-45".into(), Prediction::default()),
    ]);
    let card = &score(&labels, &predictions)?["45"];
    assert_eq!(card["strikes"], 2);
    assert_eq!(card["idle"], 1);
    assert_eq!(card["all_passed"], 1);
    assert_eq!(card["club"]["mae"], json!([1., 1., 1.]));
    assert_eq!(card["first_window"]["mae"], Value::Null);
    assert!(score(&labels, &Predictions::new()).is_err());
    predictions.get_mut("000-45").unwrap().last = Some(8.);
    assert!(score(&labels, &predictions).is_err());
    predictions.insert("002-45".into(), hit);
    let counts = fallback(&[], &labels, &predictions)?;
    assert_eq!(counts["controls"], 1);
    assert_eq!(counts["false_triggers"], 1);
    assert_eq!(counts["no_launch"], 1);
    assert_eq!(counts["estimated"], json!({"reads":0}));
    assert_eq!(counts["optical"]["within_both"], 1);
    predictions.get_mut("001-45").unwrap().launch = Some([125., 15., 0., 8.]);
    let counts = fallback(&[[125., 15., 0., 3000., 4.]; 20], &labels, &predictions)?;
    assert_eq!(counts["estimated"]["mae_rpm_deg"], json!([0., 0.]));
    Ok(())
}

#[test]
#[ignore = "requires LEAD_EVIDENCE and LEAD_REFERENCE_REPORT in the original camera and motion archive"]
fn historical_aggregates() -> Result<()> {
    let dir = PathBuf::from(env::var("LEAD_REFERENCE_REPORT")?);
    let records = PathBuf::from(env::var("LEAD_EVIDENCE")?).join("sources-v1/1-Trackman-Shots.csv");
    let out = env::temp_dir().join(format!("lead-analytics-{}", std::process::id()));
    export(dir.parent().unwrap(), &records, &out)?;
    let results = ["camera", "flight", "fallback"]
        .map(|name| load::<Value>(out.join(format!("{name}.json"))));
    fs::remove_dir_all(out)?;
    for (name, result) in ["camera", "flight", "fallback"].into_iter().zip(results) {
        assert_eq!(
            result?,
            example(&format!("analytics/{name}.json"))?,
            "{name}"
        );
    }
    Ok(())
}

#[derive(Deserialize)]
struct Placement {
    seed: u64,
    cm: i32,
    angle: i32,
    inside: bool,
    miss: bool,
    actual: [f64; 4],
    estimate: Option<[f64; 4]>,
}

/// Reconstruct the development grid's pre-confirmation choices. Keep the
/// original tie-break order and insert each control at most once.
fn shortlist(rows: &[Value]) -> Result<Vec<(i64, i64)>> {
    use std::cmp::Reverse;
    let mut ranks = Vec::new();
    for row in rows {
        let metric = |k: &str| row["all"][k].as_u64().ok_or("missing placement count");
        ranks.push((
            Reverse(metric("within_all")?),
            metric("false_triggers")?,
            Reverse(metric("scaled_pass")?),
            row["angle"].as_i64().ok_or("missing placement angle")?,
            row["cm"].as_i64().ok_or("missing placement height")?,
        ));
    }
    ranks.sort_unstable();
    let poses = ranks
        .into_iter()
        .map(|(_, _, _, a, h)| (h, a))
        .collect::<Vec<_>>();
    let controls = [
        *poses
            .iter()
            .find(|&&(h, _)| h <= 20)
            .ok_or("no low control")?,
        *poses
            .iter()
            .find(|&&(_, a)| a == 90)
            .ok_or("no rear control")?,
        *poses
            .iter()
            .find(|&&(_, a)| a == 0)
            .ok_or("no side-on control")?,
        (10, 0),
        (90, 0),
    ];
    let mut seen = BTreeSet::new();
    Ok(poses
        .into_iter()
        .take(3)
        .chain(controls)
        .filter(|p| seen.insert(*p))
        .collect())
}
#[test]
fn frozen_grid_reconstructs_every_confirmation_pose() -> Result<()> {
    let grid: Vec<Value> = load(root().join("examples/placement/grid.summary.json"))?;
    let chosen = shortlist(&grid)?;
    assert_eq!(
        chosen,
        [
            (90, 45),
            (30, 45),
            (90, 60),
            (10, 45),
            (20, 90),
            (90, 0),
            (10, 0)
        ]
    );
    let mut reversed = grid;
    reversed.reverse();
    assert_eq!(shortlist(&reversed)?, chosen);
    reversed.retain(|r| r["angle"] != 90);
    assert!(shortlist(&reversed).is_err());
    Ok(())
}
#[test]
fn camera_counts_include_missed_strikes() -> Result<()> {
    for (split, poses, swings) in [("grid", 36, 60), ("confirm", 7, 140)] {
        let trials: Vec<Placement> =
            load(root().join(format!("examples/analytics/trials/placement-{split}.json")))?;
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        let mut seeds = BTreeSet::new();
        for r in &trials {
            groups.entry((r.cm, r.angle)).or_default().push(r);
            seeds.insert(r.seed);
        }
        let summary: Vec<Value> =
            load(root().join(format!("examples/placement/{split}.summary.json")))?;
        assert_eq!(seeds.len(), swings);
        assert_eq!(groups.len(), poses);
        assert_eq!(summary.len(), poses);
        for row in summary {
            let pose = (
                serde_json::from_value(row["cm"].clone())?,
                serde_json::from_value(row["angle"].clone())?,
            );
            let group = groups.remove(&pose).unwrap();
            assert_eq!(group.len(), swings);
            assert_eq!(group.iter().map(|r| r.seed).collect::<BTreeSet<_>>(), seeds);
            for (label, indoor) in [
                ("all", None),
                ("indoor", Some(true)),
                ("outdoor", Some(false)),
            ] {
                let mut counts = [0; 5];
                for r in group
                    .iter()
                    .filter(|r| indoor.is_none_or(|x| x == r.inside))
                {
                    counts[0] += 1;
                    counts[1] += usize::from(!r.miss);
                    if let Some(est) = r.estimate {
                        if r.miss {
                            counts[4] += 1;
                        } else {
                            counts[2] += 1;
                            counts[3] += usize::from(
                                errors(est, r.actual)[..3]
                                    .iter()
                                    .zip([3., 1.5, 1.5])
                                    .all(|(&e, k)| e <= k),
                            );
                        }
                    }
                }
                for (key, count) in ["swings", "hits", "read", "within_all", "false_triggers"]
                    .into_iter()
                    .zip(counts)
                {
                    assert_eq!(row[label][key], count, "{split} {pose:?} {label} {key}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn marker_scores() -> Result<()> {
    let data = example("motion/markers.json")?;
    for d in data.as_object().unwrap().values() {
        let errors: Vec<Option<Spin>> = serde_json::from_value(d["errors_rpm_deg"].clone())?;
        assert_eq!(errors.len(), d["attempts"]);
        let good: Vec<_> = errors.into_iter().flatten().collect();
        assert_eq!(good.len(), d["reads"]);
        assert_eq!(
            good.into_iter().filter(|&e| passes_spin(e)).count(),
            d["passed"]
        );
    }
    Ok(())
}

#[test]
fn foam_counts_and_error_columns() -> Result<()> {
    let data = example("motion/foam.json")?;
    assert_eq!(data["error_order"][5], "carry_yd");
    for d in data["tests"].as_object().unwrap().values() {
        let returned = d["returned"].as_u64().unwrap();
        assert!(
            d["carry_within_10yd"].as_u64().unwrap() <= returned
                && returned <= d["attempts"].as_u64().unwrap()
        );
        assert_eq!(
            d["mae"].as_array().unwrap().len(),
            data["error_order"].as_array().unwrap().len()
        );
    }
    Ok(())
}

#[test]
fn synthetic_trials_have_no_empirical_rows() -> Result<()> {
    let launch = example("analytics/trials/launch.json")?;
    let rear = example("analytics/trials/rear-tracking.json")?;
    for rows in [&launch, &rear["clips"]] {
        let rows = rows.as_array().unwrap();
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|r| r["empirical"] == false));
    }
    Ok(())
}

#[test]
fn local_document_links() -> Result<()> {
    let mut paths = vec![root().join("README.md"), root().join("iOS/README.md")];
    for entry in fs::read_dir(root().join("docs"))? {
        let file = entry?.path();
        if file.extension().is_some_and(|ext| ext == "md") {
            paths.push(file);
        }
    }
    for path in paths {
        let text = fs::read_to_string(&path)?;
        for link in text
            .split("](")
            .skip(1)
            .filter_map(|s| s.split_once(')').map(|(l, _)| l))
        {
            if !link.starts_with("https:") && !link.starts_with("http:") && !link.starts_with('#') {
                let file = link.split('#').next().unwrap();
                assert!(
                    path.parent().unwrap().join(file).exists(),
                    "{} links to {link}",
                    path.display()
                );
            }
        }
    }
    Ok(())
}
