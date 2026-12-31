//! Reuse detections across calibration variants while leaving the measured
//! trajectory untouched. Only the dimmer arm runs the detector a second time.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

fn scaled(lens: &Lens, ratio: f64) -> Result<Lens> {
    let c = &lens.camera;
    let mut out = Lens::new(c.eye * ratio, lens.aim * ratio, c.focal, lens.k1, c.readout)?;
    (out.camera.width, out.camera.height) = (c.width, c.height);
    Ok(out)
}
fn score_shot(net: &BallNet, file: &Path, stress: bool) -> Result<Value> {
    let Video {
        mut frames,
        info,
        w,
        h,
        truth,
    } = Video::read(file)?;
    let mut lens = Lens::parse(&info["camera"])?;
    let points = net.detect(&frames, w, h, None)?;
    let (track, estimate) = track::measure(&lens, &points, true, 5.)?;
    let shift = scaled(&lens, if stress { 0.98 } else { 1.02 })?;
    let scaled = track::measure(&shift, &points, true, 5.)?.1;
    if stress {
        lens.camera.readout = 0.;
        let raw = track::measure(&lens, &points, true, 5.)?.1;
        for pixel in frames.iter_mut().flatten() {
            *pixel = ((*pixel as f64) * 0.8).round_ties_even() as u8;
        }
        let dark = net.detect(&frames, w, h, None)?;
        let dimmed = track::measure(&Lens::parse(&info["camera"])?, &dark, true, 5.)?.1;
        return Ok(
            json!({"cm":info["cm"],"angle":info["angle"],"miss":miss(&info)?,"actual":reference(&info)?,
            "reference":estimate,"minus_2_percent":scaled,"no_row_correction":raw,"dimmer_rgb":dimmed}),
        );
    }
    let [v, a, d] = reference(&info)?;
    let actual = [v, a, d, -offset(&info)?];
    let whiff = miss(&info)?;
    let mut visible = 0;
    let mut correct = 0;
    for (i, &[x, y, _, shown, t]) in truth.iter().enumerate() {
        if whiff || shown < 0.72 || t <= 0. {
            continue;
        }
        visible += 1;
        if track
            .iter()
            .any(|&[k, u, v, _]| k == i as f64 && (u - x).hypot(v - y) <= 3.)
        {
            correct += 1;
        }
    }
    let error = estimate.map(|e| std::array::from_fn::<_, 4, _>(|i| (actual[i] - e[i]).abs()));
    let clip = file
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid placement name")?;
    Ok(
        json!({"clip":clip,"actual":actual,"estimate":estimate,"base":estimate,"scaled":scaled,"error":error,
        "visible":visible,"correct":correct,"tracks":track,"cm":info["cm"],"angle":info["angle"],"seed":info["seed"],
        "miss":whiff,"inside":info["inside"],"club":info["club"]}),
    )
}

pub fn passed(row: &Value, key: &str) -> Result<bool> {
    if miss(row)? || row[key].is_null() {
        return Ok(false);
    }
    for (i, limit) in [3., 1.5, 1.5].into_iter().enumerate() {
        let y = row["actual"][i].as_f64().ok_or("missing launch")?;
        let p = row[key][i].as_f64().ok_or("missing prediction")?;
        if (y - p).abs() > limit {
            return Ok(false);
        }
    }
    Ok(true)
}
type Groups<'a> = BTreeMap<(u64, u64), Vec<&'a Value>>;
fn groups(rows: &[Value]) -> Result<Groups<'_>> {
    if rows.is_empty() {
        return Err("no placement clips".into());
    }
    let mut grouped = Groups::new();
    for row in rows {
        let cm = row["cm"].as_u64().ok_or("missing camera height")?;
        let angle = row["angle"].as_u64().ok_or("missing camera angle")?;
        grouped.entry((cm, angle)).or_default().push(row);
    }
    Ok(grouped)
}
type Signature = (u64, [f64; 4], bool, bool);
fn signatures(rows: &[&Value]) -> Result<Vec<Signature>> {
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    for r in rows {
        let seed = r["seed"].as_u64().ok_or("missing seed")?;
        if !seen.insert(seed) {
            return Err("duplicate swing".into());
        }
        let actual = serde_json::from_value(r["actual"].clone())?;
        result.push((seed, actual, inside(r)?, miss(r)?));
    }
    result.sort_unstable_by_key(|t| t.0);
    Ok(result)
}
fn count(rows: &[&Value], key: &str) -> Result<usize> {
    rows.iter()
        .try_fold(0, |n, r| Ok(n + usize::from(passed(r, key)?)))
}
pub fn aggregate(rows: &[Value]) -> Result<Vec<Value>> {
    let mut result = Vec::new();
    let groups = groups(rows)?;
    let canonical = signatures(groups.first_key_value().unwrap().1)?;
    for ((cm, angle), group) in groups {
        if signatures(&group)? != canonical {
            return Err("unmatched swings".into());
        }
        let mut entry = json!({"cm":cm,"angle":angle});
        for (key, mode) in [
            ("all", None),
            ("indoor", Some(true)),
            ("outdoor", Some(false)),
        ] {
            let subset: Vec<_> = group
                .iter()
                .copied()
                .filter(|r| mode.is_none_or(|v| r["inside"] == v))
                .collect();
            let mut stats = super::super::score::rear_stats(&subset)?;
            stats
                .as_object_mut()
                .ok_or("missing summary")?
                .remove("base_median_abs");
            stats["scaled_pass"] = json!(count(&subset, "scaled")?);
            entry[key] = stats;
        }
        result.push(entry);
    }
    Ok(result)
}
fn sensitivity(rows: &[Value]) -> Result<Vec<Value>> {
    let mut results = Vec::new();
    for ((cm, angle), group) in groups(rows)? {
        let mut stats =
            json!({"cm":cm,"angle":angle,"hits":group.iter().filter(|r|r["miss"]==false).count()});
        for key in [
            "reference",
            "minus_2_percent",
            "no_row_correction",
            "dimmer_rgb",
        ] {
            stats[key] = json!(count(&group, key)?);
        }
        results.push(stats);
    }
    Ok(results)
}
fn evaluate(folder: &Path, weights: &Path, stress: bool) -> Result<Vec<Value>> {
    let net = BallNet::load(weights, Device::Cpu)?;
    super::super::score::clips(folder, ".npz")?
        .iter()
        .map(|path| score_shot(&net, path, stress))
        .collect()
}
pub fn compare(folder: &Path, weights: &Path, out: &Path) -> Result<()> {
    let rows = evaluate(folder, weights, false)?;
    let stats = aggregate(&rows)?;
    fs::write(out, serde_json::to_vec(&rows)?)?;
    fs::write(
        out.with_extension("summary.json"),
        serde_json::to_vec_pretty(&stats)?,
    )?;
    Ok(())
}
pub fn stress(folder: &Path, weights: &Path, out: &Path) -> Result<()> {
    let stats = sensitivity(&evaluate(folder, weights, true)?)?;
    fs::write(out, serde_json::to_vec_pretty(&stats)?)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identical_swings_required_and_missed_flights_count() -> Result<()> {
        let row = json!({"cm":5,"angle":0,"miss":false,"inside":true,"actual":[110,12,3,5],"seed":1,"estimate":null,
            "error":null,"base":null,"scaled":null,"visible":4,"correct":0});
        let mut other = row.clone();
        other["angle"] = json!(30);
        assert_eq!(
            aggregate(&[row.clone(), other.clone()])?[0]["all"]["within_all"],
            0
        );
        other["seed"] = json!(2);
        assert!(aggregate(&[row.clone(), other])
            .unwrap_err()
            .to_string()
            .contains("unmatched"));
        assert!(aggregate(&[row.clone(), row])
            .unwrap_err()
            .to_string()
            .contains("duplicate"));
        Ok(())
    }
    #[test]
    fn stress_keeps_hits_and_applies_tolerances() -> Result<()> {
        let mut row = json!({"cm":10,"angle":0,"miss":false,"actual":[110,12,3],"reference":[107,10.5,4.5,6],
            "minus_2_percent":null,"no_row_correction":[107,10.4,4,6],"dimmer_rgb":[109,12,3,6]});
        let mut control = row.clone();
        control["miss"] = json!(true);
        let rows = [row.clone(), control];
        assert_eq!(
            sensitivity(&rows)?,
            [
                json!({"cm":10,"angle":0,"hits":1,"reference":1,"minus_2_percent":0,"no_row_correction":0,"dimmer_rgb":1})
            ]
        );
        row["dimmer_rgb"] = json!([1, 2]);
        row["actual"] = json!([1, 2, 3]);
        assert!(passed(&row, "dimmer_rgb").is_err());
        Ok(())
    }
    fn comparable(actual: &Value, expected: &Value) {
        match expected {
            Value::Number(n) if n.is_f64() => assert!(
                (actual.as_f64().unwrap() - n.as_f64().unwrap()).abs() < 1e-12,
                "{actual} vs {expected}"
            ),
            Value::Object(m) => {
                assert_eq!(actual.as_object().unwrap().len(), m.len());
                for (key, v) in m {
                    comparable(&actual[key], v);
                }
            }
            Value::Array(v) => {
                assert_eq!(actual.as_array().unwrap().len(), v.len());
                for (i, x) in v.iter().enumerate() {
                    comparable(&actual[i], x);
                }
            }
            _ => assert_eq!(actual, expected),
        }
    }
    #[test]
    fn published_grid_and_confirmation() -> Result<()> {
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        for split in ["grid", "confirm"] {
            let rows: Vec<Value> = serde_json::from_slice(&fs::read(
                examples.join(format!("analytics/trials/placement-{split}.json")),
            )?)?;
            let expected: Value = serde_json::from_slice(&fs::read(
                examples.join(format!("placement/{split}.summary.json")),
            )?)?;
            comparable(&json!(aggregate(&rows)?), &expected);
        }
        Ok(())
    }
}
