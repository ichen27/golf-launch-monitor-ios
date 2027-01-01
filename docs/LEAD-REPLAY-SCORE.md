# Score chronological 1× Lead replay

Run the camera test on a continuous recording with its own setup. Keep the event marks and TrackMan data out of that test. After the final `summary` row is written, run from the repository root.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --bin lead_replay_score
cargo run --quiet --locked --manifest-path rust/lead/Cargo.toml --bin lead_replay_score -- \
  live.jsonl markers.json references.csv > score.json
```

- `live.jsonl` contains one setup, time-ordered camera events including every burst and a final summary. The scorer checks the frame inventory, burst identities, native coverage and summary counters. A missing launch is recorded as `null`. A comparison run also includes `candidate` and `candidateLaunch` on every burst.
- `markers.json` contains `{"cases":[{"id":1,"marker":12.345}]}` with one entry per reviewed stroke. Use the recording’s presentation clock in seconds.
- `references.csv` uses the [swing comparison](LEAD-OVERLAY.md) format. Supply one row for each marker. The scorer reads `stroke` and only the `_trackman` columns for `ball_mph`, `launch_deg`, `direction_deg`, `club_mph`, `attack_deg`, `path_deg` and `face_deg`. Leave unavailable labels blank. Keep recordings, inputs and reports private.

The scorer pairs the closest remaining marker and burst event within 100 ms, breaking ties by marker time then burst order. Each can match once. A second trigger inside an occupied window counts as a duplicate. An event outside every window is unmatched. A marker with no trigger is missed. Launch success and accuracy never affect assignment.

Use `attempts` as the denominator for end-to-end coverage and joint passes. The three limits are 3 mph for ball speed and 1.5° each for launch elevation and direction. Each axis reports available labels, matched estimates, pairs, mean absolute error and signed bias (estimate minus reference). Errors are null without pairs. `replay.live.flights` counts returned flight projections and `inferred_spin` counts estimated spin on matched bursts. The `all_burst_` totals include duplicate and unmatched triggers.

Check `production.could_arm_at_fixed_pose` first. If alignment blocked arming, production-eligible counts are zero. The scorer retains every missed shot. Any bursts obtained with a diagnostic override appear under `replay` with `conditional_on_pose_override` set to true. A fixed historical pose cannot reproduce per-frame device motion. Synchronous decoding cannot establish phone throughput.
