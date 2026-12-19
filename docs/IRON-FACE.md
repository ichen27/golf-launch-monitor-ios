# Standard Trail iron strike refinement

The rear-oblique camera sees the back of a moving iron. The contact point on the front face is hidden. The [outline fit](../vision/iron_face.py) estimates a correction to an existing seven-iron pose using the upper lip, sole, toe and heel. Keep both outputs marked **inferred**. Dynamic loft, face angle, speed and attack are supplied estimates. This fit cannot independently identify loft.

## Replay a calibrated clip

Install the [vision dependencies](VISION.md). Use a 1920 × 1080 landscape movie and the [burst setup file](CLUB-ROTATION.md#replay-one-phone-recording). The launch comes from the phone. For the delivery use [the seven-iron schema](IRON-SPIN.md) with camera estimates. Keep monitor measurements outside this step.

```python
import json
from pathlib import Path
from vision.club_rotation import read_burst
from vision.iron_face import refine

setup = json.loads(Path("private/setup.json").read_text())
inputs = json.loads(Path("private/camera-input.json").read_text())
burst = read_burst("private/shot.mov", setup)
phone = inputs["phone"]
launch = [phone[k] for k in ("speed", "loft", "direction")]
if burst is not None and all(x is not None for x in launch):
    print(refine(*burst, launch, inputs["delivery"]))
```

Run `python -m unittest discover -s tests -p test_iron_face.py` for input checks, rejection of static and one-sided footage, and simulated signs and drift. The moving-contour test requires OpenCV.

## Interpreting results

1. Subtract the median background and sample profiles perpendicular to the projected edges of the [generic club](CLUB-POSE.md). Exclude the 1.5 ms on either side of impact and frames farther than 13 ms from impact. Cross-frame motion and occlusion blur the closest observations.
2. Measure displacement around each contour with an outward gradient and contrast score. Require both vertical and lateral evidence in at least two frames before and two after impact. Each edge receives bounded influence regardless of how many samples lie on it.
3. Use finite differences of the calibrated projection to estimate millimetres from pixel offsets. Additional independent slopes before and after impact absorb trajectory drift. The fit regularizes the corrections toward zero. The Arc face bounds and minimum support can trigger an abstention.

The output gives toe-positive `side` and high-positive `height` in mm, supported `frames` and two conditional scale estimates in mm from the regularized linear system. The scales depend on assumed edge noise and priors. They omit systematic errors from the head geometry, glare, shadows, strike time and camera alignment. They are unsuitable as calibrated confidence intervals.

In the development replay, 21 of 22 matched Trail seven-iron clips had a usable launch and clock. The edge fit returned 15 offsets. Across these 15, mean absolute changes from the prior were 1.34 mm laterally and 0.88 mm vertically. These changes measure how much the estimates moved. Only separately paired impact labels can establish accuracy. Preserve abstentions and disclose any fallback to the original pose.
