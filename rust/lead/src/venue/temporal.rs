//! Historical alignment and classification study. The scorer takes a sealed
//! submission, verifies its receipts, then opens the independent references.
use super::flight_study::digest;
use dimple_ios_tools::{data::load, Result};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
mod benchmark;
pub mod clock;
pub mod features;
pub mod infer;
pub mod model;
pub mod plan;
pub mod rtx;
pub mod stream;
#[cfg(test)]
mod tests;
pub use benchmark::summarize;
const MODELS: [&str; 2] = ["single", "temporal"];
const PANELS: [&str; 2] = ["original", "covered"];
const HZ: f64 = 240.;
fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| "expected text".into())
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64().ok_or_else(|| "expected finite number".into())
}
fn list(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected list".into())
}
fn map(v: &Value) -> Result<&serde_json::Map<String, Value>> {
    v.as_object().ok_or_else(|| "expected object".into())
}
fn atom(v: &str) -> Result<&str> {
    if v.is_empty() || matches!(v, "." | "..") || v.contains(['/', '\\', '\0']) {
        return Err("invalid archive name".into());
    }
    Ok(v)
}

pub fn match_alarms(
    alarms: &[Value],
    kind: &str,
    bracket: Option<[f64; 2]>,
    seconds: f64,
    times: Option<&[f64]>,
) -> Result<Value> {
    if !seconds.is_finite()
        || seconds < 0.
        || times.is_some_and(|x| {
            x.is_empty() || x.iter().any(|t| !t.is_finite()) || x.windows(2).any(|t| t[1] <= t[0])
        })
    {
        return Err("invalid recording duration or presentation times".into());
    }
    let tick = |frame: f64| {
        let Some(t) = times else { return frame };
        let at = frame.clamp(0., (t.len() - 1) as f64);
        let i = at as usize;
        (t[i] + (t[at.ceil() as usize] - t[i]) * at.fract()) * HZ
    };
    let strike = kind == "strike";
    let [lo, hi] = if strike {
        bracket
            .filter(|[a, b]| a.is_finite() && b.is_finite() && a <= b)
            .ok_or("missing strike bracket")?
            .map(tick)
    } else {
        [0., 0.]
    };
    let mut lag = None;
    let mut error = None;
    let mut reason = "none";
    let mut candidate = false;
    let mut false_accepts = 0;
    for alarm in alarms {
        let t = tick(number(&alarm["trigger"])?);
        let accepted = alarm["accepted"].as_bool().ok_or("invalid timing state")?;
        if !candidate && (!strike || (lo - 2.0..=hi + 32.).contains(&t)) {
            reason = text(&alarm["reason"])?;
            candidate = true;
            if strike {
                lag = Some(t - hi);
                if accepted {
                    let x = tick(number(&alarm["frame"])?);
                    error = Some(x - x.clamp(lo, hi));
                }
                continue;
            }
        }
        false_accepts += usize::from(accepted);
    }
    Ok(
        json!({"kind":kind,"detected":candidate,"extra":alarms.len()-usize::from(candidate),
        "frame_error":error,"duration_s":seconds,"trigger_lag":lag,"false_timing_accepts":false_accepts,"timing_reason":reason}),
    )
}
fn synthetic(root: &Path, role: &str, results: &Value, model: &str) -> Result<Vec<Value>> {
    if !matches!(role, "train" | "dev" | "test") {
        return Err("unexpected synthetic role".into());
    }
    let inventory = load(&root.join("protocol/streams.json"))?;
    let expected: BTreeSet<_> = map(&inventory)?
        .iter()
        .filter_map(|(k, v)| (v["split"] == role).then_some(k))
        .collect();
    if map(results)?.keys().collect::<BTreeSet<_>>() != expected {
        return Err("predictions missing or repeated".into());
    }
    let mut rows = vec![];
    for (code, arms) in map(results)? {
        let stream = &inventory[code];
        let family = atom(text(&stream["family"])?)?;
        let actions = load(&root.join(format!("keys/{role}/{family}.json")))?;
        let alarms = list(&arms[model])?;
        let mut first = 0.;
        let mut seen = 0;
        for a in list(&actions)? {
            let frames = number(&a["frames"])?;
            let end = first + frames;
            let events: Vec<_> = alarms
                .iter()
                .filter(|x| {
                    x["trigger"]
                        .as_f64()
                        .is_some_and(|v| (first..end).contains(&v))
                })
                .cloned()
                .collect();
            seen += events.len();
            let reference = first + number(&a["frame"])?;
            let mut r = match_alarms(
                &events,
                text(&a["kind"])?,
                Some([reference; 2]),
                frames / HZ,
                None,
            )?;
            for (k, v) in [
                ("event_id", &a["id"]),
                ("family_id", &a["family"]),
                ("club", &a["club"]),
                ("view", &stream["view"]),
                ("tee_mm", &a["teeMM"]),
            ] {
                r[k] = v.clone();
            }
            rows.push(r);
            first = end;
        }
        if first != number(&stream["frames"])? || seen != alarms.len() {
            return Err("prediction outside stream".into());
        }
    }
    Ok(rows)
}
// Bind the roster and every original recording once, then score all arms
// against that same immutable snapshot.
struct Phone<'a> {
    roster: Value,
    results: &'a Value,
}
impl<'a> Phone<'a> {
    fn verified(path: &Path, results: &'a Value) -> Result<Self> {
        let roster = load(path)?;
        let mut expected = map(results)?
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        for rec in list(&roster)? {
            let file = atom(text(&rec["file"])?)?;
            if !expected.remove(file) {
                return Err("wrong phone inventory".into());
            }
            let item = &results[file];
            if digest(
                &path
                    .parent()
                    .ok_or("missing recording directory")?
                    .join("inputs")
                    .join(file),
            )? != item["sha256"]
            {
                return Err("changed recording".into());
            }
        }
        if !expected.is_empty() {
            return Err("wrong phone inventory".into());
        }
        Ok(Self { roster, results })
    }
    fn rows(&self, model: &str) -> Result<Vec<Value>> {
        let mut rows = vec![];
        for rec in list(&self.roster)? {
            let item = &self.results[text(&rec["file"])?];
            let times = list(&item["times"])?
                .iter()
                .map(number)
                .collect::<Result<Vec<_>>>()?;
            let duration = times.last().ok_or("empty video")? - times[0];
            let strike = rec["strike"].as_bool().ok_or("invalid phone action")?;
            let bracket = if strike {
                Some([number(&rec["last_rest"])?, number(&rec["first_departure"])?])
            } else {
                None
            };
            let mut r = match_alarms(
                list(&item["results"][model])?,
                if strike { "strike" } else { "control" },
                bracket,
                duration,
                Some(&times),
            )?;
            for (k, v) in [
                ("event_id", "family"),
                ("family_id", "family"),
                ("view", "view"),
                ("club", "club"),
                ("tee_mm", "tee_mm"),
            ] {
                r[k] = rec[v].clone();
            }
            rows.push(r);
        }
        Ok(rows)
    }
}
pub fn phone(path: &Path, results: &Value, model: &str) -> Result<Vec<Value>> {
    Phone::verified(path, results)?.rows(model)
}

const ASSETS: [&str; 10] = [
    "models/single.npz",
    "models/temporal.npz",
    "models/training.json",
    "models/thresholds.json",
    "protocol/RUN.md",
    "protocol/features.json",
    "protocol/streams.json",
    "protocol/coverage.json",
    "protocol/assets.json",
    "protocol/references.json",
];
fn source() -> Result<Value> {
    Ok(json!({"rust_executable_sha256":digest(&std::env::current_exe()?)?}))
}
/// Freeze the two fitted models and the agreed protocol before scoring.
/// A dated submission retains its original provenance file unchanged.
pub fn freeze(root: &Path) -> Result<()> {
    let mut assets = json!({});
    for file in ASSETS {
        assets[file] = json!(digest(&root.join(file))?);
    }
    let seal = root.join("provenance/study/freeze.sha256");
    if seal.try_exists()? {
        return Err("submission already sealed".into());
    }
    let file = root.join("frozen.json");
    dimple_ios_tools::data::write_new(&file, &json!({"code": source()?, "assets": assets}))?;
    fs::create_dir_all(root.join("provenance/study"))?;
    use std::io::Write;
    writeln!(
        fs::File::create_new(seal)?,
        "{}  frozen.json",
        digest(&file)?
    )?;
    Ok(())
}
/// Check the source seal, then every current asset. The dated study retains
/// source fingerprints from its original environment.
fn verify_frozen(root: &Path) -> Result<()> {
    let expected = fs::read_to_string(root.join("provenance/study/freeze.sha256"))?;
    let file = root.join("frozen.json");
    if expected.split_whitespace().next() != Some(digest(&file)?.as_str()) {
        return Err("changed frozen submission".into());
    }
    let frozen = load(&file)?;
    if map(&frozen["assets"])?.len() != ASSETS.len() || map(&frozen["code"])?.is_empty() {
        return Err("incomplete submission".into());
    }
    if frozen["code"].get("rust_executable_sha256").is_some() && frozen["code"] != source()? {
        return Err("changed executable".into());
    }
    for k in ASSETS {
        if digest(&root.join(k))? != frozen["assets"][k] {
            return Err("changed frozen asset".into());
        }
    }
    Ok(())
}
pub fn score(root: &Path, role: &str, truth: Option<&Path>) -> Result<Value> {
    verify_frozen(root)?;
    if !matches!(role, "dev" | "test" | "real") {
        return Err("invalid evaluation split".into());
    }
    let replay = role == "real";
    let keys = load(&root.join("protocol/references.json"))?;
    if replay {
        if digest(truth.ok_or("missing phone reference")?)? != keys["phone"] {
            return Err("unsealed replay reference".into());
        }
    } else {
        for (k, sha) in map(&keys["keys"])? {
            if let Some(name) = k.strip_prefix(&format!("keys/{role}/")) {
                atom(name)?;
                if digest(&root.join(k))? != *sha {
                    return Err("changed reference".into());
                }
            }
        }
    }
    let dir = root.join("returns").join(role);
    let receipt = load(&dir.join("receipt.json"))?;
    let mut out = json!({});
    let panels = if replay { &["replay"][..] } else { &PANELS[..] };
    for &panel in panels {
        let file = dir.join(format!("{panel}.json"));
        if digest(&file)? != receipt[panel] {
            return Err("changed predictions".into());
        }
        let results = load(&file)?;
        let phone = replay
            .then(|| Phone::verified(truth.unwrap(), &results))
            .transpose()?;
        for model in MODELS {
            let rows = if let Some(phone) = &phone {
                phone.rows(model)?
            } else {
                synthetic(root, role, &results, model)?
            };
            let report = summarize(
                &rows,
                if replay { "replay" } else { "rendered" },
                if replay { "dev" } else { role },
            )?;
            out[format!("{panel}-{model}-rows")] = Value::Array(rows);
            out[format!("{panel}-{model}")] = report;
        }
    }
    Ok(out)
}
