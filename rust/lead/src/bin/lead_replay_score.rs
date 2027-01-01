//! Score a finished chronological Lead replay. Reference data is opened only
//! after the run and all its counters have been validated.
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const WINDOW: f64 = 0.1;
const AXES: [&str; 7] = [
    "ball_mph",
    "launch_deg",
    "direction_deg",
    "club_mph",
    "attack_deg",
    "path_deg",
    "face_deg",
];
type Metrics = [Option<f64>; AXES.len()];

#[derive(Deserialize)]
struct Mark {
    id: u64,
    marker: f64,
}
#[derive(Deserialize)]
struct Markers {
    cases: Vec<Mark>,
}

struct Burst {
    event: f64,
    live: Metrics,
    candidate: Metrics,
    flight: bool,
    spin: bool,
    issue: Option<String>,
}
struct Run {
    bursts: Vec<Burst>,
    comparison: bool,
    armed: bool,
    diagnostic: bool,
    pose: Value,
    first: f64,
    last: f64,
}

fn num(v: &Value) -> Result<f64> {
    Ok(v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or("invalid number")?)
}

fn predictions(v: &Value, replay: &Value) -> Result<Metrics> {
    let mut values = [None; AXES.len()];
    if !v.is_null() {
        for (i, key) in ["mph", "elevation", "direction"].iter().enumerate() {
            values[i] = Some(num(&v[*key])?);
        }
        if values[0].unwrap() <= 0.0 {
            return Err("invalid launch speed".into());
        }
    }
    for (i, path) in [
        "/clubMPH",
        "/attackDegrees",
        "/pathDegrees",
        "/faceFit/yawDegrees",
    ]
    .iter()
    .enumerate()
    {
        values[3 + i] = replay
            .pointer(path)
            .filter(|x| !x.is_null())
            .map(num)
            .transpose()?;
    }
    Ok(values)
}

fn read_run(input: &str) -> Result<Run> {
    let mut lines = input.lines();
    let setup: Value = serde_json::from_str(lines.next().ok_or("empty run")?)?;
    let summary: Value = serde_json::from_str(lines.next_back().ok_or("missing summary")?)?;
    let armed = setup["productionCouldArmAtFixedPose"]
        .as_bool()
        .ok_or("missing alignment result")?;
    let diagnostic = setup["poseAcknowledgedInDiagnosticOnly"]
        .as_bool()
        .ok_or("missing diagnostic alignment flag")?;
    let frames = setup["metadata"]["continuous"]["timing"]["frames"]
        .as_u64()
        .ok_or("missing frame inventory")?;
    let first = num(&summary["firstPTS"])?;
    let last = num(&summary["lastPTS"])?;
    if setup["kind"] != "setup"
        || setup["frame"] != 0
        || (armed && diagnostic)
        || summary["kind"] != "summary"
        || summary["frames"] != frames
        || summary["frame"] != frames
        || frames == 0
        || first >= last
        || summary["pts"] != last
        || summary["saveFailures"] != 0
        || summary["missingNative"] != 0
    {
        return Err("incomplete replay or inconsistent setup".into());
    }

    let mut bursts = Vec::<Burst>::new();
    let mut ids = BTreeSet::new();
    let (mut saved, mut observations) = (0usize, 0usize);
    let (mut frame, mut pts) = (0, first);
    let mut comparison = None;
    for line in lines {
        let row: Value = serde_json::from_str(line)?;
        let n = row["frame"].as_u64().ok_or("missing frame")?;
        let t = num(&row["pts"])?;
        if n == 0
            || n > frames
            || n < frame
            || t < pts
            || t > last
            || (frame != 0 && (n == frame) != (t == pts))
        {
            return Err("out-of-order frame or timestamp".into());
        }
        (frame, pts) = (n, t);
        match row["kind"].as_str() {
            Some("burst") => (),
            Some("progress" | "state" | "unlocked" | "review" | "gap") => continue,
            _ => return Err("unexpected row kind".into()),
        }
        let id = row["id"].as_str().ok_or("missing burst ID")?;
        let event = num(&row["event"])?;
        let live = &row["live"];
        let ab = row.get("candidateLaunch").is_some();
        if id.is_empty()
            || !ids.insert(id.to_owned())
            || row["index"] != bursts.len() + 1
            || !(first..=t).contains(&event)
            || live["event"] != event
            || bursts.last().is_some_and(|b| b.event > event)
            || row["hasNativeLead"] != true
            || row.get("launch").is_none()
            || comparison
                .replace(ab)
                .is_some_and(|previous| previous != ab)
            || (ab && row["candidate"]["event"] != event)
        {
            return Err(format!("invalid burst at frame {frame}").into());
        }
        saved += usize::from(row["saved"].as_bool().ok_or("missing save status")?);
        observations += live["observations"]
            .as_array()
            .ok_or("missing observations")?
            .len();
        let spin = row["spin"]["source"]
            .as_str()
            .ok_or("missing spin source")?;
        if !matches!(spin, "estimated" | "unavailable" | "optical") {
            return Err("unknown spin source".into());
        }
        let flight = &row["flight"];
        if !flight.is_null() {
            num(&flight["carryYards"])?;
            num(&flight["sideYards"])?;
            if row["launch"].is_null() {
                return Err("flight without launch".into());
            }
        }
        bursts.push(Burst {
            event,
            live: predictions(&row["launch"], &row["replay"])?,
            candidate: predictions(&row["candidateLaunch"], &Value::Null)?,
            flight: !flight.is_null(),
            spin: spin == "estimated",
            issue: live["issue"].as_str().map(str::to_owned),
        });
    }
    let comparison = comparison.unwrap_or(summary.get("candidateLaunches").is_some());
    if (!armed && !diagnostic && !bursts.is_empty())
        || summary["bursts"] != bursts.len()
        || summary["saved"] != saved
        || summary["observations"] != observations
        || summary["launches"] != bursts.iter().filter(|b| b.live[0].is_some()).count()
        || (comparison
            && summary["candidateLaunches"]
                != bursts.iter().filter(|b| b.candidate[0].is_some()).count())
    {
        return Err("summary disagrees with burst records".into());
    }
    let pose = json!({
        "alignment_failure": setup["productionAlignmentFailure"], "mount_changed": setup["metadata"]["mountChanged"],
        "per_frame_motion": setup["perFrameMotionAvailable"], "frames":frames, "first_pts":first, "last_pts":last,
        "diagnostic_pose_exception":diagnostic
    });
    Ok(Run {
        bursts,
        comparison,
        armed,
        diagnostic,
        pose,
        first,
        last,
    })
}

fn references(csv: &[u8]) -> Result<BTreeMap<u64, Metrics>> {
    let mut rows = csv::Reader::from_reader(csv);
    let headers = rows.headers()?.clone();
    let column = |name: &str| -> Result<usize> {
        let mut indexes = headers.iter().enumerate().filter(|(_, h)| *h == name);
        let (i, _) = indexes.next().ok_or_else(|| format!("missing {name}"))?;
        if indexes.next().is_some() {
            return Err(format!("duplicate {name}").into());
        }
        Ok(i)
    };
    let id = column("stroke")?;
    let columns = AXES
        .iter()
        .map(|k| column(&format!("{k}_trackman")))
        .collect::<Result<Vec<_>>>()?;
    let mut out = BTreeMap::new();
    for row in rows.records() {
        let row = row?;
        let mut values = [None; AXES.len()];
        for (i, &col) in columns.iter().enumerate() {
            if !row[col].is_empty() {
                let v = row[col].parse::<f64>()?;
                if !v.is_finite() {
                    return Err("non-finite reference".into());
                }
                values[i] = Some(v);
            }
        }
        if out.insert(row[id].parse()?, values).is_some() {
            return Err("duplicate reference".into());
        }
    }
    Ok(out)
}

// Sort all possible pairs using time only. Break exact ties by marker and
// burst order. Never promote another trigger because it produced a launch.
fn score(run: &Run, mut marks: Vec<Mark>, labels: &BTreeMap<u64, Metrics>) -> Result<Value> {
    marks.sort_by(|a, b| a.marker.total_cmp(&b.marker));
    if marks.is_empty()
        || marks.len() != labels.len()
        || marks
            .iter()
            .any(|m| !labels.contains_key(&m.id) || !(run.first..=run.last).contains(&m.marker))
        || marks.iter().map(|m| m.id).collect::<BTreeSet<_>>().len() != marks.len()
        || marks.windows(2).any(|m| m[0].marker == m[1].marker)
    {
        return Err("incomplete or invalid marker and reference inventory".into());
    }
    let bursts = &run.bursts;
    let mut edges = Vec::new();
    let mut near = vec![false; bursts.len()];
    for (i, m) in marks.iter().enumerate() {
        for (j, b) in bursts.iter().enumerate() {
            let dt = (m.marker - b.event).abs();
            if dt <= WINDOW + 1e-12 {
                near[j] = true;
                edges.push((dt, i, j));
            }
        }
    }
    edges.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut matched = vec![None; marks.len()];
    let mut used = vec![false; bursts.len()];
    for (_, i, j) in edges {
        if matched[i].is_none() && !used[j] {
            matched[i] = Some(j);
            used[j] = true;
        }
    }
    let hits = used.iter().filter(|&&b| b).count();
    let unmatched = near.iter().filter(|&&b| !b).count();
    let pairs: Vec<_> = marks
        .iter()
        .zip(&matched)
        .filter_map(|(m, j)| j.map(|index| (&bursts[index], labels[&m.id])))
        .collect();
    let report = |candidate: bool| {
        let metric = |b: &Burst| if candidate { b.candidate } else { b.live };
        let mut axes = BTreeMap::new();
        for (i, key) in AXES
            .iter()
            .take(if candidate { 3 } else { AXES.len() })
            .enumerate()
        {
            let errors: Vec<_> = pairs
                .iter()
                .filter_map(|(b, r)| Some(metric(b)[i]? - r[i]?))
                .collect();
            let n = errors.len();
            let mae = (n > 0).then(|| errors.iter().map(|e| e.abs()).sum::<f64>() / n as f64);
            let bias = (n > 0).then(|| errors.iter().sum::<f64>() / n as f64);
            axes.insert(key, json!({"labels":labels.values().filter(|r|r[i].is_some()).count(),
                "estimates":pairs.iter().filter(|(b,_)|metric(b)[i].is_some()).count(), "paired":n, "mae":mae, "bias":bias}));
        }
        let joint: Vec<_> = pairs
            .iter()
            .filter_map(|(b, r)| {
                let p = metric(b);
                let error = [
                    (p[0]? - r[0]?).abs(),
                    (p[1]? - r[1]?).abs(),
                    (p[2]? - r[2]?).abs(),
                ];
                Some(error[0] <= 3.0 && error[1] <= 1.5 && error[2] <= 1.5)
            })
            .collect();
        json!({"all_burst_launches":bursts.iter().filter(|b|metric(b)[0].is_some()).count(),
            "launches":pairs.iter().filter(|(b,_)|metric(b)[0].is_some()).count(),
            "joint_passes":joint.iter().filter(|&&yes|yes).count(), "joint_paired":joint.len(), "axes":axes})
    };
    let mut live = report(false);
    live["flights"] = json!(pairs.iter().filter(|(b, _)| b.flight).count());
    live["inferred_spin"] = json!(pairs.iter().filter(|(b, _)| b.spin).count());
    live["all_burst_flights"] = json!(bursts.iter().filter(|b| b.flight).count());
    live["all_burst_inferred_spin"] = json!(bursts.iter().filter(|b| b.spin).count());
    let assignments: Vec<_> = marks
        .iter()
        .zip(matched)
        .map(|(m, j)| {
            let b = j.map(|k| &bursts[k]);
            json!({"stroke":m.id, "burst":j.map(|k|k+1),
            "offset_ms":b.map(|b|(b.event-m.marker)*1000.0),
            "launch":b.map(|b|b.live[0].is_some()), "issue":b.and_then(|b|b.issue.as_deref()),
            "candidate_launch":b.filter(|_|run.comparison).map(|b|b.candidate[0].is_some())})
        })
        .collect();
    Ok(json!({
        "attempts":marks.len(), "pose":run.pose,
        "production":{"could_arm_at_fixed_pose":run.armed, "eligible_triggers":if run.armed {hits} else {0},
            "eligible_launches":if run.armed { live["launches"].as_u64().unwrap() } else {0}},
        "replay":{"conditional_on_pose_override":run.diagnostic,
          "triggers":{"total":bursts.len(), "matched":hits, "missed":marks.len()-hits,
            "duplicate":bursts.len()-hits-unmatched,"unmatched":unmatched},
          "live":live, "candidate":run.comparison.then(|| report(true)), "assignments":assignments}
    }))
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [run, marks, csv] = &args[..] else {
        return Err("usage: lead_replay_score live.jsonl markers.json references.csv".into());
    };
    let run = read_run(&fs::read_to_string(run)?)?;
    let markers: Markers = serde_json::from_slice(&fs::read(marks)?)?;
    let report = score(&run, markers.cases, &references(&fs::read(csv)?)?)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> [Value; 5] {
        let launch = json!({"mph":83.0,"elevation":11.5,"direction":-1.5});
        let burst = |n: usize, t: f64, read: bool| {
            json!({
                "kind":"burst","index":n,"id":n.to_string(),"frame":n*100,"pts":t+0.12,
                "event":t,"live":{"event":t,"observations":[]}, "hasNativeLead":true,
                "candidate":{"event":t},"candidateLaunch":launch,"launch":read.then_some(&launch),
                "spin":{"source": if read {"estimated"} else {"unavailable"}},
                "flight":read.then(||json!({"carryYards":30,"sideYards":-4})), "saved":true
            })
        };
        [
            json!({"kind":"setup","frame":0,"productionCouldArmAtFixedPose":false,
          "poseAcknowledgedInDiagnosticOnly":true,"metadata":{"continuous":{"timing":{"frames":500}}}}),
            burst(1, 0.94, true),
            burst(2, 1.01, false),
            burst(3, 1.4, true),
            json!({"kind":"summary","frame":500,"frames":500,"firstPTS":0,"lastPTS":2,"pts":2,
          "bursts":3,"launches":2,"candidateLaunches":3,"saved":3,"saveFailures":0,"observations":0,"missingNative":0}),
        ]
    }
    fn run(rows: &[Value]) -> Result<Run> {
        read_run(
            &rows
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    #[test]
    fn timing_precedes_all_readings_and_reference_values() {
        let data = run(&fixture()).unwrap();
        let refs = references(b"stroke,ball_mph_estimate,ball_mph_trackman,launch_deg_trackman,direction_deg_trackman,club_mph_trackman,attack_deg_trackman,path_deg_trackman,face_deg_trackman\n1,5,80,10,0,60,,,\n2,0,87,8,0,,,,\n").unwrap();
        let marks = vec![Mark { id: 1, marker: 1.0 }, Mark { id: 2, marker: 1.8 }];
        let result = score(&data, marks, &refs).unwrap();
        let r = &result["replay"];
        assert_eq!(
            r["triggers"],
            json!({"total":3,"matched":1,"missed":1,"duplicate":1,"unmatched":1})
        );
        assert_eq!(r["assignments"][0]["burst"], 2);
        assert_eq!(r["live"]["launches"], 0);
        assert_eq!(r["live"]["flights"], 0);
        assert_eq!(r["live"]["all_burst_inferred_spin"], 2);
        assert_eq!(r["candidate"]["joint_passes"], 1);
        assert_eq!(r["candidate"]["axes"]["ball_mph"]["labels"], 2);
        assert_eq!(r["candidate"]["axes"]["ball_mph"]["mae"], 3.0);
        assert_eq!(r["live"]["axes"]["ball_mph"]["mae"], Value::Null);
    }

    #[test]
    fn diagnostic_alignment_does_not_count_as_production() {
        let mut rows = fixture();
        for b in &mut rows[1..4] {
            let obj = b.as_object_mut().unwrap();
            obj.remove("candidate");
            obj.remove("candidateLaunch");
        }
        rows[4].as_object_mut().unwrap().remove("candidateLaunches");
        let data = run(&rows).unwrap();
        let marks = vec![Mark { id: 1, marker: 1.5 }];
        let result = score(&data, marks, &BTreeMap::from([(1, [None; 7])])).unwrap();
        assert_eq!(result["replay"]["live"]["flights"], 1);
        assert_eq!(result["replay"]["live"]["inferred_spin"], 1);
        assert!(result["replay"]["candidate"].is_null());
        assert_eq!(result["production"]["eligible_launches"], 0);
    }

    #[test]
    fn blocked_pose_without_an_override_preserves_misses() {
        let mut rows = fixture();
        rows[0]["poseAcknowledgedInDiagnosticOnly"] = json!(false);
        assert!(run(&rows).is_err());
        for field in ["bursts", "saved", "candidateLaunches", "launches"] {
            rows[4][field] = json!(0);
        }
        let [setup, _, _, _, summary] = rows;
        let data = run(&[setup, summary]).unwrap();
        let marks = vec![Mark { id: 1, marker: 1.5 }];
        let result = score(&data, marks, &BTreeMap::from([(1, [None; 7])])).unwrap();
        assert_eq!(result["replay"]["triggers"]["missed"], 1);
        assert_eq!(result["replay"]["conditional_on_pose_override"], false);
    }

    #[test]
    fn incomplete_runs_and_unknown_launch_keys_fail() {
        assert!(run(&fixture()[..4]).is_err());
        for (index, key, value) in [
            (4, "frames", json!(450)),
            (4, "bursts", json!(2)),
            (3, "event", json!(-1)),
            (1, "launch", json!({"speed":84})),
        ] {
            let mut rows = fixture();
            rows[index][key] = value;
            assert!(run(&rows).is_err());
        }
        assert!(score(
            &run(&fixture()).unwrap(),
            vec![Mark { id: 1, marker: 1.0 }],
            &BTreeMap::new()
        )
        .is_err());
    }
}
