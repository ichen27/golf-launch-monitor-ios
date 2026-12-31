//! Fit each source movement to the same skeleton. Keep all people who
//! share a film in one split, even when the film links solo recordings.
use super::*;
use pose::{Observation, Record};
use std::collections::{BTreeMap, BTreeSet};
mod fit;
pub use fit::fit;
const INDEX: &[&str] = &[
    "id",
    "golfer",
    "club",
    "view",
    "handedness",
    "manual_review",
    "speed",
    "timing",
    "top_key",
    "impact_key",
    "flags",
    "clearance",
    "source_family",
    "replay_group",
    "estimator",
    "source_file",
    "source_start",
    "source_end",
    "notes",
    "max_clearance_shift_m",
    "sample_count",
    "observed",
    "coverage",
    "longest_missed_run",
    "hand_visibility",
    "foot_visibility",
    "wrist_span_raw_m",
    "hand_rise_m",
    "frames",
    "joints",
    "fps",
    "duration_s",
    "max_bone_error_m",
    "wrist_rmse_m",
    "ankle_rmse_m",
    "wrist_pair_error_m",
    "wrist_travel_m",
    "root_travel_m",
    "max_joint_step_deg",
    "split_group",
    "first_review",
];
const ROSTER: &[&str] = &[
    "golfer",
    "first_clip",
    "clips",
    "flags",
    "manual_review",
    "view",
    "club",
    "speed",
    "split_group",
    "clearance",
];
fn quality(row: &Record, v: &Value) -> Result<String> {
    let mut flags = vec![];
    for (bad, label) in [
        (!row.frame_map.is_empty(), "reconstructed_sequence"),
        (
            row.top.is_none() || row.impact.is_none(),
            "partial_or_rehearsal",
        ),
        (
            number(&v["coverage"])? < 0.95 || index(&v["longest_missed_run"])? > 2,
            "tracking_gaps",
        ),
        (
            number(&v["hand_visibility"])? < 0.5 || number(&v["foot_visibility"])? < 0.5,
            "occluded",
        ),
        (
            number(&v["max_clearance_shift_m"])? > 0.25,
            "large_depth_correction",
        ),
        (number(&v["hand_rise_m"])? < 0.38, "low_excursion"),
        (number(&v["wrist_rmse_m"])? > 0.08, "arm_fit"),
        (number(&v["max_joint_step_deg"])? > 100., "rotation_jump"),
    ] {
        if bad {
            flags.push(label);
        }
    }
    Ok(if flags.is_empty() {
        "none".into()
    } else {
        flags.join("|")
    })
}
fn map_event(row: &Record, f: Option<usize>) -> Result<Value> {
    let Some(t) = f else { return Ok(json!("")) };
    if row.frame_map.is_empty() {
        return Ok(json!(t - row.start));
    }
    Ok(json!(row
        .frame_map
        .binary_search(&t)
        .map_err(|_| "event missing from map")?))
}
fn process(row: &Record, obs: &Path, to: Option<&Path>) -> Result<Value> {
    let mut reader = crate::npz::Reader::open(&obs.join(format!("{}.npz", row.id)))?;
    row.check(&mut reader)?;
    let frames = row.frames();
    let raw = pose::observations(&mut reader, frames.len())?;
    let (keys, length, fps, clock): (Vec<_>, _, _, _) = if row.frame_map.is_empty() {
        (
            frames.iter().map(|v| *v - row.start).collect(),
            row.end - row.start + 1,
            row.fps,
            "encoded_playback",
        )
    } else {
        (
            (0..frames.len()).collect(),
            frames.len(),
            12.,
            "ordered_poses",
        )
    };
    let (p, stats) = fit(&raw, &keys, length)?;
    let stem = to.map(|dir| dir.join("motions").join(&row.id));
    let meta = output::evaluate(&p, fps, stem.as_deref())?;
    let mut v = row.fields.clone();
    for d in [stats, meta] {
        v.as_object_mut()
            .unwrap()
            .extend(d.as_object().unwrap().clone());
    }
    v["flags"] = json!(quality(row, &v)?);
    v["top_key"] = map_event(row, row.top)?;
    v["impact_key"] = map_event(row, row.impact)?;
    v["timing"] = json!(clock);
    Ok(v)
}
pub fn clip(row: &Record, obs: &Path, to: &Path) -> Result<Value> {
    process(row, obs, Some(to))
}
fn preference(a: &Value, b: &Value) -> std::cmp::Ordering {
    let rank = |v: &Value| {
        let bad = v["flags"] != "none";
        let flag = v["flags"].as_str().unwrap_or("");
        [
            bad || v["manual_review"] != "",
            bad,
            v["impact_key"] == "" || v["top_key"] == "",
            flag.contains("rotation_jump"),
            v["timing"] != "encoded_playback",
            v["speed"] != "Real-time",
            !v["id"].as_str().unwrap_or("").starts_with('H'),
        ]
    };
    rank(a)
        .cmp(&rank(b))
        .then_with(|| {
            b["coverage"]
                .as_f64()
                .partial_cmp(&a["coverage"].as_f64())
                .unwrap()
        })
        .then_with(|| {
            b["hand_visibility"]
                .as_f64()
                .partial_cmp(&a["hand_visibility"].as_f64())
                .unwrap()
        })
        .then_with(|| a["id"].as_str().cmp(&b["id"].as_str()))
}
pub fn roster(results: &mut [Value]) -> Result<Vec<Value>> {
    let mut groups = BTreeMap::<String, Vec<usize>>::new();
    let mut sources = BTreeMap::<&str, BTreeSet<&str>>::new();
    for (i, v) in results.iter().enumerate() {
        let name = text(&v["golfer"])?;
        groups.entry(name.to_owned()).or_default().push(i);
        if let Some(s) = v["source_family"].as_str().filter(|v| !v.is_empty()) {
            sources.entry(s).or_default().insert(name);
        }
    }
    let mut components: BTreeMap<_, _> = groups
        .keys()
        .map(|name| (name.as_str(), name.as_str()))
        .collect();
    for names in sources.into_values() {
        let linked: BTreeSet<_> = names.iter().map(|s| components[s]).collect();
        let leader = *linked.first().ok_or("empty group")?;
        for key in components.values_mut() {
            if linked.contains(key) {
                *key = leader;
            }
        }
    }
    let mut choices = vec![];
    for (name, ids) in &groups {
        let best = *ids
            .iter()
            .min_by(|&&a, &&b| preference(&results[a], &results[b]))
            .ok_or("empty roster")?;
        for &i in ids {
            results[i]["split_group"] = json!(components[name.as_str()]);
            results[i]["first_review"] = json!(i == best);
        }
        let mut selected = json!({"first_clip":results[best]["id"],"clips":ids.len()});
        for &key in ROSTER {
            if selected.get(key).is_none() {
                selected[key] = results[best][key].clone();
            }
        }
        choices.push(selected);
    }
    Ok(choices)
}

fn load(source: &Path, labels: &Path) -> Result<Vec<Record>> {
    let mut rows = vec![];
    for (kind, file) in [
        ("golfdb", "golfdb.csv"),
        ("hd", "hd.csv"),
        ("comparison", "comparisons.csv"),
    ] {
        rows.extend(pose::records(source, kind, Some(&labels.join(file)))?);
    }
    if rows.is_empty() {
        return Err("empty swing archive".into());
    }
    Ok(rows)
}
pub fn build(source: &Path, labels: &Path, obs: &Path, dest: &Path) -> Result<usize> {
    let entries = load(source, labels)?;
    fs::create_dir_all(dest).map_err(error)?;
    let mut rows: Vec<_> = entries
        .iter()
        .map(|r| clip(r, obs, dest).map_err(|e| format!("{}: {e}", r.id)))
        .collect::<Result<_>>()?;
    let choices = roster(&mut rows)?;
    for row in &mut rows {
        row["first_review"] = json!(if row["first_review"] == true {
            "True"
        } else {
            "False"
        });
    }
    write_csv(&dest.join("index.csv"), &rows, INDEX)?;
    write_csv(&dest.join("roster.csv"), &choices, ROSTER)?;
    Ok(rows.len())
}
pub fn run(args: &[String]) -> Result<()> {
    let [source, labels, obs, dest] = args else {
        return Err("video-swing-library SOURCE LABELS OBSERVATIONS DESTINATION".into());
    };
    println!(
        "{}",
        build(
            Path::new(source),
            Path::new(labels),
            Path::new(obs),
            Path::new(dest)
        )?
    );
    Ok(())
}

#[cfg(test)]
mod tests;
