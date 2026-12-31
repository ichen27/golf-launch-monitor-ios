//! Historical studies remain available to reproduce their published controls.
//! An obsolete standalone trainer must never become an active entry point.
use std::{fs, path::Path, process::Command};
const STANDALONE: &str = "
spin_transfer
bag_flight benchmark_pack benchmark_render benchmark_run calibrate camera_study
club_approach clubnet color_scenes color_score color_train compare contact_replay
contact_sensitivity contact_transfer dataset detect dual_ball dual_data dual_features
dual_session dual_study engine_training engine_video field_demo field_render
field_timing field_train flight_field flight_study foam horizontal_views impact_views
indoor_replay indoor_samples indoor_study infer ios_dual ios_export ios_fixture
ios_practice ios_trajectory launch_latency launch_study lead_recovery markers
matched_capture matched_export matched_stage models/deprecated/foam
models/deprecated/fusion models/experimental/club_study models/experimental/clubnet
models/experimental/delivery_audit models/experimental/export_club
models/experimental/spinnet motion_data motion_frames motion_infer motion_study
multiview native_benchmark omni_comparison omni_cycles omni_ground_audit
omni_library_check omni_pathtrace omni_pilot omni_render omni_scenes paired_render
paired_spin_review placement portrait_boost portrait_club portrait_club_adapt
portrait_club_data portrait_club_delivery portrait_club_replay portrait_detector
portrait_detector_export portrait_export portrait_history portrait_native/run
portrait_optical_train portrait_residual portrait_stations portrait_training
pose_synthetic range_camera range_capture range_labels range_stage range_views
rear_height replay report room_blender rtx_ball rtx_ball_export rtx_control rtx_data
rtx_edition rtx_full_export rtx_joint rtx_measurement_export rtx_metrics rtx_register
rtx_replay_fixtures rtx_run rtx_setup rtx_shared rtx_temporal rtx_trigger_export
scale_data scale_score scale_study scale_train score shared_coreml shared_replay
shared_train shortlist shot_bundle shot_replays shot_scenes shot_score shot_train
spin_evidence spinnet stress strike_ball_ml strike_benchmark strike_club_ml
strike_delivery strike_location strike_optical_ml strike_panel strike_spin_trial
strike_twins swing_stage tee_capture tee_registration tee_score tee_study
temporal_cache temporal_capture temporal_data temporal_infer temporal_model
temporal_plan temporal_predict temporal_sequences temporal_stream temporal_train
trail_audit trail_fit trail_room trail_score trail_study trajectory trajectory_data
trajectory_detail trajectory_detect trajectory_net trajectory_precision transfer_study
view_replay whole_ball whole_swing
";
fn remaining(name: &str) -> Option<String> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = if name == "spin_transfer" {
        base
    } else {
        base.join("vision")
    };
    let file = dir.join(name).with_extension("py");
    match fs::read_to_string(file) {
        Ok(source) => Some(source),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => panic!("{name}: {e}"),
    }
}
#[test]
fn archived_scripts_stop_before_imports_or_arguments() {
    for name in STANDALONE.split_whitespace() {
        let Some(source) = remaining(name) else {
            continue;
        };
        let (intro, guard) = source
            .split_once("if __name__ == \"__main__\":")
            .unwrap_or_else(|| panic!("{name} missing standalone guard"));
        assert!(
            guard
                .trim_start()
                .starts_with("raise SystemExit(\"Deprecated. Use coupled-7i-1."),
            "{name}"
        );
        // A module docstring may contain prose that begins with "from".
        // Inspect statements outside the string, including any imports
        // placed before it, even when it spans several lines.
        let mut prefix = intro.trim_start();
        while let Some(comment) = prefix.strip_prefix('#') {
            prefix = comment
                .split_once('\n')
                .map_or("", |(_, body)| body.trim_start());
        }
        for quote in ["\"\"\"", "'''"] {
            if let Some(text) = prefix.strip_prefix(quote) {
                prefix = text
                    .split_once(quote)
                    .unwrap_or_else(|| panic!("{name} unclosed docstring"))
                    .1;
                break;
            }
        }
        assert!(
            prefix.lines().all(|s| {
                let line = s.trim();
                line.is_empty()
                    || line.starts_with('#')
                    || line.starts_with("from __future__ import ")
            }),
            "{name} executes before its guard: {prefix}"
        );
    }
}

#[test]
fn retired_training_helpers_keep_early_rejections() {
    for (name, op) in [
        ("bag_flight", "train"),
        ("coverage_report", "compare_transfer"),
        ("coverage_report", "report"),
        ("dual_model", "train"),
        ("flight_field", "predict"),
        ("flight_observations", "fit"),
        ("flight_study", "train"),
        ("native_benchmark", "compare"),
        ("rtx_control", "train"),
        ("rtx_register", "train"),
        ("rtx_metrics", "train"),
        ("shared_train", "train"),
        ("trail_study", "fit"),
        ("transfer_detector", "learn"),
        ("models/deprecated/foam", "train"),
    ] {
        let Some(source) = remaining(name) else {
            continue;
        };
        let helper = source
            .split_once(&format!("def {op}("))
            .unwrap_or_else(|| panic!("{name}.{op}"))
            .1;
        let block = helper.split("\ndef ").next().unwrap();
        assert!(
            block.contains("deprecated(") && !block.contains("_archived("),
            "{name}.{op}"
        );
    }
    if let Some(source) = remaining("coverage_report") {
        assert!(source.contains("deprecated(\"paired example generation and foam transfer\")"));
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
