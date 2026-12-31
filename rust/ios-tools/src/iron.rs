//! Evaluate frozen seven-iron reconstructions without substituting one
//! camera's missing reading for a different camera's observation.
use super::*;
use crate::random::Rng;
use std::collections::{BTreeMap, BTreeSet};
const METHODS: [&str; 6] = [
    "combined",
    "optics_only",
    "launch_only",
    "strike",
    "loft",
    "speed",
];

fn values(row: &Value) -> Result<Value> {
    let mut out = json!({});
    if row.is_null() || row.as_object().is_some_and(|o| o.is_empty()) {
        return Ok(out);
    }
    if !row["delivery"].is_object() {
        return Err("expected a delivery object".into());
    }
    for (name, key) in [
        ("clubSpeed", "club_mph"),
        ("dynamicLoft", "loft_deg"),
        ("path", "path_deg"),
        ("face", "face_deg"),
        ("attack", "attack_deg"),
        ("side", "lateral_mm"),
        ("height", "height_mm"),
        ("spin", "spin_rpm"),
        ("axis", "axis_deg"),
    ] {
        let value = if matches!(name, "spin" | "axis") {
            &row[name]
        } else {
            &row["delivery"][name]
        };
        if !value.is_null() {
            out[key] = value.clone();
        }
    }
    Ok(out)
}
fn quantile(sorted: &[f64], q: f64) -> f64 {
    let t = q * (sorted.len() - 1) as f64;
    let (a, b) = (sorted[t.floor() as usize], sorted[t.ceil() as usize]);
    a + (b - a) * t.fract()
}
fn changes(pairs: &[[f64; 2]]) -> Value {
    if pairs.is_empty() {
        return json!({"n":0});
    }
    let n = pairs.len();
    let gains: Vec<_> = pairs.iter().map(|p| p[0] - p[1]).collect();
    let median = [0, 1].map(|i| {
        let mut xs = pairs.iter().map(|p| p[i]).collect::<Vec<_>>();
        xs.sort_unstable_by(f64::total_cmp);
        quantile(&xs, 0.5)
    });
    let within = [0, 1].map(|i| pairs.iter().filter(|p| p[i] <= 500.).count());
    let mut out = json!({"n":n,"improved":gains.iter().filter(|x|**x>0.).count(),"mean_gain":gains.iter().sum::<f64>()/n as f64,"median_abs":median,"within500":within});
    if n >= 10 {
        // Resample whole pairs with the frozen test seed and 10,000 draws.
        let mut rng = Rng::new(21018);
        let mut means: Vec<f64> = (0..10_000)
            .map(|_| (0..n).map(|_| gains[rng.index(n)]).sum::<f64>() / n as f64)
            .collect();
        means.sort_unstable_by(f64::total_cmp);
        out["paired_interval_rpm"] = json!([quantile(&means, 0.025), quantile(&means, 0.975)]);
    }
    out
}
fn key(row: &Value) -> Result<(&str, &str)> {
    Ok((
        row["id"].as_str().ok_or("missing attempt ID")?,
        row["view"].as_str().ok_or("missing camera position")?,
    ))
}
fn compare(labels: &Value, predictions: &Value, method: &str) -> Result<Value> {
    let mut roster = json!({"schema":1,"dataset":"iron-replay","version":"1","mode":"replay","split":"dev","stage":"raw","rows":[]});
    let mut runs = [roster.clone(), roster.clone()];
    if method == "baseline" {
        return Err("choose a distinct candidate".into());
    }
    let keys = ["baseline", method];
    for (i, k) in keys.iter().enumerate() {
        runs[i]["run"] = json!(k);
    }
    let mut truth = BTreeMap::new();
    for row in labels.as_array().ok_or("expected labels")? {
        if truth.insert(key(row)?, row).is_some() {
            return Err("repeated attempt".into());
        }
    }
    let mut seen = BTreeSet::new();
    let mut errors = BTreeMap::<&str, Vec<[f64; 2]>>::new();
    for p in predictions.as_array().ok_or("expected predictions")? {
        let (event, view) = key(p)?;
        if !seen.insert((event, view)) {
            return Err("repeated prediction".into());
        }
        let reference = values(
            truth
                .get(&(event, view))
                .ok_or("mismatched attempt or view")?,
        )?;
        roster["rows"].as_array_mut().unwrap().push(json!({"event_id":event,"view":view,"kind":"strike","family_id":event,"club":"7i","ball":"regulation","reference":reference}));
        let mut pair = [None; 2];
        for (i, k) in keys.iter().enumerate() {
            let values = values(p.get(*k).ok_or("missing comparison method")?)?;
            let mut readings = json!({});
            for (name, value) in values.as_object().unwrap() {
                readings[name] = json!({"value":value,"source":"inferred"});
            }
            runs[i]["rows"].as_array_mut().unwrap().push(json!({"event_id":event,"view":view,"values":readings,"reason":"delivery study, launch not scored"}));
            if let (Some(x), Some(y)) =
                (values["spin_rpm"].as_f64(), reference["spin_rpm"].as_f64())
            {
                pair[i] = Some((x - y).abs());
            }
        }
        if let [Some(a), Some(b)] = pair {
            errors.entry(view).or_default().push([a, b]);
        }
    }
    if seen.len() != truth.len() {
        return Err("include every attempt".into());
    }
    let mut report = measurement::score(&roster, &runs[1], Some(&runs[0]), &[])?;
    for panel in report["panels"].as_array_mut().unwrap() {
        let view = panel["view"].as_str().unwrap();
        panel["spin_changes"] = changes(errors.get(view).map(Vec::as_slice).unwrap_or_default());
    }
    Ok(report)
}
pub fn command(labels: &Path, results: &Path, out: &Path) -> Result<()> {
    let labels = data::load(labels)?;
    let predictions = data::load(results)?;
    let mut output = json!({});
    for method in METHODS {
        output[method] = compare(&labels, &predictions, method)?;
    }
    data::write_new(out, &output)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn attempts_are_kept_and_all_outputs_are_inferred() -> Result<()> {
        let labels = json!([{"id":"1","view":"trail","delivery":{},"spin":4000,"axis":1},{"id":"2","view":"trail","delivery":{},"spin":4000,"axis":1}]);
        let baseline = json!({"delivery":{},"spin":3550,"axis":1});
        let rows = json!([{"id":"1","view":"trail","baseline":baseline,"combined":{"delivery":{},"spin":4050,"axis":1}},{"id":"2","view":"trail","baseline":baseline,"combined":null}]);
        let r = compare(&labels, &rows, "combined")?;
        let panel = &r["panels"][0];
        assert_eq!(panel["spin_changes"]["n"], 1);
        assert_eq!(panel["spin_changes"]["mean_gain"], 400.);
        let gate = &panel["joint"]["spin"];
        assert_eq!(gate["passed"], 1);
        assert_eq!(gate["supported_passed"], 0);
        assert_eq!(gate["no_read"], 1);
        for p in [json!([rows[0]]), json!([rows[0], rows[1], rows[0]])] {
            assert!(compare(&labels, &p, "combined").is_err());
        }
        Ok(())
    }
    #[test]
    fn bootstrap_intervals_keep_whole_pairs() {
        let pairs: Vec<_> = (0..16).map(|i| [100. + i as f64, i as f64]).collect();
        let summary = changes(&pairs);
        assert_eq!(summary["paired_interval_rpm"], json!([100., 100.]));
        assert_eq!(summary["improved"], 16);
        assert!(changes(&pairs[..9]).get("paired_interval_rpm").is_none());
    }

    #[test]
    fn paired_iron_reports_match_both_saved_cohorts() -> Result<()> {
        let Some(root) = std::env::var_os("LEAD_IRON_REPLAY") else {
            return Ok(());
        };
        let root = Path::new(&root);
        let labels = data::load(&root.join("labels.json"))?;
        fn same(a: &Value, b: &Value) -> bool {
            match (a, b) {
                (Value::Number(x), Value::Number(y)) => {
                    (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9
                }
                (Value::Array(x), Value::Array(y)) => {
                    x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
                }
                (Value::Object(x), Value::Object(y)) => {
                    x.len() == y.len()
                        && x.iter().all(|(k, v)| y.get(k).is_some_and(|q| same(v, q)))
                }
                _ => a == b,
            }
        }
        for name in [".", "second"] {
            let cohort = root.join(name);
            let predictions = data::load(&cohort.join("outputs.json"))?;
            assert_eq!(predictions.as_array().unwrap().len(), 26);
            let reference = data::load(&cohort.join("comparison.json"))?;
            for method in METHODS {
                assert!(
                    same(&compare(&labels, &predictions, method)?, &reference[method]),
                    "changed seven-iron measurement report {name} {method}"
                );
            }
        }
        Ok(())
    }
}
