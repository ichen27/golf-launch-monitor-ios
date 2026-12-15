# From an exported full swing to a prediction

Use a frozen [paired model directory](WHOLE-SWING.md) and the [separate calibration fit](WHOLE-CALIBRATION.md) for the same mount. Export both original files from **Full swing → Clips**. Place `swing.mov` and `capture.json` together. Find impact in the video without looking at launch-monitor values. Supply its time in seconds on the native timeline from the first sample, within one frame. For example, a shot exactly two seconds after recording starts can be replayed with this command.

```sh
python -m vision.dual_study private/dual take private/take private/fit.json 2.000
```

For portrait, mount the phone on the trail-arm side. Place the lens 2.50 m behind the ball, 48 cm toward the golfer’s feet and 90 cm above the surface. Aim parallel to the target line with about 3° of downward tilt. The ball sits to the right of center in this right-handed setup. The reader requires the `trailArm` viewpoint and verifies the measured camera position and orientation separately. A face-on clip or a lens pointed straight at the ball cannot substitute for this view. Landscape keeps the angled rear station at 18°, 1.86 m radius and 89 cm lens height.

The offline reader expects 1920 × 1080 sensor samples at 240 fps and checks timing against the actual movie. It uses the recorded transform once to present portrait. It checks the camera, exposure, focal length, gravity, mount, alignment and scan direction, then crops a 16-frame window around the projected ball. Keep a 35 mm driver tee and no tee for other clubs. A capture at 120 fps can be reviewed in the app but is outside this candidate's training protocol. Preserve incomplete, interrupted or out-of-range takes as missed opportunities.

The result is experimental. A missing prediction means the tracker or solver abstained. Speed and club speed are mph, angles are degrees, impact location is mm, spin rate is rpm and distances are yards. `loft` is ball elevation, `dynamicLoft` is delivered club loft, and positive lateral outputs point right. The default flight uses still air. `calibratedLanding` contains radial carry and signed lateral distance under the fitted historical profile. See [session validation](DUAL-SESSION.md) to compare against a new export.
