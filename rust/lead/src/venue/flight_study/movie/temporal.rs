//! Recorded development crops and a separate unobserved field reservation.
use super::super::{splits, BTreeMap, BTreeSet};
use super::{
    crops, digest, fs, json, list, read, string, write, Command, Path, Result, Value, P, VIEWS,
};

const SCENARIOS: [&str; 6] = ["ground", "tee", "covered", "practice", "whiff", "setup"];
const ATTEMPTS: [&str; 18] = [
    "slot",
    "event_id",
    "family_id",
    "view",
    "session_id",
    "participant_id",
    "venue_id",
    "day",
    "club",
    "tee_mm",
    "cover",
    "outcome",
    "triggered",
    "clip_sha256",
    "monitor_id",
    "contact_s",
    "clock_uncertainty_ms",
    "notes",
];
const SESSIONS: [&str; 12] = [
    "session_id",
    "view",
    "app_build",
    "model_sha256",
    "unit",
    "fps",
    "scene",
    "light",
    "surface",
    "lens_cm",
    "idle_seconds",
    "false_idle_triggers",
];
fn directory(root: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(root)?;
    Ok(())
}
fn options() -> splits::Options {
    splits::Options {
        require_hashes: true,
        holdouts: BTreeSet::from(["session_id"]),
        ..Default::default()
    }
}
fn setup(row: &Value) -> Result<P> {
    Ok(P::from_array(serde_json::from_value(row["setup"].clone())?))
}
pub fn lineage<'a>(rows: &'a [Value], recipes: &[Value]) -> Result<BTreeMap<&'a str, &'a Value>> {
    splits::check(rows, &options())?;
    let mut lookup = BTreeMap::new();
    for row in rows {
        lookup.insert(string(&row["family_id"])?, row);
    }
    if rows.is_empty() || rows.len() != lookup.len() || lookup.len() != recipes.len() {
        return Err("expected one distinct movie per family".into());
    }
    let mut seen = BTreeSet::new();
    let mut names = BTreeSet::new();
    for r in recipes {
        let family = string(&r["family"])?;
        let row = lookup.get(family).ok_or("unknown recording family")?;
        if !seen.insert(family)
            || row["split"] != "dev"
            || row["modality"] != "phone"
            || row["view"] != r["view"]
        {
            return Err("recipe does not match a unique phone development input".into());
        }
        let name = string(&r["file"])?;
        if !name.strip_suffix(".npz").is_some_and(|s| {
            s.len() == 24
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        }) || !names.insert(name)
        {
            return Err("expected a unique opaque file name".into());
        }
        if digest(Path::new(string(&r["path"])?))? != row["asset_sha256"] {
            return Err("original movie changed".into());
        }
        crops::crop_box(string(&r["view"])?, setup(r)?)?;
    }
    Ok(lookup)
}
fn prepare_using(
    root: &Path,
    mut decode: impl FnMut(&Path, &str, P, &[f64]) -> Result<(Vec<u8>, Vec<f64>)>,
) -> Result<()> {
    let mut rows = splits::read_rows(&root.join("source.jsonl"))?;
    let input = read(&root.join("recipe.json"))?;
    let recipes = list(&input)?;
    let lookup = lineage(&rows, recipes)?;
    let dest = root.join("inputs");
    directory(&dest)?;
    let mut additions = Vec::new();
    let mut diagnostics = Vec::new();
    for recipe in recipes {
        let view = string(&recipe["view"])?;
        let setup = setup(recipe)?;
        let expected: Vec<f64> = serde_json::from_value(recipe["times"].clone())?;
        let (pixels, times) = decode(Path::new(string(&recipe["path"])?), view, setup, &expected)?;
        let file = string(&recipe["file"])?;
        let out = dest.join(file);
        crops::save(&out, &pixels, &times)?;
        let sha = digest(&out)?;
        let mut item = lookup[string(&recipe["family"])?].clone();
        item["dataset"] = json!("temporal-phone");
        item["variant"] = json!("temporal-192");
        item["asset_sha256"] = json!(sha);
        additions.push(item);
        let gaps = times
            .windows(2)
            .filter(|w| w[1] - w[0] > 1.5 / 240.)
            .count();
        diagnostics.push(
            json!({"file":file,"sha256":sha,"view":view,"frames":times.len(),"gaps":gaps,
            "duration":times.last().ok_or("empty movie")?,"box":crops::crop_box(view,setup)?}),
        );
    }
    let original = rows.len();
    rows.extend(additions);
    let audit = splits::check(&rows, &options())?;
    splits::save(&root.join("inventory.jsonl"), &rows[original..])?;
    write(&root.join("crop-check.json"), &audit)?;
    write(&root.join("diagnostics.json"), &Value::Array(diagnostics))
}
pub fn prepare(root: &Path) -> Result<()> {
    prepare_using(root, crops::decode)
}
fn output(path: &Path) -> Result<csv::Writer<fs::File>> {
    Ok(csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(fs::File::create_new(path)?))
}
pub fn reserve(root: &Path, labels: &[String]) -> Result<Value> {
    if labels.len() != 39 || labels.iter().collect::<BTreeSet<_>>().len() != 39 {
        return Err("expected 39 unique picker labels".into());
    }
    directory(root)?;
    let slots = root.join("slots.csv");
    let mut writer = output(&slots)?;
    writer.write_record(["slot", "club", "scenario", "view"])?;
    let mut count = 0;
    for label in labels {
        for scenario in SCENARIOS {
            for view in VIEWS {
                count += 1;
                writer.write_record([
                    &format!("slot-{count:03}"),
                    label.as_str(),
                    scenario,
                    view,
                ])?;
            }
        }
    }
    writer.flush()?;
    for (name, headers) in [
        ("attempts.csv", &ATTEMPTS[..]),
        ("sessions.csv", &SESSIONS[..]),
    ] {
        let mut file = output(&root.join(name))?;
        file.write_record(headers)?;
        file.flush()?;
    }
    let plan = json!({"schema":1,"split":"test","status":"uncollected","observed_at_reservation":0,"slots_sha256":digest(&slots)?,
        "views":VIEWS,"scenarios":SCENARIOS,"planned_view_slots":count});
    write(&root.join("reservation.json"), &plan)?;
    Ok(plan)
}
fn labels() -> Result<Vec<String>> {
    let output = Command::new("node")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args([
            "--input-type=module",
            "-e",
            "import {labels} from './course/bag_events.mjs'; console.log(JSON.stringify(labels))",
        ])
        .output()?;
    if !output.status.success() {
        return Err("cannot read the course engine club picker".into());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}
pub fn run(args: &[String]) -> Result<()> {
    match args {
        [root] => prepare(Path::new(root)),
        [flag, root] if flag == "--reserve" => {
            let plan = reserve(Path::new(root), &labels()?)?;
            println!("{}", serde_json::to_string_pretty(&plan)?);
            Ok(())
        }
        _ => Err("expected temporal-real [--reserve] ROOT".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opaque_crops_use_original_times_and_hashes() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let movie = root.join("example.mov");
        fs::write(&movie, b"development movie")?;
        let mut source = json!({"dataset":"test-input","version":"v1","split":"dev","event_id":"clip","family_id":"clip",
            "day":"2026-12-14","session_id":"s","modality":"phone","view":"trail","asset_sha256":digest(&movie)?});
        let recipe = json!({"path":movie,"family":"clip","file":"0123456789abcdef01234567.npz","view":"trail","times":[0,0.0042],"setup":[540,300]});
        for (key, value) in [
            ("family", "unknown"),
            ("file", "../other.npz"),
            ("view", "behind"),
        ] {
            let mut bad = recipe.clone();
            bad[key] = json!(value);
            assert!(lineage(std::slice::from_ref(&source), &[bad]).is_err());
        }
        let valid =
            |r: &Value| lineage(std::slice::from_ref(r), std::slice::from_ref(&recipe)).is_ok();
        source["split"] = json!("train");
        assert!(!valid(&source));
        source["split"] = json!("dev");
        splits::save(&root.join("source.jsonl"), std::slice::from_ref(&source))?;
        write(&root.join("recipe.json"), &json!([recipe]))?;
        prepare_using(root, |_, _, _, times| {
            Ok((vec![0; 2 * 192 * 192 * 3], times.to_vec()))
        })?;
        let mut data =
            crate::npz::Reader::open(&root.join("inputs").join(string(&recipe["file"])?))?;
        assert_eq!(data.bytes("pixels")?.0, [2, 192, 192, 3]);
        assert_eq!(data.floats("times")?, [0., 0.0042]);
        let summary = read(&root.join("crop-check.json"))?;
        assert_eq!(summary["families"], 1);
        assert_eq!(summary["hashed_assets"], 2);
        fs::write(movie, b"modified movie")?;
        assert!(!valid(&source));
        Ok(())
    }
    #[test]
    fn prospective_slots_have_no_measurements() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("plan");
        let labels = (0..39).map(|i| format!("club {i}")).collect::<Vec<_>>();
        let plan = reserve(&root, &labels)?;
        assert_eq!(plan["status"], "uncollected");
        assert_eq!(plan["observed_at_reservation"], 0);
        assert_eq!(plan["slots_sha256"], digest(&root.join("slots.csv"))?);
        let mut slots = BTreeSet::new();
        let mut records = BTreeSet::new();
        for row in csv::Reader::from_path(root.join("slots.csv"))?.records() {
            let row = row?;
            slots.insert(row[0].to_owned());
            records.insert(row.iter().skip(1).map(str::to_owned).collect::<Vec<_>>());
        }
        assert_eq!(slots.len(), 702);
        assert_eq!(records.len(), 702);
        for name in ["attempts.csv", "sessions.csv"] {
            assert_eq!(
                csv::Reader::from_path(root.join(name))?.records().count(),
                0
            );
        }
        assert!(reserve(&root, &labels).is_err());
        Ok(())
    }
}
