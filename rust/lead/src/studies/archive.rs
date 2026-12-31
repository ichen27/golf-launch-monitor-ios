//! File-based evaluators for the historical camera protocols. These commands
//! never fit a model or launch a retired image generator.
use super::Result;
use dimple_ios_tools::data::write_new;
use lead::{
    spin_evidence::dual,
    venue::{omni_stage::scenes::ground, temporal},
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) fn lie(_: &str, args: &[String]) -> Result<()> {
    let (events, output, arc) = match args {
        [events, output, flag, arc] if flag == "--arc" => (events, output, arc),
        [flag, arc, events, output] if flag == "--arc" => (events, output, arc),
        _ => return Err("omni-lie EVENTS.jsonl NEW_REPORT.json --arc ARC_CHECKOUT".into()),
    };
    let output = Path::new(output);
    if output.try_exists()? {
        return Err("choose a new lie report path".into());
    }
    let rows = dual::data::read_events(Path::new(events))?;
    let (_, report) = ground::audit(&rows, Path::new(arc))?;
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    write_new(output, &report)?;
    println!("{}", report["summary"]);
    Ok(())
}

#[derive(Default)]
struct Audit {
    full: bool,
    exposed: Vec<PathBuf>,
    cameras: Vec<PathBuf>,
}
impl Audit {
    fn parse(mut args: &[String]) -> Result<Self> {
        let mut request = Self::default();
        while let Some((key, rest)) = args.split_first() {
            args = rest;
            let paths = match key.as_str() {
                "--full" => {
                    request.full = true;
                    continue;
                }
                "--camera-assets" => &mut request.cameras,
                "--exposed" => &mut request.exposed,
                _ => return Err(format!("unexpected audit argument {key}").into()),
            };
            while let Some((path, rest)) = args.split_first() {
                if path.starts_with("--") {
                    break;
                }
                paths.push(PathBuf::from(path));
                args = rest;
            }
        }
        Ok(request)
    }
}

pub(super) fn audit(_: &str, args: &[String]) -> Result<()> {
    let (root, tail) = args
        .split_first()
        .filter(|(root, _)| !root.starts_with("--"))
        .ok_or("rtx-audit ROOT [--full] [--camera-assets FILE ...] [--exposed FILE ...]")?;
    let request = Audit::parse(tail)?;
    let report = temporal::plan::edition::audit(
        Path::new(root),
        request.full,
        &request.exposed,
        &request.cameras,
    )?;
    println!("{}", report["main"]);
    Ok(())
}

fn write_scores(root: &Path, role: &str, reports: &Value) -> Result<()> {
    let scores = root.join("scores");
    let target = scores.join(role);
    let reports = reports.as_object().ok_or("missing score reports")?;
    fs::create_dir_all(&scores)?;
    // Finish evaluation and serialization in a private staging directory.
    // Fail if the score directory for this split already exists.
    let stage = tempfile::tempdir_in(&scores)?;
    for (key, item) in reports {
        write_new(&stage.path().join(format!("{key}.json")), item)?;
    }
    fs::create_dir(&target)?;
    for key in reports.keys() {
        let name = format!("{key}.json");
        fs::rename(stage.path().join(&name), target.join(name))?;
    }
    for (key, item) in reports {
        if let Some(views) = item["by_view"].as_object() {
            let (panel, arm) = key.split_once('-').ok_or("invalid panel name")?;
            for (camera, row) in views {
                let timing = &row["timing"];
                println!(
                    "{panel} {arm} {camera} {} {} {} {} {} {}",
                    row["detected"],
                    row["strikes"],
                    row["false_triggers"],
                    timing["n"],
                    timing["within_one"],
                    timing["mae"]
                );
            }
        }
    }
    Ok(())
}
pub(super) fn temporal_score(_: &str, args: &[String]) -> Result<()> {
    let (root, role, truth) = match args {
        [root, role] => (root, role, None),
        [root, role, key, truth] if key == "--truth" => (root, role, Some(Path::new(truth))),
        _ => return Err("temporal-score ROOT dev|test|real [--truth SEALED_FILE]".into()),
    };
    let root = Path::new(root);
    if !matches!(role.as_str(), "dev" | "test" | "real") {
        return Err("invalid temporal evaluation role".into());
    }
    if root.join("scores").join(role).try_exists()? {
        return Err("choose an unscored temporal split".into());
    }
    let reports = temporal::score(root, role, truth)?;
    write_scores(root, role, &reports)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn audit_parser_separates_camera_coverage_from_exposed_sessions() -> Result<()> {
        let request = Audit::parse(
            &["--camera-assets", "a", "b", "--full", "--exposed", "x", "y"].map(str::to_owned),
        )?;
        assert!(request.full);
        assert_eq!(request.cameras, ["a", "b"].map(PathBuf::from));
        assert_eq!(request.exposed, ["x", "y"].map(PathBuf::from));
        assert!(Audit::parse(&["--unknown".to_owned()]).is_err());
        Ok(())
    }
    #[test]
    fn temporal_scores_are_separate_and_never_replaced() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let reports = json!({"covered-single-rows":[{"id":0}],"covered-single":{"by_view":{"lead":{"strikes":1,"timing":{"n":0}}}}});
        write_scores(tmp.path(), "dev", &reports)?;
        assert!(write_scores(tmp.path(), "dev", &json!({})).is_err());
        for (name, wanted) in reports.as_object().unwrap() {
            let path = tmp.path().join("scores/dev").join(format!("{name}.json"));
            assert_eq!(dimple_ios_tools::data::load(&path)?, *wanted);
        }
        assert!(temporal_score("", &[tmp.path().display().to_string(), "real".into()]).is_err());
        assert!(!tmp.path().join("scores/real").exists());
        Ok(())
    }
    #[test]
    fn existing_lie_report_is_checked_before_opening_inputs() -> Result<()> {
        let old = tempfile::NamedTempFile::new()?;
        let result = lie(
            "",
            &[
                "absent".into(),
                old.path().display().to_string(),
                "--arc".into(),
                "arc".into(),
            ],
        );
        assert!(result.unwrap_err().to_string().contains("new lie report"));
        Ok(())
    }
}
