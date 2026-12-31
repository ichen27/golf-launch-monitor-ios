# Can a setup frame replace hand-marked screen endpoints?

This experiment is for a confirmed indoor simulator with a level physical screen above a darker floor. Its normal must point at the intended target. A net, curtain, painted mat edge or projected graphic can be level and still point the wrong way. Review the edge and check the target physically before using the heading. Keep manual aim available.

## Replay a recording

Follow [the burst instructions](BURST-REPLAY.md) and install stable Rust, Cargo, FFmpeg and ffprobe. Use a private 1920 × 1080, 240 fps recording and the same setup JSON. With the first flag, omit the two `screen` endpoints. Keep the resting ball marker, camera gravity, focal length, timestamp sequence and trigger window. Supply the signed `readout` in seconds from a separate calibration.

```sh
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- burst-replay private/swing.mov private/setup.json --auto-screen
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- burst-replay private/swing.mov private/setup.json --auto-screen --profile-readout
cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib spin_evidence::contrast::
```

The first command uses the supplied timing. The second runs 19 signed scan durations from −1/240 to +1/240 second. Each row gives the assumed milliseconds and either a missing launch or speed in mph, elevation and direction in degrees, impact time in seconds and median absolute coordinate residual in pixels. The same track and original timestamps enter every fit. A missing track returns null. Invalid calibration raises an error. Count both as failures.

**Do not select a timing by the smallest residual.** Depth and velocity can compensate for scan time during a short flight. For a fixed view, check the [bidirectional edge sweep](../iOS/README.md) twice at the actual camera format or independently measure [a known pulsed source](WHOLE-CALIBRATION.md). Freeze the profile before any comparisons. A frame interval is only a timing hypothesis.

The [edge search](../rust/lead/src/spin_evidence/contrast/setup.rs) detects downward transitions toward the local floor level in frame zero. It joins collinear segments, checks their support in distinct image columns and rejects foreground edges near or below the ball and strong competing lines. The existing [hem fit](../rust/lead/src/spin_evidence/contrast/setup.rs) then refines the two seeds. This uses the image and the approximate resting ball location. Heading comes from the fitted screen and gravity. The short-flight solver, detector and live app have no new weights.

## Synthetic setup check

This pre-shot check measures heading only. A calibrated [launch benchmark v1](LAUNCH-BENCHMARK.md) already supplies heading, so its standard post-shot scores do not measure the ability to set up a camera. Use unmodified, unpacked inputs. Write predictions to a fresh file before giving the evaluator access to answers.

```sh
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- screen-check private/dev dev private/dev-headings.json
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- screen-check private/dev dev private/dev-headings.json --score examples/benchmark/dev-answers.json
```

For a frozen run, substitute the test directory, split and output, and use the separate evaluator's answer file for scoring only. The camera projects a nominal resting marker at ground level plus one ball radius to stand in for a user tap. It provides gravity and intrinsics. The estimator receives a neutral heading made from gravity, so the supplied target does not seed the search. The evaluator compares the returned vector with the known target and groups results by environment and panel. Whiffs also have a setup frame.

| Held-out panel | Indoor frames | Heading returned | Within 1.5° of target | Outdoor proposals / frames |
| --- | ---: | ---: | ---: | ---: |
| Core | 600 | 427 | 427 | 67 / 600 |
| Stress | 150 | 111 | 107 | 19 / 150 |
| Foam | 150 | 108 | 108 | 12 / 150 |
| Whiff | 100 | 69 | 69 | 11 / 100 |

The 400 development scenes informed thresholds. On the 2,000 held-out setup frames, 711 of 1,000 indoor headings met tolerance, including 285 abstentions in the denominator. The 109 outdoor proposals are all inappropriate for a screen-only feature, even when a scene line coincides with the target. One missed by almost 90°. Require an explicit screen setup. Never use this as an indoor/outdoor classifier. Synthetic backdrops cannot validate a particular real bay.

The frozen test prediction SHA-256 was `cf01f74ce53f063f8aebe8367ac83355e51dbcaf0d662f8276b1b4c3d2c5c191`. A single OpenCV thread on an Apple silicon Mac took 24.70 s for input verification, decoding and prediction with a peak memory footprint of 275 MB. Neither live latency nor capture reliability was measured.
