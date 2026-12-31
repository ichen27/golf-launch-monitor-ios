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
/// The published table grouped PW with the woods by suffix. The corrected
/// family lookup in groups() remains the default for subsequent evaluations.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Grouping {
    ClubFamilies,
    PublishedSuffix,
}
fn run(
    model: &Model,
    p: &Panel,
    solver: &Path,
    reference: &[f64],
    grouping: Grouping,
) -> Result<Value> {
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
    if text.lines().count() != p.rows.len() {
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
    let mut buckets = groups(&p.rows, reference)?;
    if grouping == Grouping::PublishedSuffix {
        for (i, row) in p.rows.iter().enumerate() {
            if NAMES[row.assignment.club] == "PW" {
                let k = if row.tee > 0. {
                    "woods-tee"
                } else {
                    "woods-ground"
                };
                buckets.get_mut(k).ok_or("missing woods group")?.push(i);
            }
        }
    }
    for (key, ids) in buckets {
        if ids.is_empty() {
            return Err(format!("Empty audit group {key}").into());
        }
        let mean = ids.iter().map(|&i| delta[i]).sum::<f64>() / ids.len() as f64;
        let count = |f: &dyn Fn(usize) -> bool| ids.iter().filter(|&&i| f(i)).count();
        report[key] = json!({"attempts":ids.len(),"club_speed_mae":(mean*1000.).round_ties_even()/1000.,
            "club_within3":count(&|i|delta[i]<=3.),"unscored":count(&|i|!carry_error[i].is_finite()),
            "launch_pass":count(&|i|passed[i]),"carry_within3":count(&|i|carry_error[i]<=3.),"carry_within10":count(&|i|carry_error[i]<=10.)});
    }
    Ok(report)
}
pub fn audit(folder: &Path, solver: &Path, incumbent: Option<(&Path, &Path)>) -> Result<Value> {
    audit_with_groups(folder, solver, incumbent, Grouping::ClubFamilies)
}
pub fn audit_with_groups(
    folder: &Path,
    solver: &Path,
    incumbent: Option<(&Path, &Path)>,
    grouping: Grouping,
) -> Result<Value> {
    let p = Panel::data(43500, 72104)?;
    let reference = p
        .rows
        .iter()
        .map(|r| carry(r.regulation))
        .collect::<Result<Vec<_>>>()?;
    let mut report = json!({"seed":72104,"selected":run(&Model::selected(folder)?,&p,solver,&reference,grouping)?});
    if let Some((path, exe)) = incumbent {
        report["incumbent"] = run(
            &Model::load_file(path, Head::Tcn)?,
            &p,
            exe,
            &reference,
            grouping,
        )?;
    }
    Ok(report)
}
