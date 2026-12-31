# Local validation · 2026-12-12

This is the original test inventory. Current flight, camera, preview and chart regressions live under [rust/lead](../rust/lead/src). Run them with `cargo test --locked --manifest-path rust/lead/Cargo.toml`.

The full Python environment passed 41 tests, including the graphics and training checks. The iPhone simulator passed nine native tests and two UI tests with the evaluation models. The same app suites also passed in collection mode on a clean source export. The [original test guide](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/176896f90815bb9222203a8adfaeb4d6b4e931ce/docs/VALIDATION.md) records the historical Python suite. See the [reproduction steps](RESULTS.md).

Both MP4 demonstrations and all six MOV fixtures decoded end to end. Chrome rendered the three SVG figures and ran the placement, motion and flight HTML files offline. The 10 cm height replay reproduced the saved trial results. Re-scoring the two motion sets and both placement sets reproduced their summaries.

The device release compiled without signing. The Mac Catalyst build launched. The simulator logged thread priority warnings while analyzing clips. Physical capture, on-device latency and paired real-ball accuracy remain untested.

## Python

- `test_analytics.AnalyticsTests.test_camera_counts_include_missed_strikes`
- `test_analytics.AnalyticsTests.test_charts_match_archived_results`
- `test_analytics.AnalyticsTests.test_foam_counts_and_error_columns`
- `test_analytics.AnalyticsTests.test_local_document_links`
- `test_analytics.AnalyticsTests.test_marker_scores`
- `test_analytics.AnalyticsTests.test_motion_predictions_match_scorecards`
- `test_analytics.AnalyticsTests.test_no_empirical_rows_in_synthetic_audits`
- `test_foam.FoamTests.test_rebound_changes_only_foam`
- `test_foam.FoamTests.test_regulation_agrees_with_independent_collision`
- `test_foam.FoamTests.test_spin_unavailable_has_no_privileged_inputs`
- `test_launch_model.CorrectionTests.test_bounded_and_abstains`
- `test_launch_model.LaunchStudyTests.test_identical_coverage_and_miss_accounting`
- `test_launch_model.LaunchStudyTests.test_learn_and_score_known_correction`
- `test_launch_model.LaunchStudyTests.test_reject_leakage_and_unpaired_views`
- `test_motion.DeliveryTests.test_collision`
- `test_motion.DeliveryTests.test_head_center_derivative_and_contact`
- `test_motion.DeliveryTests.test_no_reads_and_late_windows`
- `test_motion.DeliveryTests.test_report_consistency`
- `test_motion.OpticalTests.test_known_rotation_from_pixels`
- `test_motion.OpticalTests.test_stationary_and_blank`
- `test_motion.OpticalTests.test_texture_and_crop`
- `test_motion.OpticalTests.test_veto`
- `test_placement.PlacementPixelTests.test_reject_unpaired_grid`
- `test_placement.PlacementPixelTests.test_rolling_distorted_camera_centers`
- `test_placement.PlacementTests.test_diagonal_and_side_motion_with_false_highlight`
- `test_placement.PlacementTests.test_static_clutter_does_not_launch`
- `test_preview.PreviewTests.test_calibrated_preview`
- `test_research.SimulationTests.test_invalid`
- `test_research.SimulationTests.test_low_launch`
- `test_research.SimulationTests.test_matches_vacuum_solution`
- `test_research.SimulationTests.test_screening_and_duplicate_detection`
- `test_research.SimulationTests.test_spin_predictions_do_not_use_target_spin`
- `test_research.SimulationTests.test_symmetry_and_batch`
- `test_research.SimulationTests.test_trace_and_convergence`
- `test_research.SimulationTests.test_track_learning_and_saved_weights`
- `test_vision.GeometryTests.test_abstention`
- `test_vision.GeometryTests.test_contact_and_miss`
- `test_vision.GeometryTests.test_fitted_impact_time`
- `test_vision.GeometryTests.test_pinhole_projection`
- `test_vision.PixelTests.test_no_candidate_on_blank_frame`
- `test_vision.PixelTests.test_rgb_projection_and_occlusion`

## iOS simulator

- `FlightTests.testFoamFlightParityAndStorage`
- `FlightTests.testIndoorAndMiss`
- `FlightTests.testMotionAndMiss`
- `FlightTests.testRecorderRoundTrip`
- `FlightTests.testRecoverPose`
- `FlightTests.testReference`
- `FlightTests.testReplay`
- `FlightTests.testSpinReplays`
- `FlightTests.testSpinRouting`
- `RecorderTests.testFoamAndOptical`
- `RecorderTests.testReplayAndSave`
