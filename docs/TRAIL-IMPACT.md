# Trail-side impact

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

In Range, Course, Closest to the Pin or Shot Lab, choose **Trail side → Use the closer impact mount**, then **Driver** or **7 iron**. This mount assumes a right-handed swing and a plain white regulation ball. Choose **Foam** on the camera screen for unscored detection and replay only. For ordinary landscape video, use **Trail side → Set up camera** and the [standard Trail guide](../iOS/README.md#play-a-swing).

<img src="../examples/trail-impact/range.jpg" alt="Trail side selected in Range" width="250"> <img src="../examples/trail-impact/setup.jpg" alt="Trail-side impact placement and club choice" width="250">

Earlier setup screens from the iPhone 18 Pro simulator on iOS 27.0, app revision `9576e5b`. The simulator cannot validate live impact tracking.

## Mount and record

1. Look toward the target. Set the rear lens **10 cm behind the ball, 75 cm to the right and 1.20 m above the mat**. The stand needs to clear the entire swing and shot path and stay inside the bay. Skip the test if it cannot.
2. Turn the top edge left, level the long edge and aim at a point **16 cm downrange and 17 cm above the mat** on the target line. These offsets imply about 19.1° forward from square and 52.4° down. Gravity supplies tilt and roll. The forward angle is assumed, so an aim error biases direction and face estimates.
3. Use bright light and the rear wide camera at 240 fps. Move the square over the hitting area. The ball should sit just left of and below center and depart toward screen right. Move the camera if prompted. Tap **Start** and wait for the ball to lock and **Ready** to appear.
4. Review the frames. Orange marks detected ball positions and blue marks club positions. Estimates include speed, path, face angle, face to path, dynamic loft, heel/toe and vertical contact, spin rate and axis. A rejected shot can have launch alone or no read at all. Spin is inferred. The camera cannot see through the club and ball.
5. Regulation sessions save every triggered burst, including no-reads. Retry a failed save before the next swing. Only foam review can turn off **Save every burst**. If you do, tap **Save burst** before the next swing to keep those frames. Reopen bursts in **Sessions → Saved impacts**. If detection misses, use **Keep last 6s** immediately and look under **Sessions → Clips**. Each exported folder under **Horizontal Close** contains original gray frames and `capture.json` with timing, calibration assumptions, club, camera ID `horizontalClose` and available estimates. Missing estimates stay absent. A swing that never triggers a burst needs a separate entry in a field log.

## What carries over

This keeps the original landscape approach of using the known 42.67 mm ball, timed flight positions and camera geometry, then estimating delivery from moving club pixels. The closer, higher view needs its own calibration. The app shares the [high-angle capture pipeline](STRIKE.md) and [perspective solver](../iOS/App/StrikeLaunch.swift). It removes camera roll, accounts for a nominal 3 ms sensor sweep and transforms the flight heading into the target frame. It bypasses the lead-side neural and marked-ball optical models. Scored flight requires launch and spin from this mount’s calibration. The [shared impact fit](HORIZONTAL-DELIVERY.md) can supply additional delivery estimates but cannot replace missing close Trail spin.

[TrailImpact](../iOS/App/TrailImpact.swift) masks the ball and compares each image with the resting background. It fits broad moving shapes on both sides of contact, downweights the shaft and compensates for row timing. It needs two observations on each side. Unknown shutters and exposures longer than 1/5000 s cannot contribute. A narrow field of view, a fast shot leaving too early, insufficient light or a missing calibration can prevent a reading. There is no center-hit substitution.

[Calibration](../vision/trail_fit.py) compares a small regularized regression on raw launch alone with regressions that also use the measured club motion. Both controls and candidates have the same choice of regularization and spin representation. The development split selected two signed spin components per unit ball speed for both club motion models. The app converts these to rpm and axis. Motion must improve development mean absolute error by at least 5% for each output. Contact must beat both a center guess and launch alone or it stays blank. A per-club speed correction is fitted separately from training data.

## Held-out simulation

The original close Trail calibration was frozen before rendering an independent panel of **288 strikes and 24 whiffs**. The app's Swift processing code received 960 × 540 luma frames, timestamps, field of view, tilt, a noisy ball tap and the selected club. The evaluator retained the separate labels. No TrackMan inputs or phone recordings were used. The [summary](../examples/trail-impact/summary.json) includes all counts and [per-attempt data](../examples/trail-impact/trials.csv) include rejected shots.

| Club | Ball reads | Contact and spin reads | Contact within 5 mm on both axes | Spin within 300 rpm and 5° |
| --- | ---: | ---: | ---: | ---: |
| Driver | 118/144 | 118/144 | 111/144 | 69/144 |
| 7 iron | 139/144 | 137/144 | 131/144 | 95/144 |
| Combined | 257/288 | 255/288 | 242/288 | 164/288 |

There were zero false launches on 24 simulated whiffs. No-reads count against every pass rate above. On the 255 matched returns the launch-only control passed 36 contact and 48 spin checks. Guessing center passed 32 matched contact checks and 35 of all 288. Contact tolerances are particularly forgiving for iron height because simulated iron offsets span only −6 to +5 mm.

| Mean absolute error on matched returns | Driver (118) | 7 iron (137) | Combined (255) | Launch only (255) |
| --- | ---: | ---: | ---: | ---: |
| Club speed, mph | 0.66 | 0.52 | 0.59 | 2.12 |
| Path, ° | 1.02 | 0.82 | 0.91 | 1.87 |
| Face angle, ° | 0.73 | 0.73 | 0.73 | 1.05 |
| Dynamic loft, ° | 0.28 | 0.33 | 0.31 | 0.60 |
| Heel/toe, mm | 1.72 | 1.84 | 1.78 | 9.95 |
| Height, mm | 2.07 | 1.25 | 1.63 | 3.44 |
| Spin rate, rpm | 277 | 234 | 254 | 556 |
| Spin axis, ° | 3.89 | 1.37 | 2.54 | 10.89 |

The first motion fit predicted rate and angle directly. Replaying its frozen coefficients on the same 255 feature vectors gave 317 rpm and 3.92° mean absolute errors. The second fit changed the training volume, features and target representation together. This comparison cannot assign the gain to one change. The hardest cases remain material. The 90th percentile of driver axis error was 9.31°.

CSV columns starting with `truth_` are synthetic references. `read_` contains the Swift result. `control_` uses raw measured launch and the selected club. `previous_` replays the earlier motion regression on matched reads only. Empty fields are unavailable. Positive lateral contact is toward the toe, positive height is above center, and positive direction is right. The JSON contact `control_mae` uses center, with `launch_only_mae` reported separately. The JSON ball diagnostics use raw geometric launch as the control and a 3 mph, 1.5° elevation and 1.5° direction joint tolerance. This is a specialized impact study, separate from the general [launch benchmark](LAUNCH-BENCHMARK.md).

## Reproduce the calibration

Use a fresh private output folder on macOS with Xcode, Python 3.13 and the dependencies in `requirements-vision.txt`. Run from the repository root. Each block has 12 strikes and one whiff per club. Output commands refuse to overwrite existing files.

```bash
mkdir -p private/trail
bash iOS/Tools/strike-audit.sh private/trail/audit
python -m vision.trail_audit private/trail/audit private/trail/train.jsonl train --blocks 38
python -m vision.trail_audit private/trail/audit private/trail/dev.jsonl dev --blocks 12
python -m vision.trail_fit private/trail/train.jsonl private/trail/dev.jsonl private/trail/TrailFit.json
python -m vision.trail_audit private/trail/audit private/trail/test.jsonl test --first 8 --blocks 12 --model private/trail/TrailFit.json
python -m vision.trail_score private/trail/test.jsonl private/trail/TrailFit.json
```

Set the Xcode build setting `TRAIL_FIT` to the absolute path of `TrailFit.json` version 2. See [horizontal capture exports](HORIZONTAL-DELIVERY.md#horizontal-capture-exports). Without this setting, the app can save bursts and launch readings, but cannot score close Trail shots. The model file is private. The first eight test blocks were used to evaluate the first fit and excluded from this final panel. The second fit used 988 training clips and 312 development clips, including whiffs. The two clubs contributed 374 and 438 matched training strikes, then 103 and 140 development strikes.

The [renderer](../vision/trail_scene.py) varies eye position by ±2 cm, aim by ±1.5 cm, tap by ±3 pixels, sensor sweep from 2.7 to 3.3 ms and focal length from 710 to 740 pixels. It uses six lighting presets, simplified club shapes, level roll, exact tilt and 1/6000 s exposure. It shares its collision assumptions across splits. Glare, mount drift, different head shapes, other phone lenses, exposure fluctuations and motion outside the brief window may all change the result.

Before relying on these estimates, compare the same swings against independent face marks, launch and measured spin on multiple days. Record the club, lighting, camera placement and every no-trigger or rejected attempt. Split by day, freeze the calibration before evaluation and compare matched returns against launch alone. In particular, check driver axis and the proportion of drivers that leave the frame too early.
