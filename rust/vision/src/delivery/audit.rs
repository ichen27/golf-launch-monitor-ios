//! Pass bounded pre-impact predictions to the historical Swift solver. Each
//! checkpoint is paired with its own solver when evaluating the incumbent.
use super::*;
use lead::{
    launch::{self, Air, Shot},
    spin_evidence::simulation::KINDS,
};
use std::{
    collections::BTreeMap,
    io::{Seek, Write},
    process::Command,
};

pub fn label(club: &str) -> Result<String> {
    if matches!(club, "Driver" | "PW") {
        return Ok(club.into());
    }
    if let Some(raw) = club.strip_suffix('°') {
        let head = match raw.parse::<u32>()? {
            ..=48 => "PW",
            49..=52 => "GW",
            53..=56 => "SW",
            _ => "LW",
        };
        return Ok(format!("{head} {club}"));
    }
    for (suffix, name) in [('H', "hybrid"), ('W', "wood"), ('i', "iron")] {
        if let Some(n) = club.strip_suffix(suffix) {
            return Ok(format!("{n} {name}"));
        }
    }
    Err("Unknown audit club".into())
}
pub fn groups(rows: &[Trial], reference: &[f64]) -> Result<BTreeMap<String, Vec<usize>>> {
    if rows.len() != reference.len() {
        return Err("Reference count mismatch".into());
    }
    let mut result = BTreeMap::new();
    let mut add = |key: String, f: &dyn Fn(&Trial, f64) -> bool| {
        result.insert(
            key,
            rows.iter()
                .zip(reference)
                .enumerate()
                .filter_map(|(i, (r, y))| f(r, *y).then_some(i))
                .collect(),
        );
    };
    add("all".into(), &|_, _| true);
    for (i, name) in NAMES.iter().enumerate() {
        add(name.to_string(), &|r, _| r.assignment.club == i);
    }
    for k in KINDS {
        add(k.into(), &|r, _| r.assignment.kind == k);
    }
    for (name, clubs) in [("driver", 0..1), ("woods", 1..8)] {
        for (surface, tee) in [("ground", false), ("tee", true)] {
            add(format!("{name}-{surface}"), &|r, _| {
                clubs.contains(&r.assignment.club) && (r.tee > 0.) == tee
            });
        }
    }
    for (lo, hi) in [(0., 0.02), (0.02, 0.04), (0.04, 0.06), (0.06, 0.071)] {
        add(format!("driver-{}mm", (lo * 1000.) as i32), &|r, _| {
            r.assignment.club == 0 && (lo..hi).contains(&r.tee)
        });
    }
    for distance in [5, 10, 15, 20, 30, 40] {
        add(format!("chip-{distance}yd"), &|r, y| {
            r.assignment.kind == "chip" && (y - distance as f64).abs() < 2.5
        });
    }
    Ok(result)
}
fn carry(s: Shot) -> Result<f64> {
    Ok(launch::simulate(s, Air::default(), 0.01, 0., None)?.landing[0])
}
struct Audit {
    report: Value,
    #[cfg(test)]
    error: Vec<f64>,
}
fn run(model: &Model, p: &Panel, solver: &Path, reference: &[f64]) -> Result<Audit> {
    let pred: Vec<Vec<f64>> = Vec::try_from(model.predict(&p.input())?.to_kind(Kind::Double))?;
    let mut input = tempfile::tempfile()?;
    let mut delta = vec![];
    for ((row, t), y) in p.rows.iter().zip(&p.tracks).zip(pred) {
        let [speed, path, attack] = std::array::from_fn(|i| y[i] * SCALE[i] + CENTER[i]);
        let count = t.iter().filter(|step| step[8] > 0.).count();
        let name = label(NAMES[row.assignment.club])?;
        writeln!(
            input,
            "{name}|{speed}|{path}|{attack}|{}|{count}|{}|{}",
            y[3] as f32 * SCALE[0] as f32,
            row.practice[1],
            row.practice[2]
        )?;
        delta.push((speed - row.delivery()[0]).abs());
    }
    input.rewind()?;
    let output = Command::new(solver.canonicalize()?)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .stdin(input)
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    let text = std::str::from_utf8(&output.stdout)?;
    metrics(p, reference, &delta, text)
}
fn metrics(p: &Panel, reference: &[f64], delta: &[f64], text: &str) -> Result<Audit> {
    if text.lines().count() != p.rows.len() || delta.len() != p.rows.len() {
        return Err("Mismatched native audit response length".into());
    }
    let mut carry_error = vec![f64::INFINITY; p.rows.len()];
    let mut passed = vec![false; p.rows.len()];
    for (i, line) in text.lines().enumerate() {
        let values = line
            .split_whitespace()
            .map(str::parse::<f64>)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let s: Shot = values
            .try_into()
            .map_err(|_| "Expected five launch values")?;
        if s.iter().all(|v| v.is_finite()) {
            carry_error[i] = (carry(s)? - reference[i]).abs();
            passed[i] = [3., 1.5, 1.5]
                .iter()
                .enumerate()
                .all(|(j, &max)| (s[j] - p.rows[i].regulation[j]).abs() <= max);
        }
    }
    let mut report = json!({});
    for (key, ids) in groups(&p.rows, reference)? {
        if ids.is_empty() {
            return Err(format!("Empty audit group {key}").into());
        }
        let mean = ids.iter().map(|&i| delta[i]).sum::<f64>() / ids.len() as f64;
        let count = |f: &dyn Fn(usize) -> bool| ids.iter().filter(|&&i| f(i)).count();
        report[key] = json!({"attempts":ids.len(),"club_speed_mae":(mean*1000.).round_ties_even()/1000.,
            "club_within3":count(&|i|delta[i]<=3.),"unscored":count(&|i|!carry_error[i].is_finite()),
            "launch_pass":count(&|i|passed[i]),"carry_within3":count(&|i|carry_error[i]<=3.),"carry_within10":count(&|i|carry_error[i]<=10.)});
    }
    Ok(Audit {
        report,
        #[cfg(test)]
        error: carry_error,
    })
}
pub fn audit(folder: &Path, solver: &Path, incumbent: Option<(&Path, &Path)>) -> Result<Value> {
    let p = Panel::data(43500, 72104)?;
    let reference = p
        .rows
        .iter()
        .map(|r| carry(r.regulation))
        .collect::<Result<Vec<_>>>()?;
    let mut report = json!({"seed":72104,"selected":run(&Model::selected(folder)?,&p,solver,&reference)?.report});
    if let Some((path, exe)) = incumbent {
        report["incumbent"] = run(&Model::load_file(path, Head::Tcn)?, &p, exe, &reference)?.report;
    }
    Ok(report)
}

#[test]
#[ignore = "43500-event flight panel and two private macOS Swift binaries"]
fn both_native_delivery_audits() -> Result<()> {
    tch::set_num_threads(3);
    let root = std::path::PathBuf::from(std::env::var("LEAD_DELIVERY")?);
    let expected: Value = serde_json::from_slice(include_bytes!(
        "../../../../examples/club-lab/delivery-audit.json"
    ))?;
    let p = Panel::data(43500, 72104)?;
    let reference = p
        .rows
        .iter()
        .map(|r| carry(r.regulation))
        .collect::<Result<Vec<_>>>()?;
    for (name, solver, net) in [
        (
            "selected",
            "audit",
            Model::selected(&root.join("candidate"))?,
        ),
        (
            "incumbent",
            "previous",
            Model::load_file(&root.join("incumbent/tcn.pt"), Head::Tcn)?,
        ),
    ] {
        let actual = run(&net, &p, &root.join(solver), &reference)?;
        // Verify the original rows against the publication independently of
        // the new model. Never adjust counts to compensate for rounding.
        let inputs = std::path::PathBuf::from(std::env::var("LEAD_DELIVERY_ORACLE")?);
        let old = fs::read_to_string(inputs.join(format!("{solver}.txt")))?;
        let delta = old
            .lines()
            .zip(&p.rows)
            .map(|(line, row)| -> Result<f64> {
                let speed = line
                    .split('|')
                    .nth(1)
                    .ok_or("Missing reference speed")?
                    .parse::<f64>()?;
                Ok((speed - row.delivery()[0]).abs())
            })
            .collect::<Result<Vec<_>>>()?;
        let historical = metrics(
            &p,
            &reference,
            &delta,
            &fs::read_to_string(inputs.join(format!("{solver}.out")))?,
        )?;
        assert_eq!(
            historical.report.as_object().unwrap().len(),
            expected[name].as_object().unwrap().len()
        );
        for (key, row) in expected[name].as_object().unwrap() {
            assert_eq!(
                &historical.report[key], row,
                "{name} archived outputs for {key}"
            );
        }
        let mut crossings = vec![];
        for (i, (&a, &b)) in historical.error.iter().zip(&actual.error).enumerate() {
            assert!(a == b || (a - b).abs() < 0.0001, "{name} {i} {a} vs {b}");
            assert_eq!(a <= 3., b <= 3.);
            if (a <= 10.) != (b <= 10.) {
                eprintln!(
                    "{name} {} {i}: published {a} yd, replay {b} yd",
                    NAMES[p.rows[i].assignment.club]
                );
                crossings.push(i);
            }
        }
        assert!(
            crossings.is_empty()
                || (name == "selected"
                    && crossings == [27326]
                    && NAMES[p.rows[27326].assignment.club] == "6W")
        );
        let membership = groups(&p.rows, &reference)?;
        let groups = actual.report.as_object().unwrap();
        assert_eq!(groups.len(), expected[name].as_object().unwrap().len());
        for (key, row) in groups {
            let original = &expected[name][key];
            for (metric, v) in row.as_object().unwrap() {
                if metric == "carry_within10" {
                    let boundary = crossings
                        .iter()
                        .filter(|i| membership[key].contains(i))
                        .count() as u64;
                    assert_eq!(
                        v.as_u64()
                            .unwrap()
                            .abs_diff(original[metric].as_u64().unwrap()),
                        boundary,
                        "{name} {key}"
                    );
                } else {
                    assert_eq!(v, &original[metric], "{name} {key} {metric}");
                }
            }
        }
    }
    Ok(())
}
