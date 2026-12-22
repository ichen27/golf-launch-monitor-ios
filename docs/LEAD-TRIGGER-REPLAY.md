# Replay Lead launches after the trigger

Use this optional diagnostic to measure how much of the [Lead temporal model’s](LEAD-TEMPORAL.md) performance survives the trigger’s choice of launch window and address. The two runs use the same synthetic videos, detector and 3D solver. The default search box starts at pixel (320, 270). The centered box starts on the rounded projection of the resting ball. This gives the centered run ideal box placement.

Both runs use a square with an 84 px half-width. Live setup fits a perspective footprint and moves the search area to the measured address on a successful Ultra Wide lock. The fixed default in this experiment represents an untouched box. The centered run omits errors in finding the address. The replay bypasses the live roll and tilt checks. See the [measured differences](LEAD-RESULTS.md#trigger-sensitivity).

## Run on a frozen development split

Use the Python 3.13 project environment, FFmpeg and the native tools in the [training guide](LEAD-TEMPORAL.md). Set `data` to the unmodified Lead render archive, `run` to the training run directory, and `weights` to its selected `LeadTemporal.json` beside `fit.json`. Use the exact temporal executable recorded in that file. The example assumes the native solver is at `$run/geometry`.

```sh
bash iOS/Tools/strike-audit.sh "$run/strike"
python -m vision.lead_trigger_audit "$data" "$run/strike" "$run/triggers.json" --split dev
shasum -a 256 "$run/triggers.json" > "$run/triggers.sha256"
python -m vision.lead_trigger_replay "$data" "$run/triggers.json" "$run/strike" \
  "$run/temporal" "$weights" "$run/geometry" "$run/trigger-replay" \
  --split dev --audit-sha256 "$(awk '{print $1}' "$run/triggers.sha256")"
```

For an existing trigger report, retain its original receipt and executable. A fresh hash of an edited report cannot prove its original contents. Use `--split test` only after freezing the model and analysis choices. Choose a new report and output location for each split. The replay checks the report hash, trigger binary, split, archive inventory, clip identities and hashes, detector and weights. Prediction and freeze files are written before launch labels are scored.

## Interpret the results

- **Window.** The trigger harness repeats the first image 33 times and the last image 18 times to allow acquisition and timeout. It supplies a fixed 45° tilt and 0° roll. Each trigger sets time zero to its first missing-ball frame. The replay takes up to 12 preceding and 24 following frames from that burst, preserving endpoint repeats. Bursts shorter than 25 ms before or 15 ms after departure are no-reads. Multiple bursts are ambiguous because the audit keeps details of the last one only.
- **Approximate calibration.** The replay intersects the trigger’s observed ball-center ray with the plane at the known tee gap plus ball radius. That depth sets apparent diameter. It uses the renderer’s pose, focal length, height and target direction and assumes a 3 ms sensor readout. It skips phone calibration, aim taps and the additional pre-impact silhouette check. Physical iPhone shots with independent launch-monitor readings are still needed.
- **Coverage.** In `score.json`, compare `passed` and `resolved` against all moving `attempts`. Missed triggers stay in the denominator. Early and late departures are more than one frame before or after the nominal center tick. These are timing counts and can overlap successful reads. For stationary practice swings, compare `false_triggers` and `false_reads` against `controls`.
- **Accuracy.** A read requires a confident forward, upward solution between 1 and 230 mph inclusive. A pass also needs absolute speed error at most 3 mph and both angle errors at most 1.5°. Error arrays list mph, elevation degrees and direction degrees on reads only. Frame localization uses original render times and excludes repeated endpoints from the detected points. Repeats can still affect the model and the fit.
- **Audit trail.** `predictions.json` retains trigger-relative measurements, `freeze.json` records inputs and prediction hashes, and `events.json` records shot outcomes and padded-frame counts for each search mode.
