# Estimating strike location from club motion

This offline experiment fits a rigid head to the original phone images around impact. It compares two ways to find the head and tests whether the resulting geometry improves a frozen estimate of strike or spin. It leaves capture, launch, optical spin, fallback weights and gameplay unchanged.

## Replay one burst

Install the [vision dependencies](VISION.md). Start with the [calibrated recording and setup JSON](CLUB-ROTATION.md#replay-one-phone-recording). Add `launch` as an array of camera ball speed in mph, elevation in degrees and signed direction in degrees. For flight residuals also provide the original `exposure` duration in seconds. Keep the launch and mid-scan impact timestamp fixed across methods. Never use reference labels to initialize the image search.

```sh
python -m vision.club_pose private/shot.mov private/setup.json
```

The result is a JSON object or null. The fit uses a temporal median background from −24 to +30 ms and evaluates frames within 15 ms of impact. It follows the top band, contour, back, hosel and shaft together. One impact pose anchors the contact plane one ball radius from the resting center. Incoming speed, attack, path, arc, angular velocity and a change of velocity after impact describe the motion. The fit uses a 3 ms interpolation grid with separate pieces before and after contact to estimate the exposure time of each landmark from its row.

The assumed face, head masses (203 g wood and 256 g iron) and shaft geometry are generic. A supplied `wood` hint triggers a check for a large dark moving area before contact. Set `known_family` to true to use the selected geometry directly. The toe is on the positive lateral side. The model assumes a rigid shaft segment. Turf interaction, shaft flex and changing reflections can bias it. The optimizer regularizes all 18 parameters and limits the search to 2.7 prior standard deviations. The impact offsets are in meters, positive toward the toe and up. Angular velocities are in radians per second. Support values are average image scores, without probability calibration.

The default fit searches for a bright moving band on irons and a highlight on woods. Set `difference` to true to use gradients in the difference from the background instead. Both fits require moving contour, back and shaft or hosel support on at least two frames more than 1 ms before impact and two more than 1 ms after impact. Weak average support also withholds a fit. A successful optimization alone cannot establish which physical edge is visible or how the ball rotated.

## Synthetic image check

Run `python -m vision.pose_synthetic` with an OpenGL context. The [stored results](../examples/benchmark/pose-synthetic.json) include separate club groups. The independent scene renderer uses a 7-iron, pitching wedge and driver, five strike types per club, and four views per type. Each of the 60 bursts contains nine 1080p image crops at 240 fps. The renderer supplies calibration, resting ball center, club family and nominal motion. The noisy condition perturbs speed, launch angles, impact time and club speed. The brightness test multiplies the same frames by 1.6 and clips them. Counts across conditions overlap.

| Method | Reads / 60 | Lateral MAE | Center control | Height MAE | Center control | Both within 5 mm |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Highlight, exact or noisy motion | 0 | — | — | — | — | 0 |
| Highlight, brightened | 15 | 6.91 mm | 12.22 mm | 12.24 mm | 7.37 mm | 0 |
| Difference, exact motion | 49 | 6.75 mm | 12.85 mm | 7.80 mm | 5.93 mm | 8 |
| Difference, noisy motion | 48 | 10.19 mm | 12.56 mm | 8.24 mm | 6.02 mm | 6 |
| 2D template, exact motion | 60 | 11.48 mm | 12.52 mm | 8.26 mm | 6.04 mm | 9 |
| Always predict center | 60 | 12.52 mm | 12.52 mm | 6.04 mm | 6.04 mm | 7 |

Each center control uses the exact rows accepted by that method. A missing read never counts as a pass. Synthetic height is relative to the renderer's face origin. Noise, camera placement, appearance and geometry can differ on real clubs. These exploratory images were used during development. The comparison measures strike recovery only. It cannot validate phone accuracy or spin.

## Appearance control

`vision.club_template.estimate` matches a 2D iron or wood contrast pattern on a moving plane perpendicular to the target. Each sample is reprojected four times to estimate its exposure row. The template searches 2 mm translations and 4° tilts with angular interpolation. It uses a generic swing arc with a 0.73 post-impact speed ratio. This is a projected template fit. A glint, the departing ball or the club shadow can still be mistaken for part of the head.

```python
import numpy as np
from vision.club_template import estimate

# Grayscale uint8 burst near impact. Keep frame times aligned with this burst.
seconds = np.asarray(frame_times) - config["impact_seconds"]
features = estimate(images, seconds, config, origin=(crop_left, crop_top))
position = features[:2]
change = features[12:15]
```

Use the [club rotation setup](CLUB-ROTATION.md) with calibrated `ball`, `rotation`, `height_above_tee`, `focal`, `readout`, incoming `club_mph` and `wood` flag. Crop coordinates use full 1920 × 1080 pixels and default to (0, 0). Include the entire head arc within −24 to +30 ms. Ball coordinates and focal length use the 960 × 540 reference image. The toe is assumed to appear on the right. The first two columns approximate the ball's horizontal and vertical offsets from the template center in millimeters, positive toward the toe and up. The last three describe head motion in the moving plane, right and down in millimeters and clockwise in degrees, between fitted −6 and +6 ms positions. Weak or missing fits yield NaN. A successful fit does not establish valid strike or spin.

## Short-flight image residuals

Call `vision.flight_residual.replay(movie, config, shot)` with the [club rotation setup](CLUB-ROTATION.md) and an additional `exposure` field in seconds. Club speed and wood selection are unused. `shot` contains only frozen camera ball speed in mph, launch elevation and direction in degrees. Use an undistorted, stationary 1920 × 1080 recording at 240 fps with at least 150 ms of pre-impact background. This optional analysis needs the [vision dependencies](VISION.md).

At a fixed 4,000 rpm and zero tilt, the program projects a short trajectory with constant initial acceleration and row timing. A moving disc model integrates exposure and fits subpixel centers against the median of three pre-impact backgrounds. Require at least five accepted observations spanning 1.15 m of nominal travel, starting after 3 ms and ending within 2.8 m or 115 ms. The 2.8 m cutoff assumes enough clear flight before a screen. Returns `None` for insufficient evidence. Keep the original estimates on those attempts.

The four outputs in m/s² are apparent acceleration errors across and along the projected path, first with displacement anchored at impact and then with a free intercept. Both fits absorb linear drift. Test the two anchored features against the free-intercept control on the same attempts. Only an independently recorded day can distinguish repeatable improvement from session effects. Blur, lighting, uncertain depth, exposure timing and calibration can dominate the tiny change caused by spin. A learned reduction in rate error does not establish a direct spin measurement.

## Compare on matched recordings

Produce one row per attempt in chronological order. Match reference records independently of the measured shot values. Keep all missing estimates, failed detections and absent references as NaN. Supply frozen camera estimates in `base` and primary reference values in `truth`. Both have four columns in order of horizontal strike in mm, height in mm, spin rate in rpm and signed axis in degrees.

```python
import numpy as np
from vision import club_pose, flight_residual


def extract(movie, setup):
    launch = setup["launch"]

    def parameters(difference):
        fit = club_pose.replay(movie, dict(setup, difference=difference), launch)
        return fit

    bright = parameters(False)
    motion = parameters(True)

    curve = flight_residual.replay(movie, setup, launch)
    return (
        np.full(18, np.nan) if bright is None else bright.parameters,
        np.full(18, np.nan) if motion is None else motion.parameters,
        np.full(4, np.nan) if curve is None else curve,
        launch,
        np.nan if motion is None else float(motion.wood),
    )


# attempts contains (movie, setup) pairs aligned with base and truth.
pose, difference, flight, launch, wood = map(
    np.stack, zip(*(extract(*a) for a in attempts))
)
np.savez(
    "private/poses.npz",
    base=base,
    truth=truth,
    pose=pose,
    difference=difference,
    flight=flight,
    launch=launch,
    wood=wood,
)
```

Run `python -m vision.pose_replay private/poses.npz`. Use at least 15 attempts. If an attempt has no recording, insert an all-NaN row for each image input. Counts refer to the supplied attempts. Report missed captures separately if the input only includes matched clips.

- `direct` replaces strike coordinates with the bright fit. `pose` learns a correction from position and the fitted changes in angular and linear velocity. `recoil` uses only the two linear terms.
- `anchored` and `free` test short-flight residuals with and without an impact anchor. `flight_recoil` joins the two anchored residuals with the linear recoil parameters.
- `combined` uses direct lateral strike, the pose correction for height and axis, and the flight plus recoil correction for rate. The optional second fit in `difference` enables `dual`, which uses its direct height and recoil. A missing cue preserves the corresponding frozen target. A missing baseline estimate stays missing.
- With both fits and the N × 3 `launch` array, `plane` uses the normal to club travel and ball launch from the difference fit for axis. `blend` averages both plane estimates, then takes the angular midpoint with the baseline axis. Both leave spin rate unchanged and need no reference fitting. They assume centered contact and omit gear effect. The `dual_plane` and `dual_blend` variants also use the calibrated rate and direct strike estimates from `dual`.
- An optional N-element `wood` vector (1 for a wood, 0 for an iron, NaN for unknown) enables a fixed gear-effect control. `gear` uses the [simulated contact assumptions](../vision/shot_matrix.py) without training on reference labels. It subtracts 35 rpm per mm above center from the baseline rate and subtracts 0.5° per mm toward the toe for woods or 0.12° for irons from the delivery-plane tilt. The original rate may already include off-center effects. These coefficients are hypotheses. `dual_gear` keeps the same axis but uses only the calibrated rate correction to avoid double counting height.

The [ridge correction](CLUB-ROTATION.md#compare-on-paired-data) trains separately per target with penalty 20. Five contiguous held blocks allow later swings in training. A second evaluation trains on the first two thirds only. With more than 15 rows, rolling evaluation starts with 15 earlier attempts, predicts up to six more and then expands the training pool. Report circular axis error, rate error, coverage and the number of individual shots below both 100 rpm and 1°. Session calibration assumes paired reference shots are available. Choose methods before collecting a fresh day of validation. Keep personal movies, fitted weights and paired data private.

```sh
python -m unittest tests.test_club_pose tests.test_club_template tests.test_flight_residual tests.test_pose_replay tests.test_pose_synthetic
```
