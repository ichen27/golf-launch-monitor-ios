//! Read-only evaluation of the 550-attempt camera archive. Load the
//! reference side only after all predictions for all views are frozen.
use super::*;
use crate::paired::{club_source, readings, reference, COLUMNS, POSITIONS};
use std::collections::{BTreeMap, BTreeSet};

const N: usize = 550;
const KEYS: [&str; 12] = [
    "mph",
    "elevation_deg",
    "direction_deg",
    "club_mph",
    "loft_deg",
    "path_deg",
    "face_deg",
    "attack_deg",
    "toe_mm",
    "height_mm",
    "spin_rpm",
    "axis_deg",
];
const STATUSES: [&str; 5] = ["pass", "outside", "no read", "quiet", "false launch"];
const META: [&str; 14] = [
    "case",
    "family",
    "view",
    "club",
    "shape",
    "scene",
    "exposure_ms",
    "scan_ms",
    "status",
    "points",
    "reason",
    "club_error",
    "projected_face_deg",
    "edge_mm",
];
type Spins = BTreeMap<String, Vec<Option<[f64; 2]>>>;
struct Observation {
    view: usize,
    raw: Value,
    values: [Value; 12],
}
fn classify(shot: Option<[f64; 3]>, values: &[Value; 12]) -> &'static str {
    let [a, b, c] = [0, 1, 2].map(|i| values[i].as_f64());
    match (shot, a, b, c) {
        (None, Some(_), Some(_), Some(_)) => "false launch",
        (None, ..) => "quiet",
        (Some(reference), Some(a), Some(b), Some(c)) => {
            if reference
                .into_iter()
                .zip([a, b, c])
                .zip([3., 1.5, 1.5])
                .all(|((x, y), lim)| (x - y).abs() <= lim)
            {
                "pass"
            } else {
                "outside"
            }
        }
        (Some(_), ..) => "no read",
    }
}
fn delta(k: &str, a: &Value, b: &Value) -> Option<f64> {
    let diff = a.as_f64()? - b.as_f64()?;
    Some(if k == "axis_deg" {
        (diff + 180.).rem_euclid(360.) - 180.
    } else {
        diff
    })
}
fn evidence(obs: &Observation, club: usize) -> Result<Case> {
    let (raw, view) = (&obs.raw, obs.view);
    let mut values =
        [0, 1, 2, 3, 5, 7, 6, 4, 8, 9].map(|i| obs.values[i].as_f64().unwrap_or(f64::NAN));
    let mut sigma = [f64::NAN; 10];
    let mut source = ["tracked"; 10];
    match POSITIONS[view] {
        "Lead" => {
            for (i, k) in [(6, "face_deg"), (8, "lateral_mm")] {
                values[i] = raw[k].as_f64().unwrap_or(f64::NAN);
                source[i] = "projected";
            }
        }
        "Behind" => {
            source.fill("estimated");
            if !raw["station"].as_array().is_some_and(|st| {
                st.len() == 128
                    && st[39].as_f64() == Some(0.)
                    && st[56..]
                        .iter()
                        .step_by(10)
                        .any(|x| x.as_f64().is_some_and(|v| v > 0.))
            }) {
                source[3..].fill("inferred");
            }
        }
        _ => {
            source[3..].fill("estimated");
            values[4..].fill(f64::NAN);
            if club_source("Trail", raw)? == "image" {
                sigma[3] = raw["club"]["speedError"].as_f64().unwrap();
            } else {
                values[3] = f64::NAN;
            }
        }
    }
    for (s, x) in source.iter_mut().zip(values) {
        if !x.is_finite() {
            *s = "missing";
        }
    }
    let mut case = Case {
        view,
        club,
        values,
        sigma,
        source,
        weights: [f64::NAN; 10],
        quality: None,
    };
    case.weights = case.confidence();
    Ok(case)
}
fn club(label: &str) -> usize {
    let simplify = |s: &str| {
        s.to_ascii_lowercase()
            .trim()
            .replace(' ', "")
            .replace("wood", "w")
            .replace("iron", "i")
            .replace("pitchingwedge", "pw")
            .replace("gapwedge", "gw")
            .replace("sandwedge", "sw")
            .replace("lobwedge", "lw")
    };
    let key = simplify(label);
    CLUBS
        .iter()
        .position(|x| simplify(x) == key)
        .unwrap_or(CLUBS.len())
}
fn freeze(render: &Path, results: &Path, models: &[&Path]) -> Result<(Vec<Observation>, Spins)> {
    let mut observations = Vec::with_capacity(N * 3);
    let mut cases = Vec::new();
    let mut camera = Vec::new();
    for i in 0..N {
        for (view, name) in POSITIONS.iter().enumerate() {
            let raw = data::load(&results.join(format!("{i:03}-{name}.json")))?;
            if raw.get("id").is_some_and(|x| x != &format!("{i:03}")) {
                return Err("wrong paired result ID".into());
            }
            let values = readings(name, &raw)?;
            let obs = Observation { view, raw, values };
            if !models.is_empty() {
                let meta = data::load(&render.join(format!("data/{i:03}/{name}.json")))?;
                let idx = club(meta["club"].as_str().ok_or("missing selected club")?);
                cases.push(evidence(&obs, idx)?);
                camera.push(
                    obs.values[10]
                        .as_f64()
                        .zip(obs.values[11].as_f64())
                        .map(|(x, y)| [x, y]),
                );
            }
            observations.push(obs);
        }
    }
    let mut spins = Spins::new();
    if !models.is_empty() {
        spins.insert("camera".to_string(), camera);
        let tools = swift::Tools::compile(&["SharedContact"])?;
        for path in models {
            let model = data::load(path)?;
            schema::shared(&model)?;
            let net: Net = serde_json::from_value(model)?;
            let name = format!("v{}", net.version);
            if spins.contains_key(&name) {
                return Err("duplicate shared network version".into());
            }
            let eligible = cases
                .iter()
                .enumerate()
                .filter_map(|(i, c)| c.delivery(&net).map(|(x, d)| (i, x, d)))
                .collect::<Vec<_>>();
            let input = eligible
                .iter()
                .map(|(i, _, d)| (cases[*i].club, *d))
                .collect::<Vec<_>>();
            let mut estimates = vec![None; cases.len()];
            if !input.is_empty() {
                for ((i, x, d), y) in eligible.into_iter().zip(tools.forward(&input)?) {
                    estimates[i] = cases[i].predict(&net, x, d, y).map(|p| [p[7], p[8]]);
                }
            }
            spins.insert(name, estimates);
        }
    }
    Ok((observations, spins))
}
fn record(
    c: &Value,
    truth: &Value,
    expected: &Value,
    obs: &Observation,
    i: usize,
) -> Result<Value> {
    let name = POSITIONS[obs.view];
    let shot = if c["group"] == "control" {
        None
    } else {
        Some([0, 1, 2].map(|j| expected[COLUMNS[j]].as_f64().unwrap()))
    };
    let status = classify(shot, &obs.values);
    let raw = &obs.raw;
    let points = if name == "Lead" {
        raw["positions"].clone()
    } else {
        json!(raw["track"].as_array().map(Vec::len))
    };
    let reason = if status != "no read" {
        ""
    } else if name != "Lead" {
        "no saved launch"
    } else {
        match points.as_u64() {
            None => "no burst",
            Some(0) => "rest only",
            Some(1..4) => "short track",
            _ => "fit rejected",
        }
    };
    let scan = truth["trial"]["scan"]
        .as_f64()
        .ok_or("missing scan duration")?;
    let mut row = json!({"case":i,"family":c["family"],"view":name,"club":c["club"],"shape":c["kind"],"scene":c["environment"],
        "exposure_ms":c["exposure_ms"],"scan_ms":scan*1000.,"status":status,"points":points,"reason":reason,
        "club_error":raw["clubError"],"projected_face_deg":raw["face_deg"],"edge_mm":raw["lateral_mm"]});
    for (j, k) in KEYS.iter().enumerate() {
        let reference = &expected[COLUMNS[j]];
        row[*k] = obs.values[j].clone();
        row[format!("ref_{k}")] = reference.clone();
        row[format!("error_{k}")] = json!(delta(k, &obs.values[j], reference));
    }
    Ok(row)
}
fn join(render: &Path, observations: &[Observation]) -> Result<Vec<Value>> {
    let inventory = data::load(&render.join("roster.json"))?;
    let cases = inventory.as_array().ok_or("invalid camera roster")?;
    let ids = cases
        .iter()
        .map(|c| c["id"].as_str().ok_or("missing event"))
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;
    if cases.len() != N
        || ids.len() != N
        || cases.iter().filter(|c| c["group"] == "control").count() != 50
        || observations.len() != 3 * N
    {
        return Err("incomplete or duplicate camera roster".into());
    }
    let mut rows = Vec::with_capacity(observations.len());
    for (i, c) in cases.iter().enumerate() {
        let truth = data::load(&render.join(format!("data/{i:03}/truth.json")))?;
        let expected = reference(c, &truth)?;
        for obs in &observations[3 * i..3 * i + 3] {
            rows.push(record(c, &truth, &expected, obs, i)?);
        }
    }
    Ok(rows)
}
fn summary(rows: &[Value]) -> Value {
    let mut report = json!({});
    for name in POSITIONS {
        let group = rows
            .iter()
            .filter(|r| r["view"] == name)
            .collect::<Vec<_>>();
        for k in STATUSES {
            report[name]["counts"][k] = json!(group.iter().filter(|r| r["status"] == k).count());
        }
        for k in KEYS {
            let key = format!("error_{k}");
            let x = group
                .iter()
                .filter_map(|r| r[&key].as_f64())
                .collect::<Vec<_>>();
            report[name][k] = if x.is_empty() {
                json!({"n":0})
            } else {
                let mut abs = x.iter().map(|x| x.abs()).collect::<Vec<_>>();
                abs.sort_unstable_by(f64::total_cmp);
                let t = (x.len() - 1) as f64 * 0.95;
                let lo = abs[t.floor() as usize];
                let p95 = lo + (abs[t.ceil() as usize] - lo) * t.fract();
                json!({"n":x.len(),"bias":x.iter().sum::<f64>()/x.len() as f64,"mae":abs.iter().sum::<f64>()/x.len() as f64,"p95":p95})
            };
        }
    }
    report
}
fn spin_report(rows: &mut [Value], spins: &Spins) -> Value {
    let mut output = json!({});
    for view in POSITIONS {
        for (name, values) in spins {
            let (mut reads, mut pass, mut whiffs, mut common, mut shared) = (0, 0, 0, 0, 0);
            let mut total = [0., 0.];
            for (i, row) in rows
                .iter_mut()
                .enumerate()
                .filter(|(_, r)| r["view"] == view)
            {
                for (j, k) in ["rpm", "axis_deg"].iter().enumerate() {
                    row[format!("{name}_{k}")] = json!(values[i].map(|a| a[j]));
                }
                let Some([rpm, axis]) = values[i] else {
                    continue;
                };
                let (Some(ref_rpm), Some(ref_axis)) =
                    (row["ref_spin_rpm"].as_f64(), row["ref_axis_deg"].as_f64())
                else {
                    whiffs += 1;
                    continue;
                };
                let e = [
                    (rpm - ref_rpm).abs(),
                    ((axis - ref_axis + 180.).rem_euclid(360.) - 180.).abs(),
                ];
                let ok = usize::from(e[0] <= 300. && e[1] <= 5.);
                reads += 1;
                pass += ok;
                if spins.values().all(|other| other[i].is_some()) {
                    common += 1;
                    shared += ok;
                    total[0] += e[0];
                    total[1] += e[1];
                }
            }
            output[view][name] = json!({"reads":reads,"passes":pass,"false_spin":whiffs,"common":common,"common_passes":shared,
                "common_mae":(common>0).then(||total.map(|e|e/common as f64))});
        }
    }
    output
}
pub fn report(render: &Path, results: &Path, out: &Path, models: &[&Path]) -> Result<()> {
    let (observations, spins) = freeze(render, results, models)?;
    let mut rows = join(render, &observations)?;
    let (stem, name, stats) = if models.is_empty() {
        ("attempts", "metrics", summary(&rows))
    } else {
        ("comparisons", "comparison", spin_report(&mut rows, &spins))
    };
    let mut headings = META.map(str::to_string).to_vec();
    for k in KEYS {
        headings.extend([k.to_owned(), format!("ref_{k}"), format!("error_{k}")]);
    }
    for k in spins.keys() {
        headings.extend([format!("{k}_rpm"), format!("{k}_axis_deg")]);
    }
    let mut csv = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(Vec::new());
    csv.write_record(&headings)?;
    for r in &rows {
        csv.write_record(headings.iter().map(|k| match &r[k] {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            v => v.to_string(),
        }))?;
    }
    let bytes = csv.into_inner()?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(out)?;
    data::write_new(&out.join(format!("{name}.json")), &stats)?;
    use std::io::Write;
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .create_new(true)
        .write(true)
        .open(out.join(format!("{stem}.csv")))?
        .write_all(&bytes)?;
    Ok(())
}
#[cfg(test)]
mod tests;
