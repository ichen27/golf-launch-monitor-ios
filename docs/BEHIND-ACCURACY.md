# Behind launch refit

[Behind geometry](../vision/behind_geometry.py) is an offline comparison on frozen [paired camera](PAIRED-CAMERAS.md) outputs. It accepts the original portrait detector's 16-frame regulation burst, its selected track, the station record and the original camera calibration. It updates only the first three estimated values. Detection, timing metadata, club, impact and spin outputs stay frozen. Use a fresh baseline per comparison. The app and gameplay keep their existing estimates.

## Method and limits

The [native solver](../iOS/App/PortraitSolver.swift) approximates drag and gravity before its learned correction. The refit uses the original estimated spin and launch to compute initial acceleration from the [flight model](../flight.py), including lift. It holds that acceleration fixed for the short burst. The solver then estimates velocity and impact time together against observed centers and apparent diameters. The upright rolling shutter scans from right to left. Low-confidence points and partially cropped balls have less influence. These weights are heuristic.

It keeps the original reading on absent or short tracks, failed or implausible solutions, or disagreement over 10 mph speed, 3° elevation or 2° direction. The refit deliberately skips zone positions using center-only depth. An exploratory size-based fit on an already inspected phone visit produced larger errors there. Blurred diameters and unknown target alignment remain separate calibration problems. The successful development result below cannot establish better phone accuracy or recover missing triggers.

## Reproduce

Use the Python development environment and the original three-view exports. The following creates a parallel prediction directory and scores it with the [measurement scorecard](MEASUREMENT-SCORE.md). It reads a camera's calibration and output before the scorer sees any ground truth. Native station features are kept for audit. Use the candidate's `values` for the refitted launch.

```sh
python -m unittest tests.test_behind_geometry
python - "$OUT" <<'PY'
import json
import sys
from pathlib import Path

from vision.behind_geometry import apply
from vision.paired_score import VIEWS, read

root = Path(sys.argv[1])
dest = root / "behind-refit"
dest.mkdir()
for i in range(550):
    for view in VIEWS:
        name = f"{i:03d}-{view}.json"
        raw = read(root / "results" / name)
        if view == "Behind":
            meta = read(root / "render/data" / f"{i:03d}" / "Behind.json")
            raw = apply(raw, meta)
        (dest / name).write_text(json.dumps(raw, allow_nan=False))
PY
python -m vision.measurement_replay "$OUT/render" "$OUT/behind-refit" "$OUT/behind-score" --run behind-refit
```

## Paired development result

Each run returned 494 of 500 launches. Both stayed quiet on all 50 whiffs. Joint launch success improved from **409 to 440** with 43 gains and 12 losses. Indoor passes rose from 186 to 198 of 250 and outdoor from 223 to 242 of 250. The candidate changed 487 estimates. Each error below uses the same 494 paired readings.

| Field | Native MAE | Refit MAE | Native p95 | Refit p95 |
| --- | ---: | ---: | ---: | ---: |
| Speed (mph) | 1.698 | 1.359 | 5.915 | 5.092 |
| Elevation (°) | 0.513 | 0.449 | 1.532 | 1.328 |
| Direction (°) | 0.175 | 0.132 | 0.592 | 0.439 |

The paired 95% interval for the +6.2 percentage point change was +3.4 to +9.0 points. This uses 10,000 bootstrap draws of 500 strike families in roster order with seed 27. We compared residual scales, diameter weights, crop-edge tapers and detector confidence on development. This interval describes variation across these simulated swings only. Selection on the same panel makes a fresh comparison necessary.

## Separate off-station speed check

[Behind speed](../vision/behind_speed.py) is an opt-in diagnostic for a center-only regulation capture outside the fixed station. Call `vision.behind_speed.apply(raw, meta)` on the original native return with upright portrait calibration, crop offset, scan seconds and tee height in meters. The function checks the camera pose and the native center-only flag or the legacy zone fallback flag. It fits the same track twice with the native short-window drag and gravity equations. The second fit downweights uncertain detections and points near the top or bottom of the crop. Apparent size informs clipping only. The difference in fitted speeds adjusts the original speed. Angles, club and spin stay unchanged. Failed, bound-limited or implausible corrections preserve the original reading.

Run `python -m unittest tests.test_behind_speed` for the synthetic fixture. This option was selected during exploratory replay and needs a new field visit with measured target alignment and sensor timing. It is excluded from the standard comparison above and from gameplay.
