//! Benchmark the frozen calibration passes after inference. The original
//! report is the authority for pairing, flags, and partial reference fields.
use lead::score::Metric;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io::Write, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const REPORT: &str = "2fd21d919c9905d0b3b8ceaf3c879887500040d98e5e4e6eac12a06ba6a6978a";
const FIELDS: [&str; 12] = [
    "ball_speed_mph",
    "launch_deg",
    "direction_deg",
    "club_mph",
    "attack_deg",
    "path_deg",
    "face_deg",
    "loft_deg",
    "toe_mm",
    "high_mm",
    "spin_rpm",
    "axis_deg",
];
const TOL: [f64; 3] = [3., 1.5, 1.5];
fn load(path: &Path, pin: &str) -> Result<Value> {
    let bytes = fs::read(path)?;
    if format!("{:x}", Sha256::digest(&bytes)) != pin {
        return Err(format!("checksum mismatch at {}", path.display()).into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}
fn estimate(p: &Value, i: usize) -> Option<f64> {
    match i {
        0..=2 => &p["launch"][i],
        3..=9 => &p["club"][i - 3],
        _ => &p["spin"][i - 10],
    }
    .as_f64()
}
fn nearest(x: f64, t: f64, i: usize) -> f64 {
    if matches!(i, 1 | 2 | 4..=7 | 11) {
        t + (x - t + 180.).rem_euclid(360.) - 180.
    } else {
        x
    }
}
fn summary(ids: &[&str], refshots: &Value, base: &Value, shots: &Value) -> Value {
    let mut result = json!({"attempts":ids.len()});
    let mut passes = 0;
    for (i, field) in FIELDS.iter().enumerate() {
        let mut all = Metric::default();
        let mut before = Metric::default();
        let mut after = Metric::default();
        let mut improved = 0;
        let mut above = 0;
        for &id in ids {
            let target = refshots[id]["reference"][field].as_f64();
            let a = estimate(&base[id]["auto"], i);
            let b = estimate(&shots[id]["auto"], i);
            let wrap = |v: f64| target.map_or(v, |t| nearest(v, t, i));
            all.add(b.map(wrap), target);
            if let (Some(old), Some(new), Some(t)) = (a, b, target) {
                before.add(Some(wrap(old)), target);
                after.add(Some(wrap(new)), target);
                improved += usize::from((wrap(old) - t).abs() > (wrap(new) - t).abs());
            }
            if let (Some(v), Some(t)) = (b, target) {
                above += usize::from(wrap(v) > t)
            }
        }
        let tol = TOL.get(i).copied();
        result[field] = all.report(tol);
        result[field]["above"] = json!(above);
        result[field]["shared"] =
            json!({"before":before.report(tol),"after":after.report(tol),"improved":improved});
    }
    for &id in ids {
        if TOL.iter().enumerate().all(|(i, &tol)| {
            estimate(&shots[id]["auto"], i)
                .zip(refshots[id]["reference"][FIELDS[i]].as_f64())
                .is_some_and(|(v, t)| (nearest(v, t, i) - t).abs() <= tol)
        }) {
            passes += 1
        }
    }
    result["joint"] = json!(passes);
    result
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [locked, report, out] = args.as_slice() else {
        return Err("expected LOCKED REPORT NEW_OUTPUT".into());
    };
    let locked = Path::new(locked);
    let out = Path::new(out);
    let truth = load(report.as_ref(), REPORT)?;
    let refs = &truth["shots"];
    let mut panels = BTreeMap::new();
    for (file, pin) in [
        (
            "optical-receipt",
            "feea152791a09068c347dd5ce28e6c7fae8dcde3d5e1ab53e4ff74481a2b2dfd",
        ),
        (
            "assisted",
            "1f2728237fb1883a809a95f8a5c9d9a2bdf1a120c3038a3747d028a9b12231f9",
        ),
        (
            "transfer-receipt",
            "6fc8f47cbc0c812b488e63552f832210cc7ce89aba0054548931c74fa6fa3f0b",
        ),
    ] {
        let manifest = load(&locked.join(format!("{file}.json")), pin)?;
        for (name, digest) in manifest["files"].as_object().ok_or("invalid manifest")? {
            let predictions = load(
                &locked.join(format!("{name}.json")),
                digest.as_str().ok_or("missing digest")?,
            )?;
            panels.insert(name.clone(), predictions["shots"].clone());
        }
    }
    let base = &panels["Frozen"];
    for (id, r) in refs.as_object().ok_or("missing references")? {
        for index in [0, 1, 2, 3, 10] {
            if estimate(&base[id]["auto"], index)
                != r["auto"]["new"]["estimate"][FIELDS[index]].as_f64()
            {
                return Err(format!("baseline mismatch {id} {}", FIELDS[index]).into());
            }
        }
    }
    let mut results = json!({});
    let mut rows=String::from("shot,club_selected,flagged,panel,trackman_mph,predicted_mph,error_mph,trackman_launch_deg,predicted_launch_deg,trackman_direction_deg,predicted_direction_deg,trackman_club_mph,predicted_club_mph,trackman_spin_rpm,predicted_spin_rpm\n");
    for (name, shots) in &panels {
        let ids = shots
            .as_object()
            .ok_or("missing shots")?
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let mut groups: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for &id in &ids {
            let r = &refs[id];
            let p = &shots[id]["auto"];
            let flagged = !r["flags"].as_array().ok_or("missing flags")?.is_empty();
            let club = r["club_selected"].as_str().ok_or("missing club")?;
            groups
                .entry(format!("take_{}", &id[..1]))
                .or_default()
                .push(id);
            groups
                .entry(format!("selected_{club}"))
                .or_default()
                .push(id);
            if !flagged {
                groups.entry("unflagged".into()).or_default().push(id)
            }
            if name == "Transfer" && !id.starts_with('A') {
                groups.entry("other_takes".into()).or_default().push(id)
            }
            let mut values = vec![
                id.to_owned(),
                club.to_owned(),
                flagged.to_string(),
                name.to_owned(),
            ];
            for i in [0, 1, 2, 3, 10] {
                let t = r["reference"][FIELDS[i]].as_f64();
                let v = estimate(p, i);
                let fmt = |x: Option<f64>| x.map_or(String::new(), |x| format!("{x:.6}"));
                values.extend([fmt(t), fmt(v)]);
                if i == 0 {
                    values.push(fmt(v.zip(t).map(|(a, b)| a - b)))
                }
            }
            rows.push_str(&values.join(","));
            rows.push('\n');
        }
        groups.insert("all".into(), ids);
        for (group, subset) in groups {
            let row = &mut results[name][&group];
            *row = summary(&subset, refs, base, shots);
            if (name.ends_with("Later") || name == "Transfer")
                && (group == "all" || group == "other_takes")
            {
                row["optical_control"] = summary(&subset, refs, base, &panels["Streak"]);
            }
        }
    }
    fs::create_dir(out)?;
    fs::write(out.join("swings.csv"), rows)?;
    fs::File::create_new(out.join("comparison.json"))?.write_all(&serde_json::to_vec(&results)?)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_matches_never_count_as_zero_error() {
        let refs = json!({"a":{"reference":{"ball_speed_mph":90.,"direction_deg":179.,"launch_deg":12.,"club_mph":71.}},"b":{"reference":{"ball_speed_mph":95.}}});
        let base = json!({"a":{"auto":{"launch":[101.,8.,174.]}}});
        let next = json!({"a":{"auto":{"launch":[93.,13.5,-180.],"club":[71.]}}});
        let s = summary(&["a", "b"], &refs, &base, &next);
        assert_eq!(s["ball_speed_mph"]["labels"], 2);
        assert_eq!(s["ball_speed_mph"]["n"], 1);
        assert_eq!(s["ball_speed_mph"]["mae"], 3.);
        assert_eq!(s["club_mph"]["n"], 1);
        assert_eq!(s["club_mph"]["shared"]["after"]["n"], 0);
        assert!(s["spin_rpm"]["mae"].is_null());
        assert_eq!(s["joint"], 1);
    }
}
