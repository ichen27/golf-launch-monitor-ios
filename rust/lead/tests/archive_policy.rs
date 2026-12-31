//! Historical studies remain available to reproduce their published controls.
//! An obsolete standalone trainer must never become an active entry point.
use std::{fs, path::Path, process::Command};

fn python_source(file: &str) -> bool {
    let extension = file
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());
    matches!(
        extension.as_deref(),
        Some("py" | "pyc" | "pyo" | "pyw" | "pyx" | "pyi" | "ipynb")
    )
}

fn check_commands(file: &str, source: &str) {
    for line in source.lines().map(str::trim_start) {
        if line.starts_with('#') && !line.starts_with("#!") {
            continue;
        }
        for token in line.split_whitespace() {
            let command = token
                .trim_matches(['\'', '"', ';'])
                .rsplit('/')
                .next()
                .unwrap();
            let name = command.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
            assert!(
                !line.contains("setup-python") && !matches!(name, "python" | "pip" | "uv" | "ruff"),
                "unexpected tool in {file}: {line}"
            );
        }
    }
}

#[test]
fn migrated_sources_and_ci_do_not_run_a_python_interpreter() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for file in ["ci/run.sh", ".github/workflows/checks.yml"] {
        check_commands(file, &fs::read_to_string(root.join(file)).unwrap());
    }
    // Only inspect tracked paths. A developer may have local datasets,
    // SDKs or an old environment in their checkout.
    if !root.join(".git").exists() {
        return;
    }
    let files = Command::new("git")
        .current_dir(&root)
        .args(["ls-files", "-z"])
        .output()
        .unwrap();
    assert!(files.status.success());
    let names = String::from_utf8(files.stdout).unwrap();
    for file in names.split('\0').filter(|f| !f.is_empty()) {
        let path = Path::new(file);
        if !root.join(path).is_file() {
            continue;
        }
        assert!(
            !python_source(file),
            "Port {file} to Rust and add a regression"
        );
        if file.ends_with(".sh") {
            check_commands(file, &fs::read_to_string(root.join(path)).unwrap());
        } else if file.ends_with(".zip") {
            let archive = zip::ZipArchive::new(fs::File::open(root.join(path)).unwrap()).unwrap();
            for name in archive.file_names() {
                assert!(!python_source(name), "{file} still bundles {name}");
            }
        }
    }
}

#[test]
fn archived_fits_cannot_write_outputs_through_the_replay_cli() {
    let dir = tempfile::tempdir().unwrap();
    for (tool, op) in [
        ("flight-study", "train"),
        ("flight-field", "predict"),
        ("coverage-report", "--compare-transfer"),
        ("coverage-report", "report"),
        ("rtx-register", "fit"),
        ("rtx-data", "legacy"),
        ("rtx-control", "train"),
        ("spin-transfer", "train"),
        ("dual-model", "train"),
        ("portrait-boost", "fit"),
        ("portrait-training", "fit"),
        ("portrait-residual", "fit"),
        ("portrait-history", "fit"),
        ("shared-train", "train"),
        ("dataset", "--help"),
    ] {
        let status = Command::new(env!("CARGO_BIN_EXE_lead"))
            .current_dir(dir.path())
            .args([tool, op, "legacy"])
            .output()
            .unwrap();
        assert!(
            !status.status.success() && !status.stderr.is_empty(),
            "{tool} {op}"
        );
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    }
}

#[test]
fn retired_paired_camera_and_model_commands_stop_before_reading_inputs() {
    // Exercise both the old zero-argument entry point and its explicit
    // loader with its two arguments. A missing input must never be the
    // reason the command stops, even for otherwise valid argument counts.
    let dir = tempfile::tempdir().unwrap();
    for (tool, op, paths) in [
        ("paired-native", "", 0),
        ("paired-native", "load", 2),
        ("native-detector-eval", "synthetic", 1),
        ("native-detector-sweep", "select", 2),
        ("expansion-fit", "run", 6),
        ("native-fast", "augmentation", 1),
        ("native-fast", "train", 6),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lead"));
        command.current_dir(dir.path()).arg(tool);
        if !op.is_empty() {
            command.arg(op);
        }
        let output = command
            .args(std::iter::repeat_n("invalid-legacy-input", paths))
            .output()
            .unwrap();
        let reason = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{tool} {op}");
        assert!(
            reason.contains("expected ")
                || reason.contains("usage:")
                || reason.to_lowercase().contains("deprecated"),
            "{tool} {op} reached a loader: {reason}"
        );
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    }
}
