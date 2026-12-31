# Field evaluation for two Dimple cameras

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

This protocol compares the [two recording modes](WHOLE-SWING-IOS.md) on a new right-handed virtual-range session with regulation balls. It runs the frozen models offline. A person marks the approximate impact time independently from the phone video. The results include missed captures and unusable clips but cannot measure an automatic trigger in a manual recording workflow.

## Before recording

1. Finish development, retain both model directories and record the last local date used for training, tuning, calibration or model selection. Use a later session with a new session ID. Record the Git revision separately. The software checks the declared cutoff against the selected export, so an accurate cutoff still matters.
2. Use [independent camera calibration](WHOLE-CALIBRATION.md) for each mount. Keep each recording with its original `swing.mov` and `capture.json`. Use 1080p240, a 35 mm driver tee and no tee for the remaining clubs. A change in placement requires a fresh calibration.
3. Prefer two synchronized phones and swap them between mounts partway through. With one phone, alternate short randomized blocks within club and lighting condition. Keep these results separate by station. Two successive swings are different attempts.
4. Give every planned strike an opaque ID for each camera scheduled to record it. Include every in-session range shot, warmups and failed reads. Record a missing clip even if that camera saved nothing. Independently record the TrackMan measurement ID of each strike in a separate crosswalk. Keep people, videos, predictions and all reference data private.

## Freeze predictions before scoring

Create a private `ledger.json`. Paths are relative to this file. The sample shows two separate shots and a third attempt without a clip. Replace the date and names with the actual session values.

```json
{
  "session": "new-session-id",
  "lastDevelopmentDay": "2026-12-15",
  "simultaneous": false,
  "attempts": [
    {"id":"A1","mode":"portrait","folder":"face/take1","calibration":"face/fit.json","impact":4.267},
    {"id":"B1","mode":"horizontal","folder":"rear/take1","calibration":"rear/fit.json","impact":5.421},
    {"id":"B2","mode":"horizontal"}
  ]
}
```

Use seconds relative to the first frame and mark contact within one frame. Set `impact` to `null` if no impact can be identified. Keep shot outcomes and reference measurements out of the ledger. Set `simultaneous` to true only when two cameras observed the same physical swings. In that case, give each camera its own attempt ID and link both to the same reference measurement.

The archived workflow is available through the Rust [session library](../rust/lead/src/spin_evidence/dual/session.rs). The model root must contain `portrait/models` and `horizontal/models` with intact frozen manifests. Call `dual::session::infer` with the model root, ledger path and a detector function that accepts the station mode and grayscale burst. Decoding requires FFmpeg and ffprobe. Landing prediction requires Node. Save the returned JSON as a new private file before opening the reference data.

Retain the predictions unchanged. The file includes a hash for each model manifest. The statuses distinguish no movie, no identifiable contact, rejected setup or timing, model abstention and a complete read.

## Join the primary TrackMan export

Create `links.json` with exactly one entry per ledger ID. Use the recorded `measurement_id` from the CSV or `null` if TrackMan recorded nothing. A phone miss with a valid TrackMan result still gets that measurement ID.

```json
{"A1":"measurement-1","B1":"measurement-2","B2":"measurement-3"}
```

Load predictions and links using `dual::session::read` to reject duplicate JSON keys. Pass these two objects and the primary CSV path to `dual::session::score`. To run the public fixtures, use `cargo test --manifest-path rust/lead/Cargo.toml --locked --lib spin_evidence::dual::session`.

The scorer requires every selected `session_id` row with activity `Virtual range` exactly once per applicable camera and rejects unexplained extra measurements. It reads the primary columns listed in [the field mapping](../rust/lead/src/spin_evidence/dual/session.rs), excluding normalized variants. Missing and flagged references stay in attempt counts. Report these alongside results.

- `attempts`, `statuses` and `noReads` include all scheduled attempts. Coverage equals the number of reads divided by all attempts.
- `launchPassed` counts readings within 3 mph of speed and 1.5° of each angle. Its denominator is `launchEligible`, all unflagged right-handed attempts with the three reference launch fields, including phone misses.
- `referenceCounts` counts available primary measurements per metric. Each error summary gives its own paired count, mean absolute error and 90th percentile among returned readings. Spin-axis errors wrap at 180°. Speed is in mph, angles in degrees, impact offsets in mm, spin rate in rpm, carry and lateral landing in yards. `loft` is ball launch elevation. `dynamicLoft` describes the club.
- `calibrated_carry` and `calibrated_offline` use the corrected flight coefficients on camera estimates. Compare them with `carry` and `offline` on identical readings. This includes upstream errors. See the [separate flight check](WHOLE-FLIGHT.md) for a test with measured launch inputs.

Do not interpret interleaved results as a matched comparison or tune on the held-out session. Any choices made after opening this report require another independent session.
