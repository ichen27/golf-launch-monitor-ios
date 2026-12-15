# Portrait optical spin diagnostic

Dimple can look for rotation on a densely marked ball recorded in the trail-arm camera mode. This is a secondary measurement. [PortraitAnalysis](../iOS/App/PortraitAnalysis.swift) uses the contact-based spin estimate for the experimental flight even when the optical search succeeds. Coverage is low in simulation. No optical accuracy has been measured on real iPhone swings.

## What the estimator sees

The right-handed camera is beside the trail arm, looking along the hand line. The nominal station is 2.5 m behind the ball, 0.48 m to the side and 0.9 m high, pitched down 3°. The lens sees a ball only about 11 pixels across at address after downsampling. The disk gets smaller in flight. This experiment uses 21–34 randomly displaced dark ink dots, each 6–9 mm across, spread around the ball. Ordinary logos, dimples and a few small pen marks are outside the training distribution.

[PortraitOptical.swift](../iOS/App/PortraitOptical.swift) accepts 16 upright grayscale frames of 464 × 192 pixels at 240 fps. Its track rows contain frame index, crop x, crop y, diameter in pixels and probability. The launch input contains speed in mph, elevation and direction in degrees. Only the angles orient the spin search. Measured scan time in seconds advances along negative x in the 540-pixel-wide upright sensor image. Frame timing and camera placement must already be checked by the portrait caller.

For each of the first five to seven usable flight observations, the estimator unwraps the visible surface into latitude bands around trial axes. It removes mean dark texture so small rotations gain no advantage from disk overlap. It compares the bands at up to six temporal lags and searches 600–10,000 rpm in 100 rpm steps and −45° to +45° in 3° steps. The leading eight distinct peaks enter a learned logistic ranker. Inputs include optical contrast, correlations, peak separation, stationary evidence, apparent diameter and frame count. No club identity, simulator spin label or flight outcome enters that ranker.

A read contains rpm, signed axis in degrees and a model quality score. The sign follows the shared launch convention, positive to the right. The quality score ranks optical evidence and has no demonstrated probability interpretation on a phone. A short or discontinuous track, weak texture, or no sufficiently strong candidate yields no reading.

## Training and evaluation

Use the [spin pilot](SPIN-PILOT.md) train, development and test files. The optional detector check requires the original [portrait windows and detector pair](DUAL-BALL.md) in the same arrangement as the camera study. Use Python 3.13 and the vision dependencies in a virtual environment. Select fresh output paths.

```sh
python -m pip install -r requirements-vision.txt
node course/engine/spin-pilot.js private/pilot
python -m vision.portrait_optical_train private/pilot private/optical --portrait private/dual/portrait
python -m unittest discover -s tests -p test_portrait_optical.py -v
```

Omit `--portrait` to train and evaluate the isolated rotation model without the detector check. Bundle the private `Optical.json` under `Portrait/` in the app. Keep the generated weights, development and test records, and `report.json` outside source control.

The [training renderer](../vision/portrait_optical_train.py) uses the shared engine's flight paths and signed spin axes. It casts rays at the moving 42.67 mm sphere at five instants per exposure. Lighting, grain, optical blur, exposure, scan time, camera pose and initial dot orientation vary. The isolated experiment supplies noisy projected tracks with 0.22 px horizontal, 0.28 px vertical and 0.38 px diameter standard deviations. Launch angles also receive noise. These are assumed errors. They do not establish the accuracy of a detector on a marked ball.

The run used 5,000 training events, including 1,000 texture controls. Of 27,600 hypotheses, 1,082 were marked rotations within 300 rpm and 5° of the simulated answer. A 0.60 threshold was the first 0.10 step from 0.50 with zero control reads on development data. The threshold and coefficients were frozen before running the held-out test.

| Synthetic panel | Attempts | Optical reads | Within 300 rpm and 5° | Mean absolute errors on returned reads |
| --- | ---: | ---: | ---: | --- |
| Development, marked | 500 | 25 | 17 | 54.2 rpm, 4.05° |
| Test, marked | 500 | 15 | 10 | 132.5 rpm, 4.59° |
| Test, plain | 500 | 0 | — | — |
| Test, marks held still | 500 | 0 | — | — |
| Test, randomly reordered orientations | 500 | 1 false read | — | — |

For the isolated marked test, 485 attempts produced no reading. Only 10 of all 500 attempts met both tolerances. One accepted estimate missed by 1,159 rpm. The 15-read average should never be presented as accuracy across the shot set. Each control uses the same event families with newly sampled camera conditions and texture. Swift and Python agreed on all 64 selected development fixtures, including 25 accepted cases. This checks implementation parity.

## Detector check

A second test paired each original synthetic impact window with a copy containing projected ink during visible flight. The mask uses the original camera and exposure clock. This approximation applies ink after compression and leaves the stationary ball unchanged. It does not simulate a fully marked recording. The ordinary grayscale tracker, geometric launch fit and optical ranker ran on the resulting pixels. This check did not run the iPhone movie reader or the app's launch correction.

| Synthetic window | Attempts | Track found | Optical reads | Within 300 rpm and 5° |
| --- | ---: | ---: | ---: | ---: |
| Projected ink | 500 | 487 | 38 | 21 |
| Original unmarked strike | 500 | 487 | 0 | — |
| Original whiff | 50 | 0 | 0 | — |

On the 38 returned reads, mean absolute error was 397.2 rpm and 6.01°. Of all 500 attempts, 462 had no optical read and 17 returned a value outside at least one tolerance. These results support keeping the optical output separate from scoring. Before relying on it for shot measurements, evaluate the entire capture pipeline on independent, matched phone and launch-monitor sessions with plain and marked balls.
