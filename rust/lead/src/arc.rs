//! Export private Arc Lab tests from saved range shots or a frozen replay.
//! Only the simulator sees the calibrated profile. The attempt ledger stays
//! separate from playback, and includes failures and unmatched references.
use crate::launch::{valid_launch, Shot};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

mod matrix;
#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const YARD: f64 = 0.9144;
const FIELDS: [&str; 5] = ["speed", "loft", "direction", "spin", "axis"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn read(path: &Path) -> Result<Value> {
    let bytes = fs::read(path)?;
    Ok(serde_json::from_slice(
        bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes),
    )?)
}
fn destination(path: &Path) -> Result<PathBuf> {
    let parent = path
        .parent()
        .filter(|s| !s.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .canonicalize()?;
    let dest = parent.join(path.file_name().ok_or("missing file name")?);
    let repo = root().canonicalize()?;
    if dest.starts_with(&repo) && !dest.starts_with(repo.join("private")) {
        return Err("use private/ or a destination outside this checkout".into());
    }
    if dest.symlink_metadata().is_ok() {
        return Err("choose a fresh output path".into());
    }
    Ok(dest)
}

fn write_private(path: &Path, value: &Value) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(destination(path)?)?;
    serde_json::to_writer(&mut file, value)?;
    file.sync_all()?;
    Ok(())
}

// The course simulator and its trace packing remain the app's JavaScript
// implementation. No private payload goes on the process command line.
fn engine(script: &str, input: Value) -> Result<Value> {
    let mut process = Command::new("node")
        .arg(root().join("course").join(script))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let bytes = serde_json::to_vec(&input)?;
    let write = process
        .stdin
        .take()
        .ok_or("missing simulator pipe")?
        .write_all(&bytes);
    let output = process.wait_with_output()?;
    write?;
    if !output.status.success() {
        return Err("course simulator rejected the replay".into());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn number(x: &Value) -> Result<f64> {
    x.as_f64()
        .ok_or_else(|| "expected a numeric launch, trace or landing value".into())
}

fn saved(path: &Path) -> Result<Value> {
    let shot = read(path)?;
    let game = &shot["game"];
    if !matches!(
        shot["mapID"].as_str(),
        Some("range" | "cove-pins" | "closest-to-pin")
    ) || !matches!(
        game["source"].as_str(),
        Some("preset" | "capture" | "csv" | "manual")
    ) || !matches!(game["land"].as_str(), Some("fairway" | "green"))
        || game["wind"].as_f64() != Some(0.)
        || !game["trace"]
            .as_array()
            .is_some_and(|v| (2..=3000).contains(&v.len()))
    {
        return Err("expected a saved still-air range or pin game".into());
    }
    let mut launch = json!({});
    let mut values = [0.; 5];
    for (key, n) in FIELDS.into_iter().zip(&mut values) {
        *n = number(&game["launch"][key])?;
        launch[key] = game["launch"][key].clone();
    }
    if !valid_launch(values) {
        return Err("saved shot outside launch bounds".into());
    }
    let trace: Vec<[f64; 4]> = serde_json::from_value(game["trace"].clone())?;
    Ok(
        json!({"launch":launch,"source":game["source"],"land":game["land"],
        "trace":trace,"hang":number(&game["hang"])?,"aim":number(&game["aim"])?}),
    )
}

#[derive(Deserialize)]
struct Entry {
    trackman_no: String,
    dimple_no: String,
    match_status: String,
    club: String,
    dimple_result: String,
    dimple_ball_mph: String,
    dimple_spin_rpm: String,
    tm_measurement_id: String,
}

struct Roster {
    attempts: Vec<Value>,
    rows: BTreeMap<usize, Entry>,
    matched: BTreeMap<usize, usize>,
}

fn roster(path: &Path, first: usize, last: usize) -> Result<Roster> {
    let mut rows = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for record in csv::Reader::from_path(path)?.deserialize::<Entry>() {
        let row = record?;
        if row.trackman_no.is_empty() {
            continue;
        }
        let n = row.trackman_no.parse::<usize>()?;
        if !(first..=last).contains(&n) {
            continue;
        }
        if row.tm_measurement_id.is_empty() || !ids.insert(row.tm_measurement_id.clone()) {
            return Err("missing or duplicate measurement ID".into());
        }
        if !matches!(row.match_status.as_str(), "Matched" | "Unmatched")
            || rows.insert(n, row).is_some()
        {
            return Err("duplicate or out-of-session attempt".into());
        }
    }
    if first < 1 || last < first || rows.len() != last - first + 1 {
        return Err("incomplete reference attempt window".into());
    }
    let mut attempts = Vec::new();
    let mut matched = BTreeMap::new();
    for (&n, row) in &rows {
        let paired = row.match_status == "Matched";
        if paired == row.dimple_no.is_empty() {
            return Err("inconsistent pairing".into());
        }
        let clip = if paired {
            if !matches!(
                row.dimple_result.as_str(),
                "Estimate" | "Check speed" | "No read"
            ) {
                return Err("unknown capture result".into());
            }
            let clip = row.dimple_no.parse::<usize>()?;
            if clip == 0 || matched.insert(clip, n).is_some() {
                return Err("expected unique positive replay numbers".into());
            }
            Some(clip)
        } else {
            None
        };
        attempts.push(json!({"attempt":n,"replay":clip,
            "original":if paired{row.dimple_result.as_str()}else{"Unmatched"},
            "launch_read":paired && !row.dimple_ball_mph.is_empty(),
            "spin_read":paired && !row.dimple_spin_rpm.is_empty()}));
    }
    if matched.is_empty() {
        return Err("no matched replays".into());
    }
    Ok(Roster {
        attempts,
        rows,
        matched,
    })
}

// Never pass a player name or arbitrary CSV text through the club label.
fn club(input: &str) -> &str {
    let s = input.trim();
    let lower = s.to_ascii_lowercase();
    let valid = match lower.as_bytes() {
        b"driver" => true,
        [b'1'..=b'9', b' ' | b'-', label @ ..] => matches!(label, b"iron" | b"wood" | b"hybrid"),
        [b'p' | b'g' | b's' | b'l', b'w', rest @ ..] => {
            matches!(rest, [] | [b' ', b'0'..=b'9', b'0'..=b'9', 0xc2, 0xb0])
        }
        _ => false,
    };
    if valid {
        s
    } else {
        "Shot"
    }
}

fn pairs(
    roster: &Roster,
    trackman: &Path,
    replay: &Path,
    archive: &Path,
    profile: &Path,
) -> Result<Value> {
    let source = read(trackman)?;
    let mut lookup = BTreeMap::new();
    for stroke in source["strokes"].as_array().ok_or("missing strokes")? {
        let m = &stroke["measurement"];
        let id = m["id"].as_str().ok_or("missing source measurement ID")?;
        if lookup.insert(id, m).is_some() {
            return Err("duplicate source measurement".into());
        }
    }
    if roster
        .rows
        .values()
        .any(|r| !lookup.contains_key(r.tm_measurement_id.as_str()))
    {
        return Err("missing source measurement".into());
    }
    let x = matrix::replay(replay, roster.matched.len())?;
    let mut truth = Vec::new();
    let mut records = Vec::new();
    for ((&clip, n), &launch) in roster.matched.iter().zip(&x) {
        let row = &roster.rows[n];
        let m = lookup[row.tm_measurement_id.as_str()];
        let target = [
            number(&m["ballSpeed"])? / 0.44704,
            number(&m["launchAngle"])?,
            number(&m["launchDirection"])?,
            number(&m["spinRate"])?,
            number(&m["spinAxis"])?,
            number(&m["carry"])? / YARD,
            number(&m["carrySide"])? / YARD,
        ];
        let [speed, loft, direction, spin, axis, carry, offline] = target;
        if !valid_launch(launch)
            || !valid_launch(target[..5].try_into()?)
            || carry > 2000.
            || carry < offline.abs()
        {
            return Err("invalid replay, reference launch or landing".into());
        }
        truth.push(target);
        records.push(
            json!({"name":format!("{} · #{clip}",club(&row.club)),"launch":launch,
            "reference":{"speed":speed,"loft":loft,"direction":direction,"spin":spin,"axis":axis,
            "carry":carry,"offline":offline}}),
        );
    }
    matrix::verify(archive, &x, &truth)?;
    let aero: [f64; 5] = serde_json::from_value(read(profile)?)?;
    engine("arc_export.js", json!({"pairs":records,"aero":aero}))
}

fn errors(shot: &Value, target: &Value) -> Result<Value> {
    let first = shot["first"].as_u64().ok_or("missing first contact")? as usize;
    let contact = &shot["path"][first];
    let (x, y) = (number(&contact[1])?, number(&contact[2])?);
    let (carry, right) = (number(&target["carry"])?, number(&target["offline"])?);
    let forward = (carry.powi(2) - right.powi(2)).sqrt();
    Ok(
        json!({"landing_miss_yd":(x/YARD-forward).hypot(y/YARD-right),
        "carry_error_yd":x.hypot(y)/YARD-carry,"offline_error_yd":y/YARD-right}),
    )
}

fn diagnose(roster: Roster, tests: &Value) -> Result<Value> {
    let mut attempts = roster.attempts;
    let tests = tests
        .as_array()
        .filter(|t| t.len() == roster.matched.len())
        .ok_or("incomplete simulator output")?;
    let n = tests.len();
    let mut summary = json!({"attempts":attempts.len(),"matched":n,"unmatched":attempts.len()-n,
        "original_launch":attempts.iter().filter(|r|r["launch_read"]==true).count(),
        "original_spin":attempts.iter().filter(|r|r["spin_read"]==true).count(),
        "original_no_read":attempts.iter().filter(|r|r["original"]=="No read").count()});
    let mut matched: Vec<_> = attempts
        .iter_mut()
        .filter(|a| a["replay"].is_u64())
        .collect();
    matched.sort_by_key(|a| a["replay"].as_u64());
    for arm in ["pinned", "current", "trackman"] {
        let (mut miss, mut within, mut carry, mut side) = (0., 0, 0., 0.);
        for (row, test) in matched.iter_mut().zip(tests) {
            let e = errors(&test[arm], &test["reference"])?;
            let distance = number(&e["landing_miss_yd"])?;
            miss += distance;
            within += usize::from(distance <= 5.);
            carry += number(&e["carry_error_yd"])?.abs();
            side += number(&e["offline_error_yd"])?.abs();
            row[arm] = e;
        }
        summary[arm] = json!({"mean_miss_yd":miss/n as f64,"within_5yd":within,
            "carry_mae_yd":carry/n as f64,"offline_mae_yd":side/n as f64});
    }
    summary["improved"] = json!(matched
        .iter()
        .filter(
            |a| a["current"]["landing_miss_yd"].as_f64() < a["pinned"]["landing_miss_yd"].as_f64()
        )
        .count());
    Ok(json!({"summary":summary,"attempts":attempts}))
}

const USAGE:&str="expected arc saved SHOT... --out NEW_JSON or arc paired --crosswalk CSV --trackman JSON --archive NPZ --replay NPY --profile JSON --window FIRST LAST --out NEW_JSON --ledger NEW_JSON";

pub fn run(args: &[String]) -> Result<()> {
    let (mode, rest) = args.split_first().ok_or(USAGE)?;
    let mut it = rest.iter().map(String::as_str);
    let mut files = BTreeMap::new();
    let mut shots = vec![];
    let mut window = None;
    while let Some(arg) = it.next() {
        match arg {
            "--window" if mode == "paired" && window.is_none() => {
                window = Some((
                    it.next().ok_or(USAGE)?.parse()?,
                    it.next().ok_or(USAGE)?.parse()?,
                ));
            }
            "--out" | "--ledger" | "--crosswalk" | "--trackman" | "--archive" | "--replay"
            | "--profile" => {
                let path = Path::new(it.next().ok_or(USAGE)?);
                if files.insert(arg, path).is_some() {
                    return Err(USAGE.into());
                }
            }
            name if mode == "saved" && !name.starts_with("--") => shots.push(Path::new(name)),
            _ => return Err(USAGE.into()),
        }
    }
    let out = destination(files.remove("--out").ok_or(USAGE)?)?;
    let tests = match mode.as_str() {
        "saved" if !shots.is_empty() && files.is_empty() => {
            let games = shots.into_iter().map(saved).collect::<Result<Vec<_>>>()?;
            engine("arc_export.js", json!({"saved":games}))?
        }
        "paired" if files.len() == 6 => {
            let (first, last) = window.ok_or(USAGE)?;
            let ledger = destination(files["--ledger"])?;
            if out == ledger {
                return Err("use separate paths for the attempt ledger and tests".into());
            }
            let roster = roster(files["--crosswalk"], first, last)?;
            let tests = pairs(
                &roster,
                files["--trackman"],
                files["--replay"],
                files["--archive"],
                files["--profile"],
            )?;
            let report = diagnose(roster, &tests)?;
            write_private(&ledger, &report)?;
            println!("{}", serde_json::to_string_pretty(&report["summary"])?);
            tests
        }
        _ => return Err(USAGE.into()),
    };
    write_private(&out, &tests)
}
