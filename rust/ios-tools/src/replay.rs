//! Replay historical synthetic horizontal cases with reference labels held in
//! Rust. Swift only receives estimated measurements and the selected club.
use super::*;
use crate::{
    random::Rng,
    shared::{
        root,
        swift::{batch, Tools},
    },
};
use serde::Deserialize;
use std::process::Command;

type Spin = [f64; 2];
struct Attempt {
    reference: Option<Spin>,
    prior: Option<Spin>,
    input: Option<Value>,
    result: Value,
}
fn spin(row: &Value) -> Option<Spin> {
    Some([row["rpm"].as_f64()?, row["axisDegrees"].as_f64()?])
}
fn run(binary: &Path, rows: &mut [Attempt]) -> Result<()> {
    let mut data = Vec::new();
    for row in rows.iter().filter_map(|row| row.input.as_ref()) {
        serde_json::to_writer(&mut data, row)?;
        data.push(b'\n');
    }
    let bytes = batch(&mut Command::new(binary), data)?;
    let mut outputs = std::str::from_utf8(&bytes)?.lines();
    for row in rows.iter_mut().filter(|row| row.input.is_some()) {
        row.result = serde_json::from_str(outputs.next().ok_or("missing Swift replay row")?)?;
    }
    if outputs.next().is_some() {
        return Err("unexpected Swift replay row".into());
    }
    Ok(())
}
#[derive(Default, Debug)]
struct Score {
    n: usize,
    rpm: f64,
    axis: f64,
    hits: usize,
}
impl Score {
    fn add(&mut self, truth: Spin, estimate: Spin) {
        let rpm = (estimate[0] - truth[0]).abs();
        let axis = ((estimate[1] - truth[1] + 180.).rem_euclid(360.) - 180.).abs();
        self.n += 1;
        self.rpm += rpm;
        self.axis += axis;
        self.hits += usize::from(rpm <= 300. && axis <= 5.);
    }
}
impl std::fmt::Display for Score {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.n == 0 {
            return write!(f, "-");
        }
        write!(
            f,
            "{:.2}/{:.2}/{}",
            self.rpm / self.n as f64,
            self.axis / self.n as f64,
            self.hits
        )
    }
}
#[derive(Default)]
struct Summary {
    strikes: usize,
    whiffs: usize,
    false_returns: usize,
    returned: Score,
    prior: Score,
    old: Score,
    new: Score,
    retained: Score,
}
fn summary(rows: &[Attempt], key: &str) -> Summary {
    let mut s = Summary::default();
    for row in rows {
        let Some(truth) = row.reference else {
            s.whiffs += 1;
            s.false_returns += usize::from(row.result.get(key).is_some());
            continue;
        };
        s.strikes += 1;
        let result = spin(&row.result[key]);
        if let Some(candidate) = result {
            s.returned.add(truth, candidate);
        }
        if let Some(prior) = row.prior {
            s.prior.add(truth, prior);
            s.retained.add(truth, result.unwrap_or(prior));
            if let Some(candidate) = result {
                s.old.add(truth, prior);
                s.new.add(truth, candidate);
            }
        }
    }
    s
}
fn show(s: Summary, key: &str) {
    print!("{key}: {}/{} reads", s.returned.n, s.strikes);
    if s.whiffs > 0 {
        print!(", {}/{} whiff returns", s.false_returns, s.whiffs);
    }
    println!(", MAE/hits {}", s.returned);
    if s.prior.n > 0 {
        println!("  prior: {} reads, MAE/hits {}", s.prior.n, s.prior);
        println!("  matched {}: {} -> {}", s.old.n, s.old, s.new);
    }
    if key == "adjusted" {
        println!("  retaining the prior elsewhere: {}", s.retained);
    }
}
fn project(v: &Value, keys: &[&str]) -> Value {
    let mut obj = json!({});
    for key in keys {
        if let Some(x) = v.get(*key) {
            obj[*key] = x.clone();
        }
    }
    obj
}
pub(crate) fn archive(rows: &Value, repeat: bool) -> Result<Vec<(&'static str, &Value, &Value)>> {
    let views: &[&str] = if repeat {
        &["range", "narrow", "shutter"]
    } else {
        &[
            "range", "raised", "wide", "middle", "guide", "narrow", "far", "far25", "shutter",
        ]
    };
    let rows = rows
        .as_array()
        .filter(|rows| rows.len() == 52)
        .ok_or("incomplete trail panel")?;
    let mut attempts = Vec::with_capacity(52 * views.len());
    for (index, row) in rows.iter().enumerate() {
        let seed = 14261000 + index + if repeat { 52 } else { 0 };
        let truth = &row["truth"];
        if truth["seed"] != seed || !data::keys(&row["views"], views) {
            return Err("incomplete or reordered trail panel".into());
        }
        // The capture schedule alternated clubs before rendering.
        let club = if index % 2 == 0 { "Driver" } else { "7 iron" };
        for name in views {
            attempts.push((club, &row["views"][*name], truth));
        }
    }
    Ok(attempts)
}
fn trail(rows: &Value, repeat: bool, pose: bool) -> Result<Vec<Attempt>> {
    let mut attempts = Vec::new();
    for (club, v, truth) in archive(rows, repeat)? {
        let reference = if truth["miss"].as_bool().ok_or("missing whiff flag")? {
            None
        } else {
            let shot: [f64; 5] = serde_json::from_value(truth["shot"].clone())?;
            Some([shot[3], shot[4]])
        };
        {
            let input = if v["club"].is_object()
                && v["launch"].is_object()
                && (!pose || v["pose_mm"].is_array())
            {
                let mut input = project(
                    &v["club"],
                    &[
                        "speed",
                        "path",
                        "attack",
                        "face",
                        "loft",
                        "count",
                        "speedError",
                    ],
                );
                input["launch"] = project(
                    &v["launch"],
                    &[
                        "mph",
                        "elevation",
                        "direction",
                        "impactSeconds",
                        "medianPixelError",
                    ],
                );
                input["club"] = json!(club);
                if pose {
                    let [side, high]: Spin = serde_json::from_value(v["pose_mm"].clone())?;
                    input["lateralMM"] = json!(side);
                    input["heightMM"] = json!(high);
                }
                if v["spin"].is_object() {
                    input["baseline"] =
                        project(&v["spin"], &["source", "rpm", "axisDegrees", "reason"]);
                }
                Some(input)
            } else {
                None
            };
            attempts.push(Attempt {
                reference,
                prior: spin(&v["spin"]),
                input,
                result: Value::Null,
            });
        }
    }
    Ok(attempts)
}
fn launch(mph: f64, elevation: f64, direction: f64) -> Value {
    json!({"mph":mph,"elevation":elevation,"direction":direction,"impactSeconds":1,"medianPixelError":0})
}

#[derive(Deserialize)]
struct Close {
    whiff: u8,
    launch_read: u8,
    club: String,
    truth_spin_rpm: Option<f64>,
    truth_axis_deg: Option<f64>,
    read_spin_rpm: Option<f64>,
    read_axis_deg: Option<f64>,
    read_ball_mph: Option<f64>,
    read_elevation_deg: Option<f64>,
    read_azimuth_deg: Option<f64>,
    read_club_mph: Option<f64>,
    read_path_deg: Option<f64>,
    read_face_deg: Option<f64>,
    read_loft_deg: Option<f64>,
    read_lateral_mm: Option<f64>,
    read_height_mm: Option<f64>,
}
fn close() -> Result<Vec<Attempt>> {
    let mut out = Vec::new();
    for row in csv::Reader::from_path(root().join("examples/trail-impact/trials.csv"))?
        .deserialize::<Close>()
    {
        let r = row?;
        let num = |x: Option<f64>| x.filter(|v| v.is_finite()).ok_or("missing close reading");
        let reference = if r.whiff != 0 {
            None
        } else {
            Some([num(r.truth_spin_rpm)?, num(r.truth_axis_deg)?])
        };
        let prior = r
            .read_spin_rpm
            .zip(r.read_axis_deg)
            .filter(|(r, a)| r.is_finite() && a.is_finite())
            .map(|(r, a)| [r, a]);
        let input = if let Some(speed) = r.read_club_mph.filter(|_| r.launch_read != 0) {
            let club = match r.club.as_str() {
                "Driver" => "Driver",
                "7i" => "7 iron",
                _ => return Err("unknown close club".into()),
            };
            let ball = launch(
                num(r.read_ball_mph)?,
                num(r.read_elevation_deg)?,
                num(r.read_azimuth_deg)?,
            );
            Some(
                json!({"launch":ball,"club":club,"speed":num(Some(speed))?,"path":num(r.read_path_deg)?,"face":num(r.read_face_deg)?,"loft":num(r.read_loft_deg)?,"lateralMM":num(r.read_lateral_mm)?,"heightMM":num(r.read_height_mm)?}),
            )
        } else {
            None
        };
        out.push(Attempt {
            reference,
            prior,
            input,
            result: Value::Null,
        });
    }
    Ok(out)
}
fn paired(binary: &Path) -> Result<()> {
    let js="import {event} from './course/contact_data.js'; for(let i=122000000;i<122010000;i++)console.log(JSON.stringify(event(i)));";
    let output = Command::new("node")
        .current_dir(root())
        .args(["--input-type=module", "-e", js])
        .output()?;
    if !output.status.success() {
        return Err("paired collision generation failed".into());
    }
    let table = std::str::from_utf8(&output.stdout)?
        .lines()
        .map(serde_json::from_str::<[f64; 19]>)
        .collect::<serde_json::Result<Vec<_>>>()?;
    if table.len() != 10000
        || table
            .iter()
            .enumerate()
            .any(|(i, r)| r[0] != (122000000 + i) as f64)
    {
        return Err("incomplete paired schedule".into());
    }
    let mut rng = Rng::new(7297);
    let noise: Vec<_> = table
        .iter()
        .map(|_| [1.6, 0.9, 0.6, 5., 1.6, 2.1, 5., 7.].map(|x| x * rng.normal()))
        .collect();
    for (name, j) in [("free head", 9), ("range", 14)] {
        for noisy in [false, true] {
            for offsets in [false, true] {
                let mut cases = Vec::with_capacity(table.len());
                for (r, d) in table.iter().zip(&noise) {
                    let mut x = [r[j], r[j + 1], r[j + 2], r[2], r[4], r[6], r[7], r[8]];
                    if noisy {
                        for i in 0..8 {
                            x[i] += d[i];
                        }
                        x[0] = x[0].max(1.);
                        x[3] = x[3].max(1.);
                    }
                    let club = if r[1] != 0. { "Driver" } else { "7 iron" };
                    let input = json!({"club":club,"launch":launch(x[0],x[1],x[2]),"speed":x[3],"attack":x[4],"path":x[5],"lateralMM":offsets.then_some(x[6]),"heightMM":offsets.then_some(x[7])});
                    cases.push(Attempt {
                        reference: Some([r[j + 3], r[j + 4]]),
                        prior: None,
                        input: Some(input),
                        result: Value::Null,
                    });
                }
                run(binary, &mut cases)?;
                println!(
                    "{name} {} {} offsets",
                    if noisy { "noisy" } else { "exact" },
                    if offsets { "with" } else { "without" }
                );
                show(summary(&cases, "raw"), "raw");
            }
        }
    }
    Ok(())
}
pub(crate) fn panel(name: &str) -> Result<Value> {
    data::load(&root().join(format!("examples/impact-views/{name}.json")))
}
pub fn replay(include_paired: bool) -> Result<()> {
    let tools = Tools::compile(&["HorizontalReplay"])?;
    let binary = tools.path("HorizontalReplay");
    println!("Returned and matched columns are RPM MAE / axis MAE in degrees / joint hits within 300 rpm and 5°.");
    for (name, repeat) in [("rows", false), ("repeat-rows", true)] {
        let rows = panel(name)?;
        for pose in [false, true] {
            let mut cases = trail(&rows, repeat, pose)?;
            run(&binary, &mut cases)?;
            println!(
                "Trail {name} {}",
                if pose { "pose" } else { "without contact" }
            );
            show(summary(&cases, "raw"), "raw");
            if pose {
                show(summary(&cases, "adjusted"), "adjusted");
            }
        }
    }
    let mut cases = close()?;
    run(&binary, &mut cases)?;
    println!("Close Trail");
    show(summary(&cases, "raw"), "raw");
    if include_paired {
        paired(&binary)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archived_schedule_never_leaks_reference_labels() -> Result<()> {
        for (name, repeat) in [("rows", false), ("repeat-rows", true)] {
            let mut rows = panel(name)?;
            let expected = trail(&rows, repeat, true)?;
            for r in rows.as_array_mut().unwrap() {
                r["truth"]["club"] = json!("altered club");
                r["truth"]["shot"] = json!(vec![0; 5]);
                if r["views"]["range"]["club"].is_object() {
                    r["views"]["range"]["club"]["truth"] = json!(10);
                }
            }
            let changed = trail(&rows, repeat, true)?;
            for (x, y) in expected.iter().zip(changed) {
                assert_eq!(x.input, y.input);
            }
            rows.as_array_mut().unwrap().reverse();
            assert!(trail(&rows, repeat, true).is_err());
        }
        Ok(())
    }
    #[test]
    fn wrapped_axis_and_inclusive_threshold() {
        let mut score = Score::default();
        score.add([4500., 179.], [4800., -176.]);
        assert_eq!(score.to_string(), "300.00/5.00/1");
    }
    #[test]
    fn archived_native_replay_coverage_and_joint_passes() -> Result<()> {
        if Command::new("swiftc").arg("--version").output().is_err() {
            eprintln!("Swift unavailable, skipping native replay");
            return Ok(());
        }
        let tools = Tools::compile(&["HorizontalReplay"])?;
        let binary = tools.path("HorizontalReplay");
        for (name, repeat, strikes, prior, raw, pose, adjusted, hits) in [
            ("rows", false, 432, 361, 45, 43, 38, 18),
            ("repeat-rows", true, 144, 122, 22, 15, 14, 7),
        ] {
            let rows = panel(name)?;
            for use_pose in [false, true] {
                let mut cases = trail(&rows, repeat, use_pose)?;
                run(&binary, &mut cases)?;
                let s = summary(&cases, "raw");
                assert_eq!(
                    (s.strikes, s.whiffs, s.false_returns, s.prior.n, s.old.n),
                    (
                        strikes,
                        strikes / 12,
                        0,
                        prior,
                        if use_pose { pose } else { raw }
                    )
                );
                if use_pose {
                    let adj = summary(&cases, "adjusted");
                    assert_eq!((adj.old.n, adj.retained.hits), (adjusted, hits));
                }
            }
        }
        let mut cases = close()?;
        run(&binary, &mut cases)?;
        let s = summary(&cases, "raw");
        assert_eq!(
            (
                s.strikes,
                s.whiffs,
                s.false_returns,
                s.prior.n,
                s.prior.hits,
                s.old.n,
                s.old.hits,
                s.new.hits
            ),
            (288, 24, 0, 255, 164, 177, 113, 5)
        );
        Ok(())
    }
}
