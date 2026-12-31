//! Aggregate-only diagnostics for the archived portrait replay. Keep every
//! in-session opportunity and mask missing references separately per metric.
use super::*;
use jiff::{civil::Date, tz::TimeZone, Timestamp};
use serde::Deserialize;

type Estimate = [f64; 12];
pub(crate) const FIELDS: [&str; 14] = [
    "ballSpeed",
    "launchAngle",
    "launchDirection",
    "clubSpeed",
    "dynamicLoft",
    "clubPath",
    "faceAngle",
    "attackAngle",
    "impactOffset",
    "impactHeight",
    "spinRate",
    "spinAxisActual",
    "carryActual",
    "carrySideActual",
];
pub(crate) const UNITS: [f64; 14] = [
    0.44704, 1., 1., 0.44704, 1., 1., 1., 1., 0.001, 0.001, 1., 1., 0.9144, 0.9144,
];
pub(crate) const COLUMNS: [&str; 15] = [
    "ball_speed_mph",
    "launch_angle_deg",
    "launch_direction_deg",
    "club_speed_mph",
    "dynamic_loft_deg",
    "club_path_deg",
    "face_angle_deg",
    "attack_angle_deg",
    "impact_offset_mm",
    "impact_height_mm",
    "spin_rate_rpm",
    "spin_axis_actual_deg",
    "carry_yd",
    "lateral_yd",
    "landing_miss_yd",
];
const GROUPS: [&str; 3] = ["launch", "rate", "axis"];
const METRICS: [&str; 5] = ["spinRPM", "axisDeg", "carryYd", "lateralYd", "landingYd"];

struct Row {
    actual: [f64; 14],
    clean: bool,
    base: Estimate,
    shadow: Option<Estimate>,
    changes: [Option<Estimate>; 2],
}
struct Replay {
    day: Date,
    counts: Value,
    reads: Vec<Row>,
}
fn angle(d: f64) -> f64 {
    (d + 180.).rem_euclid(360.) - 180.
}
fn subset(x: &[f64]) -> Shot {
    [x[0], x[1], x[2], x[10], x[11]]
}
fn complete(x: &[f64]) -> bool {
    x.iter().all(|v| v.is_finite())
}
fn positive(x: &Value) -> Result<u64> {
    x.as_u64()
        .filter(|&n| n > 0)
        .ok_or_else(|| "expected positive shot number".into())
}
fn changed(row: &Value, base: Estimate) -> Result<[Option<Estimate>; 2]> {
    if row.is_null() {
        return Ok([None, None]);
    }
    if !matches!(row["support"].as_u64(), Some(2..=5)) {
        return Err("expected two to five supporting frames".into());
    }
    let motion = Estimate::deserialize(&row["values"]).map_err(err)?;
    if (0..12).any(|i| !matches!(i, 7 | 8) && base[i] != motion[i]) {
        return Err("motion changed a protected measurement".into());
    }
    let alt = Option::<Estimate>::deserialize(&row["rangeEstimate"]).map_err(err)?;
    if alt.is_some_and(|range| (0..12).any(|i| !matches!(i, 3 | 4 | 10) && range[i] != motion[i])) {
        return Err("range changed a protected measurement".into());
    }
    Ok([Some(motion), alt])
}
pub(crate) fn flagged(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.),
    }
}

fn pairs(archive: &Value, rows: &[Value], motion: bool) -> Result<Replay> {
    let day: Date = archive["date"]
        .as_str()
        .ok_or("missing date")?
        .parse()
        .map_err(err)?;
    let zone = TimeZone::get("America/New_York").map_err(err)?;
    let mut ids = BTreeSet::new();
    let mut shots = BTreeSet::new();
    let mut clips = BTreeSet::new();
    let mut replay = BTreeMap::new();
    for row in rows {
        let label = row["id"]
            .as_str()
            .and_then(|s| s.strip_suffix("-0"))
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .ok_or("expected window zero")?;
        if replay
            .insert(label.parse::<u64>().map_err(err)?, row)
            .is_some()
        {
            return Err("duplicate replay".into());
        }
    }
    let mut counts = json!({});
    let mut reads = vec![];
    let (mut missing, mut incomplete, mut unread) = (0, 0, 0);
    for shot in archive["shots"].as_array().ok_or("missing shots")? {
        let status = shot["status"].as_str().ok_or("missing capture status")?;
        if status == "After session" {
            continue;
        }
        let m = &shot["trackman"]["measurement"];
        let when: Timestamp = m["time"]
            .as_str()
            .ok_or("missing measurement time")?
            .parse()
            .map_err(err)?;
        let number = positive(&shot["shot"])?;
        let key = m["id"].as_str().ok_or("missing measurement ID")?;
        if when.to_zoned(zone.clone()).date() != day
            || m["kind"] != "Measurement"
            || !shots.insert(number)
            || key.is_empty()
            || !ids.insert(key)
        {
            return Err("invalid or duplicate local session measurement".into());
        }
        let camera = &shot["dimple"];
        if status == "No clip" && camera.is_null() {
            missing += 1;
            continue;
        }
        let clip = positive(&camera["clip"])?;
        if !matches!(status, "Clip estimate" | "Paired")
            || camera["trackman_shot"] != number
            || !clips.insert(clip)
        {
            return Err("duplicate or inconsistent clip match".into());
        }
        let mut actual = [f64::NAN; 14];
        for (j, name) in FIELDS.iter().enumerate() {
            if !motion && (3..10).contains(&j) {
                continue;
            }
            let value = m.get(*name);
            if !motion && value.is_none() {
                return Err(format!("missing {name}"));
            }
            if let Some(v) = value.filter(|v| !v.is_null()) {
                actual[j] = v.as_f64().ok_or("invalid primary measurement")? / UNITS[j];
            }
        }
        let full = complete(&subset(&actual)) && complete(&actual[12..]);
        if full {
            cartesian([actual[12], actual[13]])?;
        } else {
            incomplete += 1;
        }
        let row = replay.remove(&clip).ok_or("include explicit no-reads")?;
        let raw = if motion {
            &row["base"]
        } else {
            row.get("values").ok_or("missing replay reading")?
        };
        if raw.is_null() {
            if !row[if motion { "prediction" } else { "shadow" }].is_null() {
                return Err("estimate without camera reading".into());
            }
            if full {
                unread += 1;
            }
            continue;
        }
        let base = Estimate::deserialize(raw).map_err(err)?;
        let (shadow, changes) = if motion {
            (None, changed(&row["prediction"], base)?)
        } else {
            let shadow = Option::<Estimate>::deserialize(&row["shadow"]).map_err(err)?;
            if shadow.is_some_and(|h| h[..3] != base[..3]) {
                return Err("history changed the camera launch".into());
            }
            (shadow, [None, None])
        };
        if motion || full {
            reads.push(Row {
                actual,
                base,
                shadow,
                changes,
                clean: status == "Paired" && !flagged(&m["reducedAccuracy"]),
            });
        }
    }
    if !replay.is_empty() || ids.is_empty() {
        return Err("empty session or unknown replay".into());
    }
    let dirty = reads.iter().filter(|r| !r.clean).count();
    counts["attempts"] = json!(ids.len());
    counts["noClip"] = json!(missing);
    if motion {
        counts["noRead"] = json!(clips.len() - reads.len());
        counts["readings"] = json!(reads.len());
        counts["flaggedReadings"] = json!(dirty);
    } else {
        counts["incompleteReference"] = json!(incomplete);
        counts["noReadWithReference"] = json!(unread);
        counts["matched"] = json!(reads.len());
        counts["flaggedMatched"] = json!(dirty);
        counts["historyAvailable"] = json!(reads.iter().filter(|r| r.shadow.is_some()).count());
    }
    Ok(Replay { day, counts, reads })
}
fn scales(v: &Value) -> Result<Pair> {
    let p = [
        v["drag"].as_f64().ok_or("missing drag")?,
        v["lift"].as_f64().ok_or("missing lift")?,
    ];
    if p.iter().any(|x| !(75.0..=125.).contains(x)) {
        return Err("expected percentages from 75 to 125".into());
    }
    Ok(p)
}
fn flights(shots: &[Shot], profile: Pair) -> Result<Vec<Landing>> {
    let rows = engine(shots, &vec![profile; shots.len()])?;
    if !rows.iter().all(|r| complete(r)) {
        return Err("flight failed for a paired replay".into());
    }
    Ok(rows)
}
fn misses(reference: &[f64; 14], pred: Landing) -> Result<[f64; 3]> {
    let [forward, side] = cartesian([reference[12], reference[13]])?;
    let ds = pred[2] - side;
    Ok([
        (pred[0] - reference[12]).abs(),
        ds.abs(),
        (pred[1] - forward).hypot(ds),
    ])
}

fn motion_score(replay: &Replay, profile: Option<Pair>) -> Result<Value> {
    let mut report = json!({"coverage":replay.counts});
    let rows = &replay.reads;
    if rows.is_empty() {
        return Ok(report);
    }
    let estimates: Vec<_> = rows
        .iter()
        .map(|r| {
            let motion = r.changes[0].unwrap_or(r.base);
            [r.base, motion, r.changes[1].unwrap_or(motion)]
        })
        .collect();
    let landings = profile
        .map(|p| {
            flights(
                &estimates
                    .iter()
                    .flatten()
                    .map(|v| subset(v))
                    .collect::<Vec<_>>(),
                p,
            )
        })
        .transpose()?;
    let mut errors = vec![];
    for (i, r) in rows.iter().enumerate() {
        let mut e = [[0.; 15]; 3];
        for (j, model) in e.iter_mut().enumerate() {
            for (k, val) in model[..12].iter_mut().enumerate() {
                let diff = estimates[i][j][k] - r.actual[k];
                *val = if k == 11 { angle(diff) } else { diff }.abs();
            }
            if let Some(p) = &landings {
                model[12..].copy_from_slice(&misses(&r.actual, p[3 * i + j])?);
            }
        }
        errors.push(e);
    }
    for (name, clean) in [("all", false), ("unflagged", true)] {
        let indices: Vec<_> = (0..rows.len())
            .filter(|&i| !clean || rows[i].clean)
            .collect();
        let available = |j: usize| {
            indices
                .iter()
                .filter(|&&i| rows[i].changes[j].is_some())
                .count()
        };
        let mut mae = json!({});
        for (k, &column) in COLUMNS
            .iter()
            .enumerate()
            .take(if profile.is_some() { 15 } else { 12 })
        {
            let sample: Vec<_> = indices
                .iter()
                .map(|&i| &errors[i])
                .filter(|e| e[0][k].is_finite())
                .collect();
            let mut stats = json!({"n":sample.len()});
            if !sample.is_empty() {
                for (j, label) in ["baseline", "motion", "range"].into_iter().enumerate() {
                    stats[label] =
                        json!(sample.iter().map(|e| e[j][k]).sum::<f64>() / sample.len() as f64);
                    if j > 0 {
                        stats[format!("{label}Wins")] =
                            json!(sample.iter().filter(|e| e[j][k] - e[0][k] < -1e-9).count());
                        stats[format!("{label}Losses")] =
                            json!(sample.iter().filter(|e| e[j][k] - e[0][k] > 1e-9).count());
                    }
                }
            }
            mae[column] = stats;
        }
        report[name] = json!({"n":indices.len(),"motionAvailable":available(0),"rangeAvailable":available(1),"mae":mae});
    }
    Ok(report)
}

fn panel(rows: &[Row]) -> Vec<Shot> {
    let count = if rows.iter().any(|r| r.shadow.is_some()) {
        11
    } else {
        8
    };
    let mut out = Vec::with_capacity(count * rows.len());
    for (i, mask) in [0, 1, 2, 3, 4, 5, 6, 7, 2, 4, 6]
        .into_iter()
        .take(count)
        .enumerate()
    {
        for row in rows {
            let phone = subset(&row.base);
            let reference = if i < 8 {
                subset(&row.actual)
            } else {
                subset(&row.shadow.unwrap_or(row.base))
            };
            out.push(std::array::from_fn(|k| {
                if [1, 1, 1, 2, 4][k] & mask == 0 {
                    phone[k]
                } else {
                    reference[k]
                }
            }));
        }
    }
    out
}

fn attribution(rows: &[Row], launches: &[Shot], points: &[Landing]) -> Result<Value> {
    let mut report = json!({});
    for (group, clean) in [("matched", false), ("unflagged", true)] {
        let ids: Vec<_> = (0..rows.len())
            .filter(|&i| !clean || rows[i].clean)
            .collect();
        if ids.is_empty() || clean && ids.len() == rows.len() {
            continue;
        }
        let names = [
            "phone",
            "launch",
            "rate",
            "launch+rate",
            "axis",
            "launch+axis",
            "rate+axis",
            "launch+rate+axis",
            "historyRate",
            "historyAxis",
            "historyBoth",
        ];
        let mut means = vec![];
        let mut errors = json!({});
        for (j, (inputs, results)) in launches
            .chunks(rows.len())
            .zip(points.chunks(rows.len()))
            .enumerate()
        {
            let mut total = [0.; 5];
            let mut closer = 0;
            for &i in &ids {
                let r = &rows[i].actual;
                let [carry, side, miss] = misses(r, results[i])?;
                if miss < misses(r, points[i])?[2] {
                    closer += 1;
                }
                let delta = [
                    (inputs[i][3] - r[10]).abs(),
                    angle(inputs[i][4] - r[11]).abs(),
                    carry,
                    side,
                    miss,
                ];
                for (s, e) in total.iter_mut().zip(delta) {
                    *s += e;
                }
            }
            let avg = total.map(|x| x / ids.len() as f64);
            let mut line = json!({"closerThanPhone":closer});
            for (label, m) in METRICS.into_iter().zip(avg) {
                line[label] = json!(m);
            }
            errors[names[j]] = line;
            means.push(avg);
        }
        // Average the incremental change over every ordering of the three inputs.
        let mut parts = [[0.; 3]; 3];
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let mut mask = 0;
            for axis in order {
                let after = mask | (1 << axis);
                for k in 0..3 {
                    parts[axis][k] += (means[mask][k + 2] - means[after][k + 2]) / 6.;
                }
                mask = after;
            }
        }
        let mut reductions = json!({});
        for (g, values) in GROUPS.into_iter().zip(parts) {
            for (key, v) in METRICS[2..].iter().zip(values) {
                reductions[g][*key] = json!(v);
            }
        }
        report[group] = json!({"n":ids.len(),"errors":errors,"reductions":reductions});
    }
    Ok(report)
}

fn profiles(study: &Value, day: Date, profile: Pair) -> Result<[Shot; 3]> {
    let cutoff: Date = study["session_day"]
        .as_str()
        .ok_or("missing study date")?
        .parse()
        .map_err(err)?;
    let dates = study["folds"].as_object().ok_or("missing study folds")?;
    if cutoff >= day
        || dates.is_empty()
        || dates
            .keys()
            .any(|d| !matches!(d.parse::<Date>(),Ok(d) if d<cutoff))
    {
        return Err("flight profiles must predate evaluation".into());
    }
    let mut current = INITIAL;
    for v in &mut current[..3] {
        *v *= profile[0] / 100.;
    }
    current[3] *= profile[1] / 100.;
    let values = &study["session"]["settings"];
    Ok([
        current,
        Shot::deserialize(&values["older_landing"]).map_err(err)?,
        Shot::deserialize(&values["older_refit"]).map_err(err)?,
    ])
}

fn score(replay: &Replay, profile: Pair, study: Option<&Value>, gameplay: &Path) -> Result<Value> {
    let rows = &replay.reads;
    if rows.is_empty() {
        return Ok(json!({"coverage":replay.counts}));
    }
    let launches = panel(rows);
    let primary = flights(&launches, profile)?;
    let mut report = attribution(rows, &launches, &primary)?;
    report["coverage"] = replay.counts.clone();
    if let Some(input) = study {
        let settings = profiles(input, replay.day, profile)?;
        let n = launches.len();
        let scales: Vec<_> = settings
            .into_iter()
            .flat_map(|s| std::iter::repeat_n(s, n))
            .collect();
        let results = engine_at(gameplay, &launches.repeat(3), &scales)?;
        let worst = primary
            .iter()
            .flatten()
            .zip(results.iter().flatten())
            .map(|(a, b)| (a - b).abs())
            .fold(0., f64::max);
        if !results.iter().all(|r| complete(r)) || worst > 1e-8 {
            return Err("gameplay failed to reproduce first landings".into());
        }
        report["gameplayMaxDifferenceYd"] = json!(worst);
        for (key, batch) in ["earlierLanding", "earlierFiveTargets"]
            .into_iter()
            .zip(results[n..].chunks(n))
        {
            report["priorProfiles"][key] = attribution(rows, &launches, batch)?;
        }
    }
    Ok(report)
}

pub fn run(args: &[String], motion: bool) -> Result<()> {
    let mut options = BTreeMap::new();
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        if !(matches!(
            flag.as_str(),
            "--answers" | "--prediction" | "--flight" | "--output"
        ) || !motion && matches!(flag.as_str(), "--air-study" | "--gameplay"))
        {
            return Err("unknown portrait score option".into());
        }
        let path = Path::new(it.next().ok_or("missing option value")?);
        if options.insert(flag.as_str(), path).is_some() {
            return Err("duplicated option".into());
        }
    }
    let required = |key: &str| {
        options
            .get(key)
            .copied()
            .ok_or_else(|| format!("missing {key}"))
    };
    let read = |p: &Path| serde_json::from_slice::<Value>(&fs::read(p).map_err(err)?).map_err(err);
    let answers = read(required("--answers")?)?;
    let input = fs::read_to_string(required("--prediction")?).map_err(err)?;
    let rows = input
        .lines()
        .map(|s| serde_json::from_str(s).map_err(err))
        .collect::<Result<Vec<_>>>()?;
    let replay = pairs(&answers, &rows, motion)?;
    let profile = options
        .get("--flight")
        .map(|p| scales(&read(p)?))
        .transpose()?;
    let report = if motion {
        motion_score(&replay, profile)?
    } else {
        let study = options.get("--air-study").map(|p| read(p)).transpose()?;
        if study.is_none() && options.contains_key("--gameplay") {
            return Err("--gameplay requires --air-study".into());
        }
        let default = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        score(
            &replay,
            profile.ok_or("missing --flight")?,
            study.as_ref(),
            options.get("--gameplay").copied().unwrap_or(&default),
        )?
    };
    let mut f = fs::File::create_new(required("--output")?).map_err(err)?;
    serde_json::to_writer_pretty(&mut f, &report).map_err(err)?;
    writeln!(f).map_err(err)
}

pub mod benchmark;
#[cfg(test)]
mod tests;
