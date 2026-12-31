# Reproducing Dimple studies in Rust

Dimple uses Rust for study preparation, simulation, training, evaluation and reporting. The iOS app and reference solvers still use Swift. Browser replays use JavaScript, Unity uses C#, and Unreal capture uses an editor plugin. Rust controls these tools through their native interfaces. The [pre-conversion snapshot](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/bb45c50610bfa54ae857bce4030c35ebca26aef2) preserves the last shared baseline before this batch. Older controls and measured results retain their original dates and protocols.

## Choose a path

| Task | Native entry point | Evidence and limitations |
| --- | --- | --- |
| Launch, delivery, impact and flight | [Lead calculator](RUST-IMPACT.md) | Fitting and scoring require an authorized shot export. |
| Lead capture | [Main camera](LEAD-MAIN.md) | Use the 1× rear Main at 1920 × 1080 and 240 fps. Keep 0.5× controls and their weights separate. |
| Scene generation | [Delivery generator](LEAD-DELIVERIES.md) and [coupled validation](OMNI-FULL-SCENE.md) | Check the coupled rig, materials, tracks and views before rendering. |
| Historical camera reconstruction | [BallNet](VISION.md), [trajectory](TRAJECTORY.md), [temporal](TEMPORAL.md), [scaling](SCALING.md) | Published control splits, no-read counts and original model hashes belong together. |
| Neural training and export | [Rust vision library](../rust/vision/README.md) | Uses native LibTorch. Weights and recorded footage remain private unless distributed in a named release. |
| Practice map and comparison | [Cove](../studies/cove/README.md) and [Pebble Beach](PEBBLE.md) | Run the graphics and editor checks on their supported hosts. |
| App and device checks | [iOS tools](../rust/ios-tools) and [camera checks](../ci/camera) | Device, simulator and recorded-session results are separate from offline replay. |

## Finding a former command

Run `cargo run --locked --manifest-path rust/lead/Cargo.toml -- --help` from the repository root for the full list. The [command table](../rust/lead/src/studies.rs) links each study name to its implementation. The [shot quickstart](../README.md#run-a-shot) installs the local binary on your shell path.

| Workflow | Where to start |
| --- | --- |
| Recorded swings and contact | [Video and club analysis](../rust/lead/src/video_club.rs), [motion](../rust/lead/src/motion.rs), [impact](../rust/lead/src/impact.rs) |
| Measurement, calibration and flight | [Spin evidence](../rust/lead/src/spin_evidence.rs), [flight calibration](../rust/lead/src/flight_calibration.rs), [flight](../rust/lead/src/flight.rs) |
| Historical datasets and cameras | [Portrait](../rust/lead/src/portrait.rs), [venue and OpenUSD pipelines](../rust/lead/src/venue.rs), [archived neural methods](../rust/vision/src/lib.rs) |
| Read-only scores | [Engine video](ENGINE-VIDEO.md), [temporal camera](TEMPORAL-CAMERA.md), [RTX](RTX-REFIT.md), [lies](OMNI-LIE.md) and [Strike](STRIKE-NEURAL.md) |
| Charts, footage and maps | [Vision reports](../rust/vision/src/bin/camera-report.rs) and [course executables](../rust/course/src/bin) |
| Build and evaluation | [iOS tools](../rust/ios-tools/src/lib.rs), [model staging](../iOS/Tools/stage-models.sh) and [camera CI](CAMERA-CI.md) |

For exact historical comparisons, retain the original renderer, input manifests, checkpoints and recorded outputs. Re-encoding images or changing numerical libraries can change borderline decisions. Archived low-light refits now write their intermediate observations as JSON. The original serialized observations had no downstream reader in this repository. No checkpoint format change is required to replay the released weights.

## What the comparisons establish

| Reproduction | Evidence on the archived inputs |
| --- | --- |
| [Launch geometry](LAUNCH-BENCHMARK.md) | All 400 development clips and 12,167 projected observations checked. |
| [BallNet](BALLNET.md) | The original 34 batches contained 239,909 crops from 4,342 clips. With the released weights all 979 held-out trial records matched, including 544 passes from 719 regulation strikes and zero false links on 33 controls. This check did not retrain the model. |
| [Engine crops](ENGINE-VIDEO.md) | All 1,075,200 channel values across 350 training crops matched with the pinned native converter. |
| [Motion](MOTION.md) | All 37 raw and selected spin peaks matched. Club estimates returned for 32 windows. |
| [Landmarks](VIDEO-SWINGS.md) | Presence matched on all 253 sampled keys. Three takes matched exactly. The fourth had a 0.1885 m maximum world-coordinate difference. |
| [Scaling](SCALING.md) | All eight refiners used the same 2,300 development crops. The largest change in the reported errors was 2.99 × 10⁻⁸. The comparison SVG matched byte for byte. |
| [Temporal](TEMPORAL.md#replay-agreement) | The end-to-end development report preserved read decisions, passes, false launches and paired gains and losses for all 24 variants. Four additional test reads across 48,000 model outputs were sensitive to a change of 0.000001 pixel in a single coordinate. |
| [Cove](../studies/cove/README.md) | 1,849 placements and 435,191 vertices matched. Across 70 review views the largest mean RGB difference was 0.884 levels out of 255. Re-encoding the original plates and overlays yielded 48.42 dB PSNR over the 2560 × 720 picture area of all 264 frames, excluding titles. |
| [Delivery](TRAINING-COVERAGE.md) | The original and replacement pipelines used the same 43,500 observations for each of two model generations. One prediction changed sides of a scoring boundary. |
| [Pebble Beach](PEBBLE.md) | All 5,060,000 elevation samples, the compressed elevation file and the layout matched the archived map. |

The [training restrictions](ENVIRONMENTS.md) still apply. Previously disabled training commands stay disabled. The Rust libraries retain the methods for reviewing past experiments. Original scores and model hashes stay with their release, including when a new replay differs. New results belong in a separate directory.

## Validate

Use stable Rust and Cargo, Node.js 22 or newer and the [native tensor runtime](../rust/vision/README.md). Run these commands from the repository root.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml
cargo test --locked --manifest-path rust/course/Cargo.toml
bash ci/run.sh
```

Run a focused native test with its original inputs when checking an archive. For example, the following checks the complete public camera track, contact and rollout.

```sh
cargo test --locked --manifest-path rust/course/Cargo.toml contact_clock_and_published_poses
```

Use `cargo test --locked --manifest-path rust/vision/Cargo.toml -- --ignored --list` to inspect optional tests. Read the test's input contract before running it. Public CI excludes private recordings, unreleased checkpoints and editor or hardware jobs. Frame-level agreement on a synthetic sequence does not establish measurement accuracy on a phone. The [environment policy](ENVIRONMENTS.md) still governs which models and scenes may be used for training or deployment.
