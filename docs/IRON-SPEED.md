# Trail speed from clubhead motion

This diagnostic estimates the speed of a visible iron edge immediately before contact. It uses the original frames, saved camera geometry and the time of impact estimated by the phone. It can run without a ball velocity, launch direction, previous speed estimate or monitor labels. It requires a reliable time anchor and a bright metal iron in a rear-oblique Trail view.

## Replay one clip

Use Python with the [vision dependencies](VISION.md) and the [club rotation setup](CLUB-ROTATION.md). Provide the original movie and its timestamps, calibration and resting ball coordinates. Use undistorted 1920 × 1080 frames at 240 Hz with a zero readout setting. Supply the actual frame times in seconds. The saved readout setting is an approximation when the physical camera has a rolling shutter.

```sh
python - <<'PY'
import json
from pathlib import Path
from vision.iron_speed import replay

config = json.loads(Path("private/club.json").read_text())
print(replay("private/shot.mov", config))
PY
python -m unittest discover -s tests -p 'test_iron_speed.py'
```

## How to read the result

1. Form a median background across the burst. Search pre-impact frames from five nominal sensor periods before impact to 0.4 ms before it. A nominal 80 mph arc defines approximate search centers.
2. Find moving highlights likely to border the head cavity. Paired edges get more weight than isolated highlights. Require four frames spanning at least 11 ms, two separated pairs, and an observation within 6 ms of impact.
3. Fit a projected circular arc with a robust loss. The local model assumes constant tangential speed, a lip 36 mm behind ball center at impact and approximate angular, depth and radius priors. Its starting radius is 1.5 m and its initial plane inclination is 57°. These assumptions are specific to this experiment.
4. Return `clubSpeed` in mph. Missing motion, active parameter bounds, unstable geometry and large pixel residuals produce a null speed. `sensitivity_mph` measures the local response to assumed pixel and nuisance parameter scales. It is not a confidence interval.

The December 14 Trail development replay yielded 20 readings from 22 seven-iron pairs. One clip lacked a phone timing anchor and one fit failed the geometry checks. The accepted readings used four or five frames across 12.5–16.7 ms. Sensitivity ranged from 5.4 to 7.9 mph. Coverage alone does not establish speed accuracy. The head can rotate beneath the reflected highlight, and a single camera cannot fully separate path, radius and depth. Keep this estimate separate from the main estimator until compared on independent shots.
