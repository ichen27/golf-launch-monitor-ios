use super::*;

const HYBRID_PIN: &str = "6c00192854a26f871ecaed902903c8ac2486f60942af8d1d38a6a11495e3f850";
const ARCH_PIN: &str = "9fe11036c887adf6a41647acd74713e0d33a49a143a4fed47ea1d9a1ca40dd63";

struct Temp(PathBuf);
impl Temp {
    fn new() -> Result<Self> {
        let root = std::env::temp_dir().join(format!(
            "lead-study-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&root)?;
        Ok(Self(root))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn export(i: usize) -> Value {
    let raw = json!({"id":format!("test-{i}"),"reducedAccuracy":null,"playerDexterity":"Right","clubSpeed":36.,"attackAngle":-3,"clubPath":0,"faceAngle":0,"dynamicLoft":24,"impactOffset":0,"impactHeight":0.002,"ballSpeed":48.0,"launchAngle":17,"launchDirection":1,"spinRate":4820,"spinAxis":3});
    let norm = json!({"kind":"Normalized","ballSpeed":48.,"launchAngle":17,"launchDirection":1,"spinRate":4820,"spinAxis":3,
        "reducedAccuracy":null,"carry":139,"carrySide":2,"total":154,"maxHeight":24,"hangTime":5,"landingAngle":39});
    json!({"kind":"SIMULATOR","time":format!("2025-11-{i:02}T18:00:00Z"),"strokes":[{"club":"7Iron","measurement":raw,"normalizedMeasurement":norm}]})
}

#[test]
fn raw_units_and_normalized_frames_never_fill_invalid_labels() -> Result<()> {
    let temp = Temp::new()?;
    let dir = &temp.0;
    let mut files = String::new();
    for i in 1..=4 {
        let mut data = export(i);
        let stroke = &mut data["strokes"][0];
        match i {
            2 => stroke["normalizedMeasurement"]["total"] = Value::Null,
            3 => stroke["measurement"]["reducedAccuracy"] = json!(["SpinRate"]),
            4 => stroke["normalizedMeasurement"]["reducedAccuracy"] = json!(["Carry"]),
            _ => (),
        }
        fs::write(dir.join(format!("{i}.json")), encode(&data)?)?;
        files.push_str(&format!("{i}.json\n"));
    }
    let paths = dir.join("paths.txt");
    fs::write(&paths, &files)?;
    let folder = dir.join("inventory");
    let summary = evidence::write_inventory(&paths, &folder, None)?;
    let (rows, info) = inventory(&folder)?;
    assert_eq!(summary["shots_sha256"], info["shots_sha256"]);
    assert_eq!(rows[0]["normalized"][0], 48. / 0.44704);
    assert_eq!(rows[0]["normalized"][7], 24. / 0.3048);
    let parsed = super::super::tests::parse(&rows);
    assert!((Stage::Ground.target(&parsed[0])?[0] - 15. / 0.9144).abs() < 1e-10);
    assert!(!parsed[1].ground && parsed[1].air.is_some());
    assert!(parsed[2].impact.is_none() && parsed[2].air.is_none());
    assert_eq!(rows[2]["impact_velocity_candidate"], true);
    assert!(parsed[3].impact.is_some() && parsed[3].air.is_none());
    fs::write(&paths, format!("{files}1.json\n"))?;
    assert!(evidence::write_inventory(&paths, &dir.join("duplicate"), None).is_err());
    fs::write(dir.join("2.json"), encode(&export(4))?)?;
    assert!(inventory(&folder).is_err());
    Ok(())
}

#[test]
fn manifest_pin_file_integrity_and_new_dates() -> Result<()> {
    let temp = Temp::new()?;
    let dir = &temp.0;
    let mut info = json!({"coverage":{"attempts":2}});
    write(
        dir,
        "folds.json",
        &json!({"a":["2025-11-01",0],"b":["2025-11-02",-1]}),
        &mut info,
    )?;
    let split = json!({"transfer_from":"2025-11-02","dates":{"2025-11-01":0,"2025-11-02":-1},"folds_sha256":info["outputs"]["folds.json"]});
    write(dir, "split.json", &split, &mut info)?;
    for name in ["impact", "air", "ground", "transfer"] {
        write(dir, &format!("{name}.json"), &json!({}), &mut info)?;
    }
    let choices = json!({"impact":"physics","air":"physics","ground":"fairway"});
    write(dir, "choices.json", &choices, &mut info)?;
    let mut model = physics();
    model["schema"] = json!(HYBRID);
    for (file, day) in [
        ("frozen.json", "2025-11-01"),
        ("candidate.json", "2025-11-02"),
    ] {
        model["last_date"] = json!(day);
        for stage in STAGES {
            model["models"][stage.key()]["dates"] = json!([day]);
        }
        write(dir, file, &model, &mut info)?;
    }
    let manifest = encode(&info)?;
    fs::write(dir.join("manifest.json"), &manifest)?;
    let pin = digest(&manifest);
    assert!(Archive::open(dir, "incorrect", false).is_err());
    assert!(Archive::open(dir, &pin, true).is_err());
    let archive = Archive::open(dir, &pin, false)?;
    let mut r = super::super::tests::example(0);
    assert_eq!(archive.score(&[r.clone()])?["coverage"]["attempts"], 1);
    r["key"] = json!("a");
    assert!(archive.score(&[r.clone()]).is_err());
    r["key"] = json!("never-seen");
    r["date"] = json!("2025-11-02");
    assert!(archive.score(&[r]).is_err());
    assert!(archive.score(&[]).is_err());
    fs::remove_file(dir.join("choices.json"))?;
    write(dir, "choices.json", &base_choices(), &mut info)?;
    let incompatible = encode(&info)?;
    fs::write(dir.join("manifest.json"), &incompatible)?;
    assert!(Archive::open(dir, &digest(&incompatible), false).is_err());
    fs::write(dir.join("manifest.json"), &manifest)?;
    fs::write(dir.join("choices.json"), encode(&choices)?)?;
    fs::write(dir.join("candidate.json"), "{}")?;
    assert!(Archive::open(dir, &pin, false).is_err());
    assert!(private_output(&dir.join("manifest.json")).is_err());
    fs::create_dir(dir.join(".git"))?;
    assert!(private_output(&dir.join("private-fits.json")).is_err());
    Ok(())
}

// Compare the frozen pipeline on every historical transfer shot. A changed
// date win on a numerical tie is distinct from a changed metric or read count.
fn check(actual: &Value, expected: &Value, path: &str) -> usize {
    if let Some(fields) = actual.as_object() {
        return fields
            .iter()
            .map(|(k, v)| {
                assert!(expected.get(k).is_some(), "unexpected {path}/{k}");
                check(v, &expected[k], &format!("{path}/{k}"))
            })
            .sum();
    }
    if path.contains("/dates_better/") {
        assert_eq!(actual, expected, "{path}");
        return 0;
    }
    if let (Some(a), Some(b)) = (actual.as_f64(), expected.as_f64()) {
        assert!((a - b).abs() < 1e-7, "{path}: {a} vs {b}");
        1
    } else {
        assert_eq!(actual, expected, "{path}");
        0
    }
}

#[test]
#[ignore = "requires original evidence, hybrid and architecture manifests"]
fn frozen_transfer_and_full_inventory() -> Result<()> {
    let root = PathBuf::from(std::env::var("LEAD_EVIDENCE")?);
    let runs = PathBuf::from(std::env::var("LEAD_RUNS")?);
    let (rows, info) = inventory(&root.join("evidence-v1"))?;
    let old = Archive::open(&runs.join("dec29-04"), HYBRID_PIN, false)?;
    let new = Archive::open(&runs.join("architecture-03"), ARCH_PIN, true)?;
    let folds = super::super::super::run::partition(&rows, "2026-12-20")?;
    let signature = digest(&encode(&json!(folds))?);
    old.check_reference(&info, &signature)?;
    assert_eq!(new.folds, folds);
    assert!(old.score(&rows).is_err() && new.score(&rows).is_err());
    let plan: Plan = folds.values().cloned().collect();
    let later = rows
        .iter()
        .filter(|r| folds[r["key"].as_str().unwrap()].1 < 0)
        .map(|r| Attempt::parse_transfer(r, &plan))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let test = later.iter().collect::<Vec<_>>();
    assert_eq!(stats::coverage(&test), new.files["split.json"]["transfer"]);
    let x = inputs(&test);
    let mut altered = new.files["candidate.json"].clone();
    let cutoff = altered["last_date"].as_str().unwrap().to_owned();
    altered["alternate_impact"]["dates"] = json!(["2099-12-31"]);
    assert!(validate(&altered, true, &cutoff).is_err());
    for (run, control, count) in [
        (&old, None, 6796),
        (&new, Some(&old.files["frozen.json"]), 7513),
    ] {
        let report = evaluation::evaluate(&test, &run.files["frozen.json"], control, None)?;
        assert_eq!(report["chain"]["same_launch"], 103);
        let checked = check(&report, &run.files["transfer.json"], "transfer");
        assert_eq!(checked, count);
        eprintln!("Matched {checked} historical transfer metrics and counts");
        let model = &run.files["candidate.json"];
        let full = pipeline(model, &x)?;
        for (i, shot) in full.into_iter().enumerate() {
            let single = pipeline(model, &x[i..=i])?.remove(0);
            assert_eq!(shot.record(), single.record());
        }
    }
    Ok(())
}

#[test]
fn generation_cutoff_and_later_shots_use_distinct_evidence() -> Result<()> {
    use crate::impact::prospective;
    let temp = Temp::new()?;
    let dir = &temp.0;
    let mut paths = vec![];
    for i in 1..=10 {
        let mut data = export(i);
        let stroke = &mut data["strokes"][0];
        if i % 2 == 1 {
            stroke["club"] = json!("Driver");
        }
        if i == 7 {
            stroke["measurement"]["reducedAccuracy"] = json!(["SpinRate"]);
        }
        fs::write(dir.join(format!("{i}.json")), encode(&data)?)?;
        paths.push(format!("{i}.json"));
    }
    let mut groups = vec![];
    for (name, files) in [("all", &paths[..]), ("later", &paths[8..])] {
        let list = dir.join(format!("{name}.txt"));
        fs::write(&list, files.join("\n"))?;
        let group = dir.join(name);
        evidence::write_inventory(&list, &group, None)?;
        groups.push(group);
    }
    let scenarios = dir.join("choices.json");
    fs::write(
        &scenarios,
        encode(&json!({"tsi3":"combined","stealth_plus":"combined","pro241":"combined"}))?,
    )?;
    let out = dir.join("fit");
    let sources = groups[0].join("paths.txt");
    assert!(scene_fit::fit(&groups[0], &sources, "2025-11-16", &scenarios, &out).is_err());
    scene_fit::fit(&groups[0], &sources, "2025-11-08", &scenarios, &out)?;
    let frozen: Value = serde_json::from_slice(&fs::read(out.join("fit.json"))?)?;
    assert_eq!(frozen["coverage"]["attempts"], 8);
    assert_eq!(frozen["control"]["rows"], 7);
    assert_eq!(frozen["partial"]["rows"], 8);
    let report = dir.join("report.json");
    assert!(prospective::run(&out, &groups[0], &report).is_err());
    assert!(!report.exists());
    prospective::run(&out, &groups[1], &report)?;
    let results: Value = serde_json::from_slice(&fs::read(report)?)?;
    assert_eq!(results["coverage"]["attempts"], 2);
    for key in ["tsi3", "stealth_plus", "pro241"] {
        for mode in ["contact_gear", "response", "speed"] {
            assert_eq!(
                results["heads"][key]["impact"][mode]["overall"]["reads"], 1,
                "{key} {mode}"
            );
        }
    }
    Ok(())
}
