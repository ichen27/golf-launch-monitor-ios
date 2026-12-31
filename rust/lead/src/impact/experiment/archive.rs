//! The digest of the original manifest is supplied independently. Checking
//! only hashes read from the same mutable folder would allow a silent refit.
use super::*;
use jiff::civil::Date;
use std::path::PathBuf;

type Files = BTreeMap<String, Value>;

fn inventory(folder: &Path) -> Result<(Vec<Value>, Value)> {
    let s = evidence::verify(folder)?;
    let bytes = fs::read(folder.join("shots.jsonl"))?;
    verified(&bytes, &s["shots_sha256"], "shots.jsonl")?;
    let mut rows = std::str::from_utf8(&bytes)?
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<serde_json::Result<Vec<_>>>()?;
    join(&mut rows, &folder.join("paths.txt"), &s["sources_sha256"])?;
    if rows.is_empty() {
        return Err("empty evidence".into());
    }
    Ok((
        rows,
        json!({"shots_sha256":s["shots_sha256"],"sources_sha256":s["sources_sha256"]}),
    ))
}

fn validate(bundle: &Value, architecture: bool, last: &str) -> Result<()> {
    if bundle["schema"] != if architecture { ARCH } else { HYBRID } || bundle["last_date"] != last {
        return Err("incompatible model schema or training cutoff".into());
    }
    let valid_dates = |model: &Value| {
        model["dates"].as_array().is_some_and(|days| {
            !days.is_empty()
                && days.iter().all(|day| {
                    day.as_str()
                        .is_some_and(|x| x <= last && x.parse::<Date>().is_ok())
                })
        })
    };
    for stage in STAGES {
        let model = &bundle["models"][stage.key()];
        let name = model["variant"].as_str().ok_or("missing model name")?;
        if !stage.variants(architecture).iter().any(|t| t.0 == name)
            || model["state"]["name"] != name.trim_end_matches("+velocity")
            || model["state"]["converged"] == false
            || !valid_dates(model)
        {
            return Err(format!("invalid or unfinished {name} model").into());
        }
    }
    if !bundle["alternate_impact"].is_null() {
        let extra = &bundle["alternate_impact"];
        if !architecture
            || !valid_dates(extra)
            || extra["state"]["name"] != extra["variant"]
            || extra["state"]["converged"] == false
            || !Stage::Impact
                .variants(true)
                .iter()
                .any(|t| t.0 == extra["variant"])
        {
            return Err("invalid alternate impact".into());
        }
    }
    Ok(())
}

struct Archive {
    manifest: Value,
    files: Files,
    folds: Folds,
}

impl Archive {
    fn open(dir: &Path, pin: &str, architecture: bool) -> Result<Self> {
        let bytes = fs::read(dir.join("manifest.json"))?;
        if digest(&bytes) != pin {
            return Err("unexpected study manifest".into());
        }
        let manifest: Value = serde_json::from_slice(&bytes)?;
        let mut files = Files::new();
        for (name, hash) in manifest["outputs"].as_object().ok_or("missing outputs")? {
            if Path::new(name).file_name().and_then(|v| v.to_str()) != Some(name)
                || !name.ends_with(".json")
            {
                return Err("invalid output name".into());
            }
            let bytes = fs::read(dir.join(name))?;
            verified(&bytes, hash, name)?;
            files.insert(name.clone(), serde_json::from_slice(&bytes)?);
        }
        for name in [
            "candidate",
            "frozen",
            "choices",
            "folds",
            "split",
            "air",
            "ground",
            "impact",
            "transfer",
        ] {
            if !files.contains_key(&format!("{name}.json")) {
                return Err(format!("missing {name}").into());
            }
        }
        let folds: Folds = serde_json::from_value(files["folds.json"].clone())?;
        let split = &files["split.json"];
        let plan: Plan = serde_json::from_value(split["dates"].clone())?;
        let start = split["transfer_from"]
            .as_str()
            .ok_or("missing transfer date")?
            .parse::<Date>()?;
        if split["folds_sha256"] != manifest["outputs"]["folds.json"]
            || manifest["coverage"]["attempts"] != folds.len()
            || folds
                .iter()
                .any(|(k, (d, f))| k.is_empty() || plan.get(d) != Some(f))
            || plan.len()
                != folds
                    .values()
                    .map(|(d, _)| d)
                    .collect::<BTreeSet<_>>()
                    .len()
        {
            return Err("inconsistent folds or coverage".into());
        }
        for (date, &fold) in &plan {
            if fold < -1 || (date.parse::<Date>()? >= start) != (fold == -1) {
                return Err("invalid transfer split".into());
            }
        }
        let last = plan.keys().last().ok_or("empty folds")?;
        let cutoff = plan
            .iter()
            .rev()
            .find(|(_, f)| **f >= 0)
            .ok_or("no development folds")?
            .0;
        if last == cutoff {
            return Err("no transfer folds".into());
        }
        validate(&files["candidate.json"], architecture, last)?;
        validate(&files["frozen.json"], architecture, cutoff)?;
        let choices = &files["choices.json"];
        let stages = if architecture {
            &choices["stages"]
        } else {
            choices
        };
        for file in ["candidate.json", "frozen.json"] {
            let bundle = &files[file];
            if STAGES
                .iter()
                .any(|stage| bundle["models"][stage.key()]["variant"] != stages[stage.key()])
            {
                return Err(format!("model choices differ in {file}").into());
            }
            if architecture {
                let expected = choices["landing_impact"]
                    .as_str()
                    .filter(|name| *name != Stage::Impact.control() && stages["impact"] != *name);
                if bundle["alternate_impact"]["variant"].as_str() != expected {
                    return Err(format!("alternate impact differs in {file}").into());
                }
            }
        }
        if architecture {
            let control = files.get("control.json").ok_or("missing control")?;
            validate(control, false, last)?;
            if STAGES
                .iter()
                .any(|s| control["models"][s.key()]["variant"] != s.control())
            {
                return Err("unexpected incumbent".into());
            }
        }
        Ok(Self {
            manifest,
            files,
            folds,
        })
    }

    fn check_reference(&self, info: &Value, signature: &str) -> Result<()> {
        if self.manifest["shots_sha256"] != info["shots_sha256"]
            || self.manifest["sources_sha256"] != info["sources_sha256"]
            || self.manifest["outputs"]["folds.json"] != signature
            || self.files["choices.json"] != base_choices()
        {
            return Err("reference inventory, split or controls differ".into());
        }
        Ok(())
    }

    fn score(&self, rows: &[Value]) -> Result<Value> {
        let mut plan = Plan::new();
        for r in rows {
            if self
                .folds
                .contains_key(r["key"].as_str().ok_or("missing shot key")?)
            {
                return Err("reused training shot".into());
            }
            plan.insert(r["date"].as_str().ok_or("missing date")?.to_owned(), -1);
        }
        let attempts = rows
            .iter()
            .map(|r| Attempt::parse_transfer(r, &plan))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let test = attempts.iter().collect::<Vec<_>>();
        let result = evaluation::evaluate(
            &test,
            &self.files["candidate.json"],
            self.files.get("control.json"),
            None,
        )?;
        Ok(json!({"coverage":stats::coverage(&test),"scores":result}))
    }
}

fn encode(value: &Value) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn private_output(path: &Path) -> Result<PathBuf> {
    let parent = path.parent().ok_or("expected output path")?;
    let dir = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    }
    .canonicalize()?;
    if dir.ancestors().any(|p| p.join(".git").exists()) {
        return Err("keep private study outputs outside Git".into());
    }
    let out = dir.join(path.file_name().ok_or("missing output name")?);
    if out.try_exists()? {
        return Err("choose a fresh output path".into());
    }
    Ok(out)
}

fn write(out: &Path, name: &str, value: &Value, info: &mut Value) -> Result<()> {
    let bytes = encode(value)?;
    save(&out.join(name), &bytes)?;
    info["outputs"][name] = json!(digest(&bytes));
    Ok(())
}

fn train(
    architecture: bool,
    folder: &Path,
    start: &str,
    out: &Path,
    reference: Option<(&Path, &str)>,
) -> Result<()> {
    let out = private_output(out)?;
    let (rows, mut info) = inventory(folder)?;
    let mut directory = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        directory.mode(0o700);
    }
    directory.create(&out)?;
    let folds = super::super::run::partition(&rows, start)?;
    let plan: Plan = folds.values().cloned().collect();
    let attempts = rows
        .iter()
        .map(|r| {
            let date = r["date"].as_str().ok_or("missing date")?;
            if plan.get(date) == Some(&-1) {
                Attempt::parse_transfer(r, &plan)
            } else {
                Attempt::parse(r, &plan)
            }
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let all = attempts.iter().collect::<Vec<_>>();
    let (dev, later): (Vec<_>, Vec<_>) = all.iter().copied().partition(|r| r.fold >= 0);
    info["coverage"] = stats::coverage(&all);
    info["implementation"] = json!("lead-rust-studies-v1");
    info["executable_sha256"] = json!(digest(&fs::read(std::env::current_exe()?)?));
    write(&out, "folds.json", &json!(folds), &mut info)?;
    let signature = info["outputs"]["folds.json"].as_str().unwrap().to_owned();
    let previous = if let Some((dir, pin)) = reference {
        let run = Archive::open(dir, pin, false)?;
        run.check_reference(&info, &signature)?;
        info["reference_sha256"] = json!(pin);
        Some(run)
    } else {
        None
    };
    let mut split = json!({"folds_sha256":signature,"transfer_from":start,"dates":plan,
        "development":stats::coverage(&dev),"transfer":stats::coverage(&later)});
    if architecture {
        split["controls"] = base_choices();
        split["seeds"] = json!(SEEDS);
    }
    write(&out, "split.json", &split, &mut info)?;
    let mut choices = json!({});
    let mut alternate = None;
    for stage in STAGES {
        let k = stage.key();
        let law = if architecture {
            Stage::Air.control()
        } else {
            choices["air"].as_str().unwrap_or(Stage::Air.control())
        };
        let trial = compare::compare(stage, &dev, architecture, law)?;
        if let Some(run) = &previous {
            let old = &run.files[&format!("{k}.json")]["scores"][stage.control()];
            let new = &trial["scores"][stage.control()];
            let a = old["objective"]
                .as_f64()
                .ok_or("missing reference objective")?;
            let b = new["objective"]
                .as_f64()
                .ok_or("missing control objective")?;
            if (a - b).abs() > 1e-8 + 1e-7 * a.abs()
                || old["overall"]["no_reads"] != new["no_reads"]
            {
                return Err(format!("{k} control did not reproduce: {a} vs {b}").into());
            }
        }
        choices[k] = trial["choice"].clone();
        if architecture && stage == Stage::Impact {
            alternate = compare::alternate(&trial).map(str::to_owned);
        }
        write(&out, &format!("{k}.json"), &trial, &mut info)?;
        eprintln!("{k} selected {}", choices[k]);
    }
    let selection = if architecture {
        json!({"stages":choices,"landing_impact":alternate})
    } else {
        choices.clone()
    };
    write(&out, "choices.json", &selection, &mut info)?;
    let control = |rows: &Rows<'_>, file: &str| -> Result<Value> {
        if let Some(run) = &previous {
            Ok(run.files[file].clone())
        } else {
            compare::bundle(rows, &base_choices(), false, None)
        }
    };
    let frozen = compare::bundle(&dev, &choices, architecture, alternate.as_deref())?;
    write(&out, "frozen.json", &frozen, &mut info)?;
    let frozen: Value = serde_json::from_slice(&fs::read(out.join("frozen.json"))?)?;
    let base = architecture
        .then(|| control(&dev, "frozen.json"))
        .transpose()?;
    let transfer =
        evaluation::evaluate(&later, &frozen, base.as_ref(), architecture.then_some(&dev))?;
    write(&out, "transfer.json", &transfer, &mut info)?;
    // No transfer label is visible to the full refit until scoring is complete.
    let candidate = compare::bundle(&all, &choices, architecture, alternate.as_deref())?;
    write(&out, "candidate.json", &candidate, &mut info)?;
    if architecture {
        write(
            &out,
            "control.json",
            &control(&all, "candidate.json")?,
            &mut info,
        )?;
    }
    let manifest = encode(&info)?;
    save(&out.join("manifest.json"), &manifest)?;
    let pin = digest(&manifest);
    Archive::open(&out, &pin, architecture)?;
    println!("{pin}");
    Ok(())
}

pub fn run(command: &str, args: &[String]) -> Result<()> {
    let arch = command == "architecture";
    match args {
        [op, folder, start, out] if op == "train" => {
            train(arch, folder.as_ref(), start, out.as_ref(), None)
        }
        [op, folder, start, out, reference, pin] if arch && op == "train" => train(
            true, folder.as_ref(), start, out.as_ref(), Some((reference.as_ref(), pin)),
        ),
        [op, dir, pin, evidence, out] if op == "score" => {
            let out = private_output(out.as_ref())?;
            let run = Archive::open(dir.as_ref(), pin, arch)?;
            let (rows, mut info) = inventory(evidence.as_ref())?;
            let report = run.score(&rows)?;
            info["run_sha256"] = json!(pin);
            info["coverage"] = report["coverage"].clone();
            info["scores"] = report["scores"].clone();
            save(&out, &encode(&info)?)
        }
        [op, dir, pin, input] if op == "predict" => {
            let run = Archive::open(dir.as_ref(), pin, arch)?;
            let deliveries: Vec<Value> = serde_json::from_slice(&fs::read(input)?)?;
            let x: Vec<_> = deliveries.iter().map(project).collect();
            for shot in pipeline(&run.files["candidate.json"], &x)? {
                println!("{}", shot.record());
            }
            Ok(())
        }
        _ => Err(format!(
            "expected {command} train EVIDENCE TRANSFER_FROM NEW_DIR{} | score RUN PIN NEW_EVIDENCE NEW_REPORT | predict RUN PIN DELIVERIES",
            if arch { " [HYBRID_DIR PIN]" } else { "" }
        ).into()),
    }
}

#[cfg(test)]
mod tests;
